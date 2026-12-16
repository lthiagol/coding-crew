//! The review record (T10) through the real binary, against scratch projects
//! under the temp dir: `round file|show`, `finding open|resolve|dismiss`,
//! `comment add`, the verdict rules and `re_reviews[]`.
//!
//! core's claim and evidence writes stand in where talita has no verb yet
//! (claim is T8; evidence is T9).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use coding_crew_core::claim::{self, DEFAULT_LEASE};
use coding_crew_core::{
    Actor, Evidence, FindingStatus, Focus, Role, Round, RoundKind, Status, StepStatus, Store, Task,
    Verdict, task_to_markdown,
};
use serde_json::{Value, json};

const ENVS: [&str; 5] = [
    "TALITA_PROJECT",
    "TALITA_ACTOR",
    "TALITA_ROLE",
    "TALITA_SESSION",
    "TALITA_NATIVE_SESSION",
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

const REVIEWER2_SESSION: &str = "ses-reviewer-reviewer-2-bn6wl4jqgu3a";

const REVIEWER2: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "reviewer-2"),
    ("TALITA_ROLE", "reviewer"),
    ("TALITA_SESSION", REVIEWER2_SESSION),
];

const ORCHESTRATOR: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "orchestrator-1"),
    ("TALITA_ROLE", "orchestrator"),
    (
        "TALITA_SESSION",
        "ses-orchestrator-orchestrator-1-w7k3mv2q5rza",
    ),
];

/// Five replacement reviewers, a session each: one round an entry allows a
/// fresh session after the one that filed before it (ruling, 2026-11-30).
const REPLACEMENTS: [[(&str, &str); 3]; 5] = [
    [
        ("TALITA_ACTOR", "reviewer-1"),
        ("TALITA_ROLE", "reviewer"),
        ("TALITA_SESSION", "ses-reviewer-reviewer-1-ayn4hc2dqo6r"),
    ],
    [
        ("TALITA_ACTOR", "reviewer-2"),
        ("TALITA_ROLE", "reviewer"),
        ("TALITA_SESSION", "ses-reviewer-reviewer-2-ewk7sb5lj3pu"),
    ],
    [
        ("TALITA_ACTOR", "reviewer-3"),
        ("TALITA_ROLE", "reviewer"),
        ("TALITA_SESSION", "ses-reviewer-reviewer-3-gt6xdm4vqa2z"),
    ],
    [
        ("TALITA_ACTOR", "reviewer-4"),
        ("TALITA_ROLE", "reviewer"),
        ("TALITA_SESSION", "ses-reviewer-reviewer-4-jr3nwp7ckt5y"),
    ],
    [
        ("TALITA_ACTOR", "reviewer-5"),
        ("TALITA_ROLE", "reviewer"),
        ("TALITA_SESSION", "ses-reviewer-reviewer-5-lo2cvf6hs4bd"),
    ],
];

const HUMAN: [(&str, &str); 2] = [("TALITA_ACTOR", "luiz"), ("TALITA_ROLE", "human")];

/// A fresh scratch project for one test.
fn project(name: &str) -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::Builder::new()
        .prefix(&format!("talita-review-{name}-"))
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

/// A write of what talita has no verb for yet: a core operation or a core
/// record, saved under the project lock.
fn edit(dir: &Path, id: &str, change: impl FnOnce(&mut Task)) {
    let store = store(dir);
    let lock = store.lock().expect("the lock");
    let mut task = lock.load(id).expect("the task");
    change(&mut task);
    lock.save(&mut task).expect("the write");
}

fn runner_actor() -> Actor {
    Actor::agent("runner-1", Role::Builder).in_session("ses-builder-runner-1-vt4ybmqe7zja")
}

/// `claim take` is T8: the claim reaches the task through core's operation.
fn claim(dir: &Path, id: &str) {
    edit(dir, id, |task| {
        claim::take(
            task,
            &runner_actor(),
            DEFAULT_LEASE,
            None,
            &coding_crew_core::now_rfc3339(),
        )
        .expect("the claim");
    });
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
                "true",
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
        talita(dir, &CREATOR, &["task", "approve", id]),
        "task approve",
    );
    assert_eq!(done["data"]["status"], "approved", "{done}");
}

/// A task `executing`, claimed by `runner-1` in `ses-runner`.
fn prepared(dir: &Path) -> String {
    let id = create(dir, "Walk the review");
    groom(dir, &id);
    approve(dir, &id);
    claim(dir, &id);
    let done = applied(talita(dir, &RUNNER, &["task", "start", &id]), "task start");
    assert_eq!(done["data"]["status"], "executing", "{done}");
    id
}

/// The evidence `finish` needs; `evidence` is T9.
fn settle(dir: &Path, id: &str) {
    let now = coding_crew_core::now_rfc3339();
    edit(dir, id, |task| {
        task.steps[0].status = StepStatus::Done;
        task.acceptance_criteria[0].push_evidence(Evidence {
            command: "true".to_string(),
            exit_code: Some(0),
            summary: "it works".to_string(),
            at: now.clone(),
            by: "runner-1".to_string(),
            session: Some("ses-builder-runner-1-vt4ybmqe7zja".to_string()),
            manual: false,
            ..Evidence::default()
        });
    });
}

/// A self round through talita, as the worker files it before `finish`.
fn self_round(dir: &Path, id: &str) -> Value {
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
    )
}

/// `executing` → `code-review`: the evidence, the self round, `finish`.
fn to_review(dir: &Path) -> String {
    let id = prepared(dir);
    settle(dir, &id);
    let filed = self_round(dir, &id);
    assert_eq!(filed["data"]["round"]["n"], 0, "{filed}");
    let done = applied(
        talita(dir, &RUNNER, &["task", "finish", &id]),
        "task finish",
    );
    assert_eq!(done["data"]["status"], "code-review", "{done}");
    id
}

/// Write a round.json into the scratch project; returns its name.
fn write_round(dir: &Path, name: &str, round: &Value) -> String {
    fs::write(dir.join(name), serde_json::to_vec(round).expect("json")).expect("the round file");
    name.to_string()
}

/// An external round through `--input`, filed by `reviewer-1`.
fn input_round(dir: &Path, id: &str, focus: &str, verdict: &str, findings: Value) -> Value {
    input_round_as(dir, &REVIEWER, id, focus, verdict, findings)
}

/// The same, filed by `who`.
fn input_round_as(
    dir: &Path,
    who: &[(&str, &str)],
    id: &str,
    focus: &str,
    verdict: &str,
    findings: Value,
) -> Value {
    let round = json!({
        "kind": "external",
        "focus": focus,
        "verdict": verdict,
        "notes": "a look",
        "findings": findings,
    });
    let path = write_round(dir, "round.json", &round);
    applied(
        talita(dir, who, &["round", "file", id, "--input", &path]),
        "round file",
    )
}

