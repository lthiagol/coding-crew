//! `task groom|approve|start|finish|pass-review|request-changes|re-review|
//! escalate|resume|reopen`, and the overlays
//! `block|unblock|defer|undefer|cancel`. Every move runs core's gates and
//! reports each one that fails.

use coding_crew_core::lifecycle::{
    Event, TransitionContext, TransitionError, stranded_reviewer, transition,
};
use coding_crew_core::{Actor, EventKind, Status, StepStatus, Task};
use serde_json::{Value, json};

use crate::claim;
use crate::envelope::Done;
use crate::error::{Code, Failure, GateDetail};
use crate::parts::settle_calls;
use crate::runtime::SideEffect;
use crate::write::{Call, NewEvent, dependency_statuses, required_text, text};

/// One lifecycle move under the project lock: core's gates, talita's codes,
/// and the records the move owes.
fn apply(
    call: &Call,
    id: &str,
    verb: &str,
    event: Event,
    overlay_reason: Option<&str>,
    instructed_by: Option<&str>,
    grant_rounds: u32,
) -> Result<Done, Failure> {
    let effect = match event {
        Event::Finish | Event::ReReview => SideEffect::Idle,
        Event::PassReview | Event::Escalate => SideEffect::ReleaseIdle,
        Event::Cancel | Event::ResumeWork | Event::Reopen | Event::Unapprove => SideEffect::Release,
        _ => SideEffect::None,
    };
    call.task_journaled_with(id, effect, |task, actor| {
        match event {
            Event::Unblock if task.overlays.blocked.is_none() => {
                return Err(overlay_absent(id, "blocked"));
            }
            Event::Undefer if task.overlays.deferred.is_none() => {
                return Err(overlay_absent(id, "deferred"));
            }
            _ => {}
        }

        let now = coding_crew_core::now_rfc3339();
        // Only `start` reads the dependencies: a damaged one must not refuse
        // any other move.
        let statuses = if event == Event::Start {
            dependency_statuses(&call.project.store, task)?
        } else {
            Default::default()
        };
        let done = |dependency: &str| statuses.get(dependency) == Some(&Status::Done);
        let ctx = TransitionContext {
            dependency_done: Some(&done),
            reason: overlay_reason,
        };
        transition(task, event, actor, &ctx, &now)
            .map_err(|error| refused(error, verb, id, event, task, actor))?;

        // `human.instructed` is the task model's gate, checked here: the flag
        // must name the human who decided (ADR 0015). The status is checked
        // first, inside `transition`, as every gate follows it.
        if matches!(event, Event::ResumeWork | Event::Reopen | Event::Unapprove)
            && instructed_by.is_none()
        {
            return Err(gate_refusal(
                task,
                actor,
                verb,
                id,
                vec![GateDetail {
                    gate: "human.instructed".to_string(),
                    detail: "the move carries no --instructed-by".to_string(),
                }],
            ));
        }

        if grant_rounds > 0 {
            task.review.max_rounds = task
                .review
                .max_rounds
                .checked_add(grant_rounds)
                .ok_or_else(|| {
                    Failure::new(
                        Code::InputInvalid,
                        "--grant-rounds overflows the round budget",
                    )
                })?;
        } else if matches!(event, Event::ResumeWork | Event::Reopen)
            && task.external_rounds() as u32 >= task.review.max_rounds
        {
            // A resume or a reopen continues the work, and the review it goes
            // back to needs a round to file: a spent budget gains one round.
            // A granted resume is not skipped for its raised `max_rounds`
            // either (TSK19).
            task.review.max_rounds = task.external_rounds() as u32 + 1;
        }
        // Cancel releases a live claim (ADR 0020); an expired one holds
        // nothing and stays as the record it is. Resume and reopen release
        // the claim whatever its lease, so the next runner takes the task
        // fresh (ADR 0020). A resume into remediating keeps it: the claim
        // names the executing session the fix builder must differ from, as
        // after `request-changes` (ruling A7).
        let mut released = None;
        if event == Event::ResumeWork && task.status == Status::Remediating {
            released = Some(false);
        } else if matches!(event, Event::Cancel) {
            let live = task
                .claim
                .as_ref()
                .is_some_and(|claim| !claim.lease_expired(&now));
            if live {
                task.claim = None;
            }
            released = Some(live);
        } else if matches!(event, Event::ResumeWork | Event::Reopen | Event::Unapprove) {
            released = Some(task.claim.take().is_some());
        }

        let events = events(task, event, overlay_reason, instructed_by, released);
        Ok((
            data(task, event, overlay_reason, instructed_by, released),
            events,
        ))
    })
}

