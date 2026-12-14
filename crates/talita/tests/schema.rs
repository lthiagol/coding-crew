//! Old and new file formats: a file newer than talita knows refuses every
//! write over it, and a field talita does not know survives a save.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const ENVS: [&str; 7] = [
    "TALITA_PROJECT",
    "TALITA_ACTOR",
    "TALITA_ROLE",
    "TALITA_SESSION",
    "TALITA_NOW",
    "TALITA_LOCK_WAIT",
    "TALITA_NATIVE_SESSION",
];

const CREATOR: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "creator-1"),
    ("TALITA_ROLE", "planner"),
    ("TALITA_SESSION", "ses-planner-creator-1-hc3d6ygafk2m"),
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
        .prefix(&format!("talita-schema-{name}-"))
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
fn remedy(envelope: &Value) -> String {
    envelope["error"]["remedy"]
        .as_str()
        .unwrap_or_else(|| panic!("a remedy: {envelope}"))
        .to_string()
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

fn describe(dir: &Path, id: &str) -> (Value, i32) {
    talita(
        dir,
        &CREATOR,
        &["task", "describe", id, "--outcome", "it works"],
    )
}

/// The work file whose name starts with `id-`.
fn work_file(dir: &Path, id: &str) -> PathBuf {
    let prefix = format!("{id}-");
    fs::read_dir(dir.join("coding-crew/work"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix))
        })
        .expect("the work file")
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn edit(path: &Path, change: impl FnOnce(&mut Value)) {
    let mut value = read(path);
    change(&mut value);
    fs::write(path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
}

/// Every file of the data folder, by name, with its bytes.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    for sub in ["coding-crew", "coding-crew/work"] {
        for entry in fs::read_dir(dir.join(sub)).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() && !path.ends_with(".lock") {
                files.push((path.clone(), fs::read(&path).unwrap()));
            }
        }
    }
    files.sort();
    files
}

/// `run` is refused as a newer file, `name` in its message, and nothing in
/// the data folder changes.
fn refused_as_newer(dir: &Path, name: &str, command: &str, run: impl FnOnce() -> (Value, i32)) {
    let before = snapshot(dir);
    let refusal = refused(run(), command, "store.unreadable", 7);
    assert_eq!(remedy(&refusal), "upgrade talita");
    assert!(
        refusal["error"]["message"].as_str().unwrap().contains(name),
        "{refusal}"
    );
    assert_eq!(snapshot(dir), before, "a refused write writes nothing");
}

#[test]
fn a_task_keeps_unknown_fields_and_refuses_a_newer_version() {
    let (_scratch, dir) = project("task");
    let id = create(&dir, "Formats");
    let path = work_file(&dir, &id);
    edit(&path, |task| {
        task["future"] = json!({ "kept": [1, "two"] });
    });
    applied(describe(&dir, &id), "task describe");
    let task = read(&work_file(&dir, &id));
    assert_eq!(task["future"], json!({ "kept": [1, "two"] }));
    assert_eq!(task["intent"]["outcome"], "it works");

    let path = work_file(&dir, &id);
    edit(&path, |task| task["schema_version"] = json!(2));
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    refused_as_newer(&dir, &name, "task describe", || describe(&dir, &id));
    // A child's parent is written too: refused before the child is.
    refused_as_newer(&dir, &name, "task create", || {
        talita(
            &dir,
            &CREATOR,
            &["task", "create", "--parent", &id, "--title", "Child"],
        )
    });
    // A newer file still reads.
    applied(talita(&dir, &[], &["task", "show", &id]), "task show");

    edit(&path, |task| {
        task.as_object_mut().unwrap().remove("schema_version");
    });
    applied(describe(&dir, &id), "task describe");
    assert_eq!(read(&work_file(&dir, &id))["schema_version"], 1);
}

