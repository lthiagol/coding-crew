//! The runtime writer (T12) through the real binary, against scratch projects
//! under the temp dir: the `run`, `crew` and `queue` verbs, the derived fields
//! every write recomputes, the crew-row side effects, and the record the
//! mock's own state yields.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use coding_crew_core::{Evidence, Status, StepStatus, Store, Task};
use serde_json::{Value, json};

const ENVS: [&str; 7] = [
    "TALITA_PROJECT",
    "TALITA_ACTOR",
    "TALITA_ROLE",
    "TALITA_SESSION",
    "TALITA_MODEL",
    "TALITA_HARNESS",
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

const ORCH: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "orchestrator-1"),
    ("TALITA_ROLE", "orchestrator"),
    (
        "TALITA_SESSION",
        "ses-orchestrator-orchestrator-1-tk2ufc5wz7ea",
    ),
];

const HUMAN: [(&str, &str); 2] = [("TALITA_ACTOR", "luiz"), ("TALITA_ROLE", "human")];

/// A fresh scratch project for one test.
fn project(name: &str) -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::Builder::new()
        .prefix(&format!("talita-runtime-{name}-"))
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

fn store(dir: &Path) -> Store {
    Store::for_project(dir)
}

/// The record as the file holds it.
fn record(dir: &Path) -> Value {
    let text = fs::read_to_string(store(dir).runtime_path()).expect("the runtime record");
    serde_json::from_str(&text).expect("a runtime record")
}

fn crew_row(dir: &Path, actor: &str) -> Value {
    record(dir)["crew"]
        .as_array()
        .expect("the crew")
        .iter()
        .find(|member| member["actor"] == actor)
        .cloned()
        .unwrap_or(Value::Null)
}

fn task_file(dir: &Path, id: &str) -> Task {
    store(dir).load(id).expect("the task")
}

/// Every file of the work folder, by name and text.
fn work_files(dir: &Path) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = fs::read_dir(dir.join("coding-crew").join("work"))
        .expect("the work folder")
        .flatten()
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, fs::read_to_string(entry.path()).expect("a work file"))
        })
        .collect();
    files.sort();
    files
}

fn idea(dir: &Path, title: &str) -> String {
    applied(
        talita(
            dir,
            &CREATOR,
            &["item", "create", "--kind", "idea", "--title", title],
        ),
        "item create",
    )["data"]["id"]
        .as_str()
        .expect("an item id")
        .to_string()
}

/// A write of what talita has no verb for: a core operation or a core record,
/// saved under the project lock.
fn edit(dir: &Path, id: &str, change: impl FnOnce(&mut Task)) {
    let store = store(dir);
    let lock = store.lock().expect("the lock");
    let mut task = lock.load(id).expect("the task");
    change(&mut task);
    lock.save(&mut task).expect("the write");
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

fn take(dir: &Path, id: &str) {
    take_as(dir, &RUNNER, id);
}

fn take_as(dir: &Path, env: &[(&str, &str)], id: &str) {
    applied(talita(dir, env, &["claim", "take", id]), "claim take");
}

/// The evidence `finish` needs.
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
fn self_round(dir: &Path, id: &str) {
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

/// Write a round.json into the scratch project; returns its name.
fn write_round(dir: &Path, round: &Value) -> String {
    fs::write(
        dir.join("round.json"),
        serde_json::to_vec(round).expect("json"),
    )
    .expect("the round file");
    "round.json".to_string()
}

fn input_round(dir: &Path, id: &str, verdict: &str, findings: Value) {
    let round = json!({
        "kind": "external",
        "focus": "security",
        "verdict": verdict,
        "notes": "a look",
        "findings": findings,
    });
    let path = write_round(dir, &round);
    applied(
        talita(dir, &REVIEWER, &["round", "file", id, "--input", &path]),
        "round file",
    );
}

/// The record the mock state yields: the fixture's own work folder, driven by
/// the verbs the flow calls.
fn mock_state(dir: &Path) {
    applied(
        talita(
            dir,
            &ORCH,
            &[
                "run", "start", "--task", "TSK22", "--task", "TSK25", "--task", "TSK14", "--task",
                "TSK29", "--task", "TSK07", "--task", "TSK31",
            ],
        ),
        "run start",
    );
    for (actor, role, model) in [
        ("orchestrator-01", "orchestrator", "claude-opus-5-5"),
        ("runner-02", "builder", "claude-haiku-5-5"),
        ("reviewer-02", "reviewer", "claude-opus-5-5"),
    ] {
        applied(
            talita(
                dir,
                &ORCH,
                &["crew", "join", actor, "--role", role, "--model", model],
            ),
            "crew join",
        );
    }
    applied(
        talita(dir, &ORCH, &["crew", "assign", "runner-02", "TSK14"]),
        "crew assign",
    );
    applied(
        talita(dir, &ORCH, &["crew", "idle", "runner-02"]),
        "crew idle",
    );
    applied(
        talita(dir, &ORCH, &["crew", "assign", "reviewer-02", "TSK14"]),
        "crew assign",
    );
}

fn age_record(dir: &Path, by: Duration) {
    let path = store(dir).runtime_path();
    let at = SystemTime::now() - by;
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .expect("the record")
        .set_times(fs::FileTimes::new().set_modified(at))
        .expect("the times");
}

/// The record's last write, as talita stamped it.
fn last_write(dir: &Path) -> String {
    let record = record(dir);
    let at = record["updated_at"]
        .as_str()
        .unwrap_or_else(|| panic!("the record names no last write: {record}"))
        .to_string();
    assert!(
        coding_crew_core::parse_rfc3339(&at).is_some(),
        "the last write does not parse: {at}"
    );
    at
}

/// Rewrite the record's last write by hand: the instant talita would stamp.
fn stamp_record(dir: &Path, at: &str) {
    let path = store(dir).runtime_path();
    let mut record = record(dir);
    record["updated_at"] = json!(at);
    fs::write(&path, serde_json::to_vec_pretty(&record).expect("json")).expect("the record");
}

/// Drop the record's last write, as a record written before the field.
fn forget_last_write(dir: &Path) {
    let path = store(dir).runtime_path();
    let mut record = record(dir);
    record
        .as_object_mut()
        .expect("a record")
        .remove("updated_at");
    fs::write(&path, serde_json::to_vec_pretty(&record).expect("json")).expect("the record");
}

/// The instant `minutes` before now, RFC 3339.
fn minutes_ago(minutes: i64) -> String {
    let now = coding_crew_core::parse_rfc3339(&coding_crew_core::now_rfc3339()).expect("now");
    coding_crew_core::clock::format_rfc3339(now - minutes * 60)
}

// ---- run

#[test]
fn run_start_writes_a_new_record_and_refuses_a_second() {
    let (_scratch, dir) = project("start");
    let id = create(&dir, "A task");

    let done = applied(
        talita(&dir, &ORCH, &["run", "start", "--task", &id]),
        "run start",
    );
    assert_eq!(done["wrote"], json!(["runtime.json"]), "{done}");
    let runtime = &done["data"]["runtime"];
    assert!(runtime["started_at"].is_string(), "{runtime}");
    assert_eq!(runtime["crew"], json!([]), "{runtime}");
    assert_eq!(runtime["stamp"], json!({"runs": true}), "{runtime}");
    assert_eq!(
        runtime["queue"],
        json!([{"id": id, "status": "draft", "claimable": false, "overlays": {}}]),
        "{runtime}"
    );
    assert_eq!(record(&dir), *runtime, "the file and the answer differ");

    refused(
        talita(&dir, &ORCH, &["run", "start", "--task", &id]),
        "run start",
        "run.active",
        4,
    );

    // The unknown id is a fresh project's refusal: an active run refuses
    // first.
    let (_scratch, fresh) = project("start-unknown");
    refused(
        talita(&fresh, &ORCH, &["run", "start", "--task", "TSK99"]),
        "run start",
        "task.not_found",
        3,
    );
}

#[test]
fn run_stop_stamps_and_idles_every_row_and_keeps_their_holds() {
    let (_scratch, dir) = project("stop");
    refused(
        talita(&dir, &ORCH, &["run", "stop", "--why", "nothing yet"]),
        "run stop",
        "run.absent",
        3,
    );

    let id = create(&dir, "A task");
    applied(
        talita(&dir, &ORCH, &["run", "start", "--task", &id]),
        "run start",
    );
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew", "join", "runner-1", "--role", "builder", "--model", "M",
            ],
        ),
        "crew join",
    );
    applied(
        talita(&dir, &ORCH, &["crew", "assign", "runner-1", &id]),
        "crew assign",
    );

    let done = applied(
        talita(&dir, &ORCH, &["run", "stop", "--why", "the queue is done"]),
        "run stop",
    );
    let runtime = &done["data"]["runtime"];
    assert_eq!(
        runtime["stamp"],
        json!({"runs": false, "why": "the queue is done"}),
        "{runtime}"
    );
    assert_eq!(runtime["crew"][0]["state"], "idle", "{runtime}");
    assert_eq!(runtime["crew"][0]["holds"], id, "{runtime}");
    assert_eq!(record(&dir), *runtime);

    // A stopped record starts again.
    applied(talita(&dir, &ORCH, &["run", "start"]), "run start");
}

