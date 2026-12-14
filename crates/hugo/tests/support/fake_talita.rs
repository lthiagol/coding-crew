#![allow(dead_code)]
//! A scripted talita for the renders: hugo asks talita for the queue when no
//! run is live, so a render must not depend on the talita a machine has.
//!
//! The script answers `task list` with `task-list.json` and `run show` with
//! `run-show.json` from its own folder; a verb with no file is refused.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const SCRIPT: &str = r#"#!/bin/sh
# talita --project <root> <noun> <verb> [<id>]
here=$(dirname "$0")
file="$here/$3-$4.json"
if [ -n "${5:-}" ] && [ -f "$here/$3-$4-$5.json" ]; then file="$here/$3-$4-$5.json"; fi
if [ -f "$file" ]; then cat "$file"; exit 0; fi
echo "{\"ok\":false,\"error\":{\"message\":\"the fake has no $3 $4\"}}"
exit 3
"#;

/// A folder holding the fake talita, whose `batch list` lists no batch and
/// which answers no other verb yet. The guard removes the folder when it
/// drops: it must live as long as the processes that run the fake.
/// Each folder is the caller's own: tests run in parallel.
pub fn folder(name: &str) -> (tempfile::TempDir, PathBuf) {
    let guard = tempfile::Builder::new()
        .prefix(&format!("hugo-fake-talita-{name}-"))
        .tempdir()
        .expect("a folder for the fake");
    let dir = guard.path().to_path_buf();
    let script = dir.join("talita");
    fs::write(&script, SCRIPT).expect("the fake talita");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("executable");
    answer(&dir, "batch-list", NO_BATCHES);
    (guard, dir)
}

/// A fake whose `task list` lists no task and whose `run show` calls the
/// record live: a render then draws the record as it reads.
pub fn quiet(name: &str) -> (tempfile::TempDir, PathBuf) {
    let (guard, dir) = folder(name);
    answer(&dir, "task-list", r#"{"ok":true,"data":{"tasks":[]}}"#);
    answer(&dir, "run-show", r#"{"ok":true,"data":{"stale":false}}"#);
    (guard, dir)
}

/// A fake whose `task list` answers `list` and whose `run show` calls the
/// record live, so a render draws the queue's titles from `list`.
pub fn listed(name: &str, list: &str) -> (tempfile::TempDir, PathBuf) {
    let (guard, dir) = folder(name);
    answer(&dir, "task-list", list);
    answer(&dir, "run-show", r#"{"ok":true,"data":{"stale":false}}"#);
    (guard, dir)
}

/// talita's `task list` for the mock queue: each task with its mock-data
/// title, as the queue's rows read it.
pub const MOCK_LIST: &str = r#"{"ok":true,"data":{"tasks":[
  {"id":"TSK22","title":"The terminal column table is generated from its rules","status":"done","claimable":false},
  {"id":"TSK25","title":"The settings announcement names its hidden groups","status":"done","claimable":false},
  {"id":"TSK14","title":"The Needs you row cuts on a grapheme boundary","status":"code-review","claimable":false},
  {"id":"TSK29","title":"The fixtures keep their gates","status":"approved","claimable":true},
  {"id":"TSK07","title":"The review nests under its round","status":"approved","claimable":false},
  {"id":"TSK31","title":"The review state says a task awaits its first round","status":"code-review","claimable":false}
]}}"#;

/// talita's `batch list` with no batch.
pub const NO_BATCHES: &str = r#"{"ok":true,"data":{"batches":[],"unreadable":[]}}"#;

/// talita's `batch list` with a ready batch and a draft one, and the task
/// list that holds their members and one loose task.
pub const BATCH_LIST: &str = r#"{"ok":true,"data":{"batches":[
  {"id":"BAT01","title":"The Batches tab","status":"ready","done":0,"total":3,"tasks":["TSK41","TSK42","TSK43"]},
  {"id":"BAT02","title":"The batch queue row","status":"draft","done":0,"total":2,"tasks":["TSK44","TSK45"]}
],"unreadable":[]}}"#;

/// The task list beside [`BATCH_LIST`].
pub const BATCH_TASKS: &str = r#"{"ok":true,"data":{"tasks":[
  {"id":"TSK41","title":"First member","status":"approved","claimable":true},
  {"id":"TSK42","title":"Second member","status":"approved","claimable":false,"depends_on":["TSK41"]},
  {"id":"TSK43","title":"Third member","status":"approved","claimable":true},
  {"id":"TSK44","title":"Draft member","status":"draft","claimable":false},
  {"id":"TSK45","title":"Draft member two","status":"draft","claimable":false},
  {"id":"TSK29","title":"The fixtures keep their gates","status":"approved","claimable":true}
]}}"#;

