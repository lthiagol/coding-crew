//! `docs/talita/flow.md` through the real binary: the main path and its
//! branches, each step cited by its W-number. Every write is a talita call in
//! a session `session new` minted; no task file is written by hand. The only
//! file the test writes is a round's `--input`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use coding_crew_core::Store;
use serde_json::{Value, json};

const ENVS: [&str; 5] = [
    "TALITA_PROJECT",
    "TALITA_ACTOR",
    "TALITA_ROLE",
    "TALITA_SESSION",
    "TALITA_NATIVE_SESSION",
];

const HUMAN: [(&str, &str); 2] = [("TALITA_ACTOR", "luiz"), ("TALITA_ROLE", "human")];

/// An identity: the actor, its role and the session `session new` minted.
struct Who {
    env: Vec<(String, String)>,
    session: String,
}

/// A fresh scratch project for one test.
fn project(name: &str) -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::Builder::new()
        .prefix(&format!("talita-flow-{name}-"))
        .tempdir()
        .expect("scratch dir");
    let dir = fs::canonicalize(scratch.path()).expect("canonical scratch dir");
    applied(talita(&dir, &HUMAN, &["project", "init"]), "project init");
    (scratch, dir)
}

fn talita<K: AsRef<str>, V: AsRef<str>>(cwd: &Path, env: &[(K, V)], args: &[&str]) -> (Value, i32) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_talita"));
    command.current_dir(cwd).args(args).stdin(Stdio::null());
    for name in ENVS {
        command.env_remove(name);
    }
    for (name, value) in env {
        command.env(name.as_ref(), value.as_ref());
    }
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

fn refused(result: (Value, i32), command: &str, code: &str) -> Value {
    let (envelope, _) = result;
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], command, "{envelope}");
    assert_eq!(envelope["error"]["code"], code, "{envelope}");
    envelope
}

impl Who {
    /// W1, W6, W14: a new session through `session new`.
    fn new(dir: &Path, actor: &str, role: &str) -> Who {
        let minted = applied(
            talita(
                dir,
                &HUMAN,
                &["session", "new", "--as", actor, "--role", role],
            ),
            "session new",
        );
        let session = minted["data"]["session"].as_str().unwrap().to_string();
        let env = vec![
            ("TALITA_ACTOR".to_string(), actor.to_string()),
            ("TALITA_ROLE".to_string(), role.to_string()),
            ("TALITA_SESSION".to_string(), session.clone()),
        ];
        Who { env, session }
    }

    fn run(&self, dir: &Path, args: &[&str], command: &str) -> Value {
        applied(talita(dir, &self.env, args), command)
    }

    fn refused(&self, dir: &Path, args: &[&str], command: &str, code: &str) -> Value {
        refused(talita(dir, &self.env, args), command, code)
    }
}