/// The journal events this move appends (ADR 0018): its kind, and the note
/// the decision names.
fn events(
    task: &Task,
    event: Event,
    reason: Option<&str>,
    instructed_by: Option<&str>,
    released: Option<bool>,
) -> Vec<NewEvent> {
    let note = |kind, text: String| NewEvent::note(kind, text);
    let mut events = match event {
        Event::Groom => vec![NewEvent::new(EventKind::Groomed)],
        Event::Approve => vec![instructed(EventKind::Approved, instructed_by, None)],
        Event::Unapprove => vec![instructed(EventKind::Groomed, instructed_by, reason)],
        Event::Start => vec![NewEvent::new(EventKind::Started)],
        Event::Finish => vec![NewEvent::new(EventKind::ReviewRequested)],
        Event::PassReview => vec![NewEvent::new(EventKind::Completed)],
        // `settle` writes its own events beside the items it raises (ADR 0025).
        Event::Settle => vec![NewEvent::new(EventKind::Settled)],
        Event::RequestChanges => vec![NewEvent::new(EventKind::ChangesRequested)],
        Event::ReReview => {
            let after = task
                .review
                .re_reviews
                .last()
                .map(|record| record.after_round)
                .unwrap_or(0);
            vec![note(EventKind::Remediated, format!("after round {after}"))]
        }
        Event::Escalate => vec![NewEvent::new(EventKind::Escalated)],
        Event::ResumeWork => vec![instructed(EventKind::Resumed, instructed_by, reason)],
        Event::Reopen => vec![instructed(EventKind::Reopened, instructed_by, reason)],
        Event::Block => vec![note(
            EventKind::Blocked,
            reason.unwrap_or_default().to_string(),
        )],
        Event::Unblock => vec![NewEvent::new(EventKind::Unblocked)],
        Event::Defer => vec![note(
            EventKind::Deferred,
            reason.unwrap_or_default().to_string(),
        )],
        Event::Undefer => vec![NewEvent::new(EventKind::Undeferred)],
        Event::Cancel => vec![note(
            EventKind::Cancelled,
            reason.unwrap_or_default().to_string(),
        )],
    };
    // A move that released a claim journals the release after its own event
    // (ADR 0018); the release carries the move's reason.
    if released == Some(true)
        && matches!(
            event,
            Event::Cancel | Event::ResumeWork | Event::Reopen | Event::Unapprove
        )
    {
        events.push(note(
            EventKind::Released,
            reason.unwrap_or_default().to_string(),
        ));
    }
    events
}

/// The event a human's decision appends (ADR 0015): its note reads
/// `instructed by <human>`, with the move's reason after it when the move has
/// one. No flag, no note.
fn instructed(kind: EventKind, instructed_by: Option<&str>, reason: Option<&str>) -> NewEvent {
    let Some(human) = instructed_by else {
        return NewEvent::new(kind);
    };
    match reason {
        Some(reason) => NewEvent::note(kind, format!("instructed by {human}: {reason}")),
        None => NewEvent::note(kind, format!("instructed by {human}")),
    }
}

/// What the verb returns: the status it moved to, and what the move wrote.
fn data(
    task: &Task,
    event: Event,
    reason: Option<&str>,
    instructed_by: Option<&str>,
    released: Option<bool>,
) -> Value {
    let mut data = json!({
        "status": task.status.as_str(),
        "status_since": task.status_since,
    });
    if let Some(human) = instructed_by {
        data["instructed_by"] = json!(human);
    }
    if let Some(released) = released {
        data["released"] = json!(released);
    }
    if let Some(reason) =
        reason.filter(|_| matches!(event, Event::Block | Event::Defer | Event::Cancel))
    {
        data["reason"] = json!(reason);
    }
    match event {
        Event::Approve | Event::Unapprove => data["planned_by"] = json!(task.planned_by),
        Event::ResumeWork | Event::Reopen => data["max_rounds"] = json!(task.review.max_rounds),
        Event::ReReview => {
            data["after_round"] = json!(
                task.review
                    .re_reviews
                    .last()
                    .map(|record| record.after_round)
            );
            data["re_reviews"] = json!(task.review.re_reviews.len());
        }
        Event::Block | Event::Unblock | Event::Defer | Event::Undefer | Event::Cancel => {
            data["overlays"] = json!(task.overlays);
        }
        _ => {}
    }
    data
}

