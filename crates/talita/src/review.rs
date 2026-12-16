//! `round file|show`, `finding open|resolve|dismiss` and `comment add`: the
//! review record (ADR 0017). A round is filed whole; the rules are core's.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use coding_crew_core::lifecycle::{
    Event, GateFailure, TransitionContext, TransitionError, check_independence, check_remediation,
    check_round_current, check_round_owner, entry_round_owned_by, latest_external,
    round_filed_in_entry, transition,
};
use coding_crew_core::{
    Actor, Comment, CriterionStatus, EventKind, Finding, FindingStatus, Focus, Item, ItemKind,
    Round, RoundKind, Section, Severity, Status, Task, Verdict,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::envelope::{Done, Warning};
use crate::error::{Code, Failure, GateDetail};
use crate::parts;
use crate::project::Project;
use crate::runtime::SideEffect;
use crate::task::word;
use crate::write::{
    Call, NewEvent, next_part_id, own, part_not_found, required_text, text, work_file,
};

/// The flags of `round file`. `input` carries the whole round instead.
#[derive(Debug, Default)]
pub struct RoundFlags<'a> {
    pub kind: Option<&'a str>,
    pub focus: Option<&'a str>,
    pub verdict: Option<&'a str>,
    pub notes: Option<&'a str>,
    pub input: Option<&'a str>,
}

/// The round as the verb holds it, flags or input read alike.
struct RoundSpec {
    kind: RoundKind,
    focus: Focus,
    verdict: Verdict,
    notes: String,
    findings: Vec<FindingSpec>,
}

struct FindingSpec {
    reference: String,
    severity: Severity,
    description: String,
}

// ---- round

/// `round file`: the self pre-screen or the reviewer's external round, filed
/// whole, with its findings and its verdict (ADR 0017).
pub fn round_file(call: &Call, id: &str, flags: RoundFlags<'_>) -> Result<Done, Failure> {
    let spec = match flags.input {
        Some(input) => read_round(input)?,
        None => {
            let kind = parse_kind(required_flag("--kind", flags.kind)?)?;
            let focus = parse_focus(required_flag("--focus", flags.focus)?)?;
            let verdict = parse_verdict(required_flag("--verdict", flags.verdict)?)?;
            let notes = flags
                .notes
                .map(|value| text("--notes", value))
                .transpose()?
                .unwrap_or_default();
            RoundSpec {
                kind,
                focus,
                verdict,
                notes,
                findings: Vec::new(),
            }
        }
    };
    if spec.kind == RoundKind::SelfReview && !spec.findings.is_empty() {
        return Err(Failure::new(
            Code::InputInvalid,
            "a self round carries no findings: the builder fixes what it finds before finish",
        )
        .remedy(format!(
            "talita round file {id} --kind self --focus <f> --verdict ok|changes-needed"
        )));
    }
    let effect = match spec.kind {
        RoundKind::External => SideEffect::Idle,
        RoundKind::SelfReview => SideEffect::None,
    };
    // The warning belongs to the envelope's top-level `warnings` (ADR 0014),
    // as every other verb's: `file` fills it from the state it read.
    let mut warnings: Vec<Warning> = Vec::new();
    call.task_journaled_with(id, effect, |task, actor| {
        check_filing(task, actor, &spec, id)?;
        Ok(file(task, actor, spec, &mut warnings))
    })
    .map(|done| Done { warnings, ..done })
}

