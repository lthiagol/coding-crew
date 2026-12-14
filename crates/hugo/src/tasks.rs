//! The queue before a run exists: talita's resumable in-flight work first,
//! then the approved, claimable tasks, and the approved tasks that wait on
//! earlier queued ones.
//!
//! hugo never reads task files. With no live run it asks talita, as a
//! subprocess under the bounded runner, and draws the answer as a record
//! that does not run: a queue, no crew. The in-flight work is hugo's to
//! queue: a stopped run's holds do not narrow it, and the skill is handed
//! the tasks in the prompt rather than finding them itself.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use coding_crew_core::bounded;
use coding_crew_core::runtime::{Budget, QueueItem, Runtime, Stamp};
use coding_crew_core::task::{Priority, by_urgency};
use coding_crew_core::{Claim, Overlays, Status};
use serde_json::Value;

/// The command talita is run as, found on PATH.
pub const TALITA: &str = "talita";

/// How long a talita call may take before it is killed and reported.
const BOUND: Duration = Duration::from_secs(3);

/// The stamp's why on a queue talita listed: no run is open.
pub const NO_RUN: &str = "no run is open";

/// The stamp's why on a record talita calls stale.
pub const STALE: &str = "the run's record is stale";

/// The call the queue is read with, as the pane names it when it fails.
pub const LIST_CALL: &str = "talita task list";

/// The call the batches are read with, as the note row names it when it fails.
pub const BATCH_CALL: &str = "talita batch list";

/// An open batch as talita's `batch list` names it: what its one queue row
/// draws (id, title, derived status, count) and the members it hides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRow {
    pub id: String,
    pub title: String,
    pub status: String,
    pub done: u64,
    pub total: u64,
    pub tasks: Vec<String>,
}

impl BatchRow {
    /// Whether the batch is picked: `ready`, or `running` with no live run.
    /// A `draft` or `stuck` batch takes no mark.
    pub fn pickable(&self) -> bool {
        matches!(self.status.as_str(), "ready" | "running")
    }
}

/// Run talita on the project at `root` and read its envelope's `data`. A
/// call that cannot run, runs past the bound, or answers `ok: false` is an
/// error in talita's own words.
pub(crate) fn ask(program: &str, root: &Path, verb: &[&str]) -> Result<Value, String> {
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

/// talita's task list: every task, with its title and its status.
pub fn list(program: &str, root: &Path) -> Result<Value, String> {
    ask(program, root, &["task", "list"])
}

/// talita's batch list: every batch, with its derived status and count.
pub fn batch_list(program: &str, root: &Path) -> Result<Value, String> {
    ask(program, root, &["batch", "list"])
}

/// The open batches (`draft`, `ready`, `running`, `stuck`) of talita's batch
/// list, in its id order.
pub fn open_batches(data: &Value) -> Vec<BatchRow> {
    batch_rows(data)
        .into_iter()
        .filter(|batch| {
            matches!(
                batch.status.as_str(),
                "draft" | "ready" | "running" | "stuck"
            )
        })
        .collect()
}

/// Every batch of talita's batch list, by id, with talita's status and count.
/// A done batch is here too: a run over several runs queues only its last
/// run's members, so its count is talita's, not the queue's.
pub fn batches_by_id(data: &Value) -> HashMap<String, BatchRow> {
    batch_rows(data)
        .into_iter()
        .map(|batch| (batch.id.clone(), batch))
        .collect()
}

/// Every batch of talita's batch list, in its id order.
fn batch_rows(data: &Value) -> Vec<BatchRow> {
    data["batches"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|batch| {
            Some(BatchRow {
                id: batch["id"].as_str()?.to_string(),
                title: batch["title"].as_str().unwrap_or_default().to_string(),
                status: batch["status"].as_str()?.to_string(),
                done: batch["done"].as_u64().unwrap_or(0),
                total: batch["total"].as_u64().unwrap_or(0),
                tasks: batch["tasks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
            })
        })
        .collect()
}

/// Each task's title, by id, as talita's list names it. A task without a
/// title is not in the map, and a row of it shows its id alone.
pub fn titles(data: &Value) -> HashMap<String, String> {
    data["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|task| {
            let id = task["id"].as_str()?;
            let title = task["title"].as_str().filter(|title| !title.is_empty())?;
            Some((id.to_string(), title.to_string()))
        })
        .collect()
}

/// Each task's unmet dependencies, by id, as talita's list names them: the
/// ids in its `depends_on` that are not `done`. A task with none is not in
/// the map. A dependency the list does not hold is unmet.
pub fn waits_on(data: &Value) -> HashMap<String, Vec<String>> {
    let tasks = data["tasks"].as_array().into_iter().flatten();
    let done: Vec<&str> = tasks
        .clone()
        .filter(|task| task["status"].as_str() == Some("done"))
        .filter_map(|task| task["id"].as_str())
        .collect();
    tasks
        .filter_map(|task| {
            let id = task["id"].as_str()?;
            let unmet: Vec<String> = task["depends_on"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|dep| !done.contains(dep))
                .map(str::to_string)
                .collect();
            (!unmet.is_empty()).then(|| (id.to_string(), unmet))
        })
        .collect()
}

/// A task's state as talita's list names it: the phase it is in and the
/// overlays that hold it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskState {
    pub status: Status,
    pub overlays: Overlays,
}

