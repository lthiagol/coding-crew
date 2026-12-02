//! The queue before a run exists: talita's resumable in-flight work first,
//! then the approved, claimable tasks.
//!
//! hugo never reads task files. With no live run it asks talita, as a
//! subprocess under the bounded runner, and draws the answer as a record
//! that does not run: a queue, no crew. The in-flight work is hugo's to
//! queue: a stopped run's holds do not narrow it, and the skill is handed
//! the tasks in the prompt rather than finding them itself.

use std::path::Path;
use std::time::Duration;

use coding_crew_core::bounded;
use coding_crew_core::runtime::{Budget, QueueItem, Runtime, Stamp};
use coding_crew_core::{Claim, Status};
use serde_json::Value;

/// The command talita is run as, found on PATH.
pub const TALITA: &str = "talita";

/// How long a talita call may take before it is killed and reported.
const BOUND: Duration = Duration::from_secs(3);

/// The stamp's why on a queue talita listed: no run is open.
pub const NO_RUN: &str = "no run is open; the queue is talita's";

/// The stamp's why on a record talita calls stale.
pub const STALE: &str = "the run's record is stale";

/// The call the queue is read with, as the pane names it when it fails.
pub const LIST_CALL: &str = "talita task list";

/// Run talita on the project at `root` and read its envelope's `data`. A
/// call that cannot run, runs past the bound, or answers `ok: false` is an
/// error in talita's own words.
fn ask(program: &str, root: &Path, verb: &[&str]) -> Result<Value, String> {
    let mut args = vec!["--project".to_string(), root.display().to_string()];
    args.extend(verb.iter().map(|word| (*word).to_string()));
    let answer = bounded::run(program, &args, BOUND).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => format!("{program} is not on PATH"),
        _ => error.to_string(),
    })?;
    let envelope: Value = serde_json::from_slice(&answer.stdout).map_err(|_| {
        let said = String::from_utf8_lossy(&answer.stderr).trim().to_string();
        if said.is_empty() {
            format!("{program} answered no JSON ({})", answer.status)
        } else {
            said
        }
    })?;
    if envelope["ok"].as_bool() == Some(true) {
        return Ok(envelope["data"].clone());
    }
    Err(envelope["error"]["message"].as_str().map_or_else(
        || format!("{program} failed ({})", answer.status),
        str::to_string,
    ))
}

/// The queue talita answers with, in order: the resumable in-flight tasks
/// first, then the approved, claimable ones, each set in talita's order (by
/// number).
///
/// Resumable in-flight work is a task `executing` with no live claim, or one
/// in `code-review` or `remediating`, carrying no blocking overlay. hugo
/// queues it and hands it to the run; a live claim is another agent's work,
/// and an overlay is the human's decision not to run it.
pub fn queue(program: &str, root: &Path, now: &str) -> Result<Vec<QueueItem>, String> {
    let data = ask(program, root, &["task", "list"])?;
    let tasks = data["tasks"]
        .as_array()
        .ok_or_else(|| format!("{LIST_CALL} answered no tasks"))?;
    let mut in_flight = Vec::new();
    let mut approved = Vec::new();
    for task in tasks {
        let Some(id) = task["id"].as_str() else {
            continue;
        };
        match status_of(task) {
            Some(status) if resumable(task, status, now) => in_flight.push(item(id, status)),
            Some(Status::Approved) if task["claimable"].as_bool() == Some(true) => {
                approved.push(item(id, Status::Approved));
            }
            _ => {}
        }
    }
    in_flight.extend(approved);
    Ok(in_flight)
}

/// A queue item hugo offers the run. Both sets are offered: the approved work
/// to claim, the in-flight work to resume, so the pane picks it and the
/// prompt hands it over.
fn item(id: &str, status: Status) -> QueueItem {
    QueueItem {
        id: id.to_string(),
        status,
        claimable: true,
        overlays: Default::default(),
        extra: Default::default(),
    }
}

/// The status talita's list names, when it is one the queue acts on.
fn status_of(task: &Value) -> Option<Status> {
    match task["status"].as_str()? {
        "approved" => Some(Status::Approved),
        "executing" => Some(Status::Executing),
        "code-review" => Some(Status::CodeReview),
        "remediating" => Some(Status::Remediating),
        _ => None,
    }
}

/// Whether a task in `status` is resumable in-flight work (W19, W20, W21).
fn resumable(task: &Value, status: Status, now: &str) -> bool {
    let in_flight = match status {
        Status::Executing => !holds_a_live_claim(task, now),
        Status::CodeReview | Status::Remediating => true,
        _ => return false,
    };
    in_flight && !carries_overlay(task)
}

/// Whether a task carries a blocking overlay: blocked, deferred or cancelled.
fn carries_overlay(task: &Value) -> bool {
    task["overlays"]
        .as_object()
        .is_some_and(|overlays| overlays.values().any(|overlay| !overlay.is_null()))
}

/// Whether the task holds a claim whose lease has not passed. A claim talita
/// writes is readable; one that is not is treated as live, so a task is not
/// resumed under another agent.
fn holds_a_live_claim(task: &Value, now: &str) -> bool {
    let claim = &task["claim"];
    if claim.is_null() {
        return false;
    }
    match serde_json::from_value::<Claim>(claim.clone()) {
        Ok(claim) => !claim.lease_expired(now),
        Err(_) => true,
    }
}

