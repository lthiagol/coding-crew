//! The batch verbs (B3) through the real binary, against scratch projects:
//! each verb's write and journal, each documented refusal, `task depend`'s
//! re-check of a batch's order, and `run start --batch`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use coding_crew_core::{Status, Store, Task};
use serde_json::Value;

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

const ORCH: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "orchestrator-1"),
    ("TALITA_ROLE", "orchestrator"),
    (
        "TALITA_SESSION",
        "ses-orchestrator-orchestrator-1-tk2ufc5wz7ea",
    ),
];

const HUMAN: [(&str, &str); 2] = [("TALITA_ACTOR", "luiz"), ("TALITA_ROLE", "human")];

fn project(name: &str) -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::Builder::new()
        .prefix(&format!("talita-batches-{name}-"))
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

fn create(dir: &Path, title: &str) -> String {
    applied(
        talita(dir, &CREATOR, &["task", "create", "--title", title]),
        "task create",
    )["data"]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// A write talita has no single verb for, under the project lock.
fn edit(dir: &Path, id: &str, change: impl FnOnce(&mut Task)) {
    let store = Store::for_project(dir);
    let lock = store.lock().expect("the lock");
    let mut task = lock.load(id).expect("the task");
    change(&mut task);
    lock.save(&mut task).expect("the write");
}

fn set_status(dir: &Path, id: &str, status: Status) {
    edit(dir, id, |task| task.status = status);
}

fn depend(dir: &Path, id: &str, on: &str) {
    edit(dir, id, |task| task.depends_on.push(on.to_string()));
}

fn ids(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("an array")
        .iter()
        .map(|v| v.as_str().expect("an id").to_string())
        .collect()
}

fn batch_create(dir: &Path, title: &str, tasks: &[&str]) -> Value {
    let mut args = vec!["batch", "create", "--title", title];
    for task in tasks {
        args.extend(["--task", task]);
    }
    applied(talita(dir, &CREATOR, &args), "batch create")
}

/// The journal's events, as stored.
fn events(dir: &Path) -> Vec<Value> {
    let text = fs::read_to_string(dir.join("coding-crew/activity.json")).expect("the journal");
    let journal: Value = serde_json::from_str(&text).expect("a journal");
    journal["events"].as_array().expect("events").clone()
}

fn batch_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir.join("coding-crew/batches"))
        .expect("the batches folder")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn create_writes_the_file_and_journals_created_then_added() {
    let (_scratch, dir) = project("create");
    let a = create(&dir, "A");
    let b = create(&dir, "B");
    let out = batch_create(&dir, "First batch", &[&a, &b]);
    assert_eq!(out["data"]["batch"]["id"], "BAT01");
    assert_eq!(ids(&out["data"]["batch"]["tasks"]), [a.clone(), b.clone()]);
    assert_eq!(out["data"]["derived"]["status"], "draft");
    assert_eq!(
        out["journal"],
        serde_json::json!(["batch_created", "batch_added", "batch_added"])
    );
    assert_eq!(batch_files(&dir), ["BAT01-first-batch.json"]);
    let all = events(&dir);
    let tail = &all[all.len() - 3..];
    assert_eq!(tail[0]["kind"], "batch_created");
    assert!(tail[0].get("task").is_none(), "{}", tail[0]);
    assert_eq!(tail[0]["batch"], "BAT01");
    assert_eq!(tail[1]["task"], a.as_str());
    assert_eq!(tail[2]["task"], b.as_str());
    assert_eq!(tail[2]["batch"], "BAT01");
    assert_eq!(tail[0]["by"], "planner");

    // A human creates one too, through raul.
    let human = applied(
        talita(&dir, &HUMAN, &["batch", "create", "--title", "Second"]),
        "batch create",
    );
    assert_eq!(human["data"]["batch"]["id"], "BAT02");
    assert_eq!(events(&dir).last().unwrap()["by"], "human");
}

#[test]
fn retitle_renames_the_file() {
    let (_scratch, dir) = project("retitle");
    batch_create(&dir, "Old", &[]);
    let out = applied(
        talita(
            &dir,
            &CREATOR,
            &["batch", "retitle", "BAT01", "--title", "New name"],
        ),
        "batch retitle",
    );
    assert_eq!(out["data"]["batch"]["slug"], "new-name");
    assert_eq!(out["journal"], serde_json::json!(["batch_retitled"]));
    assert_eq!(batch_files(&dir), ["BAT01-new-name.json"]);
}