/// The failure of a refused transition, with the role or every failing gate.
/// A start or finish by someone other than the claim's holder is the holder's
/// refusal (`claim.not_holder`), not the gates' (ADR 0020).
fn refused(
    error: TransitionError,
    verb: &str,
    id: &str,
    event: Event,
    task: &Task,
    actor: &Actor,
) -> Failure {
    match error {
        TransitionError::Gates(_)
            if matches!(event, Event::Start | Event::Finish)
                && task.claim.is_some()
                && !claim::holds(task, actor) =>
        {
            claim::not_holder(task, id)
        }
        TransitionError::WrongRole { role, .. } => Failure::new(
            Code::RoleWrong,
            format!("{verb} needs the {} role", role.as_str()),
        )
        .remedy(format!("act as --role {}", role.as_str())),
        TransitionError::NotAnAgent => {
            Failure::new(Code::ActorNotAgent, format!("{verb} is an agent's act"))
                .remedy(human_route(id, event))
        }
        TransitionError::WrongStatus { status, .. } => Failure::new(
            Code::StatusWrong,
            format!("{verb} cannot move {id} from {}", status.as_str()),
        )
        .remedy(format!("talita task show {id}")),
        TransitionError::Cancelled => {
            Failure::new(Code::TaskCancelled, format!("{id} is cancelled"))
        }
        TransitionError::Gates(failures) => gate_refusal(
            task,
            actor,
            verb,
            id,
            failures
                .into_iter()
                .map(|failure| GateDetail {
                    gate: failure.gate.to_string(),
                    detail: failure.message,
                })
                .collect(),
        ),
    }
}

/// A human's route to a role-gated verb (ADR 0015): the creator agent records
/// the decision with the human's name. The verbs that take `--instructed-by`
/// name that call; every other verb names the role that owns it.
fn human_route(id: &str, event: Event) -> String {
    match event {
        Event::Approve => {
            format!("a planner agent records it: talita task approve {id} --instructed-by <human>")
        }
        Event::Unapprove => format!(
            "a planner agent records it: talita task unapprove {id} --instructed-by <human> --reason <t>"
        ),
        Event::ResumeWork => format!(
            "a planner agent records it: talita task resume {id} --instructed-by <human> --reason <t>"
        ),
        Event::Reopen => format!(
            "a planner agent records it: talita task reopen {id} --instructed-by <human> --reason <t>"
        ),
        _ => event
            .required_role()
            .map(|role| format!("act as --role {}", role.as_str()))
            .unwrap_or_else(|| format!("talita task show {id}")),
    }
}