/// Whether talita calls the project's record stale (ADR 0018). `None` when
/// talita cannot say: the record then stands as it reads.
pub fn stale(program: &str, root: &Path) -> Option<bool> {
    ask(program, root, &["run", "show"]).ok()?["stale"].as_bool()
}

/// A record that does not run, holding talita's queue and no crew.
pub fn queue_record(queue: Vec<QueueItem>) -> Runtime {
    Runtime {
        schema_version: None,
        started_at: String::new(),
        updated_at: None,
        crew: Vec::new(),
        queue,
        round: None,
        budget: Budget::default(),
        findings: 0,
        severities: None,
        stamp: Stamp {
            runs: false,
            why: Some(NO_RUN.to_string()),
        },
        extra: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    /// A scripted talita: prints `reply` and exits `code`.
    fn fake(name: &str, reply: &str, code: i32) -> (PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("hugo-tasks-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a scratch folder");
        let script = dir.join("talita");
        fs::write(
            &script,
            format!("#!/bin/sh\ncat <<'EOF'\n{reply}\nEOF\nexit {code}\n"),
        )
        .expect("the script");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("executable");
        (dir.clone(), script.display().to_string())
    }

    const NOW: &str = "2026-12-01T15:00:00Z";

    #[test]
    fn the_queue_is_the_approved_claimable_tasks_in_talitas_order() {
        let reply = r#"{"ok":true,"data":{"tasks":[
            {"id":"TSK01","status":"approved","claimable":true},
            {"id":"TSK02","status":"draft","claimable":false},
            {"id":"TSK03","status":"approved","claimable":false},
            {"id":"TSK10","status":"approved","claimable":true}]}}"#;
        let (dir, program) = fake("list", reply, 0);
        let queue = queue(&program, &dir, NOW).expect("a queue");
        let ids: Vec<&str> = queue.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["TSK01", "TSK10"]);
        let record = queue_record(queue);
        assert!(!record.stamp.runs);
        assert_eq!(record.claimable().count(), 2);
    }

    #[test]
    fn resumable_in_flight_work_is_queued_first_then_the_approved_ones() {
        // TSK04, TSK05 and TSK06 are the three resumable states; TSK11 is
        // executing with a lease that has passed, so it is a takeover. TSK08
        // holds a live claim and stays with its agent; TSK09 and TSK10 carry a
        // blocking overlay and stay where the human put them. TSK07 is the
        // approved, claimable one, queued after all the in-flight work.
        let reply = r#"{"ok":true,"data":{"tasks":[
            {"id":"TSK04","status":"remediating","overlays":{},"claimable":false},
            {"id":"TSK05","status":"code-review","overlays":{},"claimable":false},
            {"id":"TSK06","status":"executing","overlays":{},"claimable":false},
            {"id":"TSK07","status":"approved","overlays":{},"claimable":true},
            {"id":"TSK08","status":"executing","overlays":{},"claimable":false,
             "claim":{"by":"b1","at":"2026-12-01T14:00:00Z","lease_expires_at":"2026-12-01T18:00:00Z"}},
            {"id":"TSK09","status":"remediating","overlays":{"blocked":{"reason":"a dialog"}},"claimable":false},
            {"id":"TSK10","status":"code-review","overlays":{"deferred":{"reason":"later"}},"claimable":false},
            {"id":"TSK11","status":"executing","overlays":{},"claimable":false,
             "claim":{"by":"b2","at":"2026-12-01T10:00:00Z","lease_expires_at":"2026-12-01T12:00:00Z"}}]}}"#;
        let (dir, program) = fake("resumable", reply, 0);
        let queue = queue(&program, &dir, NOW).expect("a queue");
        let rows: Vec<(&str, Status)> = queue
            .iter()
            .map(|item| (item.id.as_str(), item.status))
            .collect();
        assert_eq!(
            rows,
            [
                ("TSK04", Status::Remediating),
                ("TSK05", Status::CodeReview),
                ("TSK06", Status::Executing),
                ("TSK11", Status::Executing),
                ("TSK07", Status::Approved),
            ]
        );
        assert!(queue.iter().all(|item| item.claimable));
    }

    #[test]
    fn a_cancelled_in_flight_task_is_not_resumed() {
        let reply = r#"{"ok":true,"data":{"tasks":[
            {"id":"TSK04","status":"remediating","overlays":{"cancelled":{"reason":"stop"}},"claimable":false}]}}"#;
        let (dir, program) = fake("cancelled", reply, 0);
        assert_eq!(queue(&program, &dir, NOW), Ok(Vec::new()));
    }

    #[test]
    fn a_refusal_is_talitas_message() {
        let reply = r#"{"ok":false,"error":{"code":"project.not_found","message":"/x holds no coding-crew folder"}}"#;
        let (dir, program) = fake("refused", reply, 3);
        assert_eq!(
            queue(&program, &dir, NOW),
            Err("/x holds no coding-crew folder".to_string())
        );
    }

    #[test]
    fn a_missing_talita_says_it_is_not_on_path() {
        let error = queue("/nonexistent/talita", Path::new("/"), NOW).expect_err("no talita");
        assert!(error.contains("not on PATH"), "{error}");
    }

    #[test]
    fn stale_reads_run_show() {
        let (dir, program) = fake("stale", r#"{"ok":true,"data":{"stale":true}}"#, 0);
        assert_eq!(stale(&program, &dir), Some(true));
        let (dir, program) = fake(
            "absent",
            r#"{"ok":false,"error":{"message":"no record"}}"#,
            3,
        );
        assert_eq!(stale(&program, &dir), None);
    }
}
