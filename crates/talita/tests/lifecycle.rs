//! Task lifecycle (T7) through the real binary, against scratch projects under
//! the temp dir: every transition, the overlays, `planned_by`, `--instructed-by`
//! and `--grant-rounds`.
//!
//! The claim, the work and the review go through talita's verbs; `edit` is
//! left only for records no verb writes (a criterion's verification after
//! approval).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use coding_crew_core::{
    Activity, CriterionStatus, EventKind, FindingStatus, Status, StepStatus, Store, Task, Verdict,
};
use serde_json::Value;

const ENVS: [&str; 6] = [
    "TALITA_PROJECT",
    "TALITA_ACTOR",
    "TALITA_ROLE",
    "TALITA_SESSION",
    "TALITA_NATIVE_SESSION",
    "TALITA_NOW",
];

const CREATOR: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "creator-1"),
    ("TALITA_ROLE", "planner"),
    ("TALITA_SESSION", "ses-planner-creator-1-hc3d6ygafk2m"),
];

const RUNNER: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "runner-1"),
    ("TALITA_ROLE", "builder"),
    ("TALITA_SESSION", "ses-builder-runner-1-vt4ybmqe7zja"),
];

const RUNNER2: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "runner-2"),
    ("TALITA_ROLE", "builder"),
    ("TALITA_SESSION", "ses-builder-runner-2-xq5kdl2nwbte"),
];

const REVIEWER: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "reviewer-1"),
    ("TALITA_ROLE", "reviewer"),
    ("TALITA_SESSION", "ses-reviewer-reviewer-1-md7rtz3pcyhs"),
];

const HUMAN: [(&str, &str); 2] = [("TALITA_ACTOR", "luiz"), ("TALITA_ROLE", "human")];

/// A fresh scratch project for one test.
fn project(name: &str) -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::Builder::new()
        .prefix(&format!("talita-lifecycle-{name}-"))
        .tempdir()
        .expect("scratch dir");
    let dir = fs::canonicalize(scratch.path()).expect("canonical scratch dir");
    applied(talita(&dir, &CREATOR, &["project", "init"]), "project init");
    (scratch, dir)
}

fn talita(cwd: &Path, env: &[(&str, &str)], args: &[&str]) -> (Value, i32) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_talita"));
    command.current_dir(cwd).args(args).stdin(Stdio::null());
    for name in ENVS {
        command.env_remove(name);
    }
    command.envs(env.iter().copied());
    let output = command.output().expect("talita runs");
    let stdout = String::from_utf8(output.stdout).expect("utf-8");
    assert!(output.stderr.is_empty(), "{args:?}: stderr");
    assert_eq!(stdout.lines().count(), 1, "{args:?}: {stdout:?}");
    let envelope: Value = serde_json::from_str(&stdout).expect("JSON envelope");
    (envelope, output.status.code().expect("an exit code"))
}

/// `talita` with its clock set to `now` (`TALITA_NOW`, test-only): the records
/// of a finish are dated against the claim's instant, not the wall clock's.
fn talita_at(cwd: &Path, now: &str, env: &[(&str, &str)], args: &[&str]) -> (Value, i32) {
    let mut env = env.to_vec();
    env.push(("TALITA_NOW", now));
    talita(cwd, &env, args)
}

fn applied(result: (Value, i32), command: &str) -> Value {
    let (envelope, status) = result;
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["command"], command);
    assert_eq!(status, 0);
    envelope
}

fn refused(result: (Value, i32), command: &str, code: &str, exit: i32) -> Value {
    let (envelope, status) = result;
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], command, "{envelope}");
    assert_eq!(envelope["error"]["code"], code, "{envelope}");
    assert_eq!(status, exit, "{envelope}");
    envelope
}

/// The gate names of a refusal, in core's order.
fn gates(envelope: &Value) -> Vec<&str> {
    envelope["error"]["gates"]
        .as_array()
        .expect("a gate list")
        .iter()
        .map(|gate| gate["gate"].as_str().expect("a gate name"))
        .collect()
}

fn store(dir: &Path) -> Store {
    Store::for_project(dir)
}

fn read(dir: &Path, id: &str) -> Task {
    store(dir).load(id).expect("the task")
}

/// The one file of `id` in the scratch project.
fn file_of(dir: &Path, id: &str) -> PathBuf {
    let prefix = format!("{id}-");
    let mut found: Vec<PathBuf> = fs::read_dir(dir.join("coding-crew").join("work"))
        .expect("the work folder")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(&prefix) && name.ends_with(".json"))
        })
        .collect();
    assert_eq!(found.len(), 1, "{id}: {found:?}");
    found.pop().unwrap()
}

/// A write of what no talita verb writes, saved under the project lock.
fn edit(dir: &Path, id: &str, change: impl FnOnce(&mut Task)) {
    let store = store(dir);
    let lock = store.lock().expect("the lock");
    let mut task = lock.load(id).expect("the task");
    change(&mut task);
    lock.save(&mut task).expect("the write");
}

/// `runner-1` takes the claim.
fn claim(dir: &Path, id: &str) {
    applied(talita(dir, &RUNNER, &["claim", "take", id]), "claim take");
}