#[test]
fn the_readme_unit_runs_through_talita() {
    let (_scratch, dir) = project("unit");
    let id = prepared(&dir);

    let filed = self_round(&dir, &id);
    assert_eq!(filed["data"]["round"]["kind"], "self", "{filed}");
    assert_eq!(filed["data"]["round"]["reviewer"], "runner-1");
    assert_eq!(
        filed["data"]["round"]["session"],
        "ses-builder-runner-1-vt4ybmqe7zja"
    );
    assert_eq!(filed["data"]["round"]["verdict"], "ok");
    assert!(filed.get("warnings").is_none(), "{filed}");

    settle(&dir, &id);
    let done = applied(
        talita(&dir, &RUNNER, &["task", "finish", &id]),
        "task finish",
    );
    assert_eq!(done["data"]["status"], "code-review", "{done}");

    // External round 1, filed whole with its two findings.
    let filed = input_round(
        &dir,
        &id,
        "security",
        "changes-needed",
        json!([
            {"ref": "D1", "severity": "high", "description": "the lock is not released"},
            {"ref": "D2", "severity": "low", "description": "the name is vague"},
        ]),
    );
    assert_eq!(filed["data"]["round"]["n"], 1, "{filed}");
    assert_eq!(
        filed["data"]["round"]["session"],
        "ses-reviewer-reviewer-1-md7rtz3pcyhs"
    );
    assert_eq!(
        filed["data"]["round"]["findings"],
        json!(["FIND-01", "FIND-02"])
    );
    assert_eq!(filed["data"]["refs"]["D1"], "FIND-01");
    assert_eq!(filed["data"]["refs"]["D2"], "FIND-02");
    assert_eq!(filed["data"]["round"]["notes"], "a look");
    assert!(filed.get("warnings").is_none(), "{filed}");

    let task = read(&dir, &id);
    assert_eq!(task.review.verdict, Some(Verdict::ChangesNeeded));
    assert_eq!(task.review.findings[0].status, FindingStatus::Open);
    assert!(task.review.findings[0].description.starts_with("the lock"));

    let changes = applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );
    assert_eq!(changes["data"]["status"], "remediating", "{changes}");

    // Remediation happens in a fresh session.
    let resolved = applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "resolve",
                &id,
                "FIND-01",
                "--resolution",
                "the lock is dropped now",
            ],
        ),
        "finding resolve",
    );
    assert_eq!(resolved["data"]["finding"]["status"], "fixed");
    assert_eq!(
        resolved["data"]["finding"]["resolution"],
        "the lock is dropped now"
    );
    let dismissed = applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "dismiss",
                &id,
                "FIND-02",
                "--reason",
                "it is the crate's name",
            ],
        ),
        "finding dismiss",
    );
    assert_eq!(dismissed["data"]["finding"]["status"], "dismissed");
    assert_eq!(
        dismissed["data"]["finding"]["resolution"],
        "it is the crate's name"
    );
    assert!(
        !dismissed["data"]["finding"]["resolved"]
            .as_str()
            .unwrap()
            .is_empty()
    );

    let handed = applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );
    assert_eq!(handed["data"]["status"], "code-review", "{handed}");
    let task = read(&dir, &id);
    assert_eq!(task.review.re_reviews.len(), 1, "{task:?}");
    let back = &task.review.re_reviews[0];
    assert_eq!(back.after_round, 1);
    assert_eq!(back.by, "runner-2");
    assert_eq!(
        back.session.as_deref(),
        Some("ses-builder-runner-2-xq5kdl2nwbte")
    );
    assert!(!back.at.is_empty());

    let second = applied(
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
    );
    assert_eq!(second["data"]["round"]["n"], 2, "{second}");
    assert_eq!(second["data"]["round"]["findings"], json!([]));
    assert!(second.get("warnings").is_none(), "{second}");

    let passed = applied(
        talita(&dir, &REVIEWER, &["task", "pass-review", &id]),
        "task pass-review",
    );
    assert_eq!(passed["data"]["status"], "done", "{passed}");

    // The whole record, each round with the findings it holds.
    let shown = applied(talita(&dir, &[], &["round", "show", &id]), "round show");
    let rounds = shown["data"]["rounds"].as_array().expect("the rounds");
    assert_eq!(rounds.len(), 3, "{shown}");
    assert_eq!(rounds[0]["round"]["kind"], "self");
    assert_eq!(rounds[1]["round"]["n"], 1);
    assert_eq!(
        rounds[1]["round"]["findings"],
        json!(["FIND-01", "FIND-02"])
    );
    assert_eq!(rounds[1]["findings"][0]["id"], "FIND-01");
    assert_eq!(rounds[1]["findings"][0]["status"], "fixed");
    assert_eq!(rounds[1]["findings"][1]["status"], "dismissed");
    assert_eq!(rounds[2]["round"]["n"], 2);
    assert_eq!(rounds[2]["round"]["verdict"], "ok");

    let one = applied(
        talita(&dir, &[], &["round", "show", &id, "1"]),
        "round show",
    );
    assert_eq!(one["data"]["rounds"].as_array().unwrap().len(), 1);
    assert_eq!(one["data"]["rounds"][0]["round"]["n"], 1);

    refused(
        talita(&dir, &[], &["round", "show", &id, "9"]),
        "round show",
        "part.not_found",
        3,
    );
}

#[test]
fn the_verdict_rules_refuse_both_mismatches() {
    let (_scratch, dir) = project("verdicts");
    let id = to_review(&dir);

    // changes-needed with no finding in the round.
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
                "changes-needed",
            ],
        ),
        "round file",
        "review.verdict_mismatch",
        4,
    );
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no finding")
    );
    assert_eq!(read(&dir, &id).revision, revision, "nothing was written");

    // ok while a finding stays open: a replacement reviewer's fresh round is
    // allowed in the entry, and its verdict contradicts the finding.
    input_round(
        &dir,
        &id,
        "security",
        "changes-needed",
        json!([{"ref": "D1", "severity": "high", "description": "a defect"}]),
    );
    let refusal = refused(
        talita(
            &dir,
            &REVIEWER2,
            &[
                "round",
                "file",
                &id,
                "--kind",
                "external",
                "--focus",
                "design",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
        "review.verdict_mismatch",
        4,
    );
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains("open")
    );
    let task = read(&dir, &id);
    assert_eq!(task.external_rounds(), 1, "the refused round was not filed");
    assert_eq!(task.review.findings.len(), 1);
}