/// Every task's state, by id, as talita's list names them: the status of each
/// task and the overlays it carries.
///
/// The list is the whole of talita's tasks, not the offer: a task the list
/// does not hold is not in the map, and its row keeps what the record saved.
pub fn states(data: &Value) -> HashMap<String, TaskState> {
    data["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|task| {
            let id = task["id"].as_str()?;
            let status = status_named(task["status"].as_str()?)?;
            let overlays = serde_json::from_value(task["overlays"].clone()).unwrap_or_default();
            Some((id.to_string(), TaskState { status, overlays }))
        })
        .collect()
}

/// The status talita's list names, when it is one the model knows: every
/// phase of a task's life, `done` among them.
fn status_named(word: &str) -> Option<Status> {
    serde_json::from_value(Value::String(word.to_string())).ok()
}

/// The queue talita's list answers with, in order: the resumable in-flight
/// tasks first, then the approved, claimable ones. Each block is ordered by
/// urgency (urgent first), then by id.
///
/// An approved task talita does not call claimable is queued when it carries
/// no overlay and every unmet dependency is itself queued: it waits on them,
/// and is placed after them. A dependency outside the queue keeps it out.
///
/// Resumable in-flight work is a task `executing` with no live claim, or one
/// in `code-review` or `remediating`, carrying no blocking overlay. hugo
/// queues it and hands it to the run; a live claim is another agent's work,
/// and an overlay is the human's decision not to run it.
///
/// The open `batches` lead, one row each in id order; a member of one is
/// never its own row. A task waiting on a member of a picked batch waits on
/// queued work.
pub fn queue(data: &Value, batches: &[BatchRow], now: &str) -> Result<Vec<QueueItem>, String> {
    let tasks = data["tasks"]
        .as_array()
        .ok_or_else(|| format!("{LIST_CALL} answered no tasks"))?;
    let waits = waits_on(data);
    let mut in_flight = Vec::new();
    let mut approved = Vec::new();
    let mut waiting = Vec::new();
    for task in tasks {
        let Some(id) = task["id"].as_str() else {
            continue;
        };
        if batches
            .iter()
            .any(|batch| batch.tasks.iter().any(|member| member == id))
        {
            continue;
        }
        match status_of(task) {
            Some(status) if resumable(task, status, now) => {
                in_flight.push((id, status, priority_from(task)));
            }
            Some(Status::Approved) if task["claimable"].as_bool() == Some(true) => {
                approved.push((id, Status::Approved, priority_from(task)));
            }
            Some(Status::Approved) if waits.contains_key(id) && !carries_overlay(task) => {
                waiting.push((id, Status::Approved, priority_from(task)));
            }
            _ => {}
        }
    }
    // A waiting task joins only once each of its unmet dependencies is queued:
    // one that waits on another waiting task follows it in.
    let mut queued: Vec<&str> = in_flight.iter().chain(&approved).map(|row| row.0).collect();
    queued.extend(
        batches
            .iter()
            .filter(|batch| batch.pickable())
            .flat_map(|batch| batch.tasks.iter().map(String::as_str)),
    );
    let mut joined = true;
    while joined {
        joined = false;
        for row in &waiting {
            if !queued.contains(&row.0)
                && waits[row.0]
                    .iter()
                    .all(|dep| queued.contains(&dep.as_str()))
            {
                queued.push(row.0);
                joined = true;
            }
        }
    }
    approved.extend(waiting.into_iter().filter(|row| queued.contains(&row.0)));
    let mut ordered = Vec::new();
    for mut block in [in_flight, approved] {
        // hugo passes depth 0: see `by_urgency`.
        block.sort_by(|one, other| by_urgency((0, one.2, one.0), (0, other.2, other.0)));
        ordered.extend(block);
    }
    // The batches lead: a dependency on a member is met by its row.
    let waits: HashMap<String, Vec<String>> = waits
        .into_iter()
        .map(|(id, deps)| {
            let deps = deps
                .into_iter()
                .filter(|dep| !batches.iter().any(|batch| batch.tasks.contains(dep)))
                .collect();
            (id, deps)
        })
        .collect();
    let rows = batches.iter().map(|batch| QueueItem {
        claimable: batch.pickable(),
        ..item(&batch.id, Status::Approved)
    });
    Ok(rows
        .chain(
            after_dependencies(ordered, &waits)
                .into_iter()
                .map(|(id, status)| item(id, status)),
        )
        .collect())
}