#[test]
fn run_show_measures_staleness_from_the_records_last_write() {
    let (_scratch, dir) = project("stale");
    refused(
        talita(&dir, &[], &["run", "show"]),
        "run show",
        "run.absent",
        3,
    );

    let id = create(&dir, "A task");
    groom(&dir, &id);
    approve(&dir, &id);
    applied(
        talita(&dir, &ORCH, &["run", "start", "--task", &id]),
        "run start",
    );
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew", "join", "runner-1", "--role", "builder", "--model", "M",
            ],
        ),
        "crew join",
    );
    take(&dir, &id);
    applied(
        talita(&dir, &ORCH, &["crew", "assign", "runner-1", &id]),
        "crew assign",
    );

    let shown = applied(talita(&dir, &[], &["run", "show"]), "run show");
    assert_eq!(shown["data"]["stale"], false, "{shown}");
    assert_eq!(shown["data"]["runtime"]["crew"][0]["holds"], id, "{shown}");

    // The file's modification time is not the record's last write: a clone, a
    // checkout or a copy leaves an old file over a run that wrote a minute ago.
    age_record(&dir, Duration::from_secs(3 * 3_600));
    let shown = applied(talita(&dir, &[], &["run", "show"]), "run show");
    assert_eq!(shown["data"]["stale"], false, "{shown}");

    // The claim is two hours long: a last write three hours old is stale.
    stamp_record(&dir, &minutes_ago(3 * 60));
    let shown = applied(talita(&dir, &[], &["run", "show"]), "run show");
    assert_eq!(shown["data"]["stale"], true, "{shown}");

    // The next write renews it.
    applied(
        talita(&dir, &ORCH, &["crew", "idle", "runner-1"]),
        "crew idle",
    );
    let shown = applied(talita(&dir, &[], &["run", "show"]), "run show");
    assert_eq!(shown["data"]["stale"], false, "{shown}");

    // A record written before the field names no last write, and is not
    // guessed at.
    forget_last_write(&dir);
    let shown = applied(talita(&dir, &[], &["run", "show"]), "run show");
    assert_eq!(shown["data"]["stale"], false, "{shown}");

    // An expired lease still counts: a record older than its length is stale
    // even though nobody holds a live lease any more.
    edit(&dir, &id, |task| {
        let claim = task.claim.as_mut().expect("the claim");
        claim.at = "2026-11-01T09:00:00Z".to_string();
        claim.lease_expires_at = "2026-11-01T10:00:00Z".to_string();
    });
    stamp_record(&dir, &minutes_ago(90));
    let shown = applied(talita(&dir, &[], &["run", "show"]), "run show");
    assert_eq!(shown["data"]["stale"], true, "{shown}");

    // A last write that does not parse is stale: a corrupt record cannot hold
    // a run alive, as a malformed lease reads expired.
    stamp_record(&dir, "2026-11-11 17:30");
    let shown = applied(talita(&dir, &[], &["run", "show"]), "run show");
    assert_eq!(shown["data"]["stale"], true, "{shown}");
}