fn gate_refusal(
    task: &Task,
    actor: &Actor,
    verb: &str,
    id: &str,
    gates: Vec<GateDetail>,
) -> Failure {
    let count = gates.len();
    let calls = gate_remedies(task, actor, verb, id, &gates);
    let remedy = if calls.is_empty() {
        format!("talita task show {id}")
    } else {
        calls.join("; ")
    };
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

/// The calls that clear every failing gate, in the gates' order and without
/// repeats: the remedy is the next calls, one per gate (ADR 0014).
fn gate_remedies(
    task: &Task,
    actor: &Actor,
    verb: &str,
    id: &str,
    gates: &[GateDetail],
) -> Vec<String> {
    let mut calls: Vec<String> = Vec::new();
    for gate in gates {
        let found = if gate.gate == "steps.settled" {
            unsettled_step_calls(task, id)
        } else {
            vec![gate_remedy(task, actor, verb, id, gate)]
        };
        for call in found {
            if !calls.contains(&call) {
                calls.push(call);
            }
        }
    }
    calls
}

/// The calls that settle each step not yet settled, named by its id: a failed
/// step is retried or skipped, any other is done.
fn unsettled_step_calls(task: &Task, id: &str) -> Vec<String> {
    task.steps
        .iter()
        .filter(|s| !matches!(s.status, StepStatus::Done | StepStatus::Skipped))
        .map(|s| match s.status {
            StepStatus::Failed => settle_calls(id, &s.id),
            _ => format!("talita step done {id} {}", s.id),
        })
        .collect()
}

/// The command that moves a failing gate forward, when one exists. A remedy
/// names the call that unblocks, never the verb that was just refused.
fn gate_remedy(task: &Task, actor: &Actor, verb: &str, id: &str, gate: &GateDetail) -> String {
    let criterion = criterion_of(&gate.detail).unwrap_or("<ACCEPT>");
    match gate.gate.as_str() {
        "intent.outcome_present" => format!("talita task describe {id} --outcome <t>"),
        "criteria.present" => {
            format!("talita criterion add {id} --description <t> --verification <t>")
        }
        "criteria.verified" => {
            format!("talita criterion revise {id} {criterion} --verification <cmd>")
        }
        "scope.out_of_scope_declared" => format!("talita scope exclude {id} --item <t>"),
        "questions.resolved" => format!("talita question answer {id} <QST> --answer <t>"),
        "criteria.covered" => {
            format!("talita step add {id} --action <t> --done-when <t> --covers <ACCEPT>")
        }
        "steps.done_when_present" => format!("talita step revise {id} <STP> --done-when <t>"),
        "task.claimed" => format!("talita claim take {id}"),
        "claim.held" => format!("talita claim show {id}"),
        "criteria.proven" if gate.detail.contains("without a reason") => {
            format!("talita criterion explain {id} {criterion} --failure-reason <t>")
        }
        "criteria.proven" if gate.detail.contains("without a deferral") => {
            format!("talita criterion undefer {id} {criterion}")
        }
        "evidence.attached" | "criteria.proven" => {
            format!("talita evidence run {id} {criterion}")
        }
        "self_round.filed" => {
            format!("talita round file {id} --kind self --focus spec-compliance --verdict ok")
        }
        "review.findings_exist" => {
            format!("talita finding open {id} --severity <s> --description <t>")
        }
        "review.findings_closed" | "review.no_open_findings" => {
            format!("talita finding resolve {id} <FIND> --resolution <t>")
        }
        // No round can be filed and the verdict is not this reviewer's to
        // give: the human's is the only move left (TSK19).
        "review.verdict_changes_needed"
        | "review.verdict_ok"
        | "review.round_current"
        | "review.round_owner"
        | "review.budget_left"
            if stranded_reviewer(task, actor) =>
        {
            format!("talita task escalate {id}")
        }
        "review.verdict_changes_needed"
        | "review.budget_exhausted"
        | "review.round_current"
        | "review.round_owner" => format!("talita round file {id} --input <round>"),
        "review.verdict_ok" => {
            format!("talita round file {id} --kind external --focus <f> --verdict ok")
        }
        // The ok round is filed, so this session files no other and cannot
        // escalate: a replacement reviewer files the changes-needed round.
        "review.criteria_not_failed" => format!(
            "talita session new --as <actor> --role reviewer, then talita round file {id} --input <round>: changes-needed, with a high finding for {criterion}"
        ),
        "review.independent" => "talita session new --as <actor> --role reviewer".to_string(),
        "remediation.session_distinct" => {
            "talita session new --as <actor> --role builder".to_string()
        }
        "overlay.reason_present" => format!("talita {verb} {id} --reason <t>"),
        "human.instructed" => {
            format!("talita {verb} {id} --instructed-by <human> --reason <t>")
        }
        _ => format!("talita task show {id}"),
    }
}

/// The criterion a gate's detail names, when it names one. Core's details
/// begin with the criterion's id.
fn criterion_of(detail: &str) -> Option<&str> {
    let first = detail.split_whitespace().next()?;
    let number = first.strip_prefix("ACCEPT-")?;
    (number.chars().all(|c| c.is_ascii_digit()) && !number.is_empty()).then_some(first)
}

fn overlay_absent(id: &str, overlay: &str) -> Failure {
    Failure::new(
        Code::OverlayAbsent,
        format!("{id} carries no {overlay} overlay"),
    )
    .remedy(format!("talita task show {id}"))
}

// ---- transitions

pub fn groom(call: &Call, id: &str) -> Result<Done, Failure> {
    apply(call, id, "task groom", Event::Groom, None, None, 0)
}

pub fn approve(call: &Call, id: &str, instructed_by: Option<&str>) -> Result<Done, Failure> {
    let instructed = instructed_by
        .map(|human| required_text("--instructed-by", human))
        .transpose()?;
    apply(
        call,
        id,
        "task approve",
        Event::Approve,
        None,
        instructed.as_deref(),
        0,
    )
}

pub fn unapprove(
    call: &Call,
    id: &str,
    instructed_by: Option<&str>,
    reason: &str,
) -> Result<Done, Failure> {
    // The journal's `groomed` event records the reason (ADR 0022).
    let reason = required_text("--reason", reason)?;
    let instructed = instructed_by
        .map(|human| required_text("--instructed-by", human))
        .transpose()?;
    apply(
        call,
        id,
        "task unapprove",
        Event::Unapprove,
        Some(&reason),
        instructed.as_deref(),
        0,
    )
}

pub fn start(call: &Call, id: &str) -> Result<Done, Failure> {
    apply(call, id, "task start", Event::Start, None, None, 0)
}

pub fn finish(call: &Call, id: &str) -> Result<Done, Failure> {
    apply(call, id, "task finish", Event::Finish, None, None, 0)
}

pub fn pass_review(call: &Call, id: &str) -> Result<Done, Failure> {
    apply(
        call,
        id,
        "task pass-review",
        Event::PassReview,
        None,
        None,
        0,
    )
}

pub fn request_changes(call: &Call, id: &str) -> Result<Done, Failure> {
    apply(
        call,
        id,
        "task request-changes",
        Event::RequestChanges,
        None,
        None,
        0,
    )
}

pub fn re_review(call: &Call, id: &str) -> Result<Done, Failure> {
    apply(call, id, "task re-review", Event::ReReview, None, None, 0)
}

pub fn escalate(call: &Call, id: &str) -> Result<Done, Failure> {
    apply(call, id, "task escalate", Event::Escalate, None, None, 0)
}

pub fn resume(
    call: &Call,
    id: &str,
    instructed_by: Option<&str>,
    reason: &str,
    grant_rounds: Option<u32>,
) -> Result<Done, Failure> {
    // The journal's `resumed` event records the reason (ADR 0018).
    let reason = required_text("--reason", reason)?;
    let instructed = instructed_by
        .map(|human| required_text("--instructed-by", human))
        .transpose()?;
    apply(
        call,
        id,
        "task resume",
        Event::ResumeWork,
        Some(&reason),
        instructed.as_deref(),
        grant_rounds.unwrap_or(0),
    )
}

pub fn reopen(
    call: &Call,
    id: &str,
    instructed_by: Option<&str>,
    reason: &str,
    grant_rounds: Option<u32>,
) -> Result<Done, Failure> {
    // The journal's `reopened` event records the reason (ADR 0018).
    let reason = required_text("--reason", reason)?;
    let instructed = instructed_by
        .map(|human| required_text("--instructed-by", human))
        .transpose()?;
    apply(
        call,
        id,
        "task reopen",
        Event::Reopen,
        Some(&reason),
        instructed.as_deref(),
        grant_rounds.unwrap_or(0),
    )
}

// ---- overlays

pub fn block(call: &Call, id: &str, reason: Option<&str>) -> Result<Done, Failure> {
    let reason = reason.map(|value| text("--reason", value)).transpose()?;
    apply(
        call,
        id,
        "task block",
        Event::Block,
        reason.as_deref(),
        None,
        0,
    )
}

pub fn unblock(call: &Call, id: &str) -> Result<Done, Failure> {
    apply(call, id, "task unblock", Event::Unblock, None, None, 0)
}

pub fn defer(call: &Call, id: &str, reason: Option<&str>) -> Result<Done, Failure> {
    let reason = reason.map(|value| text("--reason", value)).transpose()?;
    apply(
        call,
        id,
        "task defer",
        Event::Defer,
        reason.as_deref(),
        None,
        0,
    )
}

pub fn undefer(call: &Call, id: &str) -> Result<Done, Failure> {
    apply(call, id, "task undefer", Event::Undefer, None, None, 0)
}

pub fn cancel(call: &Call, id: &str, reason: Option<&str>) -> Result<Done, Failure> {
    let reason = reason.map(|value| text("--reason", value)).transpose()?;
    apply(
        call,
        id,
        "task cancel",
        Event::Cancel,
        reason.as_deref(),
        None,
        0,
    )
}