/// The queue in its order, with each task moved after its unmet dependencies.
/// Every dependency of a queued task is queued, so each task is placed.
fn after_dependencies<'a>(
    mut rest: Vec<(&'a str, Status, Priority)>,
    waits: &HashMap<String, Vec<String>>,
) -> Vec<(&'a str, Status)> {
    let mut placed: Vec<(&str, Status)> = Vec::new();
    while !rest.is_empty() {
        let ready = rest
            .iter()
            .position(|row| {
                waits.get(row.0).is_none_or(|deps| {
                    deps.iter()
                        .all(|dep| placed.iter().any(|done| done.0 == dep))
                })
            })
            // A cycle cannot be ordered: what is left keeps its order.
            .unwrap_or(0);
        let row = rest.remove(ready);
        placed.push((row.0, row.1));
    }
    placed
}

/// A task's priority as talita's list names it. A task whose priority cannot
/// be read sorts as normal.
fn priority_from(task: &Value) -> Priority {
    serde_json::from_value(task["priority"].clone()).unwrap_or(Priority::Normal)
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
pub(crate) mod tests {
    use super::*;

    /// A scripted talita: prints `reply` and exits `code`. The folder holding
    /// it is removed when the guard drops.
    pub(crate) fn fake(name: &str, reply: &str, code: i32) -> (tempfile::TempDir, String) {
        let dir = tempfile::Builder::new()
            .prefix(&format!("hugo-tasks-{name}-"))
            .tempdir()
            .expect("a scratch folder");
        let script = dir.path().join("talita");
        write_script(
            &script,
            &format!("#!/bin/sh\ncat <<'EOF'\n{reply}\nEOF\nexit {code}\n"),
        );
        (dir, script.display().to_string())
    }

    /// Write an executable script through a short-lived `sh`, so this process
    /// never holds it open for writing: a test thread forking meanwhile would
    /// carry that handle into its child, and running the script would fail
    /// with "Text file busy".
    pub(crate) fn write_script(path: &Path, script: &str) {
        let status = std::process::Command::new("sh")
            .args([
                "-c",
                "printf '%s' \"$1\" > \"$2\" && chmod 755 \"$2\"",
                "sh",
            ])
            .arg(script)
            .arg(path)
            .status()
            .expect("sh writes the script");
        assert!(status.success(), "the script is written");
    }

    const NOW: &str = "2026-12-01T15:00:00Z";

    /// The queue as talita's list answers it at `dir`.
    fn read_queue(program: &str, dir: &Path, now: &str) -> Result<Vec<QueueItem>, String> {
        let data = list(program, dir)?;
        queue(&data, &[], now)
    }

    #[test]
    fn the_queue_is_the_approved_claimable_tasks_in_talitas_order() {
        let reply = r#"{"ok":true,"data":{"tasks":[
            {"id":"TSK01","status":"approved","claimable":true,"priority":"normal"},
            {"id":"TSK02","status":"draft","claimable":false,"priority":"normal"},
            {"id":"TSK03","status":"approved","claimable":false,"priority":"normal"},
            {"id":"TSK10","status":"approved","claimable":true,"priority":"normal"}]}}"#;
        let (dir, program) = fake("list", reply, 0);
        let queue = read_queue(&program, dir.path(), NOW).expect("a queue");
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
            {"id":"TSK04","status":"remediating","overlays":{},"claimable":false,"priority":"normal"},
            {"id":"TSK05","status":"code-review","overlays":{},"claimable":false,"priority":"normal"},
            {"id":"TSK06","status":"executing","overlays":{},"claimable":false,"priority":"normal"},
            {"id":"TSK07","status":"approved","overlays":{},"claimable":true,"priority":"normal"},
            {"id":"TSK08","status":"executing","overlays":{},"claimable":false,"priority":"normal",
             "claim":{"by":"b1","at":"2026-12-01T14:00:00Z","lease_expires_at":"2026-12-01T18:00:00Z"}},
            {"id":"TSK09","status":"remediating","overlays":{"blocked":{"reason":"a dialog"}},"claimable":false,"priority":"normal"},
            {"id":"TSK10","status":"code-review","overlays":{"deferred":{"reason":"later"}},"claimable":false,"priority":"normal"},
            {"id":"TSK11","status":"executing","overlays":{},"claimable":false,"priority":"normal",
             "claim":{"by":"b2","at":"2026-12-01T10:00:00Z","lease_expires_at":"2026-12-01T12:00:00Z"}}]}}"#;
        let (dir, program) = fake("resumable", reply, 0);
        let queue = read_queue(&program, dir.path(), NOW).expect("a queue");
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
    fn queue_priority_orders_each_block_by_urgency_with_the_in_flight_work_first() {
        // TSK03 and TSK04 are in flight, so they lead whatever their priority;
        // within a block the more urgent comes first, then the id by number.
        let reply = r#"{"ok":true,"data":{"tasks":[
            {"id":"TSK01","status":"approved","claimable":true,"priority":"normal"},
            {"id":"TSK02","status":"approved","claimable":true,"priority":"urgent"},
            {"id":"TSK03","status":"executing","overlays":{},"claimable":false,"priority":"low"},
            {"id":"TSK04","status":"code-review","overlays":{},"claimable":false,"priority":"high"},
            {"id":"TSK05","status":"approved","claimable":true,"priority":"low"},
            {"id":"TSK9","status":"approved","claimable":true,"priority":"normal"},
            {"id":"TSK10","status":"approved","claimable":true,"priority":"normal"}]}}"#;
        let (dir, program) = fake("priority", reply, 0);
        let queue = read_queue(&program, dir.path(), NOW).expect("a queue");
        let ids: Vec<&str> = queue.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(
            ids,
            ["TSK04", "TSK03", "TSK02", "TSK01", "TSK9", "TSK10", "TSK05"]
        );
    }

    #[test]
    fn queue_priority_sorts_a_task_whose_priority_cannot_be_read_as_normal() {
        // TSK01 carries no priority and TSK02's is not a word talita names:
        // both sort as normal, between the high TSK03 and the low TSK04.
        let reply = r#"{"ok":true,"data":{"tasks":[
            {"id":"TSK01","status":"approved","claimable":true},
            {"id":"TSK02","status":"approved","claimable":true,"priority":"soon"},
            {"id":"TSK03","status":"approved","claimable":true,"priority":"high"},
            {"id":"TSK04","status":"approved","claimable":true,"priority":"low"}]}}"#;
        let (dir, program) = fake("no-priority", reply, 0);
        let queue = read_queue(&program, dir.path(), NOW).expect("a queue");
        let ids: Vec<&str> = queue.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["TSK03", "TSK01", "TSK02", "TSK04"]);
    }

    #[test]
    fn queue_a_task_waiting_on_queued_ones_joins_after_them_and_one_waiting_outside_stays_out() {
        // TSK21 waits on TSK20 and is urgent: it is queued after TSK20 all the
        // same. TSK22 waits on TSK21, so it follows it in. TSK23's dependency
        // TSK99 is not queued: it stays out. TSK24's dependency is done, so
        // talita's claimable word alone decides it. TSK25 is blocked.
        let reply = r#"{"ok":true,"data":{"tasks":[
            {"id":"TSK01","status":"done","claimable":false},
            {"id":"TSK20","status":"approved","claimable":true,"priority":"normal","depends_on":["TSK01"]},
            {"id":"TSK21","status":"approved","claimable":false,"priority":"urgent","depends_on":["TSK20","TSK01"]},
            {"id":"TSK22","status":"approved","claimable":false,"priority":"urgent","depends_on":["TSK21"]},
            {"id":"TSK23","status":"approved","claimable":false,"priority":"normal","depends_on":["TSK99"]},
            {"id":"TSK99","status":"draft","claimable":false},
            {"id":"TSK25","status":"approved","claimable":false,"overlays":{"blocked":{"reason":"x"}},"depends_on":["TSK20"]}]}}"#;
        let (dir, program) = fake("waits", reply, 0);
        let queue = read_queue(&program, dir.path(), NOW).expect("a queue");
        let ids: Vec<&str> = queue.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["TSK20", "TSK21", "TSK22"]);
        let data = list(&program, dir.path()).expect("the list");
        let waits = waits_on(&data);
        assert_eq!(waits["TSK21"], ["TSK20"]);
        assert_eq!(waits["TSK23"], ["TSK99"]);
        assert!(!waits.contains_key("TSK20"));
    }

    #[test]
    fn open_batches_lead_the_queue_and_hide_their_members() {
        let tasks: Value = serde_json::from_str(
            r#"{"tasks":[
            {"id":"TSK41","status":"approved","claimable":true},
            {"id":"TSK42","status":"approved","claimable":false,"depends_on":["TSK41"]},
            {"id":"TSK44","status":"draft","claimable":false},
            {"id":"TSK29","status":"approved","claimable":false,"depends_on":["TSK42"]},
            {"id":"TSK30","status":"approved","claimable":true}]}"#,
        )
        .expect("a list");
        let batches: Value = serde_json::from_str(
            r#"{"batches":[
            {"id":"BAT01","title":"one","status":"ready","done":0,"total":2,"tasks":["TSK41","TSK42"]},
            {"id":"BAT02","title":"two","status":"draft","done":0,"total":1,"tasks":["TSK44"]},
            {"id":"BAT03","title":"three","status":"done","done":1,"total":1,"tasks":["TSK01"]},
            {"id":"BAT04","title":"four","status":"stuck","done":0,"total":1,"tasks":["TSK45"]}]}"#,
        )
        .expect("a batch list");
        let open = open_batches(&batches);
        let ids: Vec<&str> = open.iter().map(|batch| batch.id.as_str()).collect();
        assert_eq!(ids, ["BAT01", "BAT02", "BAT04"], "a done batch is not open");
        let queue = queue(&tasks, &open, NOW).expect("a queue");
        let rows: Vec<(&str, bool)> = queue
            .iter()
            .map(|item| (item.id.as_str(), item.claimable))
            .collect();
        // TSK29 waits on a member of a picked batch, which leads: it is queued
        // in its place by id.
        assert_eq!(
            rows,
            [
                ("BAT01", true),
                ("BAT02", false),
                ("BAT04", false),
                ("TSK29", true),
                ("TSK30", true),
            ]
        );
    }

    #[test]
    fn batches_by_id_keeps_a_done_batch_with_talitas_count() {
        let batches: Value = serde_json::from_str(
            r#"{"batches":[
            {"id":"BAT02","title":"two","status":"done","done":10,"total":10,"tasks":["TSK01"]},
            {"id":"BAT03","title":"three","status":"ready","done":0,"total":1,"tasks":["TSK02"]}]}"#,
        )
        .expect("a batch list");
        let by_id = batches_by_id(&batches);
        assert_eq!(by_id["BAT02"].status, "done");
        assert_eq!((by_id["BAT02"].done, by_id["BAT02"].total), (10, 10));
        assert_eq!(by_id.len(), 2);
    }

    #[test]
    fn a_cancelled_in_flight_task_is_not_resumed() {
        let reply = r#"{"ok":true,"data":{"tasks":[
            {"id":"TSK04","status":"remediating","overlays":{"cancelled":{"reason":"stop"}},"claimable":false}]}}"#;
        let (dir, program) = fake("cancelled", reply, 0);
        assert_eq!(read_queue(&program, dir.path(), NOW), Ok(Vec::new()));
    }

    #[test]
    fn a_refusal_is_talitas_message() {
        let reply = r#"{"ok":false,"error":{"code":"project.not_found","message":"/x holds no coding-crew folder"}}"#;
        let (dir, program) = fake("refused", reply, 3);
        assert_eq!(
            read_queue(&program, dir.path(), NOW),
            Err("/x holds no coding-crew folder".to_string())
        );
    }

    #[test]
    fn a_missing_talita_says_it_is_not_on_path() {
        let error = read_queue("/nonexistent/talita", Path::new("/"), NOW).expect_err("no talita");
        assert!(error.contains("not on PATH"), "{error}");
    }

    #[test]
    fn titles_are_the_task_lists_titles_by_id() {
        let reply = r#"{"ok":true,"data":{"tasks":[
            {"id":"TSK01","title":"first","status":"approved","claimable":true},
            {"id":"TSK02","title":"","status":"draft","claimable":false},
            {"id":"TSK03","status":"done","claimable":false}]}}"#;
        let (dir, program) = fake("titles", reply, 0);
        let data = list(&program, dir.path()).expect("the list");
        let map = titles(&data);
        assert_eq!(map.len(), 1, "{map:?}");
        assert_eq!(map["TSK01"], "first");
    }

    #[test]
    fn states_are_the_task_lists_status_and_overlays_by_id() {
        // Every task the list names is in the map, with its status and its
        // overlays: the done one and the blocked one. A task whose status is
        // not one the model knows is not in it.
        let reply = r#"{"ok":true,"data":{"tasks":[
            {"id":"TSK01","title":"first","status":"done","claimable":false,"overlays":{}},
            {"id":"TSK02","title":"second","status":"approved","claimable":false,
             "overlays":{"blocked":{"reason":"a dialog"}}},
            {"id":"TSK03","title":"third","status":"nowhere","claimable":false}]}}"#;
        let (dir, program) = fake("states", reply, 0);
        let data = list(&program, dir.path()).expect("the list");
        let states = states(&data);
        assert_eq!(states.len(), 2, "{states:?}");
        assert_eq!(states["TSK01"].status, Status::Done);
        assert!(states["TSK01"].overlays.blocked.is_none());
        assert_eq!(states["TSK02"].status, Status::Approved);
        assert!(states["TSK02"].overlays.blocked.is_some());
    }

    #[test]
    fn stale_reads_run_show() {
        let (dir, program) = fake("stale", r#"{"ok":true,"data":{"stale":true}}"#, 0);
        assert_eq!(stale(&program, dir.path()), Some(true));
        let (dir, program) = fake(
            "absent",
            r#"{"ok":false,"error":{"message":"no record"}}"#,
            3,
        );
        assert_eq!(stale(&program, dir.path()), None);
    }
}