#[test]
fn every_write_of_the_record_stamps_its_last_write() {
    let (_scratch, dir) = project("stamp");
    let a = create(&dir, "First");
    let b = create(&dir, "Second");

    let started = applied(
        talita(&dir, &ORCH, &["run", "start", "--task", &a]),
        "run start",
    );
    // The write's instant is the record's: `start` began and wrote once.
    assert_eq!(last_write(&dir), started["data"]["runtime"]["started_at"]);

    // Every run, crew and queue verb that writes the record stamps it.
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew",
                "join",
                "builder-1",
                "--role",
                "builder",
                "--model",
                "M1",
            ],
        ),
        "crew join",
    );
    last_write(&dir);
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew",
                "join",
                "reviewer-1",
                "--role",
                "reviewer",
                "--model",
                "M2",
            ],
        ),
        "crew join",
    );
    last_write(&dir);
    applied(
        talita(&dir, &ORCH, &["crew", "assign", "builder-1", &a]),
        "crew assign",
    );
    last_write(&dir);
    applied(
        talita(&dir, &ORCH, &["crew", "idle", "builder-1"]),
        "crew idle",
    );
    last_write(&dir);
    applied(
        talita(&dir, &ORCH, &["crew", "stall", "builder-1"]),
        "crew stall",
    );
    last_write(&dir);
    applied(talita(&dir, &ORCH, &["queue", "add", &b]), "queue add");
    last_write(&dir);
    applied(talita(&dir, &ORCH, &["queue", "drop", &b]), "queue drop");
    last_write(&dir);
    applied(talita(&dir, &ORCH, &["run", "refresh"]), "run refresh");
    last_write(&dir);
    applied(
        talita(&dir, &ORCH, &["run", "stop", "--why", "the queue is done"]),
        "run stop",
    );
    last_write(&dir);
    applied(talita(&dir, &ORCH, &["run", "start"]), "run start");
    last_write(&dir);

    // A task write's refresh stamps the record too: an old last write moves on.
    stamp_record(&dir, "2026-01-01T00:00:00Z");
    applied(
        talita(
            &dir,
            &CREATOR,
            &["task", "retitle", &a, "--title", "Stamped"],
        ),
        "task retitle",
    );
    let old = coding_crew_core::parse_rfc3339("2026-01-01T00:00:00Z").expect("the old instant");
    let at = last_write(&dir);
    let now = coding_crew_core::parse_rfc3339(&at).expect("the stamped instant");
    assert!(now > old, "the task write kept {at}");
}

// ---- crew

#[test]
fn the_crew_verbs_change_their_rows() {
    let (_scratch, dir) = project("crew");
    applied(talita(&dir, &ORCH, &["run", "start"]), "run start");

    let joined = applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew",
                "join",
                "builder-1",
                "--role",
                "builder",
                "--model",
                "M1",
            ],
        ),
        "crew join",
    );
    assert_eq!(
        joined["data"]["crew"],
        json!([{"role": "builder", "model": "M1", "actor": "builder-1", "state": "idle"}]),
        "{joined}"
    );
    assert_eq!(joined["wrote"], json!(["runtime.json"]), "{joined}");
    refused(
        talita(
            &dir,
            &ORCH,
            &[
                "crew",
                "join",
                "builder-1",
                "--role",
                "reviewer",
                "--model",
                "M2",
            ],
        ),
        "crew join",
        "crew.exists",
        4,
    );
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew",
                "join",
                "reviewer-1",
                "--role",
                "reviewer",
                "--model",
                "M2",
            ],
        ),
        "crew join",
    );

    let id = create(&dir, "A task");
    let assigned = applied(
        talita(&dir, &ORCH, &["crew", "assign", "builder-1", &id]),
        "crew assign",
    );
    assert_eq!(assigned["data"]["crew"][0]["holds"], id, "{assigned}");
    assert!(
        assigned["data"]["crew"][0]["since"].is_string(),
        "{assigned}"
    );
    assert_eq!(
        assigned["data"]["crew"][0]["state"], "executing",
        "{assigned}"
    );
    applied(
        talita(&dir, &ORCH, &["crew", "assign", "reviewer-1", &id]),
        "crew assign",
    );
    assert_eq!(crew_row(&dir, "reviewer-1")["state"], "reviewing");
    assert_eq!(crew_row(&dir, "reviewer-1")["holds"], id);

    let idle = applied(
        talita(&dir, &ORCH, &["crew", "idle", "builder-1"]),
        "crew idle",
    );
    assert_eq!(idle["data"]["crew"][0]["state"], "idle", "{idle}");
    assert_eq!(idle["data"]["crew"][0]["holds"], id, "{idle}");

    let stall = applied(
        talita(&dir, &ORCH, &["crew", "stall", "builder-1"]),
        "crew stall",
    );
    assert_eq!(stall["data"]["crew"][0]["state"], "blocked", "{stall}");
    assert_eq!(stall["data"]["crew"][0]["holds"], id, "{stall}");

    let left = applied(
        talita(&dir, &ORCH, &["crew", "leave", "reviewer-1"]),
        "crew leave",
    );
    assert_eq!(
        left["data"]["crew"].as_array().expect("the crew").len(),
        1,
        "{left}"
    );

    refused(
        talita(&dir, &ORCH, &["crew", "idle", "nobody"]),
        "crew idle",
        "crew.unknown",
        3,
    );
    refused(
        talita(&dir, &ORCH, &["crew", "stall", "nobody"]),
        "crew stall",
        "crew.unknown",
        3,
    );
    refused(
        talita(&dir, &ORCH, &["crew", "leave", "nobody"]),
        "crew leave",
        "crew.unknown",
        3,
    );
    refused(
        talita(&dir, &ORCH, &["crew", "assign", "nobody", &id]),
        "crew assign",
        "crew.unknown",
        3,
    );
    refused(
        talita(&dir, &ORCH, &["crew", "assign", "builder-1", "TSK99"]),
        "crew assign",
        "task.not_found",
        3,
    );

    // A project with no record has no crew.
    let (_scratch, fresh) = project("crew-absent");
    refused(
        talita(
            &fresh,
            &ORCH,
            &[
                "crew",
                "join",
                "builder-1",
                "--role",
                "builder",
                "--model",
                "M1",
            ],
        ),
        "crew join",
        "run.absent",
        3,
    );
}

// ---- queue