#[test]
fn round_file_checks_the_status_the_session_the_budget_and_the_focus() {
    let (_scratch, dir) = project("filing");

    // An external round in executing: the wrong status.
    let executing = prepared(&dir);
    refused(
        talita(
            &dir,
            &REVIEWER,
            &[
                "round",
                "file",
                &executing,
                "--kind",
                "external",
                "--focus",
                "security",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
        "status.wrong",
        4,
    );
    // A self round in executing: the role's.
    refused(
        talita(
            &dir,
            &REVIEWER,
            &[
                "round",
                "file",
                &executing,
                "--kind",
                "self",
                "--focus",
                "security",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
        "role.wrong",
        5,
    );
    refused(
        talita(
            &dir,
            &HUMAN,
            &[
                "round",
                "file",
                &executing,
                "--kind",
                "self",
                "--focus",
                "security",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
        "actor.not_agent",
        5,
    );

    // An external round under the claim's runner session: the session names
    // the runner's role, so identity refuses it before the independence gate.
    let id = to_review(&dir);
    let own_session = [
        ("TALITA_ACTOR", "runner-1"),
        ("TALITA_ROLE", "reviewer"),
        ("TALITA_SESSION", "ses-builder-runner-1-vt4ybmqe7zja"),
    ];
    refused(
        talita(
            &dir,
            &own_session,
            &[
                "round",
                "file",
                &id,
                "--kind",
                "external",
                "--focus",
                "security",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
        "identity.invalid",
        5,
    );

    // Five external rounds filed: the budget is spent. Each round comes from
    // a replacement reviewer of its own, the session an entry allows after the
    // one that filed before it (the human's ruling, 2026-11-30).
    for (who, focus) in REPLACEMENTS.iter().zip([
        "security",
        "design",
        "edge-cases",
        "empirical",
        "spec-compliance",
    ]) {
        applied(
            talita(
                &dir,
                who,
                &[
                    "round",
                    "file",
                    &id,
                    "--kind",
                    "external",
                    "--focus",
                    focus,
                    "--verdict",
                    "ok",
                ],
            ),
            "round file",
        );
    }
    refused(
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
                "design",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
        "review.budget_spent",
        4,
    );

    // A repeated focus is a warning, not a refusal.
    let repeated = to_review(&dir);
    edit(&dir, &repeated, |task| {
        task.review.rounds.push(Round {
            n: 1,
            kind: RoundKind::External,
            focus: Focus::EdgeCases,
            reviewer: "reviewer-1".to_string(),
            session: Some("ses-reviewer-reviewer-1-md7rtz3pcyhs".to_string()),
            verdict: Verdict::Ok,
            at: task.status_since.clone(),
            ..Round::default()
        });
    });
    let filed = applied(
        talita(
            &dir,
            &REVIEWER2,
            &[
                "round",
                "file",
                &repeated,
                "--kind",
                "external",
                "--focus",
                "edge-cases",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
    );
    assert_eq!(filed["data"]["round"]["n"], 2, "{filed}");
    assert_eq!(
        filed["warnings"][0]["code"], "review.focus_repeated",
        "{filed}"
    );
}

/// The warning rides the envelope's top-level `warnings`, as ADR 0014 and
/// `criterion add` have it: a caller reading the envelope finds it, and no
/// verb leaves one under `data`.
#[test]
fn a_fixes_round_is_filed_and_shown() {
    let (_scratch, dir) = project("fixes");
    let id = to_review(&dir);

    // Filed by flag.
    let filed = applied(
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
                "fixes",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
    );
    assert_eq!(filed["data"]["round"]["n"], 1, "{filed}");
    assert_eq!(filed["data"]["round"]["focus"], "fixes", "{filed}");
    assert!(filed.get("warnings").is_none(), "{filed}");
    let task = read(&dir, &id);
    assert_eq!(task.review.rounds.last().unwrap().focus, Focus::Fixes);
    let shown = applied(talita(&dir, &[], &["round", "show", &id]), "round show");
    assert_eq!(
        shown["data"]["rounds"][1]["round"]["focus"], "fixes",
        "{shown}"
    );
    let doc = task_to_markdown(&task, &[]);
    assert!(doc.contains("- **focus:** `fixes`"), "{doc}");

    // Filed by input, on a task of its own.
    let input_id = to_review(&dir);
    let filed = input_round(&dir, &input_id, "fixes", "ok", json!([]));
    assert_eq!(filed["data"]["round"]["focus"], "fixes", "{filed}");
    let task = read(&dir, &input_id);
    assert_eq!(task.review.rounds.last().unwrap().focus, Focus::Fixes);
    let shown = applied(
        talita(&dir, &[], &["round", "show", &input_id]),
        "round show",
    );
    assert_eq!(
        shown["data"]["rounds"][1]["round"]["focus"], "fixes",
        "{shown}"
    );
}

#[test]
fn a_second_fixes_round_warns_and_is_filed() {
    let (_scratch, dir) = project("fixes-repeated");
    let id = to_review(&dir);

    // Round 1 is the full review; round 2 reviews the fixes.
    input_round(
        &dir,
        &id,
        "spec-compliance",
        "changes-needed",
        json!([{"ref": "D1", "severity": "medium", "description": "a defect"}]),
    );
    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );
    applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "resolve",
                &id,
                "FIND-01",
                "--resolution",
                "fixed",
            ],
        ),
        "finding resolve",
    );
    applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );

    let first_fixes = input_round(
        &dir,
        &id,
        "fixes",
        "changes-needed",
        json!([{"ref": "D1", "severity": "low", "description": "a defect in the fix"}]),
    );
    assert_eq!(first_fixes["data"]["round"]["n"], 2, "{first_fixes}");
    assert!(first_fixes.get("warnings").is_none(), "{first_fixes}");
    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );
    applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "resolve",
                &id,
                "FIND-02",
                "--resolution",
                "fixed",
            ],
        ),
        "finding resolve",
    );
    applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );

    // The second fixes round repeats the previous focus: warned, not refused.
    let filed = applied(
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
                "fixes",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
    );
    assert_eq!(filed["data"]["round"]["n"], 3, "{filed}");
    assert_eq!(filed["data"]["round"]["focus"], "fixes", "{filed}");
    let warnings = filed["warnings"].as_array().expect("top-level warnings");
    assert_eq!(warnings.len(), 1, "{filed}");
    assert_eq!(warnings[0]["code"], "review.focus_repeated", "{filed}");
    assert_eq!(
        warnings[0]["message"], "fixes repeats the previous external round's focus",
        "{filed}"
    );
    let task = read(&dir, &id);
    assert_eq!(task.status, Status::CodeReview);
    assert_eq!(task.review.rounds.last().unwrap().focus, Focus::Fixes);
    assert_eq!(task.external_rounds(), 3);
}

#[test]
fn round_file_help_lists_fixes_focus() {
    let mut command = Command::new(env!("CARGO_BIN_EXE_talita"));
    command
        .args(["round", "file", "--help"])
        .stdin(Stdio::null());
    for name in ENVS {
        command.env_remove(name);
    }
    let output = command.output().expect("talita runs");
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("utf-8");
    assert!(
        stdout.contains("spec-compliance, edge-cases, security, empirical, design or fixes"),
        "{stdout}"
    );
}

