//! Batches: an ordered package of tasks, run as one (TM § 10a, ADR 0024).
//!
//! The record, its derived status and the rules a batch write is checked
//! against. talita calls the checks; raul and hugo read the status.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::lifecycle::{Overlay, Status};
use crate::store::{ProjectLock, Store, StoreError, by_number, file_id, json_text, write_atomic};
use crate::task::{Task, slugify};

/// Schema version written into every batch file.
pub const BATCH_SCHEMA_VERSION: u32 = 1;

/// The folder beside `work/` that holds the batch files.
pub const BATCHES_DIR: &str = "batches";

/// The tasks a check reads, by id.
pub type Tasks = BTreeMap<String, Task>;

/// The batches folder of a project, from its work folder.
pub fn batches_path(work: &Path) -> PathBuf {
    work.parent().unwrap_or(work).join(BATCHES_DIR)
}

/// An ordered list of task ids with an id and a title (TM § 10a.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Batch {
    #[serde(
        default = "default_batch_schema_version",
        deserialize_with = "lenient_schema_version"
    )]
    pub schema_version: u32,
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub slug: String,
    /// Task ids, in run order; each once.
    #[serde(default)]
    pub tasks: Vec<String>,
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub updated: String,
    #[serde(default)]
    pub overlays: BatchOverlays,
    /// Fields this version does not know, carried through a save.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// A batch's overlays: `cancelled` is the only one it takes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchOverlays {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<Overlay>,
    /// Fields this version does not know, carried through a save.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

fn default_batch_schema_version() -> u32 {
    BATCH_SCHEMA_VERSION
}

/// A `null` version reads as the current one, as an absent field does.
fn lenient_schema_version<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    Ok(crate::lenient_optional_schema_version(d)?.unwrap_or(BATCH_SCHEMA_VERSION))
}

/// A batch's status, derived and never stored (TM § 10a.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BatchStatus {
    Cancelled,
    Done,
    Running,
    Stuck,
    Draft,
    Ready,
}

impl BatchStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            BatchStatus::Cancelled => "cancelled",
            BatchStatus::Done => "done",
            BatchStatus::Running => "running",
            BatchStatus::Stuck => "stuck",
            BatchStatus::Draft => "draft",
            BatchStatus::Ready => "ready",
        }
    }

    /// Neither done nor cancelled: its members are held by it (§ 10a.3).
    pub fn is_open(&self) -> bool {
        !matches!(self, BatchStatus::Done | BatchStatus::Cancelled)
    }
}

impl Batch {
    /// A new batch with no member.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        let title = title.into();
        let now = crate::now_rfc3339();
        Self {
            schema_version: BATCH_SCHEMA_VERSION,
            id: id.into(),
            slug: slugify(&title),
            title,
            tasks: Vec::new(),
            created: now.clone(),
            updated: now,
            overlays: BatchOverlays::default(),
            extra: crate::Extra::new(),
        }
    }

    /// Whether the file names a schema version newer than this code knows.
    pub fn is_newer(&self) -> bool {
        self.schema_version > BATCH_SCHEMA_VERSION
    }

    /// The file name: `<id>-<slug>.json`.
    pub fn file_name(&self) -> String {
        format!("{}-{}.json", self.id, self.slug)
    }

    /// Whether the batch holds a task.
    pub fn holds(&self, task: &str) -> bool {
        self.tasks.iter().any(|id| id == task)
    }

    /// The members that are `done`: the `n` of `n of m done`.
    pub fn done_count(&self, tasks: &Tasks) -> usize {
        self.tasks
            .iter()
            .filter(|id| tasks.get(*id).is_some_and(|t| t.status == Status::Done))
            .count()
    }

    /// The derived status: the first row of TM § 10a.2 that holds.
    ///
    /// Read from the members' statuses and overlays and the batch's own
    /// overlay, never the runtime record. `now` judges a claim's lease. A
    /// member whose task cannot be read is `stuck`: nothing can run it.
    pub fn status(&self, tasks: &Tasks, now: &str) -> BatchStatus {
        if self.overlays.cancelled.is_some() {
            return BatchStatus::Cancelled;
        }
        if self.tasks.is_empty() {
            return BatchStatus::Draft;
        }
        let members: Vec<Option<&Task>> = self.tasks.iter().map(|id| tasks.get(id)).collect();
        if members
            .iter()
            .all(|t| t.is_some_and(|t| t.status == Status::Done))
        {
            return BatchStatus::Done;
        }
        let open: Vec<Option<&Task>> = members
            .into_iter()
            .filter(|t| t.is_none_or(|t| t.status != Status::Done))
            .collect();
        if open.iter().flatten().any(|t| in_flight(t, now)) {
            return BatchStatus::Running;
        }
        if open.iter().any(|t| {
            t.is_none_or(|t| {
                t.overlays.blocked.is_some()
                    || t.overlays.deferred.is_some()
                    || t.overlays.cancelled.is_some()
                    || t.status == Status::NeedsHuman
            })
        }) {
            return BatchStatus::Stuck;
        }
        if open
            .iter()
            .flatten()
            .any(|t| matches!(t.status, Status::Draft | Status::Groomed))
        {
            return BatchStatus::Draft;
        }
        BatchStatus::Ready
    }
}