#[test]
fn nested_rows_keep_unknown_fields() {
    let (_scratch, dir) = project("nested");
    let id = create(&dir, "Nested");
    let path = work_file(&dir, &id);
    edit(&path, |task| {
        task["meta"]["future"] = json!("meta");
        task["intent"]["future"] = json!("intent");
        task["scope"]["future"] = json!("scope");
        task["claim"] = json!({
            "by": "runner-1",
            "session": "ses-builder-runner-1-vt4ybmqe7zja",
            "at": "2026-11-29T22:00:00Z",
            "lease_expires_at": "2026-11-30T00:00:00Z",
            "future": "claim",
        });
        task["overlays"] = json!({
            "blocked": {
                "reason": "waiting",
                "by": "creator-1",
                "at": "2026-11-29T22:10:00Z",
                "future": "overlay",
            },
            "future": "overlays",
        });
        task["acceptance_criteria"] = json!([{
            "id": "ACCEPT-01",
            "description": "it works",
            "verification": "cargo test",
            "evidence": [{
                "command": "cargo test",
                "exit_code": 0,
                "summary": "1 passed",
                "at": "2026-11-29T22:30:00Z",
                "by": "runner-1",
                "future": "evidence",
            }],
            "deferral": {
                "reason": "later",
                "follow_up": "TSK02",
                "future": "deferral",
            },
            "future": "criterion",
        }]);
        task["steps"] = json!([{
            "id": "STP-01",
            "order": 1,
            "action": "do it",
            "done_when": "it is done",
            "future": "step",
        }]);
        task["review"] = json!({
            "max_rounds": 5,
            "rounds": [{
                "n": 1,
                "kind": "external",
                "focus": "spec-compliance",
                "verdict": "ok",
                "at": "2026-11-29T22:40:00Z",
                "future": "round",
            }],
            "findings": [{
                "id": "FIND-01",
                "description": "a finding",
                "comments": [{
                    "id": "CMT-01",
                    "author": "reviewer-1",
                    "body": "a comment",
                    "at": "2026-11-29T22:45:00Z",
                    "future": "comment",
                }],
                "future": "finding",
            }],
            "re_reviews": [{
                "at": "2026-11-29T22:50:00Z",
                "after_round": 1,
                "by": "runner-1",
                "future": "re-review",
            }],
            "future": "review",
        });
        task["questions"] = json!([{
            "id": "Q-01",
            "question": "which way?",
            "future": "question",
        }]);
        task["notes"] = json!([{
            "id": "NOTE-01",
            "author": "runner-1",
            "body": "a note",
            "at": "2026-11-29T23:00:00Z",
            "future": "note",
        }]);
    });
    applied(describe(&dir, &id), "task describe");
    let saved = read(&work_file(&dir, &id));
    assert_eq!(saved["intent"]["outcome"], "it works");
    for (pointer, value) in [
        ("/meta/future", "meta"),
        ("/intent/future", "intent"),
        ("/scope/future", "scope"),
        ("/claim/future", "claim"),
        ("/overlays/future", "overlays"),
        ("/overlays/blocked/future", "overlay"),
        ("/acceptance_criteria/0/future", "criterion"),
        ("/acceptance_criteria/0/evidence/0/future", "evidence"),
        ("/acceptance_criteria/0/deferral/future", "deferral"),
        ("/steps/0/future", "step"),
        ("/review/future", "review"),
        ("/review/rounds/0/future", "round"),
        ("/review/findings/0/future", "finding"),
        ("/review/findings/0/comments/0/future", "comment"),
        ("/review/re_reviews/0/future", "re-review"),
        ("/questions/0/future", "question"),
        ("/notes/0/future", "note"),
    ] {
        assert_eq!(
            saved.pointer(pointer),
            Some(&json!(value)),
            "{pointer}: {saved}"
        );
    }
}