fn create(dir: &Path, title: &str) -> String {
    applied(
        talita(dir, &CREATOR, &["task", "create", "--title", title]),
        "task create",
    )["data"]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// `draft` → `groomed`: the outcome, one criterion and the out-of-scope.
fn groom(dir: &Path, id: &str) {
    applied(
        talita(
            dir,
            &CREATOR,
            &["task", "describe", id, "--outcome", "it works"],
        ),
        "task describe",
    );
    applied(
        talita(
            dir,
            &CREATOR,
            &["scope", "exclude", id, "--item", "not this"],
        ),
        "scope exclude",
    );
    applied(
        talita(
            dir,
            &CREATOR,
            &[
                "criterion",
                "add",
                id,
                "--description",
                "it works",
                "--verification",
                "echo it works",
            ],
        ),
        "criterion add",
    );
    let done = applied(talita(dir, &CREATOR, &["task", "groom", id]), "task groom");
    assert_eq!(done["data"]["status"], "groomed", "{done}");
}

/// `groomed` → `approved`: a covering step, then the approval.
fn approve(dir: &Path, id: &str) {
    applied(
        talita(
            dir,
            &CREATOR,
            &[
                "step",
                "add",
                id,
                "--action",
                "do the work",
                "--done-when",
                "the work is done",
                "--covers",
                "ACCEPT-01",
            ],
        ),
        "step add",
    );
    let done = applied(
        talita(
            dir,
            &CREATOR,
            &["task", "approve", id, "--instructed-by", "luiz"],
        ),
        "task approve",
    );
    assert_eq!(done["data"]["status"], "approved", "{done}");
    assert_eq!(
        done["data"]["planned_by"], "ses-planner-creator-1-hc3d6ygafk2m",
        "{done}"
    );
    assert_eq!(
        read(dir, id).planned_by.as_deref(),
        Some("ses-planner-creator-1-hc3d6ygafk2m")
    );
}

/// `approved` → `executing`: the claim, then the start.
fn start(dir: &Path, id: &str) {
    claim(dir, id);
    let done = applied(talita(dir, &RUNNER, &["task", "start", id]), "task start");
    assert_eq!(done["data"]["status"], "executing", "{done}");
}

/// The work `executing` → `code-review` needs: a settled step, the evidence
/// and the self round.
fn settle(dir: &Path, id: &str) {
    if read(dir, id).steps[0].status != StepStatus::Done {
        applied(
            talita(dir, &RUNNER, &["step", "done", id, "STP-01"]),
            "step done",
        );
    }
    applied(
        talita(dir, &RUNNER, &["evidence", "run", id, "ACCEPT-01"]),
        "evidence run",
    );
    applied(
        talita(
            dir,
            &RUNNER,
            &[
                "round",
                "file",
                id,
                "--kind",
                "self",
                "--focus",
                "spec-compliance",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
    );
}

/// `executing` → `code-review`.
fn finish(dir: &Path, id: &str) {
    settle(dir, id);
    let done = applied(talita(dir, &RUNNER, &["task", "finish", id]), "task finish");
    assert_eq!(done["data"]["status"], "code-review", "{done}");
}

/// `reviewer-1` files external round `n`, with `finding` opened by it.
fn file_round(dir: &Path, id: &str, n: u32, verdict: Verdict, finding: Option<&str>) {
    let verdict = match verdict {
        Verdict::Ok => "ok",
        Verdict::ChangesNeeded => "changes-needed",
    };
    let findings: Vec<Value> = finding
        .map(|_| serde_json::json!({"ref": "D", "severity": "high", "description": "a defect"}))
        .into_iter()
        .collect();
    let round = serde_json::json!({
        "kind": "external",
        "focus": "edge-cases",
        "verdict": verdict,
        "findings": findings,
    });
    // The round's input file, not a task file.
    let input = dir.join("round.json");
    fs::write(&input, serde_json::to_vec(&round).expect("json")).expect("the round file");
    let filed = applied(
        talita(
            dir,
            &REVIEWER,
            &["round", "file", id, "--input", input.to_str().unwrap()],
        ),
        "round file",
    );
    assert_eq!(filed["data"]["round"]["n"], n, "{filed}");
    if let Some(finding) = finding {
        assert_eq!(filed["data"]["refs"]["D"], finding, "{filed}");
    }
}

/// `runner-2`, a session apart from the executor's, fixes every open finding.
fn close_findings(dir: &Path, id: &str) {
    let open: Vec<String> = read(dir, id)
        .review
        .findings
        .iter()
        .filter(|finding| finding.status == FindingStatus::Open)
        .map(|finding| finding.id.clone())
        .collect();
    for finding in open {
        applied(
            talita(
                dir,
                &RUNNER2,
                &["finding", "resolve", id, &finding, "--resolution", "fixed"],
            ),
            "finding resolve",
        );
    }
}

#[test]
fn usage_and_store_refusals() {
    let (_scratch, dir) = project("inputs");
    let id = create(&dir, "Refusals of input");

    // `resume` needs its reason at the parser.
    refused(
        talita(&dir, &CREATOR, &["task", "resume", &id]),
        "task resume",
        "usage.invalid",
        2,
    );
    // An empty reason names no decision.
    refused(
        talita(&dir, &CREATOR, &["task", "reopen", &id, "--reason", ""]),
        "task reopen",
        "input.invalid",
        2,
    );
    // A task the project does not hold.
    refused(
        talita(&dir, &CREATOR, &["task", "groom", "TSK99"]),
        "task groom",
        "task.not_found",
        3,
    );

    // A stale revision refuses before the gates run.
    let revision = read(&dir, &id).revision;
    let stale = revision.saturating_sub(1).to_string();
    refused(
        talita(
            &dir,
            &CREATOR,
            &["--expect-revision", &stale, "task", "groom", &id],
        ),
        "task groom",
        "conflict.revision",
        6,
    );

    // A file that does not parse.
    fs::write(file_of(&dir, &id), "{ not json").expect("the broken file");
    refused(
        talita(&dir, &CREATOR, &["task", "groom", &id]),
        "task groom",
        "store.unreadable",
        7,
    );
}

#[test]
fn every_status_a_fixture_holds_is_reached_through_talita() {
    let (_scratch, dir) = project("statuses");
    let c = &CREATOR;
    let mut reached: BTreeSet<String> = BTreeSet::new();

    // draft
    let id = create(&dir, "Walk the lifecycle");
    reached.insert("draft".to_string());

    // groomed
    groom(&dir, &id);
    reached.insert("groomed".to_string());

    // approved: planned_by is the approving creator's session, and the
    // content is frozen.
    approve(&dir, &id);
    refused(
        talita(
            &dir,
            c,
            &["task", "describe", &id, "--outcome", "something else"],
        ),
        "task describe",
        "section.frozen",
        4,
    );
    reached.insert("approved".to_string());

    // executing
    start(&dir, &id);
    reached.insert("executing".to_string());

    // code-review
    finish(&dir, &id);
    reached.insert("code-review".to_string());

    // remediating: an external round with one finding, then the request.
    file_round(&dir, &id, 1, Verdict::ChangesNeeded, Some("FIND-01"));
    let remediating = applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );
    assert_eq!(remediating["data"]["status"], "remediating");
    reached.insert("remediating".to_string());

    // code-review again: the finding closed in a session apart from the executor.
    close_findings(&dir, &id);
    let handed_back = applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );
    assert_eq!(handed_back["data"]["status"], "code-review");
    assert_eq!(handed_back["data"]["after_round"], 1);
    assert_eq!(handed_back["data"]["re_reviews"], 1);

    // needs-human: five external rounds, the budget spent. One round to an
    // entry: the task is handed back between rounds.
    for n in 2..=4 {
        file_round(
            &dir,
            &id,
            n,
            Verdict::ChangesNeeded,
            Some(&format!("FIND-0{n}")),
        );
        applied(
            talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
            "task request-changes",
        );
        close_findings(&dir, &id);
        applied(
            talita(&dir, &RUNNER2, &["task", "re-review", &id]),
            "task re-review",
        );
    }
    file_round(&dir, &id, 5, Verdict::ChangesNeeded, Some("FIND-05"));
    let escalated = applied(
        talita(&dir, &REVIEWER, &["task", "escalate", &id]),
        "task escalate",
    );
    assert_eq!(escalated["data"]["status"], "needs-human");
    reached.insert("needs-human".to_string());

    // A human's decision, with two more rounds granted.
    let missing = refused(
        talita(
            &dir,
            c,
            &[
                "task",
                "resume",
                &id,
                "--reason",
                "carry on",
                "--grant-rounds",
                "2",
            ],
        ),
        "task resume",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&missing), vec!["human.instructed"]);
    assert_eq!(read(&dir, &id).status, Status::NeedsHuman);

    let overflow = refused(
        talita(
            &dir,
            c,
            &[
                "task",
                "resume",
                &id,
                "--instructed-by",
                "luiz",
                "--reason",
                "carry on",
                "--grant-rounds",
                "4294967295",
            ],
        ),
        "task resume",
        "input.invalid",
        2,
    );
    assert!(
        overflow["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--grant-rounds")
    );
    assert_eq!(read(&dir, &id).status, Status::NeedsHuman);

    // The reason is read from `@<path>`: the journal holds the text (CR-T1).
    let resume_reason = dir.join("resume-reason.txt");
    fs::write(&resume_reason, "carry on from a file").expect("the reason file");
    let resume_flag = format!("@{}", resume_reason.display());
    let resumed = applied(
        talita(
            &dir,
            c,
            &[
                "task",
                "resume",
                &id,
                "--instructed-by",
                "luiz",
                "--reason",
                &resume_flag,
                "--grant-rounds",
                "2",
            ],
        ),
        "task resume",
    );
    // The findings are open: the task resumes into remediating (ruling A7).
    assert_eq!(resumed["data"]["status"], "remediating");
    assert_eq!(resumed["data"]["max_rounds"], 7);
    assert_eq!(read(&dir, &id).review.max_rounds, 7);
    assert_eq!(resumed["data"]["released"], false, "{resumed}");

    // done: the findings closed in a session apart from the executor, the
    // task handed back, a sixth round ok.
    close_findings(&dir, &id);
    applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );
    file_round(&dir, &id, 6, Verdict::Ok, None);
    let passed = applied(
        talita(&dir, &REVIEWER, &["task", "pass-review", &id]),
        "task pass-review",
    );
    assert_eq!(passed["data"]["status"], "done");
    reached.insert("done".to_string());

    // done → executing on a human's word.
    let reopen_reason = dir.join("reopen-reason.txt");
    fs::write(&reopen_reason, "a regression from a file").expect("the reason file");
    let reopen_flag = format!("@{}", reopen_reason.display());
    let reopened = applied(
        talita(
            &dir,
            c,
            &[
                "task",
                "reopen",
                &id,
                "--instructed-by",
                "luiz",
                "--reason",
                &reopen_flag,
            ],
        ),
        "task reopen",
    );
    assert_eq!(reopened["data"]["status"], "executing");
    let journal = fs::read_to_string(store(&dir).activity_path()).expect("the journal");
    assert!(journal.contains("carry on from a file"), "{journal}");
    assert!(journal.contains("a regression from a file"), "{journal}");
    assert!(!journal.contains(&resume_flag) && !journal.contains(&reopen_flag));

    // Every status the mock fixtures hold was reached, and no other exists.
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mock-data/coding-crew/work");
    let mut held = BTreeSet::new();
    for entry in fs::read_dir(fixtures).expect("the mock tasks") {
        let path = entry.expect("an entry").path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if !name.starts_with("TSK") || !name.ends_with(".json") {
            continue;
        }
        let task: Task =
            serde_json::from_str(&fs::read_to_string(&path).expect("the file")).expect("a task");
        held.insert(task.status.as_str().to_string());
    }
    assert_eq!(held, reached);
}