/// Give the fake its answer to a verb.
pub fn answer(dir: &Path, verb: &str, reply: &str) {
    fs::write(dir.join(format!("{verb}.json")), reply).expect("the fake's answer");
}

/// PATH with the fake's folder first.
pub fn path(dir: &Path) -> std::ffi::OsString {
    let mut paths = vec![dir.to_path_buf()];
    if let Some(rest) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&rest));
    }
    std::env::join_paths(paths).expect("a PATH")
}

/// talita's `journal show` for a 2-agent crew: the orchestrator's own session
/// and the builder it dispatched carry the run tag `k3f9ds`, while the reviewer
/// the orchestrator acts under keeps none — its own tail is not a run.
pub const ACTING_JOURNAL: &str = r#"{"ok":true,"data":{"events":[
  {"at":"2026-12-12T20:29:00Z","kind":"claimed","task":"TSK04","by":"orchestrator",
   "harness":"claude","model":"claude-opus-5-5",
   "session":"ses-orchestrator-orchestrator-abc1dek3f9ds","native":"2f0c1111-2222-4333-8444-555566667777"},
  {"at":"2026-12-12T20:29:42Z","kind":"claimed","task":"TSK04","by":"builder",
   "harness":"opencode","model":"opencode-go/deepseek-v4.1-flash",
   "session":"ses-builder-k3f9ds-b-tsk04-0-abcdefghijkl","native":"ses_alpha"},
  {"at":"2026-12-12T21:02:00Z","kind":"round_filed","task":"TSK04","by":"reviewer",
   "harness":"claude","model":"claude-opus-5-5",
   "session":"ses-reviewer-orchestrator-q7m2x9k4vnzb","native":"9b8c7d6e-2222-4333-8444-555566667777"},
  {"at":"2026-12-11T09:00:00Z","kind":"claimed","task":"TSK09","by":"reviewer",
   "harness":"claude","model":"claude-opus-5-5",
   "session":"ses-reviewer-m92c1e-r-zyxwvutsrqpo","native":"m92c1e11-2222-4333-8444-555566667777"}
]}}"#;

/// The task the 2-agent crew's review wrote: its record names the run's
/// builder, so the reviewer the orchestrator acts under joins that run, and
/// the orchestrator's own session names no task here.
pub const ACTING_TASK: &str = r#"{"ok":true,"data":{"task":{"id":"TSK04","sessions":{
  "ses-builder-k3f9ds-b-tsk04-0-abcdefghijkl":{"actor":"k3f9ds-b-tsk04-0","role":"builder",
    "harness":"opencode","model":"opencode-go/deepseek-v4.1-flash","native":"ses_alpha"},
  "ses-reviewer-orchestrator-q7m2x9k4vnzb":{"actor":"orchestrator","role":"reviewer",
    "harness":"claude","model":"claude-opus-5-5","native":"9b8c7d6e-2222-4333-8444-555566667777"}
}}}}"#;

/// talita's `journal show` for the audit's renders: two runs, the newest with
/// one agent per harness, the older with a reviewer alone. The agents carry
/// the harness session ids the audit resumes.
pub const AUDIT_JOURNAL: &str = r#"{"ok":true,"data":{"events":[
  {"at":"2026-12-12T20:29:42Z","kind":"claimed","task":"TSK15","by":"builder",
   "harness":"opencode","model":"opencode-go/deepseek-v4.1-flash",
   "session":"ses-builder-k3f9ds-b-tsk15-0-abcdefghijkl","native":"ses_alpha"},
  {"at":"2026-12-12T20:29:00Z","kind":"claimed","task":"TSK15","by":"orchestrator",
   "harness":"claude","model":"claude-opus-5-5",
   "session":"ses-orchestrator-orchestrator-abc1dek3f9ds","native":"2f0c1111-2222-4333-8444-555566667777"},
  {"at":"2026-12-12T21:02:00Z","kind":"round_filed","task":"TSK15","by":"reviewer",
   "harness":"pi","model":"minimax/MiniMax-M3",
   "session":"ses-reviewer-k3f9ds-r-mnopqrstuvwx","native":"pi-probe-1"},
  {"at":"2026-12-11T09:00:00Z","kind":"claimed","task":"TSK09","by":"reviewer",
   "harness":"claude","model":"claude-opus-5-5",
   "session":"ses-reviewer-m92c1e-r-zyxwvutsrqpo","native":"m92c1e11-2222-4333-8444-555566667777"}
]}}"#;