fn status(dir: &Path, id: &str) -> String {
    let shown = applied(talita(dir, &HUMAN, &["task", "show", id]), "task show");
    shown["data"]["task"]["status"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The runtime record as the file holds it.
fn runtime(dir: &Path) -> Value {
    let text = fs::read_to_string(Store::for_project(dir).runtime_path()).expect("runtime.json");
    serde_json::from_str(&text).expect("a runtime record")
}

fn row(dir: &Path, actor: &str) -> Value {
    runtime(dir)["crew"]
        .as_array()
        .expect("the crew")
        .iter()
        .find(|member| member["actor"] == actor)
        .cloned()
        .unwrap_or(Value::Null)
}

/// The task's journal events, oldest first.
fn journal(dir: &Path, id: &str) -> Vec<Value> {
    let shown = applied(
        talita(dir, &HUMAN, &["journal", "show", "--task", id]),
        "journal show",
    );
    shown["data"]["events"].as_array().unwrap().clone()
}

fn last_event(dir: &Path, id: &str) -> Value {
    journal(dir, id).last().cloned().expect("an event")
}

/// W1–W4: a task created, groomed and approved by a creator on the human's
/// word.
fn planned(dir: &Path, creator: &Who) -> String {
    let id = creator.run(
        dir,
        &["task", "create", "--title", "Walk the flow"],
        "task create",
    )["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    creator.run(
        dir,
        &["task", "describe", &id, "--outcome", "it works"],
        "task describe",
    );
    creator.run(
        dir,
        &["scope", "exclude", &id, "--item", "not this"],
        "scope exclude",
    );
    creator.run(
        dir,
        &[
            "criterion",
            "add",
            &id,
            "--description",
            "it works",
            "--verification",
            "echo it works",
        ],
        "criterion add",
    );
    creator.run(dir, &["task", "groom", &id], "task groom");
    creator.run(
        dir,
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
        "step add",
    );
    let approved = creator.run(
        dir,
        &["task", "approve", &id, "--instructed-by", "luiz"],
        "task approve",
    );
    assert_eq!(approved["data"]["planned_by"], creator.session.as_str());
    id
}

/// W5–W7: a run with its builder and reviewer rows.
fn run_started(dir: &Path, orchestrator: &Who, id: &str) {
    orchestrator.run(dir, &["run", "start", "--task", id], "run start");
    for (actor, role) in [("builder-1", "builder"), ("reviewer-1", "reviewer")] {
        orchestrator.run(
            dir,
            &["crew", "join", actor, "--role", role, "--model", "M"],
            "crew join",
        );
    }
}

/// W9: the step worked, the criterion proven, the self round filed.
fn work(dir: &Path, builder: &Who, id: &str) {
    if status(dir, id) == "approved" {
        builder.run(dir, &["task", "start", id], "task start");
    }
    builder.run(dir, &["step", "begin", id, "STP-01"], "step begin");
    builder.run(dir, &["step", "done", id, "STP-01"], "step done");
    let ran = builder.run(dir, &["evidence", "run", id, "ACCEPT-01"], "evidence run");
    assert_eq!(ran["data"]["status"], "passed", "{ran}");
    builder.run(
        dir,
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
        "round file",
    );
}

/// W12: an external round, with one finding when changes are needed.
fn review(dir: &Path, reviewer: &Who, id: &str, focus: &str, changes: bool) -> Value {
    let findings = if changes {
        json!([{"ref": "D1", "severity": "high", "description": "a defect"}])
    } else {
        json!([])
    };
    let round = json!({
        "kind": "external",
        "focus": focus,
        "verdict": if changes { "changes-needed" } else { "ok" },
        "findings": findings,
    });
    let input = dir.join("round.json");
    fs::write(&input, serde_json::to_vec(&round).unwrap()).expect("the round input");
    reviewer.run(
        dir,
        &["round", "file", id, "--input", input.to_str().unwrap()],
        "round file",
    )
}

/// W14: a fix builder, in a fresh session, closes every open finding and
/// hands the task back.
fn remediate(dir: &Path, fixer: &Who, id: &str) {
    let shown = applied(talita(dir, &HUMAN, &["task", "show", id]), "task show");
    for finding in shown["data"]["task"]["review"]["findings"]
        .as_array()
        .unwrap()
    {
        if finding["status"] == "open" {
            fixer.run(
                dir,
                &[
                    "finding",
                    "resolve",
                    id,
                    finding["id"].as_str().unwrap(),
                    "--resolution",
                    "fixed",
                ],
                "finding resolve",
            );
        }
    }
    let back = fixer.run(dir, &["task", "re-review", id], "task re-review");
    assert_eq!(back["data"]["status"], "code-review", "{back}");
}

#[test]
fn the_main_path_and_its_branches_run_through_talita() {
    let (_scratch, dir) = project("main");
    let creator = Who::new(&dir, "creator-1", "planner");
    let orchestrator = Who::new(&dir, "orchestrator", "orchestrator");
    let builder = Who::new(&dir, "builder-1", "builder");
    let reviewer = Who::new(&dir, "reviewer-1", "reviewer");

    // W1–W4.
    let id = planned(&dir, &creator);
    assert_eq!(status(&dir, &id), "approved");

    // W5–W8: the run, the claim, the row.
    run_started(&dir, &orchestrator, &id);
    builder.run(&dir, &["claim", "take", &id], "claim take");
    orchestrator.run(&dir, &["crew", "assign", "builder-1", &id], "crew assign");
    assert_eq!(row(&dir, "builder-1")["holds"], id.as_str());
    assert_eq!(row(&dir, "builder-1")["state"], "executing");

    // W9–W10: the work, then finish; the builder's row goes idle.
    work(&dir, &builder, &id);
    let started = journal(&dir, &id)
        .into_iter()
        .find(|event| event["kind"] == "started")
        .expect("started");
    assert_eq!(started["session"], builder.session.as_str());
    builder.run(&dir, &["task", "finish", &id], "task finish");
    assert_eq!(status(&dir, &id), "code-review");
    assert_eq!(row(&dir, "builder-1")["state"], "idle");

    // W11–W14, four times: a changes-needed round, request-changes, a fix
    // builder in a new session.
    let focuses = ["security", "design", "edge-cases", "empirical", "security"];
    for (n, focus) in focuses.iter().enumerate().take(4) {
        orchestrator.run(&dir, &["crew", "assign", "reviewer-1", &id], "crew assign");
        assert_eq!(row(&dir, "reviewer-1")["state"], "reviewing");
        let filed = review(&dir, &reviewer, &id, focus, true);
        assert_eq!(filed["data"]["round"]["n"], n + 1, "{filed}");
        let changes = reviewer.run(
            &dir,
            &["task", "request-changes", &id],
            "task request-changes",
        );
        assert_eq!(changes["data"]["status"], "remediating");
        let record = runtime(&dir);
        assert_eq!(record["findings"], 1, "{record}");
        assert_eq!(record["budget"]["total"], 5, "{record}");
        assert_eq!(last_event(&dir, &id)["session"], reviewer.session.as_str());

        let fixer = Who::new(&dir, &format!("fixer-{}", n + 1), "builder");
        remediate(&dir, &fixer, &id);
        assert_eq!(last_event(&dir, &id)["kind"], "remediated");
        assert_eq!(last_event(&dir, &id)["session"], fixer.session.as_str());
    }

    // W18: the fifth round spends the budget; request-changes is refused and
    // the reviewer escalates. Every row holding the task is released.
    orchestrator.run(&dir, &["crew", "assign", "reviewer-1", &id], "crew assign");
    review(&dir, &reviewer, &id, focuses[4], true);
    let refusal = reviewer.refused(
        &dir,
        &["task", "request-changes", &id],
        "task request-changes",
        "gate.refused",
    );
    assert!(
        refusal.to_string().contains("review.budget_left"),
        "{refusal}"
    );
    reviewer.refused(
        &dir,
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
        "round file",
        "review.budget_spent",
    );
    let escalated = reviewer.run(&dir, &["task", "escalate", &id], "task escalate");
    assert_eq!(escalated["data"]["status"], "needs-human");
    assert!(row(&dir, "reviewer-1")["holds"].is_null());
    assert!(row(&dir, "builder-1")["holds"].is_null());

    // W19: the human resumes through a creator in a new session. The finding
    // is open, so the task returns to remediating (ruling A7), two rounds
    // granted.
    let creator2 = Who::new(&dir, "creator-1", "planner");
    let resumed = creator2.run(
        &dir,
        &[
            "task",
            "resume",
            &id,
            "--instructed-by",
            "luiz",
            "--reason",
            "two more rounds",
            "--grant-rounds",
            "2",
        ],
        "task resume",
    );
    assert_eq!(resumed["data"]["status"], "remediating", "{resumed}");
    assert_eq!(resumed["data"]["max_rounds"], 7);
    assert_eq!(resumed["journal"], json!(["resumed"]), "{resumed}");
    let event = last_event(&dir, &id);
    assert_eq!(event["session"], creator2.session.as_str());
    assert_eq!(event["note"], "instructed by luiz: two more rounds");

    // W14 after the resume: the open finding is closed, the task handed back.
    let fixer = Who::new(&dir, "fixer-5", "builder");
    remediate(&dir, &fixer, &id);

    // W12–W13: an ok round, then the pass.
    orchestrator.run(&dir, &["crew", "assign", "reviewer-1", &id], "crew assign");
    let filed = review(&dir, &reviewer, &id, "edge-cases", false);
    assert_eq!(filed["data"]["round"]["n"], 6, "{filed}");
    let passed = reviewer.run(&dir, &["task", "pass-review", &id], "task pass-review");
    assert_eq!(passed["data"]["status"], "done");
    assert!(row(&dir, "reviewer-1")["holds"].is_null());

    // W20: reopened on the human's word; the claim the remediation kept goes.
    let reopened = creator2.run(
        &dir,
        &[
            "task",
            "reopen",
            &id,
            "--instructed-by",
            "luiz",
            "--reason",
            "a regression",
        ],
        "task reopen",
    );
    assert_eq!(reopened["data"]["status"], "executing");
    assert_eq!(reopened["data"]["released"], true);
    assert_eq!(reopened["journal"], json!(["reopened", "released"]));

    // W21, W9–W13: a new builder takes the task plainly, works, finishes; the
    // seventh round passes.
    let builder2 = Who::new(&dir, "builder-2", "builder");
    let taken = builder2.run(&dir, &["claim", "take", &id], "claim take");
    assert_eq!(taken["journal"], json!(["claimed"]), "{taken}");
    assert!(last_event(&dir, &id)["note"].is_null(), "a plain claim");
    work(&dir, &builder2, &id);
    builder2.run(&dir, &["task", "finish", &id], "task finish");
    let filed = review(&dir, &reviewer, &id, "design", false);
    assert_eq!(filed["data"]["round"]["n"], 7, "{filed}");
    reviewer.run(&dir, &["task", "pass-review", &id], "task pass-review");
    assert_eq!(status(&dir, &id), "done");

    // The journal holds the whole story, in order.
    let kinds: Vec<String> = journal(&dir, &id)
        .iter()
        .map(|event| event["kind"].as_str().unwrap().to_string())
        .filter(|kind| {
            kind != "round_filed" && kind != "finding_raised" && kind != "finding_resolved"
        })
        .collect();
    let mut expected = vec![
        "created",
        "groomed",
        "approved",
        "claimed",
        "started",
        "review_requested",
    ];
    for _ in 0..4 {
        expected.extend(["changes_requested", "remediated"]);
    }
    expected.extend([
        "escalated",
        "resumed",
        "remediated",
        "completed",
        "reopened",
        "released",
        "claimed",
        "review_requested",
        "completed",
    ]);
    assert_eq!(kinds, expected);
}

/// W22–W24 during code-review and remediating, with a live `runtime.json`.
#[test]
fn overlays_hold_a_task_in_review_and_remediation_while_a_run_lives() {
    let (_scratch, dir) = project("overlays");
    let creator = Who::new(&dir, "creator-1", "planner");
    let orchestrator = Who::new(&dir, "orchestrator", "orchestrator");
    let builder = Who::new(&dir, "builder-1", "builder");
    let reviewer = Who::new(&dir, "reviewer-1", "reviewer");

    let id = planned(&dir, &creator);
    run_started(&dir, &orchestrator, &id);
    builder.run(&dir, &["claim", "take", &id], "claim take");
    orchestrator.run(&dir, &["crew", "assign", "builder-1", &id], "crew assign");
    work(&dir, &builder, &id);
    builder.run(&dir, &["task", "finish", &id], "task finish");
    orchestrator.run(&dir, &["crew", "assign", "reviewer-1", &id], "crew assign");

    // Block and defer ride beside code-review; the status and the rows stay.
    for phase in ["code-review", "remediating"] {
        assert_eq!(status(&dir, &id), phase);
        let blocked = applied(
            talita(&dir, &HUMAN, &["task", "block", &id, "--reason", "a key"]),
            "task block",
        );
        assert_eq!(blocked["data"]["status"], phase);
        assert_eq!(blocked["journal"], json!(["blocked"]));
        assert_eq!(last_event(&dir, &id)["note"], "a key");
        assert_eq!(runtime(&dir)["queue"][0]["status"], phase);
        assert_eq!(row(&dir, "reviewer-1")["holds"], id.as_str());
        applied(
            talita(&dir, &HUMAN, &["task", "unblock", &id]),
            "task unblock",
        );

        applied(
            talita(&dir, &HUMAN, &["task", "defer", &id, "--reason", "later"]),
            "task defer",
        );
        assert_eq!(last_event(&dir, &id)["kind"], "deferred");
        applied(
            talita(&dir, &HUMAN, &["task", "undefer", &id]),
            "task undefer",
        );
        assert_eq!(last_event(&dir, &id)["kind"], "undeferred");

        if phase == "code-review" {
            review(&dir, &reviewer, &id, "security", true);
            reviewer.run(
                &dir,
                &["task", "request-changes", &id],
                "task request-changes",
            );
        }
    }

    // Cancel in remediating: the builder's live claim is released, and so is
    // every row holding the task.
    let cancelled = applied(
        talita(
            &dir,
            &HUMAN,
            &["task", "cancel", &id, "--reason", "superseded"],
        ),
        "task cancel",
    );
    assert_eq!(cancelled["data"]["status"], "remediating");
    assert_eq!(cancelled["data"]["released"], true);
    assert_eq!(cancelled["journal"], json!(["cancelled", "released"]));
    assert!(row(&dir, "builder-1")["holds"].is_null());
    assert!(row(&dir, "reviewer-1")["holds"].is_null());
    let fixer = Who::new(&dir, "fixer-1", "builder");
    fixer.refused(
        &dir,
        &["task", "re-review", &id],
        "task re-review",
        "task.cancelled",
    );

    // Cancel in code-review: a second task, its claim live, its reviewer
    // holding it.
    let other = planned(&dir, &creator);
    orchestrator.run(&dir, &["queue", "add", &other], "queue add");
    builder.run(&dir, &["claim", "take", &other], "claim take");
    orchestrator.run(
        &dir,
        &["crew", "assign", "builder-1", &other],
        "crew assign",
    );
    work(&dir, &builder, &other);
    builder.run(&dir, &["task", "finish", &other], "task finish");
    orchestrator.run(
        &dir,
        &["crew", "assign", "reviewer-1", &other],
        "crew assign",
    );
    let cancelled = applied(
        talita(
            &dir,
            &HUMAN,
            &["task", "cancel", &other, "--reason", "dropped"],
        ),
        "task cancel",
    );
    assert_eq!(cancelled["data"]["status"], "code-review");
    assert_eq!(cancelled["data"]["released"], true);
    assert!(row(&dir, "reviewer-1")["holds"].is_null());
    let event = last_event(&dir, &other);
    assert_eq!(event["kind"], "released");
    assert_eq!(event["note"], "dropped");
    reviewer.refused(
        &dir,
        &[
            "round",
            "file",
            &other,
            "--kind",
            "external",
            "--focus",
            "design",
            "--verdict",
            "ok",
        ],
        "round file",
        "task.cancelled",
    );
}

/// W19 and W20 with no grant: the budget spent, a resume and a reopen each
/// leave the review a round to file, and neither dead-ends in code-review
/// (TSK19).
#[test]
fn a_spent_budget_resume_and_reopen_leave_a_round_to_file() {
    let (_scratch, dir) = project("spent");
    let creator = Who::new(&dir, "creator-1", "planner");
    let orchestrator = Who::new(&dir, "orchestrator", "orchestrator");
    let builder = Who::new(&dir, "builder-1", "builder");
    let reviewer = Who::new(&dir, "reviewer-1", "reviewer");

    let id = planned(&dir, &creator);
    run_started(&dir, &orchestrator, &id);
    builder.run(&dir, &["claim", "take", &id], "claim take");
    orchestrator.run(&dir, &["crew", "assign", "builder-1", &id], "crew assign");
    work(&dir, &builder, &id);
    builder.run(&dir, &["task", "finish", &id], "task finish");

    // W12–W13 five times: each round in an entry of its own, the budget spent
    // on the fifth. W18 then escalates.
    let focuses = [
        "security",
        "design",
        "edge-cases",
        "empirical",
        "spec-compliance",
    ];
    for (n, focus) in focuses.iter().enumerate() {
        orchestrator.run(&dir, &["crew", "assign", "reviewer-1", &id], "crew assign");
        let filed = review(&dir, &reviewer, &id, focus, true);
        assert_eq!(filed["data"]["round"]["n"], n as u32 + 1, "{filed}");
        if n + 1 < focuses.len() {
            reviewer.run(
                &dir,
                &["task", "request-changes", &id],
                "task request-changes",
            );
            let fixer = Who::new(&dir, &format!("fixer-{}", n + 1), "builder");
            remediate(&dir, &fixer, &id);
        }
    }
    let escalated = reviewer.run(&dir, &["task", "escalate", &id], "task escalate");
    assert_eq!(escalated["data"]["status"], "needs-human", "{escalated}");

    // W19 without the grant: the resume grants the round it needs, the fix job
    // hands the task back, and round six is filed and passes.
    let creator2 = Who::new(&dir, "creator-1", "planner");
    let resumed = creator2.run(
        &dir,
        &[
            "task",
            "resume",
            &id,
            "--instructed-by",
            "luiz",
            "--reason",
            "one more look",
        ],
        "task resume",
    );
    assert_eq!(resumed["data"]["status"], "remediating", "{resumed}");
    assert_eq!(resumed["data"]["max_rounds"], 6, "{resumed}");
    let fixer = Who::new(&dir, "fixer-5", "builder");
    remediate(&dir, &fixer, &id);
    orchestrator.run(&dir, &["crew", "assign", "reviewer-1", &id], "crew assign");
    let filed = review(&dir, &reviewer, &id, "spec-compliance", false);
    assert_eq!(filed["data"]["round"]["n"], 6, "{filed}");
    let passed = reviewer.run(&dir, &["task", "pass-review", &id], "task pass-review");
    assert_eq!(passed["data"]["status"], "done");

    // W20 without the grant: the reopen grants its round too, the next build
    // hands the task back, and round seven is filed and passes.
    let reopened = creator2.run(
        &dir,
        &[
            "task",
            "reopen",
            &id,
            "--instructed-by",
            "luiz",
            "--reason",
            "a regression",
        ],
        "task reopen",
    );
    assert_eq!(reopened["data"]["status"], "executing", "{reopened}");
    assert_eq!(reopened["data"]["max_rounds"], 7, "{reopened}");
    let builder2 = Who::new(&dir, "builder-2", "builder");
    let taken = builder2.run(&dir, &["claim", "take", &id], "claim take");
    assert_eq!(taken["journal"], json!(["claimed"]), "{taken}");
    work(&dir, &builder2, &id);
    builder2.run(&dir, &["task", "finish", &id], "task finish");
    orchestrator.run(&dir, &["crew", "assign", "reviewer-1", &id], "crew assign");
    let filed = review(&dir, &reviewer, &id, "edge-cases", false);
    assert_eq!(filed["data"]["round"]["n"], 7, "{filed}");
    let passed = reviewer.run(&dir, &["task", "pass-review", &id], "task pass-review");
    assert_eq!(passed["data"]["status"], "done");
}