#[test]
fn the_queue_verbs_add_insert_skip_and_drop() {
    let (_scratch, dir) = project("queue");
    applied(talita(&dir, &ORCH, &["run", "start"]), "run start");
    let a = create(&dir, "First");
    let b = create(&dir, "Second");
    let c = create(&dir, "Third");

    let added = applied(talita(&dir, &ORCH, &["queue", "add", &a, &b]), "queue add");
    assert_eq!(
        ids(&added["data"]["queue"]),
        vec![a.clone(), b.clone()],
        "{added}"
    );
    assert_eq!(added["wrote"], json!(["runtime.json"]), "{added}");

    let again = applied(talita(&dir, &ORCH, &["queue", "add", &a]), "queue add");
    assert_eq!(
        ids(&again["data"]["queue"]),
        vec![a.clone(), b.clone()],
        "an id the queue holds was added twice: {again}"
    );

    let inserted = applied(
        talita(&dir, &ORCH, &["queue", "add", &c, "--before", &b]),
        "queue add",
    );
    assert_eq!(
        ids(&inserted["data"]["queue"]),
        vec![a.clone(), c.clone(), b.clone()],
        "{inserted}"
    );

    let dropped = applied(
        talita(&dir, &ORCH, &["queue", "drop", &a, &b]),
        "queue drop",
    );
    assert_eq!(ids(&dropped["data"]["queue"]), vec![c.clone()], "{dropped}");

    let noop = applied(
        talita(&dir, &ORCH, &["queue", "drop", "TSK99"]),
        "queue drop",
    );
    assert_eq!(ids(&noop["data"]["queue"]), vec![c.clone()], "{noop}");

    // The show is the record's queue; a groomed task is approved and
    // claimable on the next write.
    let d = create(&dir, "Fourth");
    groom(&dir, &d);
    approve(&dir, &d);
    applied(talita(&dir, &ORCH, &["queue", "add", &d]), "queue add");
    let shown = applied(talita(&dir, &[], &["queue", "show"]), "queue show");
    let queue = shown["data"]["queue"].as_array().expect("the queue");
    let fourth = queue.iter().find(|item| item["id"] == d).expect("the task");
    assert_eq!(fourth["status"], "approved", "{shown}");
    assert_eq!(fourth["claimable"], true, "{shown}");

    refused(
        talita(&dir, &ORCH, &["queue", "add", "TSK99"]),
        "queue add",
        "task.not_found",
        3,
    );
    // A task the project holds but the queue does not is its own refusal,
    // and the remedy queues it; a task the project does not hold is not found.
    let held = refused(
        talita(&dir, &ORCH, &["queue", "add", &b, "--before", &a]),
        "queue add",
        "queue.not_queued",
        3,
    );
    assert_eq!(held["error"]["remedy"], format!("talita queue add {a}"));
    assert!(
        held["error"]["message"]
            .as_str()
            .unwrap()
            .contains(&format!("the queue does not hold {a}")),
        "{held}"
    );
    let missing = refused(
        talita(&dir, &ORCH, &["queue", "add", &c, "--before", "TSK99"]),
        "queue add",
        "task.not_found",
        3,
    );
    assert_eq!(
        missing["error"]["message"], "TSK99 is not in the project",
        "{missing}"
    );

    // A project with no record has an empty queue and no add.
    let (_scratch, fresh) = project("queue-absent");
    let shown = applied(talita(&fresh, &[], &["queue", "show"]), "queue show");
    assert_eq!(shown["data"]["queue"], json!([]), "{shown}");
    refused(
        talita(&fresh, &ORCH, &["queue", "add", "TSK99"]),
        "queue add",
        "run.absent",
        3,
    );
}

#[test]
fn queue_show_rows_carry_the_overlays_the_task_file_holds() {
    // An overlay is any actor's and rides beside the status; the row follows
    // the task file on every task write, and a cleared overlay leaves `{}`.
    let (_scratch, dir) = project("queue-overlays");
    let id = create(&dir, "Overlaid");
    groom(&dir, &id);
    approve(&dir, &id);
    applied(talita(&dir, &ORCH, &["run", "start"]), "run start");
    applied(talita(&dir, &ORCH, &["queue", "add", &id]), "queue add");
    let bare = applied(talita(&dir, &[], &["queue", "show"]), "queue show");
    assert_eq!(bare["data"]["queue"][0]["overlays"], json!({}), "{bare}");

    applied(
        talita(
            &dir,
            &HUMAN,
            &["task", "block", &id, "--reason", "waiting on a key"],
        ),
        "task block",
    );
    let blocked = applied(talita(&dir, &[], &["queue", "show"]), "queue show");
    let row = &blocked["data"]["queue"][0];
    assert_eq!(
        row["overlays"]["blocked"]["reason"], "waiting on a key",
        "{blocked}"
    );
    assert_eq!(row["overlays"]["blocked"]["by"], "luiz", "{blocked}");
    assert_eq!(row["claimable"], false, "{blocked}");

    applied(
        talita(&dir, &HUMAN, &["task", "unblock", &id]),
        "task unblock",
    );
    let unblocked = applied(talita(&dir, &[], &["queue", "show"]), "queue show");
    assert_eq!(
        unblocked["data"]["queue"][0]["overlays"],
        json!({}),
        "{unblocked}"
    );

    applied(
        talita(
            &dir,
            &HUMAN,
            &["task", "cancel", &id, "--reason", "the plan is gone"],
        ),
        "task cancel",
    );
    let cancelled = applied(talita(&dir, &[], &["queue", "show"]), "queue show");
    assert_eq!(
        cancelled["data"]["queue"][0]["overlays"]["cancelled"]["reason"], "the plan is gone",
        "{cancelled}"
    );
}

fn ids(queue: &Value) -> Vec<String> {
    queue
        .as_array()
        .expect("the queue")
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_string())
        .collect()
}

// ---- the crew-row side effects

#[test]
fn the_task_verbs_make_their_crew_rows_certain() {
    let (_scratch, dir) = project("effects");
    let id = create(&dir, "Walk the review");
    groom(&dir, &id);
    approve(&dir, &id);
    applied(
        talita(&dir, &ORCH, &["run", "start", "--task", &id]),
        "run start",
    );
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew", "join", "runner-1", "--role", "builder", "--model", "M1",
            ],
        ),
        "crew join",
    );
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew",
                "join",
                "reviewer-1",
                "--role",
                "reviewer",
                "--model",
                "M2",
            ],
        ),
        "crew join",
    );

    // `claim take`: the actor's row holds the task, since now, executing.
    take(&dir, &id);
    let row = crew_row(&dir, "runner-1");
    assert_eq!(row["holds"], id, "{row}");
    assert!(row["since"].is_string(), "{row}");
    assert_eq!(row["state"], "executing", "{row}");

    // `task start` leaves the row as the claim left it.
    applied(talita(&dir, &RUNNER, &["task", "start", &id]), "task start");
    assert_eq!(crew_row(&dir, "runner-1")["state"], "executing");
    assert_eq!(crew_row(&dir, "runner-1")["holds"], id);

    // A self round changes no row.
    settle(&dir, &id);
    self_round(&dir, &id);
    assert_eq!(crew_row(&dir, "runner-1")["state"], "executing");
    assert_eq!(crew_row(&dir, "runner-1")["holds"], id);

    // `task finish`: idle, keeps the hold.
    applied(
        talita(&dir, &RUNNER, &["task", "finish", &id]),
        "task finish",
    );
    let row = crew_row(&dir, "runner-1");
    assert_eq!(row["state"], "idle", "{row}");
    assert_eq!(row["holds"], id, "{row}");

    // The reviewer holds it while it reviews: external, round 1 of 5.
    applied(
        talita(&dir, &ORCH, &["crew", "assign", "reviewer-1", &id]),
        "crew assign",
    );
    assert_eq!(crew_row(&dir, "reviewer-1")["state"], "reviewing");
    let runtime = record(&dir);
    assert_eq!(runtime["round"]["stage"], "external", "{runtime}");
    assert_eq!(runtime["round"]["number"], 1, "{runtime}");
    assert_eq!(runtime["budget"], json!({"spent": 1, "total": 5}));

    // `round file` (external): idle, keeps the hold.
    input_round(
        &dir,
        &id,
        "changes-needed",
        json!([{"ref": "D1", "severity": "high", "description": "a defect"}]),
    );
    let row = crew_row(&dir, "reviewer-1");
    assert_eq!(row["state"], "idle", "{row}");
    assert_eq!(row["holds"], id, "{row}");

    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );

    // A second builder remediates; `task re-review` idles its row.
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew", "join", "runner-2", "--role", "builder", "--model", "M3",
            ],
        ),
        "crew join",
    );
    applied(
        talita(&dir, &ORCH, &["crew", "assign", "runner-2", &id]),
        "crew assign",
    );
    assert_eq!(crew_row(&dir, "runner-2")["state"], "executing");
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
    let row = crew_row(&dir, "runner-2");
    assert_eq!(row["state"], "idle", "{row}");
    assert_eq!(row["holds"], id, "{row}");

    // The second external round passes, and every row holding the task is
    // released and idle.
    applied(
        talita(&dir, &ORCH, &["crew", "assign", "reviewer-1", &id]),
        "crew assign",
    );
    applied(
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
    applied(
        talita(&dir, &REVIEWER, &["task", "pass-review", &id]),
        "task pass-review",
    );
    let runtime = record(&dir);
    for member in runtime["crew"].as_array().expect("the crew") {
        assert!(member.get("holds").is_none(), "{runtime}");
        assert!(member.get("since").is_none(), "{runtime}");
        assert_eq!(member["state"], "idle", "{runtime}");
    }
    assert_eq!(runtime["queue"][0]["status"], "done", "{runtime}");
}