/// Who may file the round, in what status, against what budget, and the
/// verdict rules against the whole round (commands.md § `round file`).
fn check_filing(task: &Task, actor: &Actor, spec: &RoundSpec, id: &str) -> Result<(), Failure> {
    match spec.kind {
        RoundKind::SelfReview => {
            if !matches!(task.status, Status::Executing | Status::Remediating) {
                return Err(status_wrong(
                    id,
                    "a self round is filed in executing or remediating",
                    task.status,
                ));
            }
            owned(Section::Review, task, actor, "round file")?;
            parts::working_runner(task, actor, "rounds")?;
        }
        RoundKind::External => {
            if task.status != Status::CodeReview {
                return Err(status_wrong(
                    id,
                    "an external round is filed in code-review",
                    task.status,
                ));
            }
            owned(Section::Review, task, actor, "round file")?;
            let failures = independence_failures(task, actor);
            if !failures.is_empty() {
                return Err(gate_refusal(task, "round file", id, failures));
            }
            let filed = task.external_rounds() as u32;
            if filed >= task.review.max_rounds {
                return Err(Failure::new(
                    Code::ReviewBudgetSpent,
                    format!(
                        "the budget of {} external rounds is spent ({filed} filed); {id} takes no more",
                        task.review.max_rounds
                    ),
                )
                .remedy(verdict_call(task, actor, id)));
            }
            // One external round to a code-review entry: the reviewer that
            // filed it gives its verdict. A replacement reviewer, in a session
            // of its own, files a fresh round, which spends budget like any
            // other (human's ruling, 2026-11-30).
            if let Some(round) = latest_external(task)
                && round_filed_in_entry(task)
                && round.session == actor.session
            {
                return Err(Failure::new(
                    Code::ReviewRoundFiled,
                    format!(
                        "round {} of this code-review is filed by this session; give its verdict instead of filing another",
                        round.n
                    ),
                )
                .remedy(verdict_call(task, actor, id)));
            }
            // A failed criterion is a high finding, never a pass (reviewer
            // skill): an ok round over one would strand pass-review.
            if spec.verdict == Verdict::Ok
                && let Some(failed) = task
                    .acceptance_criteria
                    .iter()
                    .find(|c| c.effective_status() == CriterionStatus::Failed)
            {
                return Err(Failure::new(
                    Code::ReviewVerdictMismatch,
                    format!(
                        "an ok round is filed while {} failed; a failed criterion is a high finding, not a pass",
                        failed.id
                    ),
                )
                .remedy(format!(
                    "talita round file {id} --input <round>: file it changes-needed, with a high finding for {}",
                    failed.id
                )));
            }
            match spec.verdict {
                Verdict::Ok if task.open_findings() > 0 || !spec.findings.is_empty() => {
                    return Err(Failure::new(
                        Code::ReviewVerdictMismatch,
                        format!(
                            "an ok round is filed while {} finding{} would be open",
                            task.open_findings() + spec.findings.len(),
                            if task.open_findings() + spec.findings.len() == 1 {
                                ""
                            } else {
                                "s"
                            }
                        ),
                    )
                    .remedy(format!(
                        "talita round file {id} --input <round>: file it changes-needed, with its finding"
                    )));
                }
                Verdict::ChangesNeeded if spec.findings.is_empty() => {
                    return Err(Failure::new(
                        Code::ReviewVerdictMismatch,
                        "a changes-needed round names no finding",
                    )
                    .remedy(format!(
                        "talita round file {id} --input <path>: list the findings with the round"
                    )));
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// The verdict verb the round filed for this entry waits on: the only move
/// left once a round holds the review (TSK19). The budget and the round's
/// verdict choose it, as the reviewer's ruling does, for the session that
/// filed the round alone. With no round of this entry, or one that is another
/// session's, no verdict is the caller's to give and no round can be filed:
/// the escalation is the route out of code-review.
fn verdict_call(task: &Task, actor: &Actor, id: &str) -> String {
    if !entry_round_owned_by(task, actor) {
        return format!("talita task escalate {id}");
    }
    match task.review.verdict {
        Some(Verdict::Ok) => format!("talita task pass-review {id}"),
        Some(Verdict::ChangesNeeded)
            if (task.external_rounds() as u32) < task.review.max_rounds =>
        {
            format!("talita task request-changes {id}")
        }
        _ => format!("talita task escalate {id}"),
    }
}

/// The one write: the findings, the round and `review.verdict`, and the
/// events both append. The warning a repeated focus raises is appended to
/// `warnings`, the envelope's own list (ADR 0014).
fn file(
    task: &mut Task,
    actor: &Actor,
    spec: RoundSpec,
    warnings: &mut Vec<Warning>,
) -> (Value, Vec<NewEvent>) {
    let RoundSpec {
        kind,
        focus,
        verdict,
        notes,
        findings,
    } = spec;
    let now = coding_crew_core::now_rfc3339();
    let repeated = latest_external(task).is_some_and(|round| round.focus == focus);
    let n = match kind {
        RoundKind::SelfReview => 0,
        RoundKind::External => task.external_rounds() as u32 + 1,
    };
    let mut refs = BTreeMap::new();
    let mut ids = Vec::new();
    for finding in findings {
        let fid = next_part_id("FIND", task.review.findings.iter().map(|f| f.id.as_str()));
        task.review.findings.push(Finding {
            id: fid.clone(),
            severity: finding.severity,
            status: FindingStatus::Open,
            description: finding.description,
            created: now.clone(),
            ..Finding::default()
        });
        refs.insert(finding.reference, fid.clone());
        ids.push(fid);
    }
    let round = match kind {
        RoundKind::SelfReview => "self".to_string(),
        RoundKind::External => format!("external {n}"),
    };
    let mut events = vec![NewEvent::note(
        EventKind::RoundFiled,
        format!("{round}, {}, {}", word(&focus), word(&verdict)),
    )];
    for fid in &ids {
        events.push(NewEvent::note(
            EventKind::FindingRaised,
            format!("raised {fid}"),
        ));
    }
    task.review.rounds.push(Round {
        n,
        kind,
        focus,
        reviewer: actor.id.clone(),
        session: actor.session.clone(),
        verdict,
        at: now,
        notes,
        findings: ids,
        ..Round::default()
    });
    task.review.verdict = Some(verdict);
    if repeated {
        warnings.push(Warning {
            code: "review.focus_repeated",
            message: format!(
                "{} repeats the previous external round's focus",
                word(&focus)
            ),
        });
    }
    (
        json!({
            "round": task.review.rounds.last(),
            "refs": refs,
        }),
        events,
    )
}

/// `round show`: the rounds (or those numbered `n`), each with its findings.
pub fn round_show(project: &Project, id: &str, n: Option<u32>) -> Result<Done, Failure> {
    let task = project.store.load(id)?;
    let rounds: Vec<&Round> = task
        .review
        .rounds
        .iter()
        .filter(|round| n.is_none_or(|n| round.n == n))
        .collect();
    if let Some(n) = n
        && rounds.is_empty()
    {
        return Err(part_not_found(&task, &format!("round {n}")));
    }
    let views: Vec<Value> = rounds
        .iter()
        .map(|round| {
            let findings: Vec<&Finding> = round
                .findings
                .iter()
                .filter_map(|id| {
                    task.review
                        .findings
                        .iter()
                        .find(|finding| &finding.id == id)
                })
                .collect();
            json!({ "round": round, "findings": findings })
        })
        .collect();
    Ok(Done::data(json!({ "rounds": views })))
}

// ---- finding

/// `finding open`: a finding added to the reviewer's latest round, which must
/// be an external `changes-needed` round filed by this session.
pub fn finding_open(
    call: &Call,
    id: &str,
    severity: &str,
    description: &str,
) -> Result<Done, Failure> {
    let severity = parse_severity(severity)?;
    let description = required_text("--description", description)?;
    call.task_journaled(id, |task, actor| {
        if task.status != Status::CodeReview {
            return Err(status_wrong(
                id,
                "a finding is opened in code-review",
                task.status,
            ));
        }
        owned(Section::Review, task, actor, "finding open")?;
        let mut failures = round_owner_failures(task, actor);
        // The round must belong to this code-review entry, not a cycle
        // before `re-review` (ADR 0017).
        if failures.is_empty() {
            check_round_current(&mut failures, task);
        }
        if !failures.is_empty() {
            return Err(gate_refusal(task, "finding open", id, failures));
        }
        let Some(round) = latest_external(task) else {
            unreachable!("the round-owner check names the missing round");
        };
        let (n, verdict) = (round.n, round.verdict);
        if verdict != Verdict::ChangesNeeded {
            return Err(Failure::new(
                Code::ReviewVerdictMismatch,
                format!(
                    "the latest external round is {}, not changes-needed; a finding needs a changes-needed round",
                    word(&verdict)
                ),
            )
            .remedy(format!(
                "talita round file {id} --input <round>: file it changes-needed, with its finding"
            )));
        }
        let fid = next_part_id("FIND", task.review.findings.iter().map(|f| f.id.as_str()));
        task.review.findings.push(Finding {
            id: fid.clone(),
            severity,
            status: FindingStatus::Open,
            description,
            created: coding_crew_core::now_rfc3339(),
            ..Finding::default()
        });
        if let Some(latest) = task
            .review
            .rounds
            .iter_mut()
            .find(|round| round.kind == RoundKind::External && round.n == n)
        {
            latest.findings.push(fid.clone());
        }
        Ok((
            json!({ "finding": task.review.findings.iter().find(|f| f.id == fid) }),
            vec![NewEvent::note(
                EventKind::FindingRaised,
                format!("raised {fid}"),
            )],
        ))
    })
}

/// `finding resolve`: the runner's outcome on a finding, written once.
pub fn finding_resolve(
    call: &Call,
    id: &str,
    finding: &str,
    resolution: &str,
) -> Result<Done, Failure> {
    let resolution = required_text("--resolution", resolution)?;
    close(
        call,
        id,
        "finding resolve",
        finding,
        resolution,
        FindingStatus::Fixed,
    )
}

/// `finding dismiss`: the runner's reason a finding is not fixed, written once.
pub fn finding_dismiss(
    call: &Call,
    id: &str,
    finding: &str,
    reason: &str,
) -> Result<Done, Failure> {
    let reason = required_text("--reason", reason)?;
    close(
        call,
        id,
        "finding dismiss",
        finding,
        reason,
        FindingStatus::Dismissed,
    )
}

fn close(
    call: &Call,
    id: &str,
    verb: &str,
    finding_id: &str,
    resolution: String,
    outcome: FindingStatus,
) -> Result<Done, Failure> {
    call.task_journaled(id, |task, actor| {
        if task.status != Status::Remediating {
            return Err(status_wrong(
                id,
                "a finding is closed in remediating",
                task.status,
            ));
        }
        owned(Section::FindingOutcome, task, actor, verb)?;
        if task.review.findings.iter().all(|f| f.id != finding_id) {
            return Err(part_not_found(task, finding_id));
        }
        let failures = remediation_failures(task, actor);
        if !failures.is_empty() {
            return Err(gate_refusal(task, verb, id, failures));
        }
        let Some(finding) = task.finding_mut(finding_id) else {
            unreachable!("the finding was checked");
        };
        if finding.status != FindingStatus::Open {
            let state = word(&finding.status);
            return Err(Failure::new(
                Code::FindingClosed,
                format!("{finding_id} is already {state}"),
            )
            .remedy(format!("talita task show {id}")));
        }
        finding.status = outcome;
        finding.resolved = coding_crew_core::now_rfc3339();
        finding.resolution = resolution;
        Ok((
            json!({ "finding": task.review.findings.iter().find(|f| f.id == finding_id) }),
            vec![NewEvent::note(
                EventKind::FindingResolved,
                format!("{} {finding_id}", word(&outcome)),
            )],
        ))
    })
}

// ---- settle

/// `task settle`: with the review budget spent, the orchestrator turns each
/// open low or medium finding into an item and closes the task (ADR 0025).
pub fn settle(call: &Call, id: &str) -> Result<Done, Failure> {
    call.task_with_items(id, SideEffect::ReleaseIdle, |task, actor, lock| {
        let now = coding_crew_core::now_rfc3339();
        transition(
            task,
            Event::Settle,
            actor,
            &TransitionContext::default(),
            &now,
        )
        .map_err(|error| settle_refusal(error, task, id))?;
        let open: Vec<Finding> = task
            .review
            .findings
            .iter()
            .filter(|finding| finding.status == FindingStatus::Open)
            .cloned()
            .collect();
        let mut items = Vec::new();
        let mut events = Vec::new();
        let mut wrote = Vec::new();
        for finding in open {
            let item_id = lock.next_item_id()?;
            let mut item = Item::new(&item_id, finding_title(&finding.description));
            item.kind = ItemKind::Bug;
            item.body = format!(
                "From {id}, finding {} ({}), at the last review round.\n\n{}",
                finding.id,
                word(&finding.severity),
                finding.description
            );
            item.scope = finding_where(&finding.description).into_iter().collect();
            item.created = now.clone();
            item.updated = now.clone();
            lock.save_item(&item)?;
            wrote.push(work_file(&lock.item_path(&item)));
            let closed = task.finding_mut(&finding.id).expect("the finding was open");
            closed.status = FindingStatus::Fixed;
            closed.resolved = now.clone();
            closed.resolution = format!("item {item_id}");
            events.push(NewEvent::note(
                EventKind::ItemRaised,
                format!("{item_id} from {}", finding.id),
            ));
            items.push(json!({
                "id": item_id,
                "finding": finding.id,
                "severity": word(&finding.severity),
                "title": item.title,
            }));
        }
        events.push(NewEvent::new(EventKind::Settled));
        Ok((
            json!({ "status": task.status.as_str(), "items": items }),
            events,
            wrote,
        ))
    })
}

/// The item's title is the finding's heading, `## D1 [low] <title>`; a finding
/// with no heading takes its defect's first sentence, and one with neither
/// takes its first line.
fn finding_title(description: &str) -> String {
    for line in description.lines() {
        let Some(heading) = line.trim().strip_prefix("## ") else {
            continue;
        };
        let title = match heading.find(']') {
            Some(end) => heading[end + 1..].trim(),
            None => heading.trim(),
        };
        if !title.is_empty() {
            return title.to_string();
        }
    }
    let defect = description
        .lines()
        .find_map(finding_defect)
        .and_then(|defect| defect.split(". ").next())
        .map(|sentence| sentence.trim().trim_end_matches('.'))
        .filter(|sentence| !sentence.is_empty());
    if let Some(sentence) = defect {
        return sentence.to_string();
    }
    description
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// The finding's `defect` text: a `- defect: …` or `**defect:** …` line, or the
/// part of a one-line finding after `; defect:`, up to its `; scenario` or
/// `; fix:`.
fn finding_defect(line: &str) -> Option<&str> {
    let line = line.trim();
    let line = line.strip_prefix("- ").unwrap_or(line);
    let defect = line
        .strip_prefix("**defect:**")
        .or_else(|| line.strip_prefix("defect:"))
        .or_else(|| line.split_once("; defect:").map(|(_, rest)| rest))?;
    let defect = defect.split("; scenario").next().unwrap_or_default();
    let defect = defect.split("; fix:").next().unwrap_or_default().trim();
    (!defect.is_empty()).then_some(defect)
}

/// The finding's `where` line, `- where: path:line` or `**where:** path`, as
/// the item's scope.
fn finding_where(description: &str) -> Option<String> {
    description.lines().find_map(|line| {
        let line = line.trim();
        let line = line.strip_prefix("- ").unwrap_or(line);
        let value = line
            .strip_prefix("**where:**")
            .or_else(|| line.strip_prefix("where:"))?;
        let value = value.trim().trim_matches('`').trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

fn settle_refusal(error: TransitionError, task: &Task, id: &str) -> Failure {
    match error {
        TransitionError::WrongRole { role, .. } => Failure::new(
            Code::RoleWrong,
            format!("task settle needs the {} role", role.as_str()),
        )
        .remedy(format!("act as --role {}", role.as_str())),
        TransitionError::NotAnAgent => {
            Failure::new(Code::ActorNotAgent, "task settle is the orchestrator's act")
                .remedy("act as --role orchestrator")
        }
        TransitionError::WrongStatus { status, .. } => Failure::new(
            Code::StatusWrong,
            format!("task settle cannot move {id} from {}", status.as_str()),
        )
        .remedy(format!("talita task show {id}")),
        TransitionError::Cancelled => {
            Failure::new(Code::TaskCancelled, format!("{id} is cancelled"))
        }
        TransitionError::Gates(failures) => {
            let gates: Vec<GateDetail> = failures
                .into_iter()
                .map(|failure| GateDetail {
                    gate: failure.gate.to_string(),
                    detail: failure.message,
                })
                .collect();
            let count = gates.len();
            let mut calls: Vec<String> = Vec::new();
            for gate in &gates {
                let call = settle_remedy(task, id, &gate.gate);
                if !calls.contains(&call) {
                    calls.push(call);
                }
            }
            let remedy = if calls.is_empty() {
                format!("talita task show {id}")
            } else {
                calls.join("; ")
            };
            let mut failure = Failure::new(
                Code::GateRefused,
                format!(
                    "task settle is refused by {count} gate{}",
                    if count == 1 { "" } else { "s" }
                ),
            )
            .remedy(remedy);
            failure.gates = gates;
            failure
        }
    }
}

/// The call that clears a settle gate: the round the reviewer files or its
/// verdict, the clean pass a task with no finding takes, and the escalation a
/// high finding goes to once no round is left.
fn settle_remedy(task: &Task, id: &str, gate: &str) -> String {
    let spent = task.external_rounds() as u32 >= task.review.max_rounds;
    match gate {
        // A round the entry does not carry yet is filed before any verdict:
        // the verdict's call refuses until the round it is given on exists.
        "review.round_left" if !round_filed_in_entry(task) => {
            format!("talita round file {id} --input <round>")
        }
        "review.round_left" => match task.review.verdict {
            Some(Verdict::Ok) => format!("talita task pass-review {id}"),
            Some(Verdict::ChangesNeeded) => format!("talita task request-changes {id}"),
            _ => format!("talita round file {id} --input <round>"),
        },
        "review.round_current" if task.external_rounds() as u32 >= task.review.max_rounds => {
            format!("talita task escalate {id}")
        }
        "review.round_current" => format!("talita round file {id} --input <round>"),
        // With no finding open the round's own route decides: a stale last
        // round at a spent budget has the escalation as its only way out, the
        // clean verdict has `pass-review`, and a round left can still be filed.
        "review.findings_exist" => {
            if spent && !round_filed_in_entry(task) {
                format!("talita task escalate {id}")
            } else if task.review.verdict == Some(Verdict::Ok) {
                format!("talita task pass-review {id}")
            } else {
                format!("talita round file {id} --input <round>")
            }
        }
        // A high finding is settled by spending the rest of the budget in a
        // change request; only a spent budget leaves the human the decision.
        "review.finding_high" if spent => format!("talita task escalate {id}"),
        "review.finding_high" => format!("talita task request-changes {id}"),
        _ => format!("talita task show {id}"),
    }
}

// ---- comment

/// `comment add`: discussion under a finding, open or closed. Any agent role;
/// a human too (ADR 0017, `Section::Notes`).
pub fn comment_add(call: &Call, id: &str, finding: &str, body: &str) -> Result<Done, Failure> {
    let body = required_text("--body", body)?;
    call.task_journaled(id, |task, actor| {
        owned(Section::Notes, task, actor, "comment add")?;
        if task.review.findings.iter().all(|f| f.id != finding) {
            return Err(part_not_found(task, finding));
        }
        let cid = next_part_id(
            "CMT",
            task.review
                .findings
                .iter()
                .flat_map(|f| f.comments.iter().map(|c| c.id.as_str())),
        );
        let comment = Comment {
            id: cid.clone(),
            author: actor.id.clone(),
            body,
            at: coding_crew_core::now_rfc3339(),
            ..Comment::default()
        };
        let target = task.finding_mut(finding).expect("the finding was checked");
        target.comments.push(comment);
        Ok((
            json!({ "comment": task.review.findings.iter().find(|f| f.id == finding).and_then(|f| f.comments.iter().find(|c| c.id == cid)) }),
            vec![NewEvent::new(EventKind::Commented)],
        ))
    })
}

// ---- the rules talita calls in core

fn independence_failures(task: &Task, actor: &Actor) -> Vec<GateFailure> {
    let mut failures = Vec::new();
    check_independence(&mut failures, task, actor);
    failures
}

fn round_owner_failures(task: &Task, actor: &Actor) -> Vec<GateFailure> {
    let mut failures = Vec::new();
    check_round_owner(&mut failures, task, actor);
    failures
}

fn remediation_failures(task: &Task, actor: &Actor) -> Vec<GateFailure> {
    let mut failures = Vec::new();
    check_remediation(&mut failures, task, actor);
    failures
}

// ---- refusals

/// Core's ownership table, as the noun's codes: the verb names a role, so a
/// wrong role is `role.wrong`; a human is `actor.not_agent`.
fn owned(section: Section, task: &Task, actor: &Actor, verb: &str) -> Result<(), Failure> {
    match own(section, actor, task) {
        Ok(()) => Ok(()),
        Err(mut failure) if failure.code == Code::SectionNotOwned => {
            failure.code = Code::RoleWrong;
            failure.message = format!("{verb}: {}", failure.message);
            Err(failure)
        }
        Err(failure) => Err(failure),
    }
}

fn status_wrong(id: &str, when: &str, status: Status) -> Failure {
    Failure::new(
        Code::StatusWrong,
        format!("{when}; {id} is {}", status.as_str()),
    )
    .remedy(format!("talita task show {id}"))
}

/// A refused check, with every failing gate core reported. The remedy is the
/// call that clears the gate; when the budget is spent, no round can be filed
/// and the route out of code-review is the escalation.
fn gate_refusal(task: &Task, verb: &str, id: &str, failures: Vec<GateFailure>) -> Failure {
    let count = failures.len();
    let spent = task.external_rounds() as u32 >= task.review.max_rounds;
    let gates: Vec<GateDetail> = failures
        .into_iter()
        .map(|failure| GateDetail {
            gate: failure.gate.to_string(),
            detail: failure.message,
        })
        .collect();
    let remedy = gates
        .first()
        .map(|gate| match gate.gate.as_str() {
            "review.independent" => "talita session new --as <actor> --role reviewer".to_string(),
            "review.round_owner" | "review.round_current" | "review.budget_left" if spent => {
                format!("talita task escalate {id}")
            }
            "review.round_owner" | "review.round_current" => {
                format!("talita round file {id} --input <round>")
            }
            "remediation.session_distinct" => {
                "talita session new --as <actor> --role builder".to_string()
            }
            _ => format!("talita task show {id}"),
        })
        .unwrap_or_else(|| format!("talita task show {id}"));
    let mut failure = Failure::new(
        Code::GateRefused,
        format!(
            "{verb} is refused by {count} gate{}",
            if count == 1 { "" } else { "s" }
        ),
    )
    .remedy(remedy);
    failure.gates = gates;
    failure
}

// ---- input

fn required_flag<'a>(flag: &str, value: Option<&'a str>) -> Result<&'a str, Failure> {
    value.ok_or_else(|| {
        Failure::new(
            Code::UsageInvalid,
            format!("round file needs {flag} or --input"),
        )
    })
}

fn parse_kind(value: &str) -> Result<RoundKind, Failure> {
    Ok(match value {
        "self" => RoundKind::SelfReview,
        "external" => RoundKind::External,
        other => {
            return Err(Failure::new(
                Code::InputInvalid,
                format!("kind `{other}` is not one of self, external"),
            ));
        }
    })
}

fn parse_focus(value: &str) -> Result<Focus, Failure> {
    Ok(match value {
        "spec-compliance" => Focus::SpecCompliance,
        "edge-cases" => Focus::EdgeCases,
        "security" => Focus::Security,
        "empirical" => Focus::Empirical,
        "design" => Focus::Design,
        "fixes" => Focus::Fixes,
        other => {
            return Err(Failure::new(
                Code::InputInvalid,
                format!(
                    "focus `{other}` is not one of spec-compliance, edge-cases, security, empirical, design, fixes"
                ),
            ));
        }
    })
}

fn parse_verdict(value: &str) -> Result<Verdict, Failure> {
    Ok(match value {
        "ok" => Verdict::Ok,
        "changes-needed" => Verdict::ChangesNeeded,
        other => {
            return Err(Failure::new(
                Code::InputInvalid,
                format!("verdict `{other}` is not one of ok, changes-needed"),
            ));
        }
    })
}

fn parse_severity(value: &str) -> Result<Severity, Failure> {
    Ok(match value {
        "low" => Severity::Low,
        "medium" => Severity::Medium,
        "high" => Severity::High,
        other => {
            return Err(Failure::new(
                Code::InputInvalid,
                format!("severity `{other}` is not one of low, medium, high"),
            ));
        }
    })
}

/// The closed input schema of `--input` (commands.md § `round file`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputRound {
    kind: String,
    focus: String,
    verdict: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    findings: Vec<InputFinding>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputFinding {
    #[serde(rename = "ref")]
    reference: String,
    severity: String,
    description: String,
}

fn read_round(input: &str) -> Result<RoundSpec, Failure> {
    let read = if input == "-" {
        let mut buffer = String::new();
        std::io::stdin().read_to_string(&mut buffer).map(|_| buffer)
    } else {
        std::fs::read_to_string(input)
    };
    let text =
        read.map_err(|error| Failure::new(Code::InputInvalid, format!("--input: {error}")))?;
    let round: InputRound = serde_json::from_str(&text)
        .map_err(|error| Failure::new(Code::InputInvalid, format!("--input: {error}")))?;
    let kind = parse_kind(&round.kind)?;
    let focus = parse_focus(&round.focus)?;
    let verdict = parse_verdict(&round.verdict)?;
    let mut seen = BTreeSet::new();
    let mut findings = Vec::new();
    for finding in round.findings {
        let reference = non_empty("finding ref", &finding.reference)?;
        if !seen.insert(reference.clone()) {
            return Err(Failure::new(
                Code::InputInvalid,
                format!("finding ref `{reference}` is repeated"),
            ));
        }
        findings.push(FindingSpec {
            reference,
            severity: parse_severity(&finding.severity)?,
            description: non_empty("finding description", &finding.description)?,
        });
    }
    Ok(RoundSpec {
        kind,
        focus,
        verdict,
        notes: round.notes.unwrap_or_default(),
        findings,
    })
}

/// A value of the JSON input, stored verbatim: `@` is not a file here.
fn non_empty(label: &str, value: &str) -> Result<String, Failure> {
    if value.trim().is_empty() {
        return Err(Failure::new(
            Code::InputInvalid,
            format!("{label} is empty"),
        ));
    }
    Ok(value.to_string())
}