#[test]
fn add_inserts_after_a_member_or_at_the_end() {
    let (_scratch, dir) = project("add");
    let [a, b, c, d] = ["A", "B", "C", "D"].map(|t| create(&dir, t));
    batch_create(&dir, "B", &[&a, &b]);
    applied(
        talita(&dir, &CREATOR, &["batch", "add", "BAT01", "--task", &c]),
        "batch add",
    );
    let out = applied(
        talita(
            &dir,
            &CREATOR,
            &["batch", "add", "BAT01", "--task", &d, "--after", &a],
        ),
        "batch add",
    );
    assert_eq!(ids(&out["data"]["batch"]["tasks"]), [a, d.clone(), b, c]);
    assert_eq!(out["journal"], serde_json::json!(["batch_added"]));
    assert_eq!(events(&dir).last().unwrap()["task"], d.as_str());
}

#[test]
fn remove_and_move_reorder_the_members() {
    let (_scratch, dir) = project("remove-move");
    let [a, b, c] = ["A", "B", "C"].map(|t| create(&dir, t));
    batch_create(&dir, "B", &[&a, &b, &c]);
    let out = applied(
        talita(&dir, &CREATOR, &["batch", "move", "BAT01", &c, "--first"]),
        "batch move",
    );
    assert_eq!(
        ids(&out["data"]["batch"]["tasks"]),
        [c.clone(), a.clone(), b.clone()]
    );
    let last = events(&dir).last().unwrap().clone();
    assert_eq!(last["kind"], "batch_moved");
    assert_eq!(last["note"], "first");
    let out = applied(
        talita(
            &dir,
            &CREATOR,
            &["batch", "move", "BAT01", &c, "--after", &b],
        ),
        "batch move",
    );
    assert_eq!(
        ids(&out["data"]["batch"]["tasks"]),
        [a.clone(), b.clone(), c.clone()]
    );
    let out = applied(
        talita(&dir, &CREATOR, &["batch", "remove", "BAT01", "--task", &b]),
        "batch remove",
    );
    assert_eq!(ids(&out["data"]["batch"]["tasks"]), [a.clone(), c.clone()]);
    assert_eq!(out["journal"], serde_json::json!(["batch_removed"]));
}

#[test]
fn cancel_sets_the_overlay_and_frees_the_members() {
    let (_scratch, dir) = project("cancel");
    let a = create(&dir, "A");
    batch_create(&dir, "B", &[&a]);
    let out = applied(
        talita(
            &dir,
            &HUMAN,
            &["batch", "cancel", "BAT01", "--reason", "not now"],
        ),
        "batch cancel",
    );
    assert_eq!(
        out["data"]["batch"]["overlays"]["cancelled"]["reason"],
        "not now"
    );
    assert_eq!(out["data"]["batch"]["overlays"]["cancelled"]["by"], "luiz");
    assert_eq!(out["data"]["derived"]["status"], "cancelled");
    assert_eq!(events(&dir).last().unwrap()["kind"], "batch_cancelled");
    // The member is free to join another batch.
    batch_create(&dir, "Again", &[&a]);
}

#[test]
fn show_and_list_carry_the_derived_status_and_counts() {
    let (_scratch, dir) = project("show-list");
    let [a, b] = ["A", "B"].map(|t| create(&dir, t));
    batch_create(&dir, "B", &[&a, &b]);
    set_status(&dir, &a, Status::Done);
    set_status(&dir, &b, Status::Approved);
    let show = applied(talita(&dir, &[], &["batch", "show", "BAT01"]), "batch show");
    let derived = &show["data"]["derived"];
    assert_eq!(derived["status"], "ready");
    assert_eq!(derived["done"], 1);
    assert_eq!(derived["total"], 2);
    let members = derived["members"].as_array().unwrap();
    assert_eq!(members[0]["id"], a.as_str());
    assert_eq!(members[0]["title"], "A");
    assert_eq!(members[0]["status"], "done");
    assert!(members[1]["claimable"].is_boolean());
    assert_eq!(show["data"]["batch"]["id"], "BAT01");

    batch_create(&dir, "Empty", &[]);
    fs::write(dir.join("coding-crew/batches/BAT03-broken.json"), "{").unwrap();
    let list = applied(talita(&dir, &[], &["batch", "list"]), "batch list");
    let rows = list["data"]["batches"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["status"], "ready");
    assert_eq!(rows[0]["done"], 1);
    assert_eq!(rows[0]["total"], 2);
    assert_eq!(rows[1]["status"], "draft");
    let bad = &list["data"]["unreadable"][0];
    assert_eq!(bad["id"], "BAT03");
    assert_eq!(bad["file"], "batches/BAT03-broken.json");
    assert!(
        bad["remedy"]
            .as_str()
            .unwrap()
            .starts_with("git checkout -- ")
    );
    let ready = applied(
        talita(&dir, &[], &["batch", "list", "--status", "draft"]),
        "batch list",
    );
    assert_eq!(ready["data"]["batches"].as_array().unwrap().len(), 1);
    refused(
        talita(&dir, &[], &["batch", "list", "--status", "open"]),
        "batch list",
        "input.invalid",
        2,
    );
}