#[test]
fn focus_repeated_is_a_top_level_warning() {
    let (_scratch, dir) = project("focus-repeated");
    let id = to_review(&dir);
    edit(&dir, &id, |task| {
        task.review.rounds.push(Round {
            n: 1,
            kind: RoundKind::External,
            focus: Focus::EdgeCases,
            reviewer: "reviewer-1".to_string(),
            session: Some("ses-reviewer-reviewer-1-md7rtz3pcyhs".to_string()),
            verdict: Verdict::Ok,
            at: task.status_since.clone(),
            ..Round::default()
        });
    });

    let filed = applied(
        talita(
            &dir,
            &REVIEWER2,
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
    );
    assert_eq!(filed["data"]["round"]["n"], 2, "{filed}");
    let warnings = filed["warnings"].as_array().expect("top-level warnings");
    assert_eq!(warnings.len(), 1, "{filed}");
    assert_eq!(warnings[0]["code"], "review.focus_repeated", "{filed}");
    assert_eq!(
        warnings[0]["message"], "edge-cases repeats the previous external round's focus",
        "{filed}"
    );
    assert!(filed["data"].get("warnings").is_none(), "{filed}");
}

#[test]
fn round_file_reads_a_closed_input_schema() {
    let (_scratch, dir) = project("input");
    let id = to_review(&dir);

    let unknown = json!({
        "kind": "external",
        "focus": "security",
        "verdict": "ok",
        "title": "not a field",
    });
    let path = write_round(&dir, "unknown.json", &unknown);
    refused(
        talita(&dir, &REVIEWER, &["round", "file", &id, "--input", &path]),
        "round file",
        "input.invalid",
        2,
    );

    let bad_focus = json!({"kind": "external", "focus": "style", "verdict": "ok"});
    let path = write_round(&dir, "focus.json", &bad_focus);
    refused(
        talita(&dir, &REVIEWER, &["round", "file", &id, "--input", &path]),
        "round file",
        "input.invalid",
        2,
    );

    let bad_severity = json!({
        "kind": "external",
        "focus": "security",
        "verdict": "changes-needed",
        "findings": [{"ref": "D1", "severity": "critical", "description": "x"}],
    });
    let path = write_round(&dir, "severity.json", &bad_severity);
    refused(
        talita(&dir, &REVIEWER, &["round", "file", &id, "--input", &path]),
        "round file",
        "input.invalid",
        2,
    );

    // A self round never carries findings; the remedy names the flag form.
    let self_with = json!({
        "kind": "self",
        "focus": "security",
        "verdict": "ok",
        "findings": [{"ref": "D1", "severity": "high", "description": "x"}],
    });
    let path = write_round(&dir, "self.json", &self_with);
    let refusal = refused(
        talita(&dir, &REVIEWER, &["round", "file", &id, "--input", &path]),
        "round file",
        "input.invalid",
        2,
    );
    assert!(
        refusal["error"]["remedy"]
            .as_str()
            .unwrap()
            .contains("--kind self")
    );

    // The flag form and --input do not mix, and the flags are required alone.
    let path = write_round(
        &dir,
        "ok.json",
        &json!({"kind": "external", "focus": "security", "verdict": "ok"}),
    );
    refused(
        talita(
            &dir,
            &REVIEWER,
            &["round", "file", &id, "--kind", "external", "--input", &path],
        ),
        "round file",
        "usage.invalid",
        2,
    );
    refused(
        talita(&dir, &REVIEWER, &["round", "file", &id]),
        "round file",
        "usage.invalid",
        2,
    );
}

#[test]
fn finding_open_is_the_reviewers_and_adds_to_its_round() {
    let (_scratch, dir) = project("findings");
    let id = to_review(&dir);
    input_round(
        &dir,
        &id,
        "security",
        "changes-needed",
        json!([{"ref": "D1", "severity": "high", "description": "a defect"}]),
    );

    let opened = applied(
        talita(
            &dir,
            &REVIEWER,
            &[
                "finding",
                "open",
                &id,
                "--severity",
                "medium",
                "--description",
                "another defect",
            ],
        ),
        "finding open",
    );
    assert_eq!(opened["data"]["finding"]["id"], "FIND-02");
    assert_eq!(opened["data"]["finding"]["status"], "open");
    assert_eq!(opened["data"]["finding"]["severity"], "medium");
    let task = read(&dir, &id);
    assert_eq!(task.review.rounds[1].findings, vec!["FIND-01", "FIND-02"]);

    // Only the session that filed the round adds to it.
    let refusal = refused(
        talita(
            &dir,
            &REVIEWER2,
            &[
                "finding",
                "open",
                &id,
                "--severity",
                "low",
                "--description",
                "not mine",
            ],
        ),
        "finding open",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["review.round_owner"]);
    refused(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "open",
                &id,
                "--severity",
                "low",
                "--description",
                "not a reviewer",
            ],
        ),
        "finding open",
        "role.wrong",
        5,
    );
    refused(
        talita(
            &dir,
            &HUMAN,
            &[
                "finding",
                "open",
                &id,
                "--severity",
                "low",
                "--description",
                "not an agent",
            ],
        ),
        "finding open",
        "actor.not_agent",
        5,
    );

    // A finding needs a changes-needed round.
    let clean = to_review(&dir);
    applied(
        talita(
            &dir,
            &REVIEWER,
            &[
                "round",
                "file",
                &clean,
                "--kind",
                "external",
                "--focus",
                "design",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
    );
    refused(
        talita(
            &dir,
            &REVIEWER,
            &[
                "finding",
                "open",
                &clean,
                "--severity",
                "low",
                "--description",
                "late",
            ],
        ),
        "finding open",
        "review.verdict_mismatch",
        4,
    );
}

#[test]
fn remediation_closes_each_finding_once_in_another_session() {
    let (_scratch, dir) = project("remediation");
    let id = to_review(&dir);

    refused(
        talita(
            &dir,
            &RUNNER2,
            &["finding", "resolve", &id, "FIND-01", "--resolution", "x"],
        ),
        "finding resolve",
        "status.wrong",
        4,
    );

    input_round(
        &dir,
        &id,
        "security",
        "changes-needed",
        json!([
            {"ref": "D1", "severity": "high", "description": "a defect"},
            {"ref": "D2", "severity": "low", "description": "another"},
        ]),
    );
    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );

    // The execution session cannot close its own findings.
    let refusal = refused(
        talita(
            &dir,
            &RUNNER,
            &["finding", "resolve", &id, "FIND-01", "--resolution", "x"],
        ),
        "finding resolve",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["remediation.session_distinct"]);
    let refusal = refused(
        talita(
            &dir,
            &RUNNER,
            &["finding", "dismiss", &id, "FIND-02", "--reason", "x"],
        ),
        "finding dismiss",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["remediation.session_distinct"]);

    refused(
        talita(
            &dir,
            &REVIEWER,
            &["finding", "resolve", &id, "FIND-01", "--resolution", "x"],
        ),
        "finding resolve",
        "role.wrong",
        5,
    );
    refused(
        talita(
            &dir,
            &HUMAN,
            &["finding", "resolve", &id, "FIND-01", "--resolution", "x"],
        ),
        "finding resolve",
        "actor.not_agent",
        5,
    );
    refused(
        talita(
            &dir,
            &RUNNER2,
            &["finding", "resolve", &id, "FIND-09", "--resolution", "x"],
        ),
        "finding resolve",
        "part.not_found",
        3,
    );

    let resolved = applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "resolve",
                &id,
                "FIND-01",
                "--resolution",
                "the lock is dropped now",
            ],
        ),
        "finding resolve",
    );
    assert_eq!(resolved["data"]["finding"]["status"], "fixed");
    refused(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "resolve",
                &id,
                "FIND-01",
                "--resolution",
                "again",
            ],
        ),
        "finding resolve",
        "finding.closed",
        4,
    );

    let dismissed = applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "dismiss",
                &id,
                "FIND-02",
                "--reason",
                "it is the crate's name",
            ],
        ),
        "finding dismiss",
    );
    assert_eq!(dismissed["data"]["finding"]["status"], "dismissed");
    refused(
        talita(
            &dir,
            &RUNNER2,
            &["finding", "dismiss", &id, "FIND-02", "--reason", "again"],
        ),
        "finding dismiss",
        "finding.closed",
        4,
    );

    let task = read(&dir, &id);
    assert_eq!(task.status, Status::Remediating);
    assert_eq!(task.review.findings[0].status, FindingStatus::Fixed);
    assert_eq!(task.review.findings[1].status, FindingStatus::Dismissed);
    assert_eq!(task.review.findings[1].resolution, "it is the crate's name");
    assert!(!task.review.findings[0].resolved.is_empty());
}

#[test]
fn comments_are_any_actor_and_outlive_a_closed_finding() {
    let (_scratch, dir) = project("comments");
    let id = to_review(&dir);
    input_round(
        &dir,
        &id,
        "security",
        "changes-needed",
        json!([{"ref": "D1", "severity": "high", "description": "a defect"}]),
    );
    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );
    applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "resolve",
                &id,
                "FIND-01",
                "--resolution",
                "fixed",
            ],
        ),
        "finding resolve",
    );

    let human = applied(
        talita(
            &dir,
            &HUMAN,
            &["comment", "add", &id, "FIND-01", "--body", "thank you"],
        ),
        "comment add",
    );
    assert_eq!(human["data"]["comment"]["id"], "CMT-01");
    assert_eq!(human["data"]["comment"]["author"], "luiz");
    assert_eq!(human["data"]["comment"]["body"], "thank you");
    let discussed = applied(
        talita(
            &dir,
            &REVIEWER,
            &["comment", "add", &id, "FIND-01", "--body", "noted"],
        ),
        "comment add",
    );
    assert_eq!(discussed["data"]["comment"]["id"], "CMT-02");

    let task = read(&dir, &id);
    assert_eq!(task.review.findings[0].comments.len(), 2);
    assert_eq!(task.review.findings[0].comments[0].author, "luiz");
    assert_eq!(task.review.findings[0].comments[1].id, "CMT-02");

    refused(
        talita(
            &dir,
            &RUNNER2,
            &["comment", "add", &id, "FIND-09", "--body", "x"],
        ),
        "comment add",
        "part.not_found",
        3,
    );
}