#[test]
fn an_item_keeps_unknown_fields_and_refuses_a_newer_version() {
    let (_scratch, dir) = project("item");
    let item = |title: &str| {
        applied(
            talita(
                &dir,
                &CREATOR,
                &["item", "create", "--kind", "idea", "--title", title],
            ),
            "item create",
        )["data"]["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let kept = item("Kept");
    edit(&work_file(&dir, &kept), |item| {
        item["future"] = json!("yes")
    });
    applied(
        talita(
            &dir,
            &CREATOR,
            &["item", "dismiss", &kept, "--reason", "no"],
        ),
        "item dismiss",
    );
    let saved = read(&work_file(&dir, &kept));
    assert_eq!(saved["future"], "yes");
    assert_eq!(saved["status"], "dismissed");

    let newer = item("Newer");
    let path = work_file(&dir, &newer);
    edit(&path, |item| item["schema_version"] = json!(2));
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    refused_as_newer(&dir, &name, "item dismiss", || {
        talita(
            &dir,
            &CREATOR,
            &["item", "dismiss", &newer, "--reason", "no"],
        )
    });

    edit(&path, |item| {
        item.as_object_mut().unwrap().remove("schema_version");
    });
    applied(
        talita(
            &dir,
            &CREATOR,
            &["item", "dismiss", &newer, "--reason", "no"],
        ),
        "item dismiss",
    );
}

#[test]
fn the_journal_keeps_unknown_fields_and_refuses_a_newer_version() {
    let (_scratch, dir) = project("journal");
    create(&dir, "Journaled");
    let journal = dir.join("coding-crew/activity.json");
    edit(&journal, |file| {
        file["future"] = json!({ "a": 1 });
        file["events"][0]["context"] = json!("kept");
    });
    create(&dir, "Second");
    let file = read(&journal);
    assert_eq!(file["future"], json!({ "a": 1 }));
    assert_eq!(file["events"][0]["context"], "kept");
    assert!(file["events"].as_array().unwrap().len() >= 2, "{file}");

    edit(&journal, |file| file["schema_version"] = json!(2));
    refused_as_newer(&dir, "activity.json", "task create", || {
        talita(&dir, &CREATOR, &["task", "create", "--title", "More"])
    });
    // Repair is no way around it: the newer journal is not damage.
    refused_as_newer(&dir, "activity.json", "journal repair", || {
        talita(&dir, &HUMAN, &["journal", "repair"])
    });
    applied(talita(&dir, &[], &["journal", "show"]), "journal show");

    edit(&journal, |file| {
        file.as_object_mut().unwrap().remove("schema_version");
    });
    create(&dir, "More");
    assert_eq!(read(&journal)["future"], json!({ "a": 1 }));
}

#[test]
fn the_runtime_record_keeps_unknown_fields_and_refuses_a_newer_version() {
    let (_scratch, dir) = project("runtime");
    let id = create(&dir, "Runs");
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
    let record = dir.join("coding-crew/runtime.json");
    edit(&record, |file| {
        file["future"] = json!(true);
        file["crew"][0]["future"] = json!("crew");
        file["queue"][0]["future"] = json!("queue");
    });
    applied(describe(&dir, &id), "task describe");
    let file = read(&record);
    assert_eq!(file["future"], true);
    assert_eq!(file["crew"][0]["future"], "crew");
    assert_eq!(file["queue"][0]["future"], "queue");

    edit(&record, |file| file["schema_version"] = json!(2));
    refused_as_newer(&dir, "runtime.json", "task describe", || {
        describe(&dir, &id)
    });
    // Rebuild is no way around it: the newer record is not damage.
    refused_as_newer(&dir, "runtime.json", "run refresh", || {
        talita(&dir, &HUMAN, &["run", "refresh", "--rebuild"])
    });
    applied(talita(&dir, &[], &["run", "show"]), "run show");

    edit(&record, |file| {
        file.as_object_mut().unwrap().remove("schema_version");
    });
    applied(describe(&dir, &id), "task describe");
    assert_eq!(read(&record)["crew"][0]["future"], "crew");
}

#[test]
fn journal_repair_keeps_the_journals_unknown_fields() {
    let (_scratch, dir) = project("repair");
    create(&dir, "Repaired");
    let journal = dir.join("coding-crew/activity.json");
    edit(&journal, |file| {
        file["future"] = json!({ "a": 1 });
        file["schema_version"] = json!(1);
        file["events"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "kind": "bogus" }));
        file["events"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "at": "2026-11-02T09:00Z", "kind": "created", "by": "human" }));
    });
    let repaired = applied(
        talita(&dir, &HUMAN, &["journal", "repair"]),
        "journal repair",
    );
    assert_eq!(repaired["data"]["moved"], 1, "{repaired}");
    let file = read(&journal);
    assert_eq!(file["future"], json!({ "a": 1 }));
    assert_eq!(file["schema_version"], 1);
    assert!(
        file["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["kind"] == "bogus"),
        "{file}"
    );
}

#[test]
fn a_version_talita_cannot_judge_counts_as_newer() {
    for (n, version) in [json!("2"), json!(2.0), json!(u64::from(u32::MAX) + 1)]
        .into_iter()
        .enumerate()
    {
        let (_scratch, dir) = project(&format!("unjudged-{n}"));
        let id = create(&dir, "Judged");
        let journal = dir.join("coding-crew/activity.json");
        edit(&journal, |file| file["schema_version"] = version.clone());
        refused_as_newer(&dir, "activity.json", "task create", || {
            talita(&dir, &CREATOR, &["task", "create", "--title", "More"])
        });
        refused_as_newer(&dir, "activity.json", "journal repair", || {
            talita(&dir, &HUMAN, &["journal", "repair"])
        });
        applied(talita(&dir, &[], &["journal", "show"]), "journal show");
        edit(&journal, |file| {
            file.as_object_mut().unwrap().remove("schema_version");
        });

        let path = work_file(&dir, &id);
        edit(&path, |task| task["schema_version"] = version.clone());
        refused_as_newer(&dir, &id, "task describe", || describe(&dir, &id));
    }
}

#[test]
fn a_null_version_reads_as_the_current_one() {
    let (_scratch, dir) = project("null");
    let id = create(&dir, "Nulled");
    let path = work_file(&dir, &id);
    edit(&path, |task| task["schema_version"] = Value::Null);
    applied(describe(&dir, &id), "task describe");
    assert_eq!(read(&work_file(&dir, &id))["schema_version"], 1);
}