#[test]
fn claim_release_and_task_cancel_release_the_rows() {
    let (_scratch, dir) = project("release");
    applied(talita(&dir, &ORCH, &["run", "start"]), "run start");
    for (actor, role) in [("runner-1", "builder"), ("reviewer-1", "reviewer")] {
        applied(
            talita(
                &dir,
                &ORCH,
                &["crew", "join", actor, "--role", role, "--model", "M"],
            ),
            "crew join",
        );
    }

    // `claim release`: every row holding the task is released.
    let first = create(&dir, "Released hold");
    groom(&dir, &first);
    approve(&dir, &first);
    take(&dir, &first);
    applied(
        talita(&dir, &ORCH, &["crew", "assign", "reviewer-1", &first]),
        "crew assign",
    );
    assert_eq!(crew_row(&dir, "reviewer-1")["holds"], first);
    applied(
        talita(
            &dir,
            &RUNNER,
            &["claim", "release", &first, "--reason", "the plan changed"],
        ),
        "claim release",
    );
    for actor in ["runner-1", "reviewer-1"] {
        let row = crew_row(&dir, actor);
        assert!(row.get("holds").is_none(), "{actor}: {row}");
        assert!(row.get("since").is_none(), "{actor}: {row}");
    }

    // `task cancel`: the same release.
    let second = create(&dir, "Cancelled hold");
    groom(&dir, &second);
    approve(&dir, &second);
    take(&dir, &second);
    applied(
        talita(&dir, &ORCH, &["crew", "assign", "reviewer-1", &second]),
        "crew assign",
    );
    applied(
        talita(
            &dir,
            &HUMAN,
            &["task", "cancel", &second, "--reason", "the plan is gone"],
        ),
        "task cancel",
    );
    for actor in ["runner-1", "reviewer-1"] {
        let row = crew_row(&dir, actor);
        assert!(row.get("holds").is_none(), "{actor}: {row}");
        assert!(row.get("since").is_none(), "{actor}: {row}");
    }
}

#[test]
fn resume_and_reopen_release_the_claim_and_its_rows_so_the_next_runner_takes_over() {
    let (_scratch, dir) = project("resume-release");
    applied(talita(&dir, &ORCH, &["run", "start"]), "run start");
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew", "join", "runner-1", "--role", "builder", "--model", "M",
            ],
        ),
        "crew join",
    );
    let id = create(&dir, "Needs a human");
    groom(&dir, &id);
    approve(&dir, &id);
    take(&dir, &id);
    applied(
        talita(&dir, &ORCH, &["crew", "assign", "runner-1", &id]),
        "crew assign",
    );
    // Escalation leaves the live claim and the hold in place.
    edit(&dir, &id, |task| task.status = Status::NeedsHuman);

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
                "carry on",
            ],
        ),
        "task resume",
    );
    assert_eq!(resumed["data"]["released"], true, "{resumed}");
    assert_eq!(
        resumed["journal"],
        json!(["resumed", "released"]),
        "{resumed}"
    );
    assert!(task_file(&dir, &id).claim.is_none());
    let row = crew_row(&dir, "runner-1");
    assert!(row.get("holds").is_none(), "{row}");

    // Executing with no claim: the next runner takes it over, lease unexpired.
    take_as(&dir, &RUNNER2, &id);
    assert_eq!(
        task_file(&dir, &id).claim.expect("the claim").by,
        "runner-2"
    );

    // Reopen from done releases the claim the same way.
    edit(&dir, &id, |task| task.status = Status::Done);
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
    assert_eq!(reopened["data"]["released"], true, "{reopened}");
    assert_eq!(
        reopened["journal"],
        json!(["reopened", "released"]),
        "{reopened}"
    );
    assert!(task_file(&dir, &id).claim.is_none());
    take_as(&dir, &RUNNER, &id);
    assert_eq!(
        task_file(&dir, &id).claim.expect("the claim").by,
        "runner-1"
    );
}

#[test]
fn an_orchestrators_row_takes_the_review_state_when_assigned_to_review() {
    let (_scratch, dir) = project("crew-review");
    applied(talita(&dir, &ORCH, &["run", "start"]), "run start");
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew",
                "join",
                "orchestrator-1",
                "--role",
                "orchestrator",
                "--model",
                "M",
            ],
        ),
        "crew join",
    );
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew", "join", "runner-1", "--role", "builder", "--model", "M",
            ],
        ),
        "crew join",
    );
    let id = create(&dir, "Reviewed by the orchestrator");
    groom(&dir, &id);
    approve(&dir, &id);
    take(&dir, &id);

    // Without --review the orchestrator's row executes, and the round is self.
    let executing = applied(
        talita(&dir, &ORCH, &["crew", "assign", "orchestrator-1", &id]),
        "crew assign",
    );
    assert_eq!(crew_row(&dir, "orchestrator-1")["state"], "executing");
    assert_eq!(executing["data"]["crew"][0]["state"], "executing");
    assert_eq!(record(&dir)["round"]["stage"], "self");

    // With --review it reviews, and the round is external: the pane shows it.
    let reviewing = applied(
        talita(
            &dir,
            &ORCH,
            &["crew", "assign", "orchestrator-1", &id, "--review"],
        ),
        "crew assign",
    );
    assert_eq!(
        reviewing["data"]["crew"][0]["state"], "reviewing",
        "{reviewing}"
    );
    assert_eq!(crew_row(&dir, "orchestrator-1")["holds"], id);
    assert_eq!(record(&dir)["round"]["stage"], "external");
    assert_eq!(record(&dir)["round"]["number"], 1);

    // A builder's row does not review.
    refused(
        talita(
            &dir,
            &ORCH,
            &["crew", "assign", "runner-1", &id, "--review"],
        ),
        "crew assign",
        "input.invalid",
        2,
    );
    assert_ne!(crew_row(&dir, "runner-1")["state"], "reviewing");
}