#[test]
fn finding_open_refuses_a_round_from_before_the_re_review() {
    let (_scratch, dir) = project("stale-round");
    let id = to_review(&dir);
    input_round(
        &dir,
        &id,
        "security",
        "changes-needed",
        json!([{"ref": "D1", "severity": "high", "description": "a defect"}]),
    );
    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );
    applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "resolve",
                &id,
                "FIND-01",
                "--resolution",
                "fixed",
            ],
        ),
        "finding resolve",
    );
    applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );
    // The round predates this code-review entry, whatever the clock's grain.
    edit(&dir, &id, |task| {
        let round = task.review.rounds.last_mut().expect("the round");
        round.at = "2000-01-01T00:00:00Z".to_string();
    });

    let refusal = refused(
        talita(
            &dir,
            &REVIEWER,
            &[
                "finding",
                "open",
                &id,
                "--severity",
                "low",
                "--description",
                "late",
            ],
        ),
        "finding open",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["review.round_current"], "{refusal}");
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita round file {id} --input <round>")
    );
    assert_eq!(read(&dir, &id).review.findings.len(), 1);
}

#[test]
fn a_replacement_reviewer_files_a_fresh_round_and_the_filer_gives_its_verdict() {
    let (_scratch, dir) = project("replacement");
    let id = to_review(&dir);

    let first = input_round(
        &dir,
        &id,
        "security",
        "changes-needed",
        json!([{"ref": "D1", "severity": "high", "description": "a defect"}]),
    );
    assert_eq!(first["data"]["round"]["n"], 1, "{first}");

    // The session that filed this entry's round gives its verdict; it does not
    // file a second one. The remedy is that move, not the call just refused.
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
                "design",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
        "review.round_filed",
        4,
    );
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita task request-changes {id}")
    );
    assert_eq!(read(&dir, &id).revision, revision, "nothing was written");

    // A replacement reviewer, in a session of its own, files a fresh round, and
    // that round spends budget like any other.
    let second = input_round_as(
        &dir,
        &REVIEWER2,
        &id,
        "design",
        "changes-needed",
        json!([{"ref": "D1", "severity": "medium", "description": "another defect"}]),
    );
    assert_eq!(second["data"]["round"]["n"], 2, "{second}");
    assert_eq!(
        second["data"]["round"]["session"],
        "ses-reviewer-reviewer-2-bn6wl4jqgu3a"
    );
    let task = read(&dir, &id);
    assert_eq!(task.external_rounds(), 2, "{task:?}");
    assert_eq!(task.review.findings.len(), 2, "{task:?}");

    // The replacement owns the round now: the verdict is its call.
    let refusal = refused(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["review.round_owner"]);
    let changes = applied(
        talita(&dir, &REVIEWER2, &["task", "request-changes", &id]),
        "task request-changes",
    );
    assert_eq!(changes["data"]["status"], "remediating", "{changes}");
}

#[test]
fn a_stale_round_in_the_same_second_as_the_entry_is_not_current() {
    let (_scratch, dir) = project("same-second");
    let id = to_review(&dir);
    input_round(
        &dir,
        &id,
        "security",
        "changes-needed",
        json!([{"ref": "D1", "severity": "high", "description": "a defect"}]),
    );
    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );
    applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "resolve",
                &id,
                "FIND-01",
                "--resolution",
                "fixed",
            ],
        ),
        "finding resolve",
    );
    applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );

    // The round carries the very stamp the task entered with: the record orders
    // the two, and the round is one of the entry's past.
    let entry = read(&dir, &id).status_since;
    edit(&dir, &id, |task| {
        task.review.rounds.last_mut().expect("the round").at = entry.clone();
    });
    let refusal = refused(
        talita(
            &dir,
            &REVIEWER,
            &[
                "finding",
                "open",
                &id,
                "--severity",
                "low",
                "--description",
                "late",
            ],
        ),
        "finding open",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["review.round_current"], "{refusal}");

    // A round filed after the entry in that same second is current: the record
    // says it came after, whatever the clock's grain.
    let filed = input_round(
        &dir,
        &id,
        "design",
        "changes-needed",
        json!([{"ref": "D1", "severity": "low", "description": "a defect"}]),
    );
    assert_eq!(filed["data"]["round"]["n"], 2, "{filed}");
    let opened = applied(
        talita(
            &dir,
            &REVIEWER,
            &[
                "finding",
                "open",
                &id,
                "--severity",
                "medium",
                "--description",
                "another",
            ],
        ),
        "finding open",
    );
    assert_eq!(opened["data"]["finding"]["id"], "FIND-03");
}

#[test]
fn a_spent_budget_leaves_a_round_to_file_and_the_escalation_route() {
    let (_scratch, dir) = project("spent");
    let id = to_review(&dir);

    // A record written before the entry was counted: five rounds, the budget
    // spent, each by a replacement reviewer of its own.
    for (n, (who, focus)) in REPLACEMENTS
        .iter()
        .zip([
            "security",
            "design",
            "edge-cases",
            "empirical",
            "spec-compliance",
        ])
        .enumerate()
    {
        let filed = input_round_as(
            &dir,
            who,
            &id,
            focus,
            "changes-needed",
            json!([{"ref": "D1", "severity": "high", "description": "a defect"}]),
        );
        assert_eq!(filed["data"]["round"]["n"], n as u32 + 1, "{filed}");
    }
    edit(&dir, &id, |task| {
        task.review.entry_round = None;
        for round in &mut task.review.rounds {
            round.at = "2000-01-01T00:00:00Z".to_string();
        }
    });

    // No round can be filed: the way out is the escalation, and the refusal
    // names it instead of the call it just refused.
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
                "design",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
        "review.budget_spent",
        4,
    );
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita task escalate {id}")
    );
    let escalated = applied(
        talita(&dir, &REVIEWER, &["task", "escalate", &id]),
        "task escalate",
    );
    assert_eq!(escalated["data"]["status"], "needs-human", "{escalated}");

    // W19 with no grant: the resume grants the round it needs, so the review
    // after it has one to file.
    let resumed = applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "task",
                "resume",
                &id,
                "--instructed-by",
                "luiz",
                "--reason",
                "one more look",
            ],
        ),
        "task resume",
    );
    assert_eq!(resumed["data"]["status"], "remediating", "{resumed}");
    assert_eq!(resumed["data"]["max_rounds"], 6);
    let task = read(&dir, &id);
    for finding in &task.review.findings {
        applied(
            talita(
                &dir,
                &RUNNER2,
                &[
                    "finding",
                    "resolve",
                    &id,
                    finding.id.as_str(),
                    "--resolution",
                    "fixed",
                ],
            ),
            "finding resolve",
        );
    }
    applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );
    let filed = input_round(&dir, &id, "edge-cases", "ok", json!([]));
    assert_eq!(filed["data"]["round"]["n"], 6, "{filed}");
    applied(
        talita(&dir, &REVIEWER, &["task", "pass-review", &id]),
        "task pass-review",
    );

    // W20 with no grant: the reopen grants a round too, so the build it starts
    // is reviewed instead of leaving code-review without a round to file.
    let reopened = applied(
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
                "a regression",
            ],
        ),
        "task reopen",
    );
    assert_eq!(reopened["data"]["status"], "executing", "{reopened}");
    assert_eq!(reopened["data"]["max_rounds"], 7);
    claim(&dir, &id);
    settle(&dir, &id);
    self_round(&dir, &id);
    let finished = applied(
        talita(&dir, &RUNNER, &["task", "finish", &id]),
        "task finish",
    );
    assert_eq!(finished["data"]["status"], "code-review", "{finished}");
    let filed = input_round(&dir, &id, "design", "ok", json!([]));
    assert_eq!(filed["data"]["round"]["n"], 7, "{filed}");
    let passed = applied(
        talita(&dir, &REVIEWER, &["task", "pass-review", &id]),
        "task pass-review",
    );
    assert_eq!(passed["data"]["status"], "done", "{passed}");
}