#[test]
fn each_refusal_carries_its_code_exit_and_remedy() {
    let (_scratch, dir) = project("refusals");
    let [a, b, c, d, started] = ["A", "B", "C", "D", "S"].map(|t| create(&dir, t));
    set_status(&dir, &started, Status::Executing);

    // batch.not_found (3)
    let e = refused(
        talita(&dir, &CREATOR, &["batch", "add", "BAT09", "--task", &a]),
        "batch add",
        "batch.not_found",
        3,
    );
    assert_eq!(e["error"]["remedy"], "talita batch list");
    refused(
        talita(&dir, &[], &["batch", "show", "BAT09"]),
        "batch show",
        "batch.not_found",
        3,
    );

    // task.not_found (3)
    refused(
        talita(
            &dir,
            &CREATOR,
            &["batch", "create", "--title", "X", "--task", "TSK99"],
        ),
        "batch create",
        "task.not_found",
        3,
    );

    // batch.member_status (4): a started task may not join.
    let e = refused(
        talita(
            &dir,
            &CREATOR,
            &["batch", "create", "--title", "X", "--task", &started],
        ),
        "batch create",
        "batch.member_status",
        4,
    );
    assert!(e["error"].get("remedy").is_none(), "{e}");
    assert!(!dir.join("coding-crew/batches").exists() || batch_files(&dir).is_empty());

    batch_create(&dir, "One", &[&a, &b]);

    // batch.not_member (3): --after, move and remove.
    for args in [
        vec!["batch", "add", "BAT01", "--task", &c, "--after", "TSK99"],
        vec!["batch", "move", "BAT01", &c, "--first"],
        vec!["batch", "remove", "BAT01", "--task", &c],
    ] {
        let command = format!("batch {}", args[1]);
        let e = refused(
            talita(&dir, &CREATOR, &args),
            &command,
            "batch.not_member",
            3,
        );
        assert_eq!(e["error"]["remedy"], "talita batch show BAT01");
    }

    // batch.member_open (4): a member of another open batch.
    let e = refused(
        talita(
            &dir,
            &CREATOR,
            &["batch", "create", "--title", "Two", "--task", &a],
        ),
        "batch create",
        "batch.member_open",
        4,
    );
    assert_eq!(
        e["error"]["remedy"],
        format!("talita batch remove BAT01 --task {a}")
    );
    assert!(e["error"]["message"].as_str().unwrap().contains("BAT01"));

    // batch.order (4): a member before its dependency; then a dependency
    // outside the batch, not done and in no earlier open batch.
    depend(&dir, &a, &b);
    let e = refused(
        talita(
            &dir,
            &CREATOR,
            &["batch", "move", "BAT01", &b, "--after", &a],
        ),
        "batch move",
        "batch.order",
        4,
    );
    let message = e["error"]["message"].as_str().unwrap();
    assert!(message.contains(&a) && message.contains(&b), "{message}");
    assert!(
        e["error"]["remedy"]
            .as_str()
            .unwrap()
            .starts_with("talita batch move BAT01")
    );
    depend(&dir, &c, &d);
    let e = refused(
        talita(
            &dir,
            &CREATOR,
            &["batch", "create", "--title", "Three", "--task", &c],
        ),
        "batch create",
        "batch.order",
        4,
    );
    assert!(
        e["error"]["remedy"]
            .as_str()
            .unwrap()
            .contains(&format!("talita batch add BAT02 --task {d}")),
        "{e}"
    );

    // batch.member_status (4): a started member stays.
    set_status(&dir, &b, Status::Executing);
    refused(
        talita(&dir, &CREATOR, &["batch", "remove", "BAT01", "--task", &b]),
        "batch remove",
        "batch.member_status",
        4,
    );
    set_status(&dir, &b, Status::Approved);

    // role.wrong (5): another agent role.
    refused(
        talita(&dir, &RUNNER, &["batch", "create", "--title", "X"]),
        "batch create",
        "role.wrong",
        5,
    );

    // input.invalid (2): --expect-revision.
    refused(
        talita(
            &dir,
            &CREATOR,
            &[
                "--expect-revision",
                "1",
                "batch",
                "retitle",
                "BAT01",
                "--title",
                "Y",
            ],
        ),
        "batch retitle",
        "input.invalid",
        2,
    );

    // batch.cancelled (4): every write after the cancel.
    applied(
        talita(
            &dir,
            &CREATOR,
            &["batch", "cancel", "BAT01", "--reason", "r"],
        ),
        "batch cancel",
    );
    for args in [
        vec!["batch", "retitle", "BAT01", "--title", "Z"],
        vec!["batch", "add", "BAT01", "--task", &c],
        vec!["batch", "remove", "BAT01", "--task", &a],
        vec!["batch", "move", "BAT01", &a, "--first"],
        vec!["batch", "cancel", "BAT01", "--reason", "again"],
    ] {
        let command = format!("batch {}", args[1]);
        let e = refused(
            talita(&dir, &CREATOR, &args),
            &command,
            "batch.cancelled",
            4,
        );
        assert_eq!(e["error"]["remedy"], "talita batch create");
    }
}