#[test]
fn a_task_verb_by_an_actor_with_no_row_changes_nothing() {
    let (_scratch, dir) = project("no-row");
    applied(talita(&dir, &ORCH, &["run", "start"]), "run start");
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew", "join", "runner-1", "--role", "builder", "--model", "M",
            ],
        ),
        "crew join",
    );
    let theirs = create(&dir, "Theirs");
    groom(&dir, &theirs);
    approve(&dir, &theirs);
    let mine = create(&dir, "Mine");
    groom(&dir, &mine);
    approve(&dir, &mine);

    take(&dir, &theirs);
    let before = record(&dir);
    // runner-2 has no row: the take lands on the task, and no row.
    take_as(&dir, &RUNNER2, &mine);
    let after = record(&dir);
    assert_eq!(after["crew"], before["crew"], "{after}");
    assert_eq!(
        task_file(&dir, &mine).claim.expect("the claim").by,
        "runner-2"
    );
}

// ---- the derived fields

#[test]
fn the_derived_fields_follow_the_task_files() {
    let (_scratch, dir) = project("derived");
    let id = create(&dir, "Measured");
    groom(&dir, &id);
    approve(&dir, &id);
    applied(
        talita(&dir, &ORCH, &["run", "start", "--task", &id]),
        "run start",
    );
    for (actor, role) in [("runner-1", "builder"), ("reviewer-1", "reviewer")] {
        applied(
            talita(
                &dir,
                &ORCH,
                &["crew", "join", actor, "--role", role, "--model", "M"],
            ),
            "crew join",
        );
    }

    // The queue's status and claimable flag are the task's, recomputed on
    // every write.
    assert_eq!(record(&dir)["queue"][0]["status"], "approved");
    assert_eq!(record(&dir)["queue"][0]["claimable"], true);
    take(&dir, &id);
    assert_eq!(record(&dir)["queue"][0]["claimable"], false);
    applied(talita(&dir, &RUNNER, &["task", "start", &id]), "task start");
    assert_eq!(record(&dir)["queue"][0]["status"], "executing");

    settle(&dir, &id);
    self_round(&dir, &id);
    applied(
        talita(&dir, &RUNNER, &["task", "finish", &id]),
        "task finish",
    );
    let runtime = record(&dir);
    assert_eq!(runtime["queue"][0]["status"], "code-review", "{runtime}");
    // The builder holds it and is idle: a self stage, no budget spent.
    assert_eq!(
        runtime["round"],
        json!({"task": id, "stage": "self", "number": 0}),
        "{runtime}"
    );
    assert_eq!(runtime["budget"], json!({"spent": 0, "total": 5}));
    assert_eq!(runtime["findings"], 0);
    assert_eq!(
        runtime["severities"],
        json!({"high": 0, "medium": 0, "low": 0})
    );

    // A reviewer row reviewing it makes the stage external, round 1.
    applied(
        talita(&dir, &ORCH, &["crew", "assign", "reviewer-1", &id]),
        "crew assign",
    );
    let runtime = record(&dir);
    assert_eq!(runtime["round"]["stage"], "external", "{runtime}");
    assert_eq!(runtime["round"]["number"], 1, "{runtime}");

    // The filing idles the row: the stage is self again, and the filed round
    // is the budget's spend.
    input_round(
        &dir,
        &id,
        "changes-needed",
        json!([
            {"ref": "D1", "severity": "high", "description": "a defect"},
            {"ref": "D2", "severity": "low", "description": "a nit"},
        ]),
    );
    let runtime = record(&dir);
    assert_eq!(runtime["round"]["stage"], "self", "{runtime}");
    assert_eq!(runtime["round"]["number"], 0, "{runtime}");
    assert_eq!(runtime["budget"], json!({"spent": 1, "total": 5}));
    assert_eq!(runtime["findings"], 2, "{runtime}");
    assert_eq!(
        runtime["severities"],
        json!({"high": 1, "medium": 0, "low": 1}),
        "{runtime}"
    );

    // Remediating is external: the next round, after the filed one.
    applied(
        talita(&dir, &REVIEWER, &["task", "request-changes", &id]),
        "task request-changes",
    );
    let runtime = record(&dir);
    assert_eq!(
        runtime["round"],
        json!({
            "task": id,
            "stage": "external",
            "number": 2,
            "earlier": [{"number": 1, "raised": 2}],
        }),
        "{runtime}"
    );
    assert_eq!(runtime["budget"], json!({"spent": 2, "total": 5}));

    // Closing the findings empties the count and the breakdown.
    applied(
        talita(
            &dir,
            &RUNNER2,
            &[
                "finding",
                "dismiss",
                &id,
                "FIND-02",
                "--reason",
                "it is the house style",
            ],
        ),
        "finding dismiss",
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
    let runtime = record(&dir);
    assert_eq!(runtime["findings"], 0, "{runtime}");
    assert_eq!(
        runtime["severities"],
        json!({"high": 0, "medium": 0, "low": 0}),
        "{runtime}"
    );
}

#[test]
fn every_task_write_refreshes_the_record_and_no_record_stays_missing() {
    // A project without a record gets none.
    let (_scratch, none) = project("no-record");
    let bare = create(&none, "No run");
    assert!(
        !store(&none).runtime_path().exists(),
        "a task write created a record"
    );
    applied(
        talita(
            &none,
            &CREATOR,
            &["scope", "include", &bare, "--item", "this"],
        ),
        "scope include",
    );
    assert!(!store(&none).runtime_path().exists());

    // A project with one keeps it current through every task write.
    let (_scratch, dir) = project("refresh");
    let id = create(&dir, "Current");
    groom(&dir, &id);
    assert_eq!(task_file(&dir, &id).status, Status::Groomed);
    applied(
        talita(&dir, &ORCH, &["run", "start", "--task", &id]),
        "run start",
    );
    assert_eq!(record(&dir)["queue"][0]["status"], "groomed");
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
    let approved = applied(
        talita(&dir, &CREATOR, &["task", "approve", &id]),
        "task approve",
    );
    assert_eq!(
        approved["wrote"],
        json!([
            format!("work/{id}-current.json"),
            "activity.json",
            "runtime.json"
        ]),
        "{approved}"
    );
    let runtime = record(&dir);
    assert_eq!(runtime["queue"][0]["status"], "approved", "{runtime}");
    assert_eq!(runtime["queue"][0]["claimable"], true, "{runtime}");

    // The create door and the item verbs refresh it too.
    let created = applied(
        talita(&dir, &CREATOR, &["task", "create", "--title", "Another"]),
        "task create",
    );
    assert_eq!(
        created["wrote"].as_array().expect("the writes").last(),
        Some(&json!("runtime.json")),
        "{created}"
    );
    let item = applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "item",
                "create",
                "--kind",
                "idea",
                "--title",
                "a small thing",
            ],
        ),
        "item create",
    );
    assert_eq!(
        item["wrote"].as_array().expect("the writes").last(),
        Some(&json!("runtime.json")),
        "{item}"
    );
}