/// `approved` with a live claim, or `executing`, `code-review` or
/// `remediating`.
fn in_flight(task: &Task, now: &str) -> bool {
    match task.status {
        Status::Approved => task.claim.as_ref().is_some_and(|c| !c.lease_expired(now)),
        Status::Executing | Status::CodeReview | Status::Remediating => true,
        _ => false,
    }
}

/// A refused batch write (TM § 10a.3, commands.md § batch).
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum BatchError {
    #[error("no batch {0}")]
    NotFound(String),
    #[error("{batch} does not hold {task}")]
    NotMember { batch: String, task: String },
    #[error("{task} depends on {dependency}, which is not done and does not run before it")]
    Order { task: String, dependency: String },
    #[error("{task} is already a member of the open batch {other}")]
    MemberOpen { task: String, other: String },
    #[error("{task} is {status}; a batch takes a draft, groomed or approved task")]
    MemberStatus { task: String, status: String },
    #[error("{0} is cancelled")]
    Cancelled(String),
}

impl BatchError {
    /// The refusal's code, as talita reports it.
    pub fn code(&self) -> &'static str {
        match self {
            BatchError::NotFound(_) => "batch.not_found",
            BatchError::NotMember { .. } => "batch.not_member",
            BatchError::Order { .. } => "batch.order",
            BatchError::MemberOpen { .. } => "batch.member_open",
            BatchError::MemberStatus { .. } => "batch.member_status",
            BatchError::Cancelled(_) => "batch.cancelled",
        }
    }
}

/// Refuse any write to a cancelled batch.
pub fn check_writable(batch: &Batch) -> Result<(), BatchError> {
    match batch.overlays.cancelled {
        Some(_) => Err(BatchError::Cancelled(batch.id.clone())),
        None => Ok(()),
    }
}

/// Refuse a task that may not join a batch: started, done or cancelled.
pub fn check_addable(task: &Task) -> Result<(), BatchError> {
    let started = !matches!(
        task.status,
        Status::Draft | Status::Groomed | Status::Approved
    );
    if started || task.overlays.cancelled.is_some() {
        let status = if task.overlays.cancelled.is_some() {
            "cancelled"
        } else {
            task.status.as_str()
        };
        return Err(BatchError::MemberStatus {
            task: task.id.clone(),
            status: status.to_string(),
        });
    }
    Ok(())
}

/// Refuse removing a member that has started: the order already ran past it.
pub fn check_removable(task: &Task) -> Result<(), BatchError> {
    if matches!(
        task.status,
        Status::Draft | Status::Groomed | Status::Approved
    ) {
        return Ok(());
    }
    Err(BatchError::MemberStatus {
        task: task.id.clone(),
        status: task.status.as_str().to_string(),
    })
}