#[test]
fn a_replacement_escalates_when_the_dead_reviewer_filed_the_last_round() {
    let (_scratch, dir) = project("dead-owner-spent");
    let id = to_review(&dir);

    // Five rounds, the budget of five, each changes-needed: the fifth is the
    // entry's and the filer dies before its verdict.
    for (n, (who, focus)) in REPLACEMENTS
        .iter()
        .zip([
            "security",
            "design",
            "edge-cases",
            "empirical",
            "spec-compliance",
        ])
        .enumerate()
    {
        let filed = input_round_as(
            &dir,
            who,
            &id,
            focus,
            "changes-needed",
            json!([{"ref": "D1", "severity": "high", "description": "a defect"}]),
        );
        assert_eq!(filed["data"]["round"]["n"], n as u32 + 1, "{filed}");
    }

    // A replacement in a session of its own cannot file a round, and the
    // verdict is not its to give: the escalation is the only way out, and
    // every refusal names it.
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
                "design",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
        "review.budget_spent",
        4,
    );
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita task escalate {id}")
    );
    let refusal = refused(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec!["review.budget_left", "review.round_owner"],
        "{refusal}"
    );
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita task escalate {id}"),
        "{refusal}"
    );
    let escalated = applied(
        talita(&dir, &REVIEWER, &["task", "escalate", &id]),
        "task escalate",
    );
    assert_eq!(escalated["data"]["status"], "needs-human", "{escalated}");
    assert_eq!(read(&dir, &id).external_rounds(), 5, "no round was filed");
}

#[test]
fn a_replacement_escalates_when_the_dead_reviewer_filed_a_clean_last_round() {
    let (_scratch, dir) = project("dead-owner-clean");
    let id = to_review(&dir);

    // Round 1 asks for changes; the fix lands and the re-review follows.
    input_round(
        &dir,
        &id,
        "security",
        "changes-needed",
        json!([{"ref": "D1", "severity": "high", "description": "a defect"}]),
    );
    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );
    applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "resolve",
                &id,
                "FIND-01",
                "--resolution",
                "fixed",
            ],
        ),
        "finding resolve",
    );
    applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );

    // Rounds 2 to 5 are clean, each by a replacement of its own: the last is
    // the entry's, and its filer dies before the verdict.
    for (n, (who, focus)) in REPLACEMENTS[1..]
        .iter()
        .zip(["design", "edge-cases", "empirical", "spec-compliance"])
        .enumerate()
    {
        let filed = input_round_as(&dir, who, &id, focus, "ok", json!([]));
        assert_eq!(filed["data"]["round"]["n"], n as u32 + 2, "{filed}");
    }

    // A replacement cannot file the budget's next round and cannot give the
    // clean verdict: the escalation is its route, named by both refusals.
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
                "design",
                "--verdict",
                "ok",
            ],
        ),
        "round file",
        "review.budget_spent",
        4,
    );
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita task escalate {id}")
    );
    let refusal = refused(
        talita(&dir, &REVIEWER, &["task", "pass-review", &id]),
        "task pass-review",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["review.round_owner"], "{refusal}");
    let escalated = applied(
        talita(&dir, &REVIEWER, &["task", "escalate", &id]),
        "task escalate",
    );
    assert_eq!(escalated["data"]["status"], "needs-human", "{escalated}");
}

/// Five external rounds, the budget of five, each leaving a finding open: the
/// last carries the medium one. The reviewer of each round is a session of its
/// own, as an entry allows.
fn spent_review(dir: &Path, id: &str) {
    let focuses = [
        "security",
        "design",
        "edge-cases",
        "empirical",
        "spec-compliance",
    ];
    for (n, (who, focus)) in REPLACEMENTS.iter().zip(focuses).enumerate() {
        let findings = if n == 4 {
            json!([
                {"ref": "D1", "severity": "low", "description": "## D1 [low] The report is a count\n\n- where: `crates/talita/src/review.rs:10`\n- defect: the report prints a count, not a line."},
                {"ref": "D2", "severity": "medium", "description": "## D2 [medium] The note names no task\n\n**where:** `docs/talita/commands.md:188`\n\n**defect:** the note names no task."},
            ])
        } else {
            json!([{"ref": "D1", "severity": "low", "description": format!("## D1 [low] Round {} left work\n\n- where: crates/talita/src/review.rs:{}\n- defect: the round left work.", n + 1, n + 10)}])
        };
        let filed = input_round_as(dir, who, id, focus, "changes-needed", findings);
        assert_eq!(filed["data"]["round"]["n"], n as u32 + 1, "{filed}");
    }
}

#[test]
fn settle_turns_low_and_medium_findings_into_items() {
    let (_scratch, dir) = project("settle");
    let id = to_review(&dir);
    spent_review(&dir, &id);

    let settled = applied(
        talita(&dir, &ORCHESTRATOR, &["task", "settle", &id]),
        "task settle",
    );
    assert_eq!(settled["data"]["status"], "done", "{settled}");
    // The envelope names every file the call wrote, in write order: the six
    // items, then the task, then the journal (ADR 0014).
    assert_eq!(
        settled["wrote"],
        json!([
            "work/ITM01-round-1-left-work.json",
            "work/ITM02-round-2-left-work.json",
            "work/ITM03-round-3-left-work.json",
            "work/ITM04-round-4-left-work.json",
            "work/ITM05-the-report-is-a-count.json",
            "work/ITM06-the-note-names-no-task.json",
            format!("work/{id}-walk-the-review.json"),
            "activity.json",
        ]),
        "the items, then the task, then the journal"
    );
    let items = settled["data"]["items"].as_array().expect("the items");
    assert_eq!(items.len(), 6, "{settled}");
    assert_eq!(items[0]["id"], "ITM01");
    assert_eq!(items[0]["finding"], "FIND-01");
    assert_eq!(items[5]["id"], "ITM06");
    assert_eq!(items[5]["finding"], "FIND-06");
    assert_eq!(items[5]["severity"], "medium");
    assert_eq!(items[5]["title"], "The note names no task");

    let task = read(&dir, &id);
    assert_eq!(task.status, Status::Done);
    assert!(
        task.review
            .findings
            .iter()
            .all(|finding| finding.status == FindingStatus::Fixed),
        "{task:?}"
    );
    assert_eq!(task.review.findings[0].resolution, "item ITM01");
    assert_eq!(task.review.findings[5].resolution, "item ITM06");
    assert!(!task.review.findings[0].resolved.is_empty());

    // Each item is a bug naming its finding: the heading is the title, the
    // finding's where is the scope, and the body carries the record's words.
    let first = applied(talita(&dir, &[], &["item", "show", "ITM01"]), "item show");
    assert_eq!(first["data"]["item"]["kind"], "bug", "{first}");
    assert_eq!(first["data"]["item"]["status"], "open");
    assert_eq!(
        first["data"]["item"]["title"], "Round 1 left work",
        "{first}"
    );
    assert_eq!(
        first["data"]["item"]["scope"],
        json!(["crates/talita/src/review.rs:10"])
    );
    let body = first["data"]["item"]["body"].as_str().unwrap();
    assert!(body.contains(&id), "{body}");
    assert!(body.contains("FIND-01"), "{body}");
    assert!(body.contains("low"), "{body}");
    assert!(body.contains("Round 1 left work"), "{body}");

    let second = applied(talita(&dir, &[], &["item", "show", "ITM06"]), "item show");
    assert_eq!(
        second["data"]["item"]["scope"],
        json!(["docs/talita/commands.md:188"]),
        "a `**where:**` line is a scope too"
    );

    // The journal: one event per item, then the task's settle.
    let journal: Value = serde_json::from_str(
        &fs::read_to_string(dir.join("coding-crew/activity.json")).expect("the journal"),
    )
    .expect("the journal parses");
    let events = journal["events"].as_array().expect("the events");
    let tail: Vec<&Value> = events.iter().rev().take(7).collect();
    let kinds: Vec<&str> = tail
        .iter()
        .rev()
        .map(|event| event["kind"].as_str().expect("a kind"))
        .collect();
    assert_eq!(
        kinds,
        vec![
            "item_raised",
            "item_raised",
            "item_raised",
            "item_raised",
            "item_raised",
            "item_raised",
            "settled"
        ]
    );
    for (n, event) in tail.iter().rev().take(6).enumerate() {
        assert_eq!(
            event["note"].as_str().unwrap(),
            format!("ITM0{} from FIND-0{}", n + 1, n + 1)
        );
    }
    assert_eq!(tail.first().unwrap()["task"], id.as_str());
}

