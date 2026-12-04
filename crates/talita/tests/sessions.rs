//! The sessions map (ADR 0021): the first write of a session records its
//! actor, role, harness, model and native id on the task; the journal's events
//! carry the native id; a native id needs a harness; a session keeps its first
//! native id.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

/// A creator's identity, with a harness, a model and a native id.
fn creator(native: Option<&str>) -> Vec<(String, String)> {
    let mut env = env("creator-1", "planner", "ses-planner-creator-1-hc3d6ygafk2m");
    env.push(("TALITA_HARNESS".into(), "claude".into()));
    env.push(("TALITA_MODEL".into(), "claude-opus-5-5".into()));
    if let Some(native) = native {
        env.push(("TALITA_NATIVE_SESSION".into(), native.into()));
    }
    env
}

fn env(actor: &str, role: &str, session: &str) -> Vec<(String, String)> {
    vec![
        ("TALITA_ACTOR".into(), actor.into()),
        ("TALITA_ROLE".into(), role.into()),
        ("TALITA_SESSION".into(), session.into()),
    ]
}

/// A fresh scratch project for one test.
fn project(name: &str) -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::Builder::new()
        .prefix(&format!("talita-sessions-{name}-"))
        .tempdir()
        .expect("scratch dir");
    let dir = fs::canonicalize(scratch.path()).expect("canonical scratch dir");
    applied(
        talita(&dir, &creator(None), &["project", "init"]),
        "project init",
    );
    (scratch, dir)
}

fn talita(cwd: &Path, env: &[(String, String)], args: &[&str]) -> (Value, i32) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_talita"));
    command.current_dir(cwd).args(args).stdin(Stdio::null());
    for name in ENVS {
        command.env_remove(name);
    }
    for (name, value) in env {
        command.env(name, value);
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

fn refused(result: (Value, i32), command: &str, code: &str, exit: i32) -> Value {
    let (envelope, status) = result;
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], command, "{envelope}");
    assert_eq!(envelope["error"]["code"], code, "{envelope}");
    assert_eq!(status, exit, "{envelope}");
    envelope
}

fn work(dir: &Path) -> PathBuf {
    dir.join("coding-crew").join("work")
}

/// The one file of `id` in the scratch project.
fn file_of(dir: &Path, id: &str) -> PathBuf {
    let prefix = format!("{id}-");
    let mut found: Vec<PathBuf> = fs::read_dir(work(dir))
        .unwrap()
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

fn read_task(dir: &Path, id: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(file_of(dir, id)).expect("the task file"))
        .expect("a task")
}

/// Every file of the data folder, by path, with its bytes.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    for folder in ["coding-crew", "coding-crew/work"] {
        for entry in fs::read_dir(dir.join(folder)).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() && !path.ends_with(".talita.lock") {
                files.push((path.clone(), fs::read(&path).unwrap()));
            }
        }
    }
    files.sort();
    files
}