#[test]
fn every_refusal_names_its_gates() {
    let (_scratch, dir) = project("gates");

    // groom: every content gate, not only the first.
    let id = create(&dir, "An empty draft");
    let refusal = refused(
        talita(&dir, &CREATOR, &["task", "groom", &id]),
        "task groom",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec![
            "intent.outcome_present",
            "criteria.present",
            "scope.out_of_scope_declared"
        ]
    );
    assert!(
        refusal["error"]["remedy"]
            .as_str()
            .unwrap()
            .contains("task describe")
    );

    // approve: the open question and the uncovered criterion together.
    groom(&dir, &id);
    applied(
        talita(
            &dir,
            &CREATOR,
            &["question", "ask", &id, "--question", "which?"],
        ),
        "question ask",
    );
    let refusal = refused(
        talita(&dir, &CREATOR, &["task", "approve", &id]),
        "task approve",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec!["questions.resolved", "criteria.covered"]
    );

    // start: the task carries no claim.
    applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "step",
                "add",
                &id,
                "--action",
                "do",
                "--done-when",
                "done",
                "--covers",
                "ACCEPT-01",
            ],
        ),
        "step add",
    );
    applied(
        talita(
            &dir,
            &CREATOR,
            &["question", "answer", &id, "QST-01", "--answer", "this"],
        ),
        "question answer",
    );
    applied(
        talita(&dir, &CREATOR, &["task", "approve", &id]),
        "task approve",
    );
    let refusal = refused(
        talita(&dir, &RUNNER, &["task", "start", &id]),
        "task start",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["task.claimed"]);

    // finish: no evidence and no self round (the step is settled).
    claim(&dir, &id);
    applied(talita(&dir, &RUNNER, &["task", "start", &id]), "task start");
    applied(
        talita(&dir, &RUNNER, &["step", "done", &id, "STP-01"]),
        "step done",
    );
    let refusal = refused(
        talita(&dir, &RUNNER, &["task", "finish", &id]),
        "task finish",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec!["evidence.attached", "self_round.filed"]
    );

    // code-review with no external round filed: the review gates. The self
    // round's ok verdict stands, so `review.verdict_ok` passes.
    settle(&dir, &id);
    applied(
        talita(&dir, &RUNNER, &["task", "finish", &id]),
        "task finish",
    );
    let refusal = refused(
        talita(&dir, &REVIEWER, &["task", "pass-review", &id]),
        "task pass-review",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec!["review.round_current", "review.round_owner"]
    );

    let refusal = refused(
        talita(&dir, &REVIEWER, &["task", "escalate", &id]),
        "task escalate",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec![
            "review.verdict_changes_needed",
            "review.budget_exhausted",
            "review.round_current",
            "review.round_owner"
        ]
    );

    // A changes-needed round with one finding: pass-review fails on both the
    // verdict and the open finding.
    file_round(&dir, &id, 1, Verdict::ChangesNeeded, Some("FIND-01"));
    let refusal = refused(
        talita(&dir, &REVIEWER, &["task", "pass-review", &id]),
        "task pass-review",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec!["review.verdict_ok", "review.no_open_findings"]
    );

    // request-changes, then re-review from the execution session, with the
    // finding still open.
    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );
    let refusal = refused(
        talita(&dir, &RUNNER, &["task", "re-review", &id]),
        "task re-review",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec!["review.findings_closed", "remediation.session_distinct"]
    );

    // The distinct-session gate alone; its remedy mints a runner, because
    // re-review is the runner's verb.
    close_findings(&dir, &id);
    let refusal = refused(
        talita(&dir, &RUNNER, &["task", "re-review", &id]),
        "task re-review",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["remediation.session_distinct"]);
    assert_eq!(
        refusal["error"]["remedy"],
        "talita session new --as <actor> --role builder"
    );

    // runner-2 hands the task back: a new code-review entry takes a new round,
    // and an ok round with no finding cannot ask for changes.
    applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );
    file_round(&dir, &id, 2, Verdict::Ok, None);
    let refusal = refused(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec!["review.verdict_changes_needed", "review.findings_exist"]
    );

    // block: the reason gate.
    let refusal = refused(
        talita(&dir, &HUMAN, &["task", "block", &id]),
        "task block",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["overlay.reason_present"]);
}