/// The order rule: every member comes after each member it depends on, and a
/// dependency outside the batch is `done` or a member of an earlier batch
/// (lower id) that is not cancelled. `batches` is every batch on disk; the
/// one checked is skipped there by id. A member whose task is not in `tasks`
/// is not checked: the caller refuses it as not found.
pub fn check_order(batch: &Batch, batches: &[Batch], tasks: &Tasks) -> Result<(), BatchError> {
    for (place, member) in batch.tasks.iter().enumerate() {
        let Some(task) = tasks.get(member) else {
            continue;
        };
        for dependency in &task.depends_on {
            let ok = match batch.tasks.iter().position(|id| id == dependency) {
                Some(at) => at < place,
                None => {
                    tasks
                        .get(dependency)
                        .is_some_and(|t| t.status == Status::Done)
                        || batches.iter().any(|other| {
                            other.id != batch.id
                                && by_number(&other.id, &batch.id).is_lt()
                                && other.overlays.cancelled.is_none()
                                && other.holds(dependency)
                        })
                }
            };
            if !ok {
                return Err(BatchError::Order {
                    task: member.clone(),
                    dependency: dependency.clone(),
                });
            }
        }
    }
    Ok(())
}

/// The one-open-batch rule: no member of `batch` is a member of another batch
/// that is neither done nor cancelled.
pub fn check_member_open(
    batch: &Batch,
    batches: &[Batch],
    tasks: &Tasks,
    now: &str,
) -> Result<(), BatchError> {
    for other in batches.iter().filter(|other| other.id != batch.id) {
        if !other.status(tasks, now).is_open() {
            continue;
        }
        if let Some(task) = batch.tasks.iter().find(|id| other.holds(id)) {
            return Err(BatchError::MemberOpen {
                task: task.clone(),
                other: other.id.clone(),
            });
        }
    }
    Ok(())
}

/// The rules a batch write is checked against, on the batch as it would be
/// written: the order and one open batch. The member rule is per task:
/// [`check_addable`] and [`check_removable`].
pub fn check(batch: &Batch, batches: &[Batch], tasks: &Tasks, now: &str) -> Result<(), BatchError> {
    check_order(batch, batches, tasks)?;
    check_member_open(batch, batches, tasks, now)
}

/// The `task depend` re-check (§ 10a.3): `task`, with its new dependencies,
/// must keep the order of every open batch that holds it.
pub fn check_depend(
    task: &Task,
    batches: &[Batch],
    tasks: &Tasks,
    now: &str,
) -> Result<(), BatchError> {
    let mut after = tasks.clone();
    after.insert(task.id.clone(), task.clone());
    for batch in batches.iter().filter(|b| b.holds(&task.id)) {
        if batch.status(tasks, now).is_open() {
            check_order(batch, batches, &after)?;
        }
    }
    Ok(())
}

impl Store {
    /// The project's batches folder, beside `work/`.
    pub fn batches_path(&self) -> PathBuf {
        batches_path(self.root())
    }

    /// The batch files, as paths. A project without the folder has none.
    fn batch_files(&self) -> Result<Vec<PathBuf>, StoreError> {
        let dir = self.batches_path();
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut files = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json")
                && file_id(&path).is_some_and(|id| id.starts_with("BAT"))
            {
                files.push(path);
            }
        }
        Ok(files)
    }

    /// Every batch that parses, in id order. A broken file is skipped; see
    /// [`Store::unreadable_batches`].
    pub fn list_batches(&self) -> Result<Vec<Batch>, StoreError> {
        let mut batches: Vec<Batch> = self
            .batch_files()?
            .iter()
            .filter_map(|path| load_batch_path(path).ok())
            .collect();
        batches.sort_by(|a, b| by_number(&a.id, &b.id));
        batches.dedup_by(|a, b| a.id == b.id);
        Ok(batches)
    }

    /// The batch files that do not parse: id, file and error.
    pub fn unreadable_batches(&self) -> Result<Vec<(String, PathBuf, String)>, StoreError> {
        let mut broken = Vec::new();
        for path in self.batch_files()? {
            if let Err(error) = load_batch_path(&path) {
                let id = file_id(&path).unwrap_or_default().to_string();
                broken.push((id, path, error.to_string()));
            }
        }
        broken.sort_by(|a, b| by_number(&a.0, &b.0));
        Ok(broken)
    }

    /// One batch by id, or none.
    pub fn load_batch(&self, id: &str) -> Result<Option<Batch>, StoreError> {
        for path in self.batch_files()? {
            if file_id(&path) == Some(id) {
                let batch = load_batch_path(&path)?;
                if batch.id == id {
                    return Ok(Some(batch));
                }
            }
        }
        Ok(None)
    }

    /// Next free batch id, from a scan of `batches/` by file name: a file
    /// that does not parse still holds its id.
    pub fn next_batch_id(&self) -> Result<String, StoreError> {
        let highest = self
            .batch_files()?
            .iter()
            .filter_map(|path| file_id(path)?.strip_prefix("BAT")?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        Ok(format!("BAT{:02}", highest + 1))
    }
}

