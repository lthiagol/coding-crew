//! The queue before a run exists: talita's approved, claimable tasks.
//!
//! hugo never reads task files. With no live run it asks talita, as a
//! subprocess under the bounded runner, and draws the answer as a record
//! that does not run: a queue, no crew.

use std::path::Path;
use std::time::Duration;

use coding_crew_core::Status;
use coding_crew_core::bounded;
use coding_crew_core::runtime::{Budget, QueueItem, Runtime, Stamp};
use serde_json::Value;

/// The command talita is run as, found on PATH.
pub const TALITA: &str = "talita";

/// How long a talita call may take before it is killed and reported.
const BOUND: Duration = Duration::from_secs(3);

/// The stamp's why on a queue talita listed: no run is open.
pub const NO_RUN: &str = "no run is open; the queue is talita's approved tasks";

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

/// The approved, claimable tasks, in talita's order (by number).
pub fn approved(program: &str, root: &Path) -> Result<Vec<QueueItem>, String> {
    let data = ask(program, root, &["task", "list"])?;
    let tasks = data["tasks"]
        .as_array()
        .ok_or_else(|| format!("{LIST_CALL} answered no tasks"))?;
    Ok(tasks
        .iter()
        .filter(|task| task["status"].as_str() == Some("approved"))
        .filter(|task| task["claimable"].as_bool() == Some(true))
        .filter_map(|task| task["id"].as_str())
        .map(|id| QueueItem {
            id: id.to_string(),
            status: Status::Approved,
            claimable: true,
            extra: Default::default(),
        })
        .collect())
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

    #[test]
    fn the_queue_is_the_approved_claimable_tasks_in_talitas_order() {
        let reply = r#"{"ok":true,"data":{"tasks":[
            {"id":"TSK01","status":"approved","claimable":true},
            {"id":"TSK02","status":"draft","claimable":false},
            {"id":"TSK03","status":"approved","claimable":false},
            {"id":"TSK10","status":"approved","claimable":true}]}}"#;
        let (dir, program) = fake("list", reply, 0);
        let queue = approved(&program, &dir).expect("a queue");
        let ids: Vec<&str> = queue.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["TSK01", "TSK10"]);
        let record = queue_record(queue);
        assert!(!record.stamp.runs);
        assert_eq!(record.claimable().count(), 2);
    }

    #[test]
    fn a_refusal_is_talitas_message() {
        let reply = r#"{"ok":false,"error":{"code":"project.not_found","message":"/x holds no coding-crew folder"}}"#;
        let (dir, program) = fake("refused", reply, 3);
        assert_eq!(
            approved(&program, &dir),
            Err("/x holds no coding-crew folder".to_string())
        );
    }

    #[test]
    fn a_missing_talita_says_it_is_not_on_path() {
        let error = approved("/nonexistent/talita", Path::new("/")).expect_err("no talita");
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