#[test]
fn identity_status_and_state_refusals() {
    let (_scratch, dir) = project("refusals");
    let id = create(&dir, "A draft with the wrong actor");

    // approve a draft: the status is wrong.
    let refusal = refused(
        talita(&dir, &CREATOR, &["task", "approve", &id]),
        "task approve",
        "status.wrong",
        4,
    );
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains("draft")
    );

    // groom as a runner: the role is wrong.
    let refusal = refused(
        talita(&dir, &RUNNER, &["task", "groom", &id]),
        "task groom",
        "role.wrong",
        5,
    );
    assert!(
        refusal["error"]["remedy"]
            .as_str()
            .unwrap()
            .contains("planner")
    );

    // groom as a human: agents act on tasks.
    refused(
        talita(&dir, &HUMAN, &["task", "groom", &id]),
        "task groom",
        "actor.not_agent",
        5,
    );

    // clearing an overlay that is not set.
    refused(
        talita(&dir, &HUMAN, &["task", "unblock", &id]),
        "task unblock",
        "overlay.absent",
        4,
    );
    refused(
        talita(&dir, &HUMAN, &["task", "undefer", &id]),
        "task undefer",
        "overlay.absent",
        4,
    );

    // the status is checked before the human.instructed gate.
    refused(
        talita(
            &dir,
            &CREATOR,
            &["task", "resume", &id, "--reason", "too early"],
        ),
        "task resume",
        "status.wrong",
        4,
    );

    // a cancelled task refuses every later write.
    let cancelled = applied(
        talita(
            &dir,
            &HUMAN,
            &["task", "cancel", &id, "--reason", "dropped"],
        ),
        "task cancel",
    );
    assert_eq!(
        cancelled["data"]["overlays"]["cancelled"]["reason"],
        "dropped"
    );
    assert_eq!(cancelled["data"]["released"], false);
    for (args, command) in [
        (vec!["task", "groom", &id], "task groom"),
        (vec!["task", "defer", &id, "--reason", "x"], "task defer"),
        (vec!["task", "undefer", &id], "task undefer"),
    ] {
        refused(talita(&dir, &CREATOR, &args), command, "task.cancelled", 4);
    }
}

#[test]
fn overlays_ride_beside_the_status_and_cancel_releases_a_live_claim() {
    let (_scratch, dir) = project("overlays");
    let id = create(&dir, "Carries overlays");
    groom(&dir, &id);
    approve(&dir, &id);

    let blocked = applied(
        talita(
            &dir,
            &HUMAN,
            &["task", "block", &id, "--reason", "waiting on a key"],
        ),
        "task block",
    );
    assert_eq!(blocked["data"]["status"], "approved");
    assert_eq!(
        blocked["data"]["overlays"]["blocked"]["reason"],
        "waiting on a key"
    );
    assert_eq!(blocked["data"]["overlays"]["blocked"]["by"], "luiz");
    assert_eq!(blocked["data"]["reason"], "waiting on a key");

    applied(
        talita(&dir, &HUMAN, &["task", "unblock", &id]),
        "task unblock",
    );
    assert!(read(&dir, &id).overlays.blocked.is_none());

    applied(
        talita(&dir, &HUMAN, &["task", "defer", &id, "--reason", "later"]),
        "task defer",
    );
    assert_eq!(
        read(&dir, &id).overlays.deferred.as_ref().unwrap().reason,
        "later"
    );
    applied(
        talita(&dir, &HUMAN, &["task", "undefer", &id]),
        "task undefer",
    );
    assert!(read(&dir, &id).overlays.deferred.is_none());

    // A live claim goes with the cancellation; the reason stays on the record.
    claim(&dir, &id);
    let cancelled = applied(
        talita(
            &dir,
            &HUMAN,
            &["task", "cancel", &id, "--reason", "superseded"],
        ),
        "task cancel",
    );
    assert_eq!(cancelled["data"]["released"], true);
    let task = read(&dir, &id);
    assert!(task.claim.is_none());
    assert_eq!(task.status, Status::Approved, "the overlay moved no status");
    assert_eq!(
        task.overlays.cancelled.as_ref().unwrap().reason,
        "superseded"
    );
}