#[test]
fn finding_title_takes_the_defect_line() {
    let (_scratch, dir) = project("settle-defect-title");
    let id = to_review(&dir);
    let focuses = [
        "security",
        "design",
        "edge-cases",
        "empirical",
        "spec-compliance",
    ];
    for (n, (who, focus)) in REPLACEMENTS.iter().zip(focuses).enumerate() {
        // No finding has a heading: the title is the defect's first sentence,
        // not the where line, and a finding with no defect line keeps its first
        // line. The last round files the three shapes side by side.
        let findings = if n == 4 {
            json!([
                {"ref": "D1", "severity": "low", "description": "- where: `crates/talita/src/review.rs:10`\n- defect: the report prints a count. It is not a line.\n- scenario: a reader expects a line.\n- fix: print the line."},
                {"ref": "D2", "severity": "medium", "description": "where: docs/talita/commands.md:188; defect: the note names no task. scenario: a reader finds none; fix: name it"},
                {"ref": "D3", "severity": "low", "description": "The first line is the title\nno label is here"},
            ])
        } else {
            json!([{"ref": "D1", "severity": "low", "description": format!("## D1 [low] Round {} left work\n\n- where: crates/talita/src/review.rs:{}\n- defect: the round left work.", n + 1, n + 10)}])
        };
        let filed = input_round_as(&dir, who, &id, focus, "changes-needed", findings);
        assert_eq!(filed["data"]["round"]["n"], n as u32 + 1, "{filed}");
    }

    let settled = applied(
        talita(&dir, &ORCHESTRATOR, &["task", "settle", &id]),
        "task settle",
    );
    assert_eq!(settled["data"]["status"], "done", "{settled}");
    let items = settled["data"]["items"].as_array().expect("the items");
    assert_eq!(items.len(), 7, "{settled}");
    assert_eq!(items[4]["title"], "the report prints a count", "{settled}");
    assert_eq!(items[5]["title"], "the note names no task", "{settled}");
    assert_eq!(
        items[6]["title"], "The first line is the title",
        "{settled}"
    );
}

#[test]
fn settle_bounds_a_long_finding_title_before_it_writes() {
    let (_scratch, dir) = project("settle-long-title");
    let id = to_review(&dir);
    let focuses = [
        "security",
        "design",
        "edge-cases",
        "empirical",
        "spec-compliance",
    ];
    let title = "a".repeat(300);
    for (n, (who, focus)) in REPLACEMENTS.iter().zip(focuses).enumerate() {
        let findings = if n == 4 {
            json!([{
                "ref": "D1",
                "severity": "low",
                "description": format!(
                    "## D1 [low] {title}\n\n- where: crates/talita/src/review.rs:499\n- defect: the heading is long."
                )
            }])
        } else {
            json!([{
                "ref": "D1",
                "severity": "low",
                "description": format!(
                    "## D1 [low] Round {} left work\n\n- where: crates/talita/src/review.rs:{}\n- defect: the round left work.",
                    n + 1,
                    n + 10
                )
            }])
        };
        let filed = input_round_as(&dir, who, &id, focus, "changes-needed", findings);
        assert_eq!(filed["data"]["round"]["n"], n as u32 + 1, "{filed}");
    }

    // A 300-character heading is over the name limit, so the slug is cut
    // before the first write instead of the call failing with earlier items
    // on disk.
    let settled = applied(
        talita(&dir, &ORCHESTRATOR, &["task", "settle", &id]),
        "task settle",
    );
    assert_eq!(settled["data"]["status"], "done", "{settled}");
    let items = settled["data"]["items"].as_array().expect("the items");
    assert_eq!(items.len(), 5, "{settled}");
    assert_eq!(items[4]["id"], "ITM05");
    let wrote: Vec<&str> = settled["wrote"]
        .as_array()
        .expect("wrote")
        .iter()
        .map(|path| path.as_str().expect("a path"))
        .collect();
    for path in &wrote {
        let name = path.rsplit('/').next().expect("a name");
        assert!(name.len() <= 255, "a file name over the limit: {name}");
    }

    // Every item is on disk, and the title keeps the finding's words.
    let work = dir.join("coding-crew/work");
    let mut files: Vec<String> = fs::read_dir(&work)
        .expect("the work dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("ITM"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 5, "an item was lost: {files:?}");
    assert!(files.iter().all(|name| name.len() <= 255), "{files:?}");
    let shown = applied(talita(&dir, &[], &["item", "show", "ITM05"]), "item show");
    assert_eq!(
        shown["data"]["item"]["slug"]
            .as_str()
            .expect("a slug")
            .len(),
        coding_crew_core::task::SLUG_MAX,
        "the slug is cut to the bound"
    );
    assert_eq!(
        shown["data"]["item"]["title"], title,
        "the title keeps the finding's words"
    );
}

#[test]
fn settle_refuses_a_high_finding_or_a_round_left() {
    let (_scratch, dir) = project("settle-refusals");

    // A round left in the budget: the last round is not reached yet.
    let early = to_review(&dir);
    input_round(
        &dir,
        &early,
        "security",
        "changes-needed",
        json!([{"ref": "D1", "severity": "low", "description": "## D1 [low] Left work\n\n- where: x"}]),
    );
    let refusal = refused(
        talita(&dir, &ORCHESTRATOR, &["task", "settle", &early]),
        "task settle",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["review.round_left"], "{refusal}");
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita task request-changes {early}")
    );
    let task = read(&dir, &early);
    assert_eq!(task.status, Status::CodeReview, "nothing moved");
    assert_eq!(task.review.findings[0].status, FindingStatus::Open);
    let list = applied(talita(&dir, &[], &["item", "list"]), "item list");
    assert!(list["data"]["items"].as_array().unwrap().is_empty());

    // The last round with a high finding open: the human decides it.
    let spent = to_review(&dir);
    for (n, (who, focus)) in REPLACEMENTS
        .iter()
        .zip([
            "security",
            "design",
            "edge-cases",
            "empirical",
            "spec-compliance",
        ])
        .enumerate()
    {
        let severity = if n == 4 { "high" } else { "low" };
        let filed = input_round_as(
            &dir,
            who,
            &spent,
            focus,
            "changes-needed",
            json!([{"ref": "D1", "severity": severity, "description": format!("## D1 [{severity}] Defect {n}\n\n- where: x")}]),
        );
        assert_eq!(filed["data"]["round"]["n"], n as u32 + 1, "{filed}");
    }
    let refusal = refused(
        talita(&dir, &ORCHESTRATOR, &["task", "settle", &spent]),
        "task settle",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["review.finding_high"], "{refusal}");
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita task escalate {spent}")
    );
    let task = read(&dir, &spent);
    assert_eq!(task.status, Status::CodeReview, "nothing moved");
    assert_eq!(task.open_findings(), 5);
    assert!(task.review.findings.iter().all(|f| f.resolution.is_empty()));
    let list = applied(talita(&dir, &[], &["item", "list"]), "item list");
    assert!(list["data"]["items"].as_array().unwrap().is_empty());

    // The verb is the orchestrator's.
    refused(
        talita(&dir, &REVIEWER, &["task", "settle", &spent]),
        "task settle",
        "role.wrong",
        5,
    );
    refused(
        talita(&dir, &HUMAN, &["task", "settle", &spent]),
        "task settle",
        "actor.not_agent",
        5,
    );
}