#[test]
fn run_refresh_rebuilds_the_derived_fields_and_keeps_the_written_ones() {
    let (_scratch, dir) = project("refresh-verb");
    let id = create(&dir, "Moved behind the record");
    applied(
        talita(&dir, &ORCH, &["run", "start", "--task", &id]),
        "run start",
    );
    applied(
        talita(
            &dir,
            &ORCH,
            &[
                "crew", "join", "runner-1", "--role", "builder", "--model", "M",
            ],
        ),
        "crew join",
    );
    let before = record(&dir);

    // A write outside talita leaves the record behind; the refresh repairs
    // it, and leaves the written fields alone.
    edit(&dir, &id, |task| task.status = Status::Approved);
    let done = applied(talita(&dir, &ORCH, &["run", "refresh"]), "run refresh");
    assert_eq!(done["wrote"], json!(["runtime.json"]), "{done}");
    let runtime = &done["data"]["runtime"];
    assert_eq!(runtime["queue"][0]["status"], "approved", "{runtime}");
    assert_eq!(runtime["queue"][0]["claimable"], true, "{runtime}");
    assert_eq!(runtime["started_at"], before["started_at"], "{runtime}");
    assert_eq!(runtime["crew"], before["crew"], "{runtime}");
    assert_eq!(runtime["stamp"], before["stamp"], "{runtime}");
    assert_eq!(record(&dir), *runtime);
}

#[test]
fn an_unreadable_record_refuses_the_write() {
    let (_scratch, dir) = project("unreadable");
    let id = create(&dir, "Untouched");
    groom(&dir, &id);
    approve(&dir, &id);
    take(&dir, &id);
    applied(talita(&dir, &ORCH, &["run", "start"]), "run start");
    let promote_id = idea(&dir, "Promote");
    applied(
        talita(
            &dir,
            &CREATOR,
            &["item", "shape", &promote_id, "--kind", "feature"],
        ),
        "item shape",
    );
    let shape_id = idea(&dir, "Shape");
    let dismiss_id = idea(&dir, "Dismiss");
    let path = store(&dir).runtime_path();
    let good = fs::read(&path).expect("the record");
    let task_path = store(&dir).task_path(&task_file(&dir, &id));
    let journal_path = store(&dir).activity_path();
    let task_before = fs::read(&task_path).expect("the task file");
    let journal_before = fs::read(&journal_path).expect("the journal");
    let work_before = work_files(&dir);
    fs::write(&path, "{ not json").expect("a broken record");

    // The record is read before any file is written: the refusal writes
    // nothing (ADR 0018).
    for (args, command) in [
        (
            vec!["task", "retitle", &id, "--title", "Changed"],
            "task retitle",
        ),
        (vec!["note", "add", &id, "--body", "once"], "note add"),
        (vec!["task", "finish", &id], "task finish"),
    ] {
        refused(talita(&dir, &RUNNER, &args), command, "store.unreadable", 7);
    }
    refused(
        talita(&dir, &CREATOR, &["task", "create", "--title", "Ghost"]),
        "task create",
        "store.unreadable",
        7,
    );
    refused(
        talita(
            &dir,
            &CREATOR,
            &["item", "create", "--kind", "idea", "--title", "Ghost"],
        ),
        "item create",
        "store.unreadable",
        7,
    );
    refused(
        talita(&dir, &CREATOR, &["item", "promote", &promote_id]),
        "item promote",
        "store.unreadable",
        7,
    );
    refused(
        talita(
            &dir,
            &CREATOR,
            &["item", "shape", &shape_id, "--kind", "feature"],
        ),
        "item shape",
        "store.unreadable",
        7,
    );
    refused(
        talita(
            &dir,
            &CREATOR,
            &["item", "dismiss", &dismiss_id, "--reason", "not now"],
        ),
        "item dismiss",
        "store.unreadable",
        7,
    );
    assert_eq!(
        fs::read(&task_path).expect("the task file"),
        task_before,
        "the refused write changed the task"
    );
    assert_eq!(
        fs::read(&journal_path).expect("the journal"),
        journal_before,
        "the refused write changed the journal"
    );
    assert_eq!(
        work_files(&dir),
        work_before,
        "a refused write changed the work folder"
    );
    assert_eq!(store(&dir).list().expect("the tasks").len(), 1);
    assert_eq!(
        store(&dir).list_items().expect("the items").len(),
        3,
        "a refused item write wrote an item"
    );

    // Once the record is repaired, each retry lands once.
    fs::write(&path, &good).expect("the repaired record");
    let done = applied(
        talita(&dir, &RUNNER, &["note", "add", &id, "--body", "once"]),
        "note add",
    );
    assert_eq!(done["journal"], json!(["commented"]), "{done}");
    assert_eq!(task_file(&dir, &id).notes.len(), 1);
    let promoted = applied(
        talita(&dir, &CREATOR, &["item", "promote", &promote_id]),
        "item promote",
    );
    assert_eq!(promoted["data"]["task"]["id"], "TSK02", "{promoted}");
    assert_eq!(store(&dir).list().expect("the tasks").len(), 2);
    let shaped = applied(
        talita(
            &dir,
            &CREATOR,
            &["item", "shape", &shape_id, "--kind", "feature"],
        ),
        "item shape",
    );
    assert_eq!(shaped["data"]["kind"], "feature", "{shaped}");
    let dismissed = applied(
        talita(
            &dir,
            &CREATOR,
            &["item", "dismiss", &dismiss_id, "--reason", "not now"],
        ),
        "item dismiss",
    );
    assert_eq!(dismissed["data"]["status"], "dismissed", "{dismissed}");
    fs::write(&path, "{ not json").expect("a broken record");

    for (args, command) in [
        (vec!["run", "refresh"], "run refresh"),
        (
            vec![
                "crew",
                "join",
                "builder-1",
                "--role",
                "builder",
                "--model",
                "M",
            ],
            "crew join",
        ),
        (vec!["run", "start"], "run start"),
        (vec!["queue", "show"], "queue show"),
        (vec!["run", "show"], "run show"),
    ] {
        refused(talita(&dir, &ORCH, &args), command, "store.unreadable", 7);
    }
    assert_eq!(
        fs::read_to_string(&path).expect("the record"),
        "{ not json",
        "a refused call overwrote the record"
    );
}