/// A task at work with its step settled and a self round filed; the evidence
/// is the test's to write.
fn at_work_with_a_round(dir: &Path, title: &str) -> String {
    let id = create(dir, title);
    groom(dir, &id);
    approve(dir, &id);
    start(dir, &id);
    applied(
        talita(dir, &RUNNER, &["step", "done", &id, "STP-01"]),
        "step done",
    );
    applied(
        talita(
            dir,
            &RUNNER,
            &[
                "round",
                "file",
                &id,
                "--kind",
                "self",
                "--focus",
                "spec-compliance",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
    );
    id
}

#[test]
fn task_finish_names_the_call_that_clears_its_gate() {
    let (_scratch, dir) = project("finish-remedy");

    // A criterion that failed without a reason: `criterion explain`, naming
    // the criterion the gate's detail names. The evidence was already run.
    let failed = at_work_with_a_round(&dir, "Fail without a reason");
    edit(&dir, &failed, |task| {
        task.acceptance_criteria[0].verification = "false".to_string();
    });
    applied(
        talita(&dir, &RUNNER, &["evidence", "run", &failed, "ACCEPT-01"]),
        "evidence run",
    );
    let refusal = refused(
        talita(&dir, &RUNNER, &["task", "finish", &failed]),
        "task finish",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["criteria.proven"]);
    let remedy = refusal["error"]["remedy"].as_str().expect("a remedy");
    assert!(
        remedy.contains("talita criterion explain") && remedy.contains("ACCEPT-01"),
        "{remedy}"
    );
    assert!(remedy.contains("--failure-reason"), "{remedy}");
    assert!(
        !remedy.contains("evidence run"),
        "the run already happened: {remedy}"
    );

    // A criterion with no evidence: `evidence run`, with the criterion's id.
    let bare = at_work_with_a_round(&dir, "No evidence");
    let refusal = refused(
        talita(&dir, &RUNNER, &["task", "finish", &bare]),
        "task finish",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["evidence.attached"]);
    let remedy = refusal["error"]["remedy"].as_str().expect("a remedy");
    assert_eq!(
        remedy,
        format!("talita evidence run {bare} ACCEPT-01"),
        "{refusal}"
    );

    // A criterion deferred without a deferral: `criterion undefer`.
    let parked = at_work_with_a_round(&dir, "Deferred without a deferral");
    edit(&dir, &parked, |task| {
        task.acceptance_criteria[0].status = CriterionStatus::Deferred;
    });
    let refusal = refused(
        talita(&dir, &RUNNER, &["task", "finish", &parked]),
        "task finish",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["criteria.proven"]);
    let remedy = refusal["error"]["remedy"].as_str().expect("a remedy");
    assert_eq!(
        remedy,
        format!("talita criterion undefer {parked} ACCEPT-01"),
        "{refusal}"
    );

    // A failed step and a criterion failed without a reason: each gate's call,
    // with the step's id where the gate's detail does not carry it.
    let both = at_work_with_a_round(&dir, "Two gates");
    edit(&dir, &both, |task| {
        task.acceptance_criteria[0].verification = "false".to_string();
        task.steps[0].status = StepStatus::Failed;
    });
    applied(
        talita(&dir, &RUNNER, &["evidence", "run", &both, "ACCEPT-01"]),
        "evidence run",
    );
    let refusal = refused(
        talita(&dir, &RUNNER, &["task", "finish", &both]),
        "task finish",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["steps.settled", "criteria.proven"]);
    assert_eq!(
        refusal["error"]["remedy"],
        format!(
            "talita step begin {both} STP-01 (retry); talita step skip {both} STP-01 --deviation <why>; talita criterion explain {both} ACCEPT-01 --failure-reason <t>"
        ),
        "{refusal}"
    );
}

#[test]
fn groom_refuses_a_criterion_no_command_can_prove() {
    let (_scratch, dir) = project("groom-verification");
    let id = create(&dir, "Unverified");
    applied(
        talita(
            &dir,
            &CREATOR,
            &["task", "describe", &id, "--outcome", "it works"],
        ),
        "task describe",
    );
    applied(
        talita(
            &dir,
            &CREATOR,
            &["scope", "exclude", &id, "--item", "not this"],
        ),
        "scope exclude",
    );
    applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "criterion",
                "add",
                &id,
                "--description",
                "it works",
                "--verification",
                "true",
            ],
        ),
        "criterion add",
    );
    // A promoted item's placeholder carries no verification (ITM promote).
    edit(&dir, &id, |task| {
        task.acceptance_criteria[0].verification.clear();
    });

    let refusal = refused(
        talita(&dir, &CREATOR, &["task", "groom", &id]),
        "task groom",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["criteria.verified"]);
    assert_eq!(
        refusal["error"]["gates"][0]["detail"], "ACCEPT-01 has no verification",
        "{refusal}"
    );
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita criterion revise {id} ACCEPT-01 --verification <cmd>"),
        "{refusal}"
    );
    assert_eq!(
        read(&dir, &id).status,
        Status::Draft,
        "a refusal writes nothing"
    );

    applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "criterion",
                "revise",
                &id,
                "ACCEPT-01",
                "--verification",
                "true",
            ],
        ),
        "criterion revise",
    );
    let done = applied(
        talita(&dir, &CREATOR, &["task", "groom", &id]),
        "task groom",
    );
    assert_eq!(done["data"]["status"], "groomed", "{done}");
}

/// A criterion that failed, with its reason, at finish: finish accepts it.
fn finished_with_a_failed_criterion(dir: &Path, title: &str) -> String {
    let id = at_work_with_a_round(dir, title);
    edit(dir, &id, |task| {
        task.acceptance_criteria[0].verification = "false".to_string();
    });
    applied(
        talita(dir, &RUNNER, &["evidence", "run", &id, "ACCEPT-01"]),
        "evidence run",
    );
    applied(
        talita(
            dir,
            &RUNNER,
            &[
                "criterion",
                "explain",
                &id,
                "ACCEPT-01",
                "--failure-reason",
                "it does not work",
            ],
        ),
        "criterion explain",
    );
    applied(
        talita(dir, &RUNNER, &["task", "finish", &id]),
        "task finish",
    );
    id
}

#[test]
fn round_file_refuses_an_ok_round_over_a_failed_criterion() {
    let (_scratch, dir) = project("ok-round-failed-criterion");
    let id = finished_with_a_failed_criterion(&dir, "A failed criterion");
    let revision = read(&dir, &id).revision;

    let refusal = refused(
        talita(
            &dir,
            &REVIEWER,
            &[
                "round",
                "file",
                &id,
                "--kind",
                "external",
                "--focus",
                "edge-cases",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
        "review.verdict_mismatch",
        4,
    );
    assert_eq!(
        refusal["error"]["remedy"],
        format!(
            "talita round file {id} --input <round>: file it changes-needed, with a high finding for ACCEPT-01"
        ),
        "{refusal}"
    );
    assert_eq!(read(&dir, &id).revision, revision, "nothing was written");

    // The remedy is taken: changes-needed with a high finding files.
    file_round(&dir, &id, 1, Verdict::ChangesNeeded, Some("FIND-01"));
}

#[test]
fn re_review_refuses_a_failed_criterion() {
    let (_scratch, dir) = project("re-review-failed-criterion");
    let id = create(&dir, "A failed criterion at re-review");
    groom(&dir, &id);
    approve(&dir, &id);
    start(&dir, &id);
    finish(&dir, &id);
    file_round(&dir, &id, 1, Verdict::ChangesNeeded, Some("FIND-01"));
    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );
    close_findings(&dir, &id);

    edit(&dir, &id, |task| {
        task.acceptance_criteria[0].verification = "false".to_string();
    });
    applied(
        talita(&dir, &RUNNER2, &["evidence", "run", &id, "ACCEPT-01"]),
        "evidence run",
    );
    let revision = read(&dir, &id).revision;

    let refusal = refused(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["criteria.proven"]);
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita evidence run {id} ACCEPT-01"),
        "{refusal}"
    );
    assert_eq!(read(&dir, &id).status, Status::Remediating);
    assert_eq!(read(&dir, &id).revision, revision, "nothing was written");

    // The remedy is taken: the evidence runs again and the hand-back passes.
    edit(&dir, &id, |task| {
        task.acceptance_criteria[0].verification = "true".to_string();
    });
    applied(
        talita(&dir, &RUNNER2, &["evidence", "run", &id, "ACCEPT-01"]),
        "evidence run",
    );
    let handed_back = applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );
    assert_eq!(handed_back["data"]["status"], "code-review");
}