#[test]
fn task_depend_rechecks_the_order_of_an_open_batch() {
    let (_scratch, dir) = project("depend");
    let [a, b, c] = ["A", "B", "C"].map(|t| create(&dir, t));
    batch_create(&dir, "B", &[&a, &b]);
    // b after a: fine.
    applied(
        talita(&dir, &CREATOR, &["task", "depend", &b, "--on", &a]),
        "task depend",
    );
    // a on c: c is outside the batch, not done and in no earlier batch.
    let e = refused(
        talita(&dir, &CREATOR, &["task", "depend", &a, "--on", &c]),
        "task depend",
        "batch.order",
        4,
    );
    assert!(
        e["error"]["remedy"].as_str().unwrap().contains("BAT01"),
        "{e}"
    );
    assert!(
        Store::for_project(&dir)
            .load(&a)
            .unwrap()
            .depends_on
            .is_empty()
    );
    // Once c is done, the order holds.
    set_status(&dir, &c, Status::Done);
    applied(
        talita(&dir, &CREATOR, &["task", "depend", &a, "--on", &c]),
        "task depend",
    );
}

#[test]
fn run_start_with_a_batch_queues_its_open_members_in_order() {
    let (_scratch, dir) = project("run-start");
    let [a, b, c, x] = ["A", "B", "C", "X"].map(|t| create(&dir, t));
    batch_create(&dir, "B", &[&a, &b, &c]);
    applied(
        talita(&dir, &CREATOR, &["batch", "move", "BAT01", &c, "--first"]),
        "batch move",
    );
    set_status(&dir, &a, Status::Done);
    let out = applied(
        talita(
            &dir,
            &ORCH,
            &["run", "start", "--task", &x, "--batch", "BAT01"],
        ),
        "run start",
    );
    let queue = out["data"]["runtime"]["queue"].as_array().unwrap();
    let order: Vec<&str> = queue.iter().map(|r| r["id"].as_str().unwrap()).collect();
    assert_eq!(order, [x.as_str(), c.as_str(), b.as_str()]);
    assert!(queue[0].get("batch").is_none());
    assert_eq!(queue[1]["batch"], "BAT01");
    assert_eq!(queue[2]["batch"], "BAT01");
    applied(
        talita(&dir, &ORCH, &["run", "stop", "--why", "t"]),
        "run stop",
    );

    // The flags keep the order given: the batch first.
    let out = applied(
        talita(
            &dir,
            &ORCH,
            &["run", "start", "--batch", "BAT01", "--task", &x],
        ),
        "run start",
    );
    let order: Vec<String> = out["data"]["runtime"]["queue"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(order, [c.clone(), b.clone(), x.clone()]);
    applied(
        talita(&dir, &ORCH, &["run", "stop", "--why", "t"]),
        "run stop",
    );

    // A task named twice, through the batch.
    refused(
        talita(
            &dir,
            &ORCH,
            &["run", "start", "--task", &b, "--batch", "BAT01"],
        ),
        "run start",
        "input.invalid",
        2,
    );
    refused(
        talita(&dir, &ORCH, &["run", "start", "--task", &x, "--task", &x]),
        "run start",
        "input.invalid",
        2,
    );
    refused(
        talita(&dir, &ORCH, &["run", "start", "--batch", "BAT07"]),
        "run start",
        "batch.not_found",
        3,
    );
    applied(
        talita(
            &dir,
            &CREATOR,
            &["batch", "cancel", "BAT01", "--reason", "r"],
        ),
        "batch cancel",
    );
    refused(
        talita(&dir, &ORCH, &["run", "start", "--batch", "BAT01"]),
        "run start",
        "batch.cancelled",
        4,
    );
}

#[test]
fn a_batch_write_is_refused_while_a_batch_file_is_unreadable() {
    let (_scratch, dir) = project("unreadable");
    let [a, b] = ["A", "B"].map(|t| create(&dir, t));
    batch_create(&dir, "One", &[&a]);
    let file = dir.join("coding-crew/batches").join(&batch_files(&dir)[0]);
    let original = fs::read_to_string(&file).expect("the batch file");
    fs::write(&file, "{").expect("damage the batch file");

    // A is a member of BAT01, which no longer parses: it must not look free.
    let refusal = refused(
        talita(
            &dir,
            &CREATOR,
            &["batch", "create", "--title", "Two", "--task", &a],
        ),
        "batch create",
        "store.unreadable",
        7,
    );
    assert!(
        refusal["error"]["remedy"]
            .as_str()
            .unwrap()
            .starts_with("git checkout -- "),
        "{refusal}"
    );
    refused(
        talita(&dir, &CREATOR, &["batch", "add", "BAT01", "--task", &b]),
        "batch add",
        "store.unreadable",
        7,
    );
    refused(
        talita(
            &dir,
            &CREATOR,
            &["batch", "cancel", "BAT01", "--reason", "r"],
        ),
        "batch cancel",
        "store.unreadable",
        7,
    );
    assert_eq!(batch_files(&dir).len(), 1, "no batch was written");

    // Restored, the file is in the one-open-batch rule again: A is still held.
    fs::write(&file, original).expect("restore the batch file");
    refused(
        talita(
            &dir,
            &CREATOR,
            &["batch", "create", "--title", "Two", "--task", &a],
        ),
        "batch create",
        "batch.member_open",
        4,
    );
}

#[test]
fn a_batch_read_is_refused_while_a_batch_file_is_unreadable() {
    let (_scratch, dir) = project("batch-read-unreadable");
    let [a, b, c, d] = ["A", "B", "C", "D"].map(|t| create(&dir, t));
    batch_create(&dir, "One", &[&a]);
    applied(
        talita(
            &dir,
            &CREATOR,
            &["batch", "cancel", "BAT01", "--reason", "r"],
        ),
        "batch cancel",
    );
    batch_create(&dir, "Two", &[&b]);
    let files = batch_files(&dir);
    let damaged = dir.join("coding-crew/batches").join(&files[0]);
    let original = fs::read_to_string(&damaged).expect("the batch file");
    fs::write(&damaged, "{").expect("damage the batch file");
    let restore = format!("git checkout -- {}", damaged.display());

    // `task depend` reads all batch files: a damaged one could hide a member.
    let refusal = refused(
        talita(&dir, &CREATOR, &["task", "depend", &c, "--on", &d]),
        "task depend",
        "store.unreadable",
        7,
    );
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains(&files[0]),
        "{refusal}"
    );
    assert_eq!(refusal["error"]["remedy"], restore.as_str());
    assert!(
        Store::for_project(&dir)
            .load(&c)
            .unwrap()
            .depends_on
            .is_empty()
    );

    // `run start --batch` refuses even when the damaged file is not the batch named.
    let refusal = refused(
        talita(&dir, &ORCH, &["run", "start", "--batch", "BAT02"]),
        "run start",
        "store.unreadable",
        7,
    );
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains(&files[0]),
        "{refusal}"
    );
    assert_eq!(refusal["error"]["remedy"], restore.as_str());

    fs::write(&damaged, original).expect("restore the batch file");
    applied(
        talita(&dir, &CREATOR, &["task", "depend", &c, "--on", &d]),
        "task depend",
    );
    applied(
        talita(&dir, &ORCH, &["run", "start", "--batch", "BAT02"]),
        "run start",
    );
}