fn create(dir: &Path) -> String {
    applied(
        talita(
            dir,
            &creator(None),
            &["task", "create", "--title", "Sessions"],
        ),
        "task create",
    )["data"]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn describe(dir: &Path, id: &str) {
    applied(
        talita(
            dir,
            &creator(Some("ses-claude-native")),
            &["task", "describe", id, "--outcome", "it works"],
        ),
        "task describe",
    );
}

fn note(dir: &Path, identity: &[(String, String)], id: &str, body: &str) {
    applied(
        talita(dir, identity, &["note", "add", id, "--body", body]),
        "note add",
    );
}

/// W1–W4: a task created, groomed and approved.
fn approved(dir: &Path) -> String {
    let id = create(dir);
    describe(dir, &id);
    let creator = creator(None);
    applied(
        talita(
            dir,
            &creator,
            &["scope", "exclude", &id, "--item", "not this"],
        ),
        "scope exclude",
    );
    applied(
        talita(
            dir,
            &creator,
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
    applied(talita(dir, &creator, &["task", "groom", &id]), "task groom");
    applied(
        talita(
            dir,
            &creator,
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
    applied(
        talita(
            dir,
            &creator,
            &["task", "approve", &id, "--instructed-by", "luiz"],
        ),
        "task approve",
    );
    id
}

fn journal(dir: &Path, id: &str) -> Vec<Value> {
    let shown = applied(
        talita(
            dir,
            &env("luiz", "human", "unused"),
            &["journal", "show", "--task", id],
        ),
        "journal show",
    );
    shown["data"]["events"].as_array().unwrap().clone()
}

#[test]
fn a_write_records_its_sessions_entry_once() {
    let (_scratch, dir) = project("record");
    let id = create(&dir);

    // `task create` does not seed the map: the first write of the session does.
    assert!(
        read_task(&dir, &id).get("sessions").is_none(),
        "create seeded the map"
    );
    describe(&dir, &id);
    let task = read_task(&dir, &id);
    assert_eq!(
        task["sessions"]["ses-planner-creator-1-hc3d6ygafk2m"],
        json!({
            "actor": "creator-1",
            "role": "planner",
            "harness": "claude",
            "model": "claude-opus-5-5",
            "native": "ses-claude-native",
        })
    );
    assert_eq!(task["sessions"].as_object().unwrap().len(), 1);

    // A later write by the same session keeps the entry it has.
    note(&dir, &creator(Some("ses-claude-native")), &id, "one entry");
    assert_eq!(
        read_task(&dir, &id)["sessions"].as_object().unwrap().len(),
        1
    );
    assert_eq!(
        read_task(&dir, &id)["sessions"]["ses-planner-creator-1-hc3d6ygafk2m"]["native"],
        "ses-claude-native"
    );

    // A later write by a session without a native id records it empty.
    let runner = env("builder-1", "builder", "ses-builder-builder-1-bq7tkyzv3ndl");
    note(&dir, &runner, &id, "no native");
    let task = read_task(&dir, &id);
    assert_eq!(
        task["sessions"]["ses-builder-builder-1-bq7tkyzv3ndl"],
        json!({
            "actor": "builder-1",
            "role": "builder",
            "harness": "",
            "model": "",
            "native": "",
        })
    );

    // `task show` carries the map.
    let shown = applied(
        talita(
            &dir,
            &env("luiz", "human", "unused"),
            &["task", "show", &id],
        ),
        "task show",
    );
    assert_eq!(
        shown["data"]["task"]["sessions"]["ses-builder-builder-1-bq7tkyzv3ndl"]["actor"],
        "builder-1"
    );
}

#[test]
fn an_existing_task_without_a_map_loads_and_its_file_keeps_the_old_shape_until_a_write() {
    let (_scratch, dir) = project("existing");
    let id = create(&dir);
    let path = file_of(&dir, &id);
    let mut task: Value =
        serde_json::from_str(&fs::read_to_string(&path).expect("the task file")).expect("a task");
    assert!(task.get("sessions").is_none(), "{task}");

    // The creator reads its own task: a read writes nothing.
    applied(
        talita(&dir, &creator(None), &["task", "show", &id]),
        "task show",
    );
    assert_eq!(
        serde_json::from_str::<Value>(&fs::read_to_string(&path).unwrap()).unwrap(),
        task
    );

    describe(&dir, &id);
    task = read_task(&dir, &id);
    assert_eq!(
        task["sessions"]["ses-planner-creator-1-hc3d6ygafk2m"]["actor"],
        "creator-1"
    );
}

#[test]
fn the_native_session_flag_beats_the_environment() {
    let (_scratch, dir) = project("flags");
    let id = create(&dir);
    applied(
        talita(
            &dir,
            &creator(Some("ses-env-native")),
            &[
                "task",
                "describe",
                &id,
                "--outcome",
                "it works",
                "--harness",
                "opencode",
                "--native-session",
                "ses-flag-native",
            ],
        ),
        "task describe",
    );
    let entry = &read_task(&dir, &id)["sessions"]["ses-planner-creator-1-hc3d6ygafk2m"];
    assert_eq!(entry["harness"], "opencode");
    assert_eq!(entry["native"], "ses-flag-native");
}

#[test]
fn a_later_write_with_a_different_native_id_is_refused_and_writes_nothing() {
    let (_scratch, dir) = project("different");
    let id = create(&dir);
    describe(&dir, &id);
    let before = snapshot(&dir);
    let events = journal(&dir, &id).len();

    let refusal = refused(
        talita(
            &dir,
            &creator(Some("ses-other-native")),
            &["note", "add", &id, "--body", "a second id"],
        ),
        "note add",
        "identity.conflict",
        5,
    );
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains("ses-other-native"),
        "{refusal}"
    );
    assert_eq!(snapshot(&dir), before, "a refused write wrote something");
    assert_eq!(journal(&dir, &id).len(), events);
    assert_eq!(
        read_task(&dir, &id)["sessions"]["ses-planner-creator-1-hc3d6ygafk2m"]["native"],
        "ses-claude-native"
    );
}

#[test]
fn a_native_id_without_a_harness_is_refused_and_writes_nothing() {
    let (_scratch, dir) = project("bare-native");
    let before = snapshot(&dir);
    let mut identity = env("creator-1", "planner", "ses-planner-creator-1-hc3d6ygafk2m");
    identity.push(("TALITA_NATIVE_SESSION".into(), "ses-claude-native".into()));

    let refusal = refused(
        talita(&dir, &identity, &["task", "create", "--title", "Sessions"]),
        "task create",
        "identity.missing",
        5,
    );
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains("harness"),
        "{refusal}"
    );
    assert_eq!(snapshot(&dir), before, "a refused write wrote something");
}

/// A human's write naming a native id is refused and writes nothing: a
/// human's event carries neither a session nor a native id (ADR 0021).
#[test]
fn a_human_s_write_naming_a_native_id_is_refused_and_writes_nothing() {
    let (_scratch, dir) = project("human-native");
    let id = create(&dir);
    let before = snapshot(&dir);
    let events = journal(&dir, &id).len();

    let mut identity = env("luiz", "human", "unused");
    identity.push(("TALITA_HARNESS".into(), "claude".into()));
    identity.push(("TALITA_NATIVE_SESSION".into(), "ses-claude-native".into()));

    let refusal = refused(
        talita(&dir, &identity, &["note", "add", &id, "--body", "a human"]),
        "note add",
        "identity.missing",
        5,
    );
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains("human"),
        "{refusal}"
    );
    assert_eq!(snapshot(&dir), before, "a refused write wrote something");
    assert_eq!(journal(&dir, &id).len(), events);
}

/// W5–W7: the run opens, the orchestrator claims and starts for its builder
/// with its own harness and native id, and the start's journal event carries
/// them. That is the D-F13 situation NOTE-01 names; TSK33 makes the
/// orchestrator pass the builder's ids.
#[test]
fn the_run_s_start_event_carries_the_orchestrator_s_native_id() {
    let (_scratch, dir) = project("run");
    let id = approved(&dir);

    let mut orchestrator = env(
        "orchestrator",
        "orchestrator",
        "ses-orchestrator-orchestrator-tk2ufc5wz7ea",
    );
    orchestrator.push(("TALITA_HARNESS".into(), "claude".into()));
    orchestrator.push(("TALITA_MODEL".into(), "claude-opus-5-5".into()));
    orchestrator.push((
        "TALITA_NATIVE_SESSION".into(),
        "ses-claude-orchestrator".into(),
    ));
    applied(
        talita(&dir, &orchestrator, &["run", "start", "--task", &id]),
        "run start",
    );
    applied(
        talita(
            &dir,
            &orchestrator,
            &[
                "claim",
                "take",
                &id,
                "--as",
                "builder-1",
                "--role",
                "builder",
                "--session",
                "ses-builder-builder-1-bq7tkyzv3ndl",
            ],
        ),
        "claim take",
    );
    applied(
        talita(
            &dir,
            &orchestrator,
            &[
                "task",
                "start",
                &id,
                "--as",
                "builder-1",
                "--role",
                "builder",
                "--session",
                "ses-builder-builder-1-bq7tkyzv3ndl",
            ],
        ),
        "task start",
    );

    let started = journal(&dir, &id)
        .into_iter()
        .find(|event| event["kind"] == "started")
        .expect("the run's start event");
    assert_eq!(started["session"], "ses-builder-builder-1-bq7tkyzv3ndl");
    assert_eq!(started["harness"], "claude", "{started}");
    assert_eq!(started["model"], "claude-opus-5-5", "{started}");
    assert_eq!(started["native"], "ses-claude-orchestrator", "{started}");
    assert_eq!(
        read_task(&dir, &id)["sessions"]["ses-builder-builder-1-bq7tkyzv3ndl"]["native"],
        "ses-claude-orchestrator"
    );
}

/// ACCEPT-01 (TSK52): an agent write whose session is not one `session new`
/// mints for its `--as` and `--role` is refused with `identity.invalid` and
/// writes nothing. A minted session still writes, and a human's session is
/// not checked (a human's session is not recorded).
#[test]
fn identity_refuses_a_session_talita_would_not_mint_and_writes_nothing() {
    let (_scratch, dir) = project("identity");
    let id = approved(&dir);
    let before = snapshot(&dir);

    let stubs = [
        "null",
        "ses-builder-builder-1-bq7tkyzv3ndl-REPLACE",
        "ses-builder-builder-1-bq7tkyzv3nd",
        "ses-builder-runner-2-xq5kdl2nwbte",
        "ses-reviewer-builder-1-bq7tkyzv3ndl",
    ];
    for session in stubs {
        let refusal = refused(
            talita(
                &dir,
                &env("builder-1", "builder", session),
                &["claim", "take", &id],
            ),
            "claim take",
            "identity.invalid",
            5,
        );
        assert!(
            refusal["error"]["remedy"]
                .as_str()
                .is_some_and(|remedy| remedy.contains("talita session new")),
            "{refusal}"
        );
    }
    assert_eq!(snapshot(&dir), before, "a refused write writes nothing");

    applied(
        talita(
            &dir,
            &env("builder-1", "builder", "ses-builder-builder-1-bq7tkyzv3ndl"),
            &["claim", "take", &id],
        ),
        "claim take",
    );
    assert_ne!(snapshot(&dir), before, "a minted session writes");

    note(
        &dir,
        &env("luiz", "human", "null"),
        &id,
        "a human's note is not checked",
    );
}