#[test]
fn pass_review_refuses_a_failed_criterion() {
    let (_scratch, dir) = project("pass-review-failed-criterion");

    // round file refuses an ok round over a failed criterion, so the gate is a
    // backstop: here the criterion's evidence turns failed after the ok round
    // is filed, as a hand edit or a round filed by an older talita leaves it.
    let id = at_work_with_a_round(&dir, "A failed criterion");
    applied(
        talita(&dir, &RUNNER, &["evidence", "run", &id, "ACCEPT-01"]),
        "evidence run",
    );
    applied(
        talita(&dir, &RUNNER, &["task", "finish", &id]),
        "task finish",
    );
    file_round(&dir, &id, 1, Verdict::Ok, None);
    edit(&dir, &id, |task| {
        let criterion = &mut task.acceptance_criteria[0];
        let mut failed = criterion.evidence.last().cloned().expect("evidence");
        failed.exit_code = Some(1);
        criterion.evidence.push(failed);
        criterion.mirror_status();
    });

    let refusal = refused(
        talita(&dir, &REVIEWER, &["task", "pass-review", &id]),
        "task pass-review",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["review.criteria_not_failed"]);
    assert_eq!(
        refusal["error"]["remedy"],
        format!(
            "talita session new --as <actor> --role reviewer, then talita round file {id} --input <round>: changes-needed, with a high finding for ACCEPT-01"
        ),
        "{refusal}"
    );
    assert_eq!(read(&dir, &id).status, Status::CodeReview);
}

#[test]
fn task_escalate_names_the_round_to_file_not_itself() {
    let (_scratch, dir) = project("escalate-remedy");
    let id = create(&dir, "Escalate too early");
    groom(&dir, &id);
    approve(&dir, &id);
    start(&dir, &id);
    finish(&dir, &id);
    // One changes-needed round: the verdict is set, so the budget is the only
    // gate that refuses the escalation.
    file_round(&dir, &id, 1, Verdict::ChangesNeeded, Some("FIND-01"));

    let refusal = refused(
        talita(&dir, &REVIEWER, &["task", "escalate", &id]),
        "task escalate",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["review.budget_exhausted"]);
    let remedy = refusal["error"]["remedy"].as_str().expect("a remedy");
    assert!(
        remedy.contains("talita round file") && remedy.contains("--input"),
        "{remedy}"
    );
    assert!(
        !remedy.contains("task escalate"),
        "the remedy names the call that was refused: {remedy}"
    );
}

#[test]
fn a_human_is_pointed_at_the_creators_route() {
    let (_scratch, dir) = project("human-route");
    let id = create(&dir, "A human's decision");
    groom(&dir, &id);
    let question = applied(
        talita(
            &dir,
            &CREATOR,
            &["question", "ask", &id, "--question", "which?"],
        ),
        "question ask",
    )["data"]["question"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // `question answer` is the creator's, with the human's name.
    let refusal = refused(
        talita(
            &dir,
            &HUMAN,
            &["question", "answer", &id, &question, "--answer", "this"],
        ),
        "question answer",
        "actor.not_agent",
        5,
    );
    let remedy = refusal["error"]["remedy"].as_str().expect("a remedy");
    assert!(
        remedy.contains("talita question answer")
            && remedy.contains("--instructed-by")
            && remedy.contains(&question),
        "{remedy}"
    );

    // `task start` has no human route: it names the role that owns it.
    applied(
        talita(
            &dir,
            &CREATOR,
            &["question", "answer", &id, &question, "--answer", "this"],
        ),
        "question answer",
    );
    approve(&dir, &id);
    let refusal = refused(
        talita(&dir, &HUMAN, &["task", "start", &id]),
        "task start",
        "actor.not_agent",
        5,
    );
    assert_eq!(
        refusal["error"]["remedy"], "act as --role builder",
        "{refusal}"
    );
}

#[test]
fn a_human_approves_a_groomed_task() {
    // ADR 0024 (amending 0015): raul approves through talita as the human.
    let (_scratch, dir) = project("human-approve");
    let id = create(&dir, "A human's approval");
    groom(&dir, &id);
    applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "step",
                "add",
                &id,
                "--action",
                "do the work",
                "--done-when",
                "the work is done",
                "--covers",
                "ACCEPT-01",
            ],
        ),
        "step add",
    );
    let done = applied(
        talita(&dir, &HUMAN, &["task", "approve", &id]),
        "task approve",
    );
    assert_eq!(done["data"]["status"], "approved", "{done}");
    assert_eq!(done["journal"], serde_json::json!(["approved"]), "{done}");
    assert_eq!(read(&dir, &id).planned_by.as_deref(), Some("luiz"));
    let journal = Activity::read(&store(&dir).activity_path()).expect("the journal");
    let event = journal
        .events
        .iter()
        .rev()
        .find(|event| event.task == id)
        .expect("the approval in the journal");
    assert_eq!(event.kind, EventKind::Approved, "{event:?}");
    assert_eq!(event.by, "human", "{event:?}");
    assert_eq!(event.session, None, "{event:?}");
}

#[test]
fn a_non_holders_finish_is_the_holders_refusal_not_the_gates() {
    let (_scratch, dir) = project("finish-holder");
    let id = at_work_with_a_round(&dir, "Held by the runner");

    // Another runner, and the holder's own actor in another session: both
    // are refused as non-holders, naming the holder, with no gate list.
    let other = refused(
        talita(&dir, &RUNNER2, &["task", "finish", &id]),
        "task finish",
        "claim.not_holder",
        5,
    );
    let message = other["error"]["message"].as_str().unwrap();
    assert!(message.contains("held by runner-1"), "{other}");
    assert_eq!(other["error"]["remedy"], format!("talita claim show {id}"));
    assert!(other["error"]["gates"].is_null(), "{other}");

    let elsewhere = refused(
        talita(
            &dir,
            &[
                ("TALITA_ACTOR", "runner-1"),
                ("TALITA_ROLE", "builder"),
                ("TALITA_SESSION", "ses-builder-runner-1-n5a3ymkr6tgl"),
            ],
            &["task", "finish", &id],
        ),
        "task finish",
        "claim.not_holder",
        5,
    );
    assert!(
        elsewhere["error"]["message"]
            .as_str()
            .unwrap()
            .contains("held by runner-1"),
        "{elsewhere}"
    );

    // The holder still meets the gates: no evidence yet.
    refused(
        talita(&dir, &RUNNER, &["task", "finish", &id]),
        "task finish",
        "gate.refused",
        4,
    );
    // The role comes first: a reviewer is told its role, not the holder.
    refused(
        talita(&dir, &REVIEWER, &["task", "finish", &id]),
        "task finish",
        "role.wrong",
        5,
    );
}