#[test]
fn the_flow_verbs_are_the_orchestrators() {
    let (_scratch, dir) = project("roles");
    refused(
        talita(&dir, &RUNNER, &["run", "start"]),
        "run start",
        "role.wrong",
        5,
    );
    refused(
        talita(&dir, &HUMAN, &["run", "start"]),
        "run start",
        "actor.not_agent",
        5,
    );
    refused(
        talita(
            &dir,
            &RUNNER,
            &[
                "crew",
                "join",
                "builder-1",
                "--role",
                "builder",
                "--model",
                "M",
            ],
        ),
        "crew join",
        "role.wrong",
        5,
    );

    // The reads need no identity.
    applied(talita(&dir, &[], &["queue", "show"]), "queue show");
    refused(
        talita(&dir, &[], &["run", "show"]),
        "run show",
        "run.absent",
        3,
    );
}

#[test]
fn crew_join_resolves_the_callers_role_from_the_flag_before_the_noun() {
    let (_scratch, dir) = project("crew-prenoun");
    applied(talita(&dir, &ORCH, &["run", "start"]), "run start");

    // The crew's role is the subcommand's flag; the caller's role is the
    // global flag before the noun. Flags beat env.
    let joined = applied(
        talita(
            &dir,
            &[("TALITA_ROLE", "builder")],
            &[
                "--as",
                "orchestrator-9",
                "--role",
                "orchestrator",
                "--session",
                "ses-orchestrator-orchestrator-9-ut7fkn2yqc4e",
                "crew",
                "join",
                "builder-1",
                "--role",
                "builder",
                "--model",
                "M1",
            ],
        ),
        "crew join",
    );
    assert_eq!(
        joined["data"]["crew"],
        json!([{"role": "builder", "model": "M1", "actor": "builder-1", "state": "idle"}]),
        "{joined}"
    );

    // The row's flag alone is not the caller's: the env still decides.
    applied(
        talita(
            &dir,
            &[("TALITA_ROLE", "orchestrator")],
            &[
                "--as",
                "orchestrator-8",
                "--session",
                "ses-orchestrator-orchestrator-8-zd3lbw6mhp5i",
                "crew",
                "join",
                "builder-2",
                "--role",
                "builder",
                "--model",
                "M2",
            ],
        ),
        "crew join",
    );

    refused(
        talita(
            &dir,
            &[("TALITA_ROLE", "orchestrator")],
            &[
                "--as",
                "runner-9",
                "--role",
                "builder",
                "--session",
                "ses-builder-runner-9-ic4vgq7rsx2o",
                "crew",
                "join",
                "builder-3",
                "--role",
                "builder",
                "--model",
                "M3",
            ],
        ),
        "crew join",
        "role.wrong",
        5,
    );
}

// ---- the mock

#[test]
fn the_mock_states_record_is_the_mocks_record() {
    let (_scratch, dir) = project("mock");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mock-data/coding-crew");
    copy_work(&fixture.join("work"), store(&dir).root());
    mock_state(&dir);

    let written = record(&dir);
    let mut mock: Value =
        serde_json::from_str(&fs::read_to_string(fixture.join("runtime.json")).expect("the mock"))
            .expect("a runtime record");
    // The fixture carries its own last write.
    assert!(
        mock["updated_at"].is_string(),
        "the mock names no last write: {mock}"
    );
    // The run's instants — its start, its last write and the rows' since — are
    // this run's; every other field is the mock's.
    let mut written = written;
    for value in [&mut written, &mut mock] {
        value["started_at"] = json!("");
        value["updated_at"] = json!("");
        for member in value["crew"].as_array_mut().expect("the crew") {
            member.as_object_mut().expect("a row").remove("since");
        }
    }
    assert_eq!(written, mock);

    // The crew the mock names, field for field.
    let runtime = record(&dir);
    let crew = runtime["crew"].as_array().expect("the crew");
    let summary: Vec<(String, String, String, Option<String>, String)> = crew
        .iter()
        .map(|member| {
            (
                member["role"].as_str().unwrap().to_string(),
                member["model"].as_str().unwrap().to_string(),
                member["actor"].as_str().unwrap().to_string(),
                member["holds"].as_str().map(str::to_string),
                member["state"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                "orchestrator".to_string(),
                "claude-opus-5-5".to_string(),
                "orchestrator-01".to_string(),
                None,
                "idle".to_string(),
            ),
            (
                "builder".to_string(),
                "claude-haiku-5-5".to_string(),
                "runner-02".to_string(),
                Some("TSK14".to_string()),
                "idle".to_string(),
            ),
            (
                "reviewer".to_string(),
                "claude-opus-5-5".to_string(),
                "reviewer-02".to_string(),
                Some("TSK14".to_string()),
                "reviewing".to_string(),
            ),
        ]
    );
    assert_eq!(
        runtime["queue"]
            .as_array()
            .expect("the queue")
            .iter()
            .map(|item| (
                item["id"].as_str().unwrap(),
                item["status"].as_str().unwrap(),
                item["claimable"].as_bool().unwrap()
            ))
            .collect::<Vec<_>>(),
        vec![
            ("TSK22", "done", false),
            ("TSK25", "done", false),
            ("TSK14", "code-review", false),
            ("TSK29", "approved", true),
            ("TSK07", "approved", false),
            ("TSK31", "code-review", false),
        ]
    );
    assert_eq!(
        runtime["round"],
        json!({
            "task": "TSK14",
            "stage": "external",
            "number": 2,
            "earlier": [{"number": 1, "raised": 3}],
        }),
        "{runtime}"
    );
    assert_eq!(runtime["budget"], json!({"spent": 2, "total": 5}));
    assert_eq!(runtime["findings"], 1);
    assert_eq!(
        runtime["severities"],
        json!({"high": 1, "medium": 0, "low": 0})
    );
    assert_eq!(runtime["stamp"], json!({"runs": true}));
}

fn copy_work(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("the work folder");
    for entry in fs::read_dir(from).expect("the fixture's work folder") {
        let entry = entry.expect("an entry");
        if entry.path().extension().and_then(|e| e.to_str()) == Some("json") {
            fs::copy(entry.path(), to.join(entry.file_name())).expect("a work file");
        }
    }
}
