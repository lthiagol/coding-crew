//! Many talita processes against one project: the held lock's refusal, and
//! parallel writes that lose no task, note or event (ADR 0016).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Barrier};
use std::thread;

use coding_crew_core::Store;
use serde_json::Value;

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
    ("TALITA_ROLE", "creator"),
    ("TALITA_SESSION", "ses-creator-creator-1-hc3d6ygafk2m"),
];

const RUNNER: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "runner-1"),
    ("TALITA_ROLE", "runner"),
    ("TALITA_SESSION", "ses-runner-runner-1-vt4ybmqe7zja"),
];

const RUNNER2: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "runner-2"),
    ("TALITA_ROLE", "runner"),
    ("TALITA_SESSION", "ses-runner-runner-2-xq5kdl2nwbte"),
];

/// A fresh scratch project for one test.
fn project(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("talita-concurrency-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch dir");
    let dir = fs::canonicalize(&dir).expect("canonical scratch dir");
    applied(talita(&dir, &CREATOR, &["project", "init"]), "project init");
    dir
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

/// Run `n` talita processes at once: each thread waits on one barrier, then
/// spawns its process with the arguments `args(i)` give.
fn parallel(
    dir: &Path,
    n: usize,
    env: fn(usize) -> Vec<(&'static str, &'static str)>,
    args: impl Fn(usize) -> Vec<String>,
) -> Vec<(Value, i32)> {
    let barrier = Arc::new(Barrier::new(n));
    let handles: Vec<_> = (0..n)
        .map(|i| {
            let barrier = Arc::clone(&barrier);
            let dir = dir.to_path_buf();
            let args = args(i);
            thread::spawn(move || {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                barrier.wait();
                talita(&dir, &env(i), &args)
            })
        })
        .collect();
    handles
        .into_iter()
        .map(|handle| handle.join().expect("the thread"))
        .collect()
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

/// The journal's event kinds, through `journal show`, which must read it all.
fn kinds(dir: &Path) -> Vec<String> {
    let shown = applied(talita(dir, &[], &["journal", "show"]), "journal show");
    assert_eq!(shown["data"]["unreadable"], 0, "{shown}");
    shown["data"]["events"]
        .as_array()
        .expect("events")
        .iter()
        .map(|event| event["kind"].as_str().expect("a kind").to_string())
        .collect()
}

fn count(kinds: &[String], kind: &str) -> usize {
    kinds.iter().filter(|k| k.as_str() == kind).count()
}

/// Every file under the project's data folder with its bytes, sorted.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(path: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for entry in fs::read_dir(path).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.push((path.clone(), fs::read(&path).expect("a file")));
            }
        }
    }
    let mut out = Vec::new();
    walk(
        store(dir).lock_path().parent().expect("data folder"),
        &mut out,
    );
    out.sort();
    out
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

/// `draft` → `approved`, ready for a claim.
fn ready(dir: &Path, title: &str) -> String {
    let id = create(dir, title);
    let steps: [&[&str]; 6] = [
        &["task", "describe", &id, "--outcome", "it works"],
        &["scope", "exclude", &id, "--item", "not this"],
        &[
            "criterion",
            "add",
            &id,
            "--description",
            "it works",
            "--verification",
            "true",
        ],
        &["task", "groom", &id],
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
        &["task", "approve", &id],
    ];
    for args in steps {
        let (envelope, status) = talita(dir, &CREATOR, args);
        assert_eq!(status, 0, "{args:?}: {envelope}");
    }
    id
}