#[test]
fn a_blocked_or_deferred_task_does_not_start() {
    let (_scratch, dir) = project("parked-start");
    let id = create(&dir, "Parked after the claim");
    groom(&dir, &id);
    approve(&dir, &id);
    claim(&dir, &id);

    for (park, unpark) in [("block", "unblock"), ("defer", "undefer")] {
        applied(
            talita(&dir, &HUMAN, &["task", park, &id, "--reason", "hold on"]),
            &format!("task {park}"),
        );
        let shown = applied(talita(&dir, &RUNNER, &["task", "show", &id]), "task show");
        let readiness = &shown["data"]["derived"]["start_readiness"];
        assert_eq!(readiness["ok"], false, "{shown}");
        let refusal = refused(
            talita(&dir, &RUNNER, &["task", "start", &id]),
            "task start",
            "gate.refused",
            4,
        );
        assert_eq!(gates(&refusal), vec!["overlay.clear"], "{refusal}");
        // The readiness names the gates `start` refused with, once each.
        let named: Vec<&str> = readiness["gates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|gate| gate["gate"].as_str().unwrap())
            .collect();
        assert_eq!(named, vec!["overlay.clear"], "{shown}");
        assert_eq!(read(&dir, &id).status, Status::Approved);
        applied(
            talita(&dir, &HUMAN, &["task", unpark, &id]),
            &format!("task {unpark}"),
        );
    }
    start_after_claim(&dir, &id);
}

fn start_after_claim(dir: &Path, id: &str) {
    let done = applied(talita(dir, &RUNNER, &["task", "start", id]), "task start");
    assert_eq!(done["data"]["status"], "executing", "{done}");
}

#[test]
fn a_damaged_dependency_refuses_only_start() {
    let (_scratch, dir) = project("damaged-dependency");
    let first = create(&dir, "The dependency");
    let second = create(&dir, "The dependent");
    edit(&dir, &second, |task| task.depends_on = vec![first.clone()]);
    fs::write(file_of(&dir, &first), "{ not json").expect("the damage");

    applied(
        talita(&dir, &HUMAN, &["task", "block", &second, "--reason", "x"]),
        "task block",
    );
    applied(
        talita(&dir, &HUMAN, &["task", "cancel", &second, "--reason", "x"]),
        "task cancel",
    );
}

#[test]
fn unapprove_returns_an_approved_unclaimed_task_to_grooming() {
    let (_scratch, dir) = project("unapprove");
    let id = create(&dir, "Withdraw the approval");

    // Every status but approved is wrong: a draft here, executing below.
    let refusal = refused(
        talita(
            &dir,
            &CREATOR,
            &[
                "task",
                "unapprove",
                &id,
                "--instructed-by",
                "luiz",
                "--reason",
                "changed",
            ],
        ),
        "task unapprove",
        "status.wrong",
        4,
    );
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains("draft"),
        "{refusal}"
    );

    groom(&dir, &id);
    approve(&dir, &id);
    let approved = read(&dir, &id);

    // `--reason` is required at the parser; `--instructed-by` is a gate.
    refused(
        talita(
            &dir,
            &CREATOR,
            &["task", "unapprove", &id, "--instructed-by", "luiz"],
        ),
        "task unapprove",
        "usage.invalid",
        2,
    );
    let missing = refused(
        talita(
            &dir,
            &CREATOR,
            &["task", "unapprove", &id, "--reason", "changed"],
        ),
        "task unapprove",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&missing), vec!["human.instructed"]);
    assert_eq!(
        read(&dir, &id).revision,
        approved.revision,
        "a refusal writes nothing"
    );
    assert_eq!(read(&dir, &id).status, Status::Approved);

    // A human is pointed at the creator's route.
    let human = refused(
        talita(
            &dir,
            &HUMAN,
            &[
                "task",
                "unapprove",
                &id,
                "--instructed-by",
                "luiz",
                "--reason",
                "changed",
            ],
        ),
        "task unapprove",
        "actor.not_agent",
        5,
    );
    let remedy = human["error"]["remedy"].as_str().expect("a remedy");
    assert!(
        remedy.contains("talita task unapprove")
            && remedy.contains("--instructed-by")
            && remedy.contains("--reason"),
        "{remedy}"
    );

    // The move: groomed again, `planned_by` cleared, the human and the reason
    // in the journal's note.
    let done = applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "task",
                "unapprove",
                &id,
                "--instructed-by",
                "luiz",
                "--reason",
                "the verification moved",
            ],
        ),
        "task unapprove",
    );
    assert_eq!(done["data"]["status"], "groomed", "{done}");
    assert_eq!(done["data"]["planned_by"], Value::Null, "{done}");
    assert_eq!(done["journal"], serde_json::json!(["groomed"]), "{done}");
    let task = read(&dir, &id);
    assert_eq!(task.status, Status::Groomed);
    assert!(task.planned_by.is_none());
    let journal = Activity::read(&store(&dir).activity_path()).expect("the journal");
    let event = journal
        .events
        .iter()
        .rev()
        .find(|event| event.task == id && event.kind == EventKind::Groomed)
        .expect("the unapprove event");
    assert_eq!(event.by, "planner");
    assert_eq!(
        event.session.as_deref(),
        Some("ses-planner-creator-1-hc3d6ygafk2m")
    );
    assert_eq!(
        event.note.as_deref(),
        Some("instructed by luiz: the verification moved")
    );

    // The content verbs work again.
    applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "task",
                "describe",
                &id,
                "--outcome",
                "the outcome, reworded",
            ],
        ),
        "task describe",
    );

    // A live claim refuses the move, and writes nothing.
    applied(
        talita(
            &dir,
            &CREATOR,
            &["task", "approve", &id, "--instructed-by", "luiz"],
        ),
        "task approve",
    );
    claim(&dir, &id);
    let claimed = read(&dir, &id);
    let refusal = refused(
        talita(
            &dir,
            &CREATOR,
            &[
                "task",
                "unapprove",
                &id,
                "--instructed-by",
                "luiz",
                "--reason",
                "changed",
            ],
        ),
        "task unapprove",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["claim.held"]);
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita claim show {id}")
    );
    let task = read(&dir, &id);
    assert_eq!(task.status, Status::Approved);
    assert_eq!(task.revision, claimed.revision, "a refusal writes nothing");
    assert!(task.claim.is_some());

    // An expired claim holds nothing: the move releases it.
    edit(&dir, &id, |task| {
        task.claim.as_mut().unwrap().lease_expires_at = "2020-01-01T00:00:00Z".to_string();
    });
    let done = applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "task",
                "unapprove",
                &id,
                "--instructed-by",
                "luiz",
                "--reason",
                "changed again",
            ],
        ),
        "task unapprove",
    );
    assert_eq!(
        done["journal"],
        serde_json::json!(["groomed", "released"]),
        "{done}"
    );
    assert_eq!(done["data"]["released"], true, "{done}");
    assert!(read(&dir, &id).claim.is_none());

    // Once work starts the status is wrong; nothing is written.
    applied(
        talita(
            &dir,
            &CREATOR,
            &["task", "approve", &id, "--instructed-by", "luiz"],
        ),
        "task approve",
    );
    start(&dir, &id);
    let executing = read(&dir, &id);
    let refusal = refused(
        talita(
            &dir,
            &CREATOR,
            &[
                "task",
                "unapprove",
                &id,
                "--instructed-by",
                "luiz",
                "--reason",
                "changed",
            ],
        ),
        "task unapprove",
        "status.wrong",
        4,
    );
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains("executing"),
        "{refusal}"
    );
    let task = read(&dir, &id);
    assert_eq!(task.status, Status::Executing);
    assert_eq!(
        task.revision, executing.revision,
        "a refusal writes nothing"
    );
}