#[test]
fn settle_refuses_a_high_finding_with_changes_while_a_round_is_left() {
    let (_scratch, dir) = project("settle-high-left");
    let id = to_review(&dir);

    // Round 1 leaves work; the fix lands, and a second round in the budget
    // opens a high finding.
    input_round(
        &dir,
        &id,
        "security",
        "changes-needed",
        json!([{"ref": "D1", "severity": "low", "description": "a defect"}]),
    );
    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );
    applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "resolve",
                &id,
                "FIND-01",
                "--resolution",
                "fixed",
            ],
        ),
        "finding resolve",
    );
    applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );
    let filed = input_round_as(
        &dir,
        &REPLACEMENTS[1],
        &id,
        "design",
        "changes-needed",
        json!([{"ref": "D1", "severity": "high", "description": "a defect"}]),
    );
    assert_eq!(filed["data"]["round"]["n"], 2, "{filed}");

    // Two of five rounds filed: settle is refused, and the high finding's
    // remedy spends the budget in a change request; the escalation is refused
    // with a round still left.
    let refusal = refused(
        talita(&dir, &ORCHESTRATOR, &["task", "settle", &id]),
        "task settle",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec!["review.round_left", "review.finding_high"],
        "{refusal}"
    );
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita task request-changes {id}")
    );
    // The escalation the old remedy named refuses with a round left.
    let refusal = refused(
        talita(&dir, &REPLACEMENTS[1], &["task", "escalate", &id]),
        "task escalate",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec!["review.budget_exhausted"],
        "{refusal}"
    );
    let changes = applied(
        talita(&dir, &REPLACEMENTS[1], &["task", "request-changes", &id]),
        "task request-changes",
    );
    assert_eq!(changes["data"]["status"], "remediating", "{changes}");
}

#[test]
fn settle_names_the_round_to_file_after_a_granted_round() {
    let (_scratch, dir) = project("settle-granted");
    let id = to_review(&dir);
    spent_review(&dir, &id);

    // The budget is spent, the reviewer escalates, and the human grants a
    // sixth round; the fix lands and the re-review enters a code-review whose
    // entry holds no round of its own.
    let escalated = applied(
        talita(&dir, &REPLACEMENTS[4], &["task", "escalate", &id]),
        "task escalate",
    );
    assert_eq!(escalated["data"]["status"], "needs-human", "{escalated}");
    applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "task",
                "resume",
                &id,
                "--instructed-by",
                "luiz",
                "--reason",
                "one more look",
            ],
        ),
        "task resume",
    );
    let task = read(&dir, &id);
    for finding in &task.review.findings {
        applied(
            talita(
                &dir,
                &RUNNER2,
                &[
                    "finding",
                    "resolve",
                    &id,
                    finding.id.as_str(),
                    "--resolution",
                    "fixed",
                ],
            ),
            "finding resolve",
        );
    }
    applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );

    // The granted round comes before any verdict: filing it is the call
    // settle names, and request-changes is refused with no finding open.
    let refusal = refused(
        talita(&dir, &ORCHESTRATOR, &["task", "settle", &id]),
        "task settle",
        "gate.refused",
        4,
    );
    assert_eq!(
        gates(&refusal),
        vec![
            "review.round_left",
            "review.round_current",
            "review.findings_exist"
        ],
        "{refusal}"
    );
    assert_eq!(
        refusal["error"]["remedy"],
        format!("talita round file {id} --input <round>")
    );
    let filed = input_round(&dir, &id, "security", "ok", json!([]));
    assert_eq!(filed["data"]["round"]["n"], 6, "{filed}");
}

#[test]
fn remediating_session_cannot_file_the_external_round() {
    let (_scratch, dir) = project("remediating-reviewer");
    let id = to_review(&dir);
    input_round(
        &dir,
        &id,
        "edge-cases",
        "changes-needed",
        json!([{"ref": "D1", "severity": "medium", "description": "a defect"}]),
    );
    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );

    // runner-2, a session apart from the executor's, fixes the finding and
    // hands the task back (A-F4).
    applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "resolve",
                &id,
                "FIND-01",
                "--resolution",
                "fixed",
            ],
        ),
        "finding resolve",
    );
    applied(
        talita(&dir, &RUNNER2, &["task", "re-review", &id]),
        "task re-review",
    );

    // A talita session is minted for one role, so the verbs cannot make a
    // builder session file the review: the test places the map entry the gate
    // reads (ADR 0021 records every session that wrote with its role).
    edit(&dir, &id, |task| {
        task.sessions.insert(
            REVIEWER2_SESSION.to_string(),
            coding_crew_core::SessionEntry::new("runner-2", Role::Builder),
        );
    });

    // The reviewing call names that session: the map records it as a builder,
    // so it cannot review the work it remediated (A-F4).
    let round = json!({
        "kind": "external",
        "focus": "edge-cases",
        "verdict": "ok",
        "findings": [],
    });
    let path = write_round(&dir, "remediating.json", &round);
    let refusal = refused(
        talita(&dir, &REVIEWER2, &["round", "file", &id, "--input", &path]),
        "round file",
        "gate.refused",
        4,
    );
    assert_eq!(gates(&refusal), vec!["review.independent"], "{refusal}");
    assert!(
        refusal["error"]["gates"][0]["detail"]
            .as_str()
            .unwrap()
            .contains("built or remediated"),
        "{refusal}"
    );
    assert_eq!(
        refusal["error"]["remedy"], "talita session new --as <actor> --role reviewer",
        "{refusal}"
    );
    assert_eq!(read(&dir, &id).external_rounds(), 1, "nothing was filed");

    // A reviewer's own session files it: the gate is about the session.
    let filed = input_round(&dir, &id, "edge-cases", "ok", json!([]));
    assert_eq!(filed["data"]["round"]["n"], 2, "{filed}");
}