#[test]
fn a_held_lock_refuses_a_write_with_conflict_lock_and_writes_nothing() {
    let dir = project("held");
    create(&dir, "Before the lock");
    let before = snapshot(&dir);

    // Hold the lock the way the store does: an exclusive flock on the file.
    let held = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(store(&dir).lock_path())
        .expect("the lock file");
    held.try_lock().expect("the test holds the lock");

    let mut env = CREATOR.to_vec();
    env.push(("TALITA_LOCK_WAIT", "200ms"));
    let refusal = refused(
        talita(&dir, &env, &["task", "create", "--title", "Blocked"]),
        "task create",
        "conflict.lock",
        6,
    );
    // The refusal's remedy is in its message: retry once the lock is free.
    let message = refusal["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("try again"), "{refusal}");
    assert_eq!(snapshot(&dir), before, "a refused write writes nothing");

    drop(held);
    assert_eq!(create(&dir, "After the lock"), "TSK02");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn twenty_parallel_creates_give_twenty_ids_and_twenty_events() {
    let dir = project("creates");
    let results = parallel(
        &dir,
        20,
        |_| CREATOR.to_vec(),
        |i| {
            ["task", "create", "--title", &format!("Task {i}")]
                .map(String::from)
                .to_vec()
        },
    );
    let mut ids: Vec<String> = results
        .into_iter()
        .map(|result| {
            applied(result, "task create")["data"]["id"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    ids.sort();
    let expected: Vec<String> = (1..=20).map(|n| format!("TSK{n:02}")).collect();
    assert_eq!(ids, expected);
    let mut stored: Vec<String> = store(&dir)
        .list()
        .expect("the tasks")
        .into_iter()
        .map(|task| task.id)
        .collect();
    stored.sort();
    assert_eq!(stored, expected);
    assert!(store(&dir).duplicate_ids().expect("ids").is_empty());
    assert_eq!(count(&kinds(&dir), "created"), 20);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ten_parallel_notes_on_one_task_lose_no_note_and_no_event() {
    let dir = project("notes");
    let id = create(&dir, "Noted");
    let revision = store(&dir).load(&id).expect("the task").revision;

    let results = parallel(
        &dir,
        10,
        |_| CREATOR.to_vec(),
        |i| {
            ["note", "add", "TSK01", "--body", &format!("note {i}")]
                .map(String::from)
                .to_vec()
        },
    );
    for result in results {
        applied(result, "note add");
    }

    let task = store(&dir).load(&id).expect("the task");
    let mut bodies: Vec<String> = task.notes.iter().map(|n| n.body.clone()).collect();
    bodies.sort();
    let mut expected: Vec<String> = (0..10).map(|i| format!("note {i}")).collect();
    expected.sort();
    assert_eq!(bodies, expected);
    let mut note_ids: Vec<&str> = task.notes.iter().map(|n| n.id.as_str()).collect();
    note_ids.sort();
    note_ids.dedup();
    assert_eq!(note_ids.len(), 10, "note ids are unique");
    assert_eq!(task.revision, revision + 10);
    assert_eq!(count(&kinds(&dir), "commented"), 10);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_claim_race_between_two_runners_has_exactly_one_winner() {
    let dir = project("race");
    let id = ready(&dir, "Contested");
    let results = parallel(
        &dir,
        2,
        |i| {
            if i == 0 {
                RUNNER.to_vec()
            } else {
                RUNNER2.to_vec()
            }
        },
        |_| ["claim", "take", &id].map(String::from).to_vec(),
    );
    let (wins, losses): (Vec<_>, Vec<_>) =
        results.into_iter().partition(|(_, status)| *status == 0);
    assert_eq!(wins.len(), 1, "{wins:?} {losses:?}");
    let winner = applied(wins.into_iter().next().unwrap(), "claim take");
    let by = winner["data"]["claim"]["by"]
        .as_str()
        .expect("the holder")
        .to_string();
    let refusal = refused(
        losses.into_iter().next().unwrap(),
        "claim take",
        "claim.held",
        4,
    );
    assert!(
        refusal["error"]["message"].as_str().unwrap().contains(&by),
        "{refusal}"
    );
    assert_eq!(
        store(&dir)
            .load(&id)
            .expect("the task")
            .claim
            .expect("a claim")
            .by,
        by
    );
    assert_eq!(count(&kinds(&dir), "claimed"), 1);
    let _ = fs::remove_dir_all(&dir);
}