#[test]
fn approve_rechecks_groom_gates() {
    let (_scratch, dir) = project("approve-content");
    let id = create(&dir, "An approval that proves nothing");
    groom(&dir, &id);

    // The content verbs still write the groomed sections (ADR 0013): a
    // criterion removed and the out-of-scope emptied after the groom leave a
    // task that proves nothing once approved (A-F2).
    applied(
        talita(&dir, &CREATOR, &["scope", "drop", &id, "--out", "1"]),
        "scope drop",
    );
    applied(
        talita(&dir, &CREATOR, &["criterion", "remove", &id, "ACCEPT-01"]),
        "criterion remove",
    );
    edit(&dir, &id, |task| task.intent.outcome.clear());

    let refusal = refused(
        talita(&dir, &CREATOR, &["task", "approve", &id]),
        "task approve",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec![
            "intent.outcome_present",
            "criteria.present",
            "scope.out_of_scope_declared"
        ],
        "{refusal}"
    );

    // A criterion no command can prove is refused by the same re-run.
    applied(
        talita(
            &dir,
            &CREATOR,
            &["task", "describe", &id, "--outcome", "it works"],
        ),
        "task describe",
    );
    applied(
        talita(
            &dir,
            &CREATOR,
            &["scope", "exclude", &id, "--item", "not this"],
        ),
        "scope exclude",
    );
    applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "criterion",
                "add",
                &id,
                "--description",
                "it works",
                "--verification",
                "echo it works",
            ],
        ),
        "criterion add",
    );
    applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "step",
                "add",
                &id,
                "--action",
                "do the work",
                "--done-when",
                "the work is done",
                "--covers",
                "ACCEPT-01",
            ],
        ),
        "step add",
    );
    edit(&dir, &id, |task| {
        task.acceptance_criteria[0].verification.clear()
    });
    let refusal = refused(
        talita(&dir, &CREATOR, &["task", "approve", &id]),
        "task approve",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["criteria.verified"], "{refusal}");

    // Put back, the approval passes.
    applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "criterion",
                "revise",
                &id,
                "ACCEPT-01",
                "--verification",
                "echo it works",
            ],
        ),
        "criterion revise",
    );
    let done = applied(
        talita(
            &dir,
            &CREATOR,
            &["task", "approve", &id, "--instructed-by", "luiz"],
        ),
        "task approve",
    );
    assert_eq!(done["data"]["status"], "approved", "{done}");
}

#[test]
fn start_refuses_another_session() {
    let (_scratch, dir) = project("start-session");
    let id = create(&dir, "Start in the claiming session");
    groom(&dir, &id);
    approve(&dir, &id);
    claim(&dir, &id);

    // Another builder: the holder's refusal, naming it, with no gate list.
    let other = refused(
        talita(&dir, &RUNNER2, &["task", "start", &id]),
        "task start",
        "claim.not_holder",
        5,
    );
    assert!(
        other["error"]["message"]
            .as_str()
            .unwrap()
            .contains("held by runner-1"),
        "{other}"
    );
    assert_eq!(other["error"]["remedy"], format!("talita claim show {id}"));
    assert!(other["error"]["gates"].is_null(), "{other}");

    // The holder's own actor in another session: the claim is the session's.
    let elsewhere = refused(
        talita(
            &dir,
            &[
                ("TALITA_ACTOR", "runner-1"),
                ("TALITA_ROLE", "builder"),
                ("TALITA_SESSION", "ses-builder-runner-1-n5a3ymkr6tgl"),
            ],
            &["task", "start", &id],
        ),
        "task start",
        "claim.not_holder",
        5,
    );
    assert!(
        elsewhere["error"]["message"]
            .as_str()
            .unwrap()
            .contains("held by runner-1"),
        "{elsewhere}"
    );
    assert_eq!(read(&dir, &id).status, Status::Approved);

    // The claiming session starts it.
    start_after_claim(&dir, &id);
}

#[test]
fn finish_refuses_records_from_before_the_last_executing() {
    let (_scratch, dir) = project("finish-freshness");
    let id = create(&dir, "Records from an earlier execution");
    groom(&dir, &id);
    approve(&dir, &id);

    // The first execution, at its own instant: the claim, the evidence and
    // the self round that finish it.
    applied(
        talita_at(
            &dir,
            "2026-12-01T08:00:00Z",
            &RUNNER,
            &["claim", "take", &id],
        ),
        "claim take",
    );
    applied(
        talita_at(
            &dir,
            "2026-12-01T08:30:00Z",
            &RUNNER,
            &["task", "start", &id],
        ),
        "task start",
    );
    applied(
        talita(&dir, &RUNNER, &["step", "done", &id, "STP-01"]),
        "step done",
    );
    applied(
        talita_at(
            &dir,
            "2026-12-01T09:00:00Z",
            &RUNNER,
            &["evidence", "run", &id, "ACCEPT-01"],
        ),
        "evidence run",
    );
    applied(
        talita_at(
            &dir,
            "2026-12-01T09:00:00Z",
            &RUNNER,
            &[
                "round",
                "file",
                &id,
                "--kind",
                "self",
                "--focus",
                "spec-compliance",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
    );
    applied(
        talita_at(
            &dir,
            "2026-12-01T10:00:00Z",
            &RUNNER,
            &["task", "finish", &id],
        ),
        "task finish",
    );
    file_round(&dir, &id, 1, Verdict::Ok, None);
    applied(
        talita(&dir, &REVIEWER, &["task", "pass-review", &id]),
        "task pass-review",
    );

    // Reopened: the task is `executing` again with no claim, and its old
    // records are the earlier execution's (A-F3).
    applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "task",
                "reopen",
                &id,
                "--instructed-by",
                "luiz",
                "--reason",
                "the fix regressed",
            ],
        ),
        "task reopen",
    );
    applied(
        talita_at(
            &dir,
            "2026-12-01T12:00:00Z",
            &RUNNER,
            &["claim", "take", &id],
        ),
        "claim take",
    );
    let refusal = refused(
        talita_at(
            &dir,
            "2026-12-01T13:00:00Z",
            &RUNNER,
            &["task", "finish", &id],
        ),
        "task finish",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec!["evidence.attached", "self_round.filed"],
        "{refusal}"
    );
    assert_eq!(read(&dir, &id).status, Status::Executing);

    // The new execution proves its own work: fresh evidence and a self round.
    applied(
        talita_at(
            &dir,
            "2026-12-01T14:00:00Z",
            &RUNNER,
            &["evidence", "run", &id, "ACCEPT-01"],
        ),
        "evidence run",
    );
    applied(
        talita_at(
            &dir,
            "2026-12-01T14:00:00Z",
            &RUNNER,
            &[
                "round",
                "file",
                &id,
                "--kind",
                "self",
                "--focus",
                "spec-compliance",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
    );
    let done = applied(
        talita_at(
            &dir,
            "2026-12-01T15:00:00Z",
            &RUNNER,
            &["task", "finish", &id],
        ),
        "task finish",
    );
    assert_eq!(done["data"]["status"], "code-review", "{done}");
}