impl ProjectLock<'_> {
    /// Write a batch file, atomically, and move `updated` on. A file the same
    /// batch had under another name is removed, so one batch is one file.
    pub fn save_batch(&self, batch: &mut Batch) -> Result<(), StoreError> {
        let dir = self.batches_path();
        let path = dir.join(batch.file_name());
        if batch.is_newer() {
            return Err(StoreError::Newer {
                path,
                found: batch.schema_version,
                known: BATCH_SCHEMA_VERSION,
            });
        }
        fs::create_dir_all(&dir)?;
        batch.updated = crate::now_rfc3339();
        write_atomic(&path, &json_text(batch)?)?;
        for other in self.batch_files()? {
            if other != path && file_id(&other) == Some(batch.id.as_str()) {
                fs::remove_file(other)?;
            }
        }
        Ok(())
    }

    /// Create an empty batch: the id scan and the write, under this lock.
    pub fn create_batch(&self, title: &str) -> Result<Batch, StoreError> {
        let mut batch = Batch::new(self.next_batch_id()?, title);
        self.save_batch(&mut batch)?;
        Ok(batch)
    }
}

fn load_batch_path(path: &Path) -> Result<Batch, StoreError> {
    let contents = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&contents)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::Claim;

    const NOW: &str = "2026-12-02T10:00:00Z";

    fn task(id: &str, status: Status) -> Task {
        let mut task = Task::new(id, id);
        task.status = status;
        task
    }

    fn overlay() -> Option<Overlay> {
        Some(Overlay {
            reason: "r".into(),
            by: "human".into(),
            at: NOW.into(),
            extra: crate::Extra::new(),
        })
    }

    fn claim(lease: &str) -> Option<Claim> {
        Some(Claim {
            by: "runner".into(),
            at: NOW.into(),
            lease_expires_at: lease.into(),
            ..Claim::default()
        })
    }

    fn set(list: Vec<Task>) -> Tasks {
        list.into_iter().map(|t| (t.id.clone(), t)).collect()
    }

    fn batch(id: &str, members: &[&str]) -> Batch {
        let mut batch = Batch::new(id, "B");
        batch.tasks = members.iter().map(|m| m.to_string()).collect();
        batch
    }

    fn status_of(members: Vec<Task>) -> BatchStatus {
        let ids: Vec<String> = members.iter().map(|t| t.id.clone()).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        batch("BAT01", &ids).status(&set(members), NOW)
    }

    #[test]
    fn the_file_round_trips_unknown_fields_and_reads_the_example() {
        let text = r#"{
          "schema_version": 1, "id": "BAT01", "title": "The Batches tab",
          "slug": "the-batches-tab", "tasks": ["TSK40", "TSK41", "TSK43"],
          "created": "2026-12-02T09:00:00Z", "updated": "2026-12-02T09:20:00Z",
          "overlays": {"future": 1}, "later": true
        }"#;
        let batch: Batch = serde_json::from_str(text).expect("a batch");
        assert_eq!(batch.tasks, ["TSK40", "TSK41", "TSK43"]);
        assert_eq!(batch.file_name(), "BAT01-the-batches-tab.json");
        let json = serde_json::to_value(&batch).expect("a batch");
        assert_eq!(json["later"], true);
        assert_eq!(json["overlays"]["future"], 1);
        let newer: Batch =
            serde_json::from_str(r#"{"schema_version": 2, "id": "BAT01", "title": "B"}"#).unwrap();
        assert!(newer.is_newer());
    }

    #[test]
    fn each_row_of_the_status_table_holds() {
        let mut cancelled = batch("BAT01", &["TSK01"]);
        cancelled.overlays.cancelled = overlay();
        let all_done = set(vec![task("TSK01", Status::Done)]);
        assert_eq!(cancelled.status(&all_done, NOW), BatchStatus::Cancelled);

        assert_eq!(
            status_of(vec![
                task("TSK01", Status::Done),
                task("TSK02", Status::Done)
            ]),
            BatchStatus::Done
        );
        for status in [Status::Executing, Status::CodeReview, Status::Remediating] {
            assert_eq!(
                status_of(vec![task("TSK01", Status::Done), task("TSK02", status)]),
                BatchStatus::Running,
                "{status:?}"
            );
        }
        let mut claimed = task("TSK01", Status::Approved);
        claimed.claim = claim("2026-12-02T11:00:00Z");
        assert_eq!(status_of(vec![claimed]), BatchStatus::Running);

        let mut lapsed = task("TSK01", Status::Approved);
        lapsed.claim = claim("2026-12-02T09:00:00Z");
        assert_eq!(status_of(vec![lapsed]), BatchStatus::Ready);

        assert_eq!(
            status_of(vec![task("TSK01", Status::NeedsHuman)]),
            BatchStatus::Stuck
        );
        for which in 0..3 {
            let mut held = task("TSK01", Status::Approved);
            match which {
                0 => held.overlays.blocked = overlay(),
                1 => held.overlays.deferred = overlay(),
                _ => held.overlays.cancelled = overlay(),
            }
            assert_eq!(status_of(vec![held]), BatchStatus::Stuck, "{which}");
        }
        for status in [Status::Draft, Status::Groomed] {
            assert_eq!(
                status_of(vec![task("TSK01", status), task("TSK02", Status::Approved)]),
                BatchStatus::Draft
            );
        }
        assert_eq!(
            status_of(vec![
                task("TSK01", Status::Done),
                task("TSK02", Status::Approved)
            ]),
            BatchStatus::Ready
        );
    }

    #[test]
    fn an_empty_batch_is_draft_and_a_missing_member_is_stuck() {
        assert_eq!(
            batch("BAT01", &[]).status(&Tasks::new(), NOW),
            BatchStatus::Draft
        );
        let mut cancelled = batch("BAT01", &[]);
        cancelled.overlays.cancelled = overlay();
        assert_eq!(cancelled.status(&Tasks::new(), NOW), BatchStatus::Cancelled);
        let tasks = set(vec![task("TSK01", Status::Approved)]);
        assert_eq!(
            batch("BAT01", &["TSK01", "TSK09"]).status(&tasks, NOW),
            BatchStatus::Stuck
        );
    }

    #[test]
    fn the_first_row_that_holds_wins_a_tie() {
        // Cancelled beats done.
        let mut cancelled = batch("BAT01", &["TSK01"]);
        cancelled.overlays.cancelled = overlay();
        assert_eq!(
            cancelled.status(&set(vec![task("TSK01", Status::Done)]), NOW),
            BatchStatus::Cancelled
        );
        // Running beats stuck: a blocked member in flight, or one beside it.
        let mut blocked = task("TSK01", Status::Executing);
        blocked.overlays.blocked = overlay();
        assert_eq!(status_of(vec![blocked]), BatchStatus::Running);
        assert_eq!(
            status_of(vec![
                task("TSK01", Status::NeedsHuman),
                task("TSK02", Status::Executing)
            ]),
            BatchStatus::Running
        );
        // Stuck beats draft.
        assert_eq!(
            status_of(vec![
                task("TSK01", Status::Draft),
                task("TSK02", Status::NeedsHuman)
            ]),
            BatchStatus::Stuck
        );
        // Draft beats ready.
        assert_eq!(
            status_of(vec![
                task("TSK01", Status::Approved),
                task("TSK02", Status::Groomed)
            ]),
            BatchStatus::Draft
        );
    }

    #[test]
    fn the_done_count_counts_done_members() {
        let tasks = set(vec![
            task("TSK01", Status::Done),
            task("TSK02", Status::Approved),
        ]);
        assert_eq!(batch("BAT01", &["TSK01", "TSK02"]).done_count(&tasks), 1);
    }

    #[test]
    fn the_order_rule_refuses_a_member_before_its_dependency() {
        let mut later = task("TSK02", Status::Approved);
        later.depends_on = vec!["TSK01".into()];
        let tasks = set(vec![task("TSK01", Status::Approved), later]);
        assert!(check_order(&batch("BAT01", &["TSK01", "TSK02"]), &[], &tasks).is_ok());
        let refused = check_order(&batch("BAT01", &["TSK02", "TSK01"]), &[], &tasks).unwrap_err();
        assert_eq!(refused.code(), "batch.order");
        assert_eq!(
            refused,
            BatchError::Order {
                task: "TSK02".into(),
                dependency: "TSK01".into()
            }
        );
    }

    #[test]
    fn a_dependency_outside_is_done_or_in_an_earlier_batch_not_cancelled() {
        let mut member = task("TSK02", Status::Approved);
        member.depends_on = vec!["TSK01".into()];
        let open = set(vec![task("TSK01", Status::Approved), member.clone()]);
        let this = batch("BAT02", &["TSK02"]);
        assert_eq!(
            check_order(&this, &[], &open).unwrap_err().code(),
            "batch.order"
        );
        let done = set(vec![task("TSK01", Status::Done), member]);
        assert!(check_order(&this, &[], &done).is_ok());

        let earlier = batch("BAT01", &["TSK01"]);
        assert!(check_order(&this, std::slice::from_ref(&earlier), &open).is_ok());
        let later = batch("BAT03", &["TSK01"]);
        assert!(check_order(&this, &[later], &open).is_err());
        let mut cancelled = earlier;
        cancelled.overlays.cancelled = overlay();
        assert!(check_order(&this, &[cancelled], &open).is_err());
    }

    #[test]
    fn a_task_is_in_one_open_batch_at_most() {
        let tasks = set(vec![task("TSK01", Status::Approved)]);
        let other = batch("BAT01", &["TSK01"]);
        let this = batch("BAT02", &["TSK01"]);
        let refused = check(&this, &[other.clone(), this.clone()], &tasks, NOW).unwrap_err();
        assert_eq!(refused.code(), "batch.member_open");
        assert_eq!(
            refused,
            BatchError::MemberOpen {
                task: "TSK01".into(),
                other: "BAT01".into()
            }
        );
        let mut cancelled = other;
        cancelled.overlays.cancelled = overlay();
        assert!(check(&this, &[cancelled], &tasks, NOW).is_ok());
        // A done batch holds nothing open.
        let done = set(vec![task("TSK01", Status::Done)]);
        assert!(check_member_open(&this, &[batch("BAT01", &["TSK01"])], &done, NOW).is_ok());
    }

    #[test]
    fn a_started_done_or_cancelled_task_may_not_join() {
        for status in [Status::Draft, Status::Groomed, Status::Approved] {
            assert!(check_addable(&task("TSK01", status)).is_ok());
            assert!(check_removable(&task("TSK01", status)).is_ok());
        }
        for status in [
            Status::Executing,
            Status::CodeReview,
            Status::Remediating,
            Status::NeedsHuman,
            Status::Done,
        ] {
            let refused = check_addable(&task("TSK01", status)).unwrap_err();
            assert_eq!(refused.code(), "batch.member_status");
            assert_eq!(
                check_removable(&task("TSK01", status)).unwrap_err().code(),
                "batch.member_status"
            );
        }
        let mut cancelled = task("TSK01", Status::Approved);
        cancelled.overlays.cancelled = overlay();
        assert_eq!(
            check_addable(&cancelled).unwrap_err(),
            BatchError::MemberStatus {
                task: "TSK01".into(),
                status: "cancelled".into()
            }
        );
    }

    #[test]
    fn a_cancelled_batch_refuses_every_write() {
        let mut cancelled = batch("BAT01", &[]);
        assert!(check_writable(&cancelled).is_ok());
        cancelled.overlays.cancelled = overlay();
        assert_eq!(
            check_writable(&cancelled).unwrap_err().code(),
            "batch.cancelled"
        );
    }

    #[test]
    fn a_new_dependency_is_checked_against_the_open_batch() {
        let tasks = set(vec![
            task("TSK01", Status::Approved),
            task("TSK02", Status::Approved),
        ]);
        let batches = [batch("BAT01", &["TSK02", "TSK01"])];
        let mut depends = tasks["TSK02"].clone();
        depends.depends_on = vec!["TSK01".into()];
        assert_eq!(
            check_depend(&depends, &batches, &tasks, NOW)
                .unwrap_err()
                .code(),
            "batch.order"
        );
        let mut fine = tasks["TSK01"].clone();
        fine.depends_on = vec!["TSK02".into()];
        assert!(check_depend(&fine, &batches, &tasks, NOW).is_ok());
    }

    #[test]
    fn the_codes_are_the_documented_ones() {
        let codes = [
            BatchError::NotFound("BAT01".into()).code(),
            BatchError::NotMember {
                batch: "BAT01".into(),
                task: "TSK01".into(),
            }
            .code(),
        ];
        assert_eq!(codes, ["batch.not_found", "batch.not_member"]);
    }

    fn project(name: &str) -> (Store, tempfile::TempDir) {
        let dir = tempfile::Builder::new()
            .prefix(&format!("coding-crew-batch-{name}-"))
            .tempdir()
            .expect("a scratch project");
        fs::create_dir_all(dir.path().join("coding-crew/work")).expect("a scratch project");
        (Store::new(dir.path().join("coding-crew/work")), dir)
    }

    #[test]
    fn batches_are_written_beside_work_and_ids_are_never_reused() {
        let (store, _dir) = project("ids");
        assert!(store.list_batches().unwrap().is_empty());
        let lock = store.lock().unwrap();
        let first = lock.create_batch("The first").unwrap();
        let mut second = lock.create_batch("The second").unwrap();
        assert_eq!((first.id.as_str(), second.id.as_str()), ("BAT01", "BAT02"));
        assert!(store.batches_path().join("BAT01-the-first.json").is_file());

        // A broken file holds its id; a removed one does not hand it back.
        fs::write(store.batches_path().join("BAT03-broken.json"), "{").unwrap();
        assert_eq!(store.next_batch_id().unwrap(), "BAT04");
        assert_eq!(store.unreadable_batches().unwrap()[0].0, "BAT03");

        // A retitle renames the file and keeps one file per id.
        second.title = "Renamed".into();
        second.slug = slugify(&second.title);
        second.tasks.push("TSK01".into());
        lock.save_batch(&mut second).unwrap();
        let files: Vec<_> = fs::read_dir(store.batches_path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with("BAT02"))
            .collect();
        assert_eq!(files, ["BAT02-renamed.json"]);
        let read = store.load_batch("BAT02").unwrap().expect("BAT02");
        assert_eq!(read.tasks, ["TSK01"]);
        assert!(store.load_batch("BAT09").unwrap().is_none());
        let ids: Vec<String> = store
            .list_batches()
            .unwrap()
            .into_iter()
            .map(|b| b.id)
            .collect();
        assert_eq!(ids, ["BAT01", "BAT02"]);
        let text = fs::read_to_string(store.batches_path().join("BAT02-renamed.json")).unwrap();
        assert!(text.ends_with("}\n") && text.contains("\"overlays\": {}"));
    }

    #[test]
    fn a_newer_batch_file_is_not_rewritten() {
        let (store, _dir) = project("newer");
        let lock = store.lock().unwrap();
        let mut batch = Batch::new("BAT01", "B");
        batch.schema_version = BATCH_SCHEMA_VERSION + 1;
        assert!(matches!(
            lock.save_batch(&mut batch),
            Err(StoreError::Newer { .. })
        ));
    }
}
