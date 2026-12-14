//! `batch create|retitle|add|remove|move|cancel|show|list`: an ordered
//! package of tasks, run as one (TM § 10a, ADR 0024).

use std::collections::BTreeSet;

use coding_crew_core::batch::{
    BATCHES_DIR, Tasks, check, check_addable, check_removable, check_writable,
};
use coding_crew_core::claim::claim_failures;
use coding_crew_core::store::{ACTIVITY_FILE, RUNTIME_FILE};
use coding_crew_core::{
    Activity, Actor, ActorKind, Batch, BatchError, BatchStatus, EventKind, Overlay, ProjectLock,
    Role, Runtime, Status, Store, StoreError,
};
use serde_json::{Value, json};

use crate::envelope::Done;
use crate::error::{Code, Failure, unreadable_remedy};
use crate::project::Project;
use crate::runtime;
use crate::write::{Call, NewEvent, append_batch_journal, read_journal, required_text, title};

/// A creator agent or a human; any other role is `role.wrong` (ADR 0024).
fn writer(actor: &Actor, verb: &str) -> Result<(), Failure> {
    if actor.kind == ActorKind::Human || actor.role == Some(Role::Planner) {
        return Ok(());
    }
    Err(Failure::new(
        Code::RoleWrong,
        format!("{verb} is the planner's or the human's"),
    )
    .remedy("act as --role planner"))
}

/// A core refusal as talita's code, with the remedy commands.md names.
/// `batch` is the batch the call wrote.
pub fn failure(batch: &str, error: BatchError) -> Failure {
    let code = match &error {
        BatchError::NotFound(_) => Code::BatchNotFound,
        BatchError::NotMember { .. } => Code::BatchNotMember,
        BatchError::Order { .. } => Code::BatchOrder,
        BatchError::MemberOpen { .. } => Code::BatchMemberOpen,
        BatchError::MemberStatus { .. } => Code::BatchMemberStatus,
        BatchError::Cancelled(_) => Code::BatchCancelled,
    };
    let remedy = match &error {
        BatchError::NotFound(_) => Some("talita batch list".to_string()),
        BatchError::NotMember { batch, .. } => Some(format!("talita batch show {batch}")),
        BatchError::Order { task, dependency } => Some(format!(
            "talita batch move {batch} {task} --after {dependency}, or talita batch add {batch} --task {dependency}"
        )),
        BatchError::MemberOpen { task, other } => {
            Some(format!("talita batch remove {other} --task {task}"))
        }
        BatchError::MemberStatus { .. } => None,
        BatchError::Cancelled(_) => Some("talita batch create".to_string()),
    };
    debug_assert_eq!(code.as_str(), error.code());
    let failure = Failure::new(code, error.to_string());
    match remedy {
        Some(remedy) => failure.remedy(remedy),
        None => failure,
    }
}

fn unreadable(path: &std::path::Path, error: &str) -> Failure {
    Failure::new(
        Code::StoreUnreadable,
        format!("{} does not parse: {error}", path.display()),
    )
    .remedy(unreadable_remedy(path, error))
}

/// Every batch that parses, refusing while any batch file does not parse: a
/// damaged file's members would look free.
pub fn batches(store: &Store) -> Result<Vec<Batch>, Failure> {
    if let Some((_, path, error)) = store.unreadable_batches()?.into_iter().next() {
        return Err(unreadable(&path, &error));
    }
    Ok(store.list_batches()?)
}

/// One batch by id for a write or `run start`: an id no file holds is
/// `batch.not_found`; a file that does not parse is `store.unreadable`,
/// named with its git remedy. Refuses while any batch file does not parse.
pub fn load(store: &Store, id: &str) -> Result<Batch, Failure> {
    if let Some((_, path, error)) = store.unreadable_batches()?.into_iter().next() {
        return Err(unreadable(&path, &error));
    }
    load_one(store, id)
}

/// One batch by id, naming it when that file does not parse.
fn load_one(store: &Store, id: &str) -> Result<Batch, Failure> {
    match store.load_batch(id) {
        Ok(Some(batch)) => Ok(batch),
        Ok(None) => {
            if let Some((_, path, error)) = store
                .unreadable_batches()?
                .into_iter()
                .find(|(bad, ..)| bad == id)
            {
                return Err(Failure::new(
                    Code::StoreUnreadable,
                    format!("{} does not parse: {error}", path.display()),
                )
                .remedy(unreadable_remedy(&path, &error.to_string())));
            }
            Err(failure(id, BatchError::NotFound(id.to_string())))
        }
        Err(StoreError::Parse(error)) => {
            let path = store
                .unreadable_batches()?
                .into_iter()
                .find(|(bad, ..)| bad == id)
                .map(|(_, path, _)| path);
            let failure = Failure::new(
                Code::StoreUnreadable,
                format!("{id} does not parse: {error}"),
            );
            Err(match path {
                Some(path) => failure.remedy(unreadable_remedy(&path, &error.to_string())),
                None => failure,
            })
        }
        Err(other) => Err(other.into()),
    }
}

/// The tasks a check reads, by id.
fn tasks(store: &Store) -> Result<Tasks, Failure> {
    Ok(store
        .list()?
        .into_iter()
        .map(|task| (task.id.clone(), task))
        .collect())
}

/// The batch file's path relative to `coding-crew/`.
fn batch_file(batch: &Batch) -> String {
    format!("{BATCHES_DIR}/{}", batch.file_name())
}

/// Task ids from `--task`, each once.
fn distinct(ids: &[String]) -> Result<(), Failure> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id.as_str()) {
            return Err(Failure::new(
                Code::InputInvalid,
                format!("--task names {id} twice; a batch holds each task once"),
            ));
        }
    }
    Ok(())
}

/// A batch write in progress: everything read under the lock.
struct Write<'a> {
    lock: ProjectLock<'a>,
    journal: Activity,
    record: Option<Runtime>,
    tasks: Tasks,
    batches: Vec<Batch>,
    now: String,
}

impl<'a> Write<'a> {
    fn open(call: &'a Call, verb: &str) -> Result<Self, Failure> {
        writer(&call.actor, verb)?;
        let lock = call.project.store.lock()?;
        let journal = read_journal(&lock)?;
        let record = runtime::before_write(&lock)?;
        let tasks = tasks(&lock)?;
        // A file that does not parse is not in `batches`, so its members would
        // look free: refuse every batch write until the file is restored.
        let batches = batches(&lock)?;
        Ok(Self {
            lock,
            journal,
            record,
            tasks,
            batches,
            now: coding_crew_core::now_rfc3339(),
        })
    }

    /// The batch `id`, refused when cancelled.
    fn load(&self, id: &str) -> Result<Batch, Failure> {
        let batch = load_one(&self.lock, id)?;
        check_writable(&batch).map_err(|e| failure(id, e))?;
        Ok(batch)
    }

    /// A task named by `--task`: `task.not_found` for an unknown id.
    fn task(&self, id: &str) -> Result<&coding_crew_core::Task, Failure> {
        match self.tasks.get(id) {
            Some(task) => Ok(task),
            None => {
                // Not in the parsed list: the load names the cause, missing or
                // damaged.
                self.lock.load(id)?;
                Err(StoreError::NotFound(id.to_string()).into())
            }
        }
    }

    /// The order and one-open-batch rules, on the batch as it would be written.
    fn check(&self, batch: &Batch) -> Result<(), Failure> {
        check(batch, &self.batches, &self.tasks, &self.now).map_err(|e| failure(&batch.id, e))
    }

    /// Save the batch, journal the events and refresh the record.
    fn commit(
        mut self,
        call: &Call,
        mut batch: Batch,
        events: Vec<(String, NewEvent)>,
    ) -> Result<Done, Failure> {
        self.lock.save_batch(&mut batch)?;
        let mut wrote = vec![batch_file(&batch)];
        let kinds = append_batch_journal(
            &self.lock,
            &mut self.journal,
            &batch.id,
            &call.actor,
            &call.ran,
            &self.now,
            events,
        )?;
        if !kinds.is_empty() {
            wrote.push(ACTIVITY_FILE.to_string());
        }
        if runtime::refreshed(&self.lock, self.record)? {
            wrote.push(RUNTIME_FILE.to_string());
        }
        let status = batch.status(&self.tasks, &self.now);
        let done = batch.done_count(&self.tasks);
        let total = batch.tasks.len();
        Ok(Done {
            data: json!({
                "batch": batch,
                "derived": { "status": status.as_str(), "done": done, "total": total },
            }),
            wrote,
            journal: kinds,
            warnings: Vec::new(),
        })
    }
}

fn member(batch: &Batch, task: &str) -> Result<usize, Failure> {
    batch.tasks.iter().position(|id| id == task).ok_or_else(|| {
        failure(
            &batch.id,
            BatchError::NotMember {
                batch: batch.id.clone(),
                task: task.to_string(),
            },
        )
    })
}

fn added(task: &str) -> (String, NewEvent) {
    (task.to_string(), NewEvent::new(EventKind::BatchAdded))
}

/// `batch create`: a new `BAT<nn>`, its members the `--task` flags in order.
pub fn create(call: &Call, title_value: &str, members: &[String]) -> Result<Done, Failure> {
    let title = title(title_value)?;
    distinct(members)?;
    let write = Write::open(call, "batch create")?;
    let mut batch = Batch::new(write.lock.next_batch_id()?, title);
    for id in members {
        check_addable(write.task(id)?).map_err(|e| failure(&batch.id, e))?;
        batch.tasks.push(id.clone());
    }
    write.check(&batch)?;
    let mut events = vec![(String::new(), NewEvent::new(EventKind::BatchCreated))];
    events.extend(members.iter().map(|id| added(id)));
    write.commit(call, batch, events)
}

/// `batch retitle`: title and slug; the file is renamed.
pub fn retitle(call: &Call, id: &str, title_value: &str) -> Result<Done, Failure> {
    let title = title(title_value)?;
    let write = Write::open(call, "batch retitle")?;
    let mut batch = write.load(id)?;
    write.check(&batch)?;
    batch.slug = coding_crew_core::task::slugify(&title);
    batch.title = title;
    let events = vec![(String::new(), NewEvent::new(EventKind::BatchRetitled))];
    write.commit(call, batch, events)
}

/// `batch add`: the tasks, in the order given, after `--after` or at the end.
pub fn add(
    call: &Call,
    id: &str,
    members: &[String],
    after: Option<&str>,
) -> Result<Done, Failure> {
    distinct(members)?;
    let write = Write::open(call, "batch add")?;
    let mut batch = write.load(id)?;
    let at = match after {
        Some(after) => member(&batch, after)? + 1,
        None => batch.tasks.len(),
    };
    for (offset, task) in members.iter().enumerate() {
        if batch.holds(task) {
            return Err(
                Failure::new(Code::InputInvalid, format!("{id} already holds {task}"))
                    .remedy(format!("talita batch move {id} {task} --after <TSK>")),
            );
        }
        check_addable(write.task(task)?).map_err(|e| failure(id, e))?;
        batch.tasks.insert(at + offset, task.clone());
    }
    write.check(&batch)?;
    let events = members.iter().map(|task| added(task)).collect();
    write.commit(call, batch, events)
}

/// `batch remove`: the members leave; a started one stays.
pub fn remove(call: &Call, id: &str, members: &[String]) -> Result<Done, Failure> {
    distinct(members)?;
    let write = Write::open(call, "batch remove")?;
    let mut batch = write.load(id)?;
    for task in members {
        let at = member(&batch, task)?;
        if let Some(found) = write.tasks.get(task) {
            check_removable(found).map_err(|e| failure(id, e))?;
        }
        batch.tasks.remove(at);
    }
    write.check(&batch)?;
    let events = members
        .iter()
        .map(|task| (task.clone(), NewEvent::new(EventKind::BatchRemoved)))
        .collect();
    write.commit(call, batch, events)
}

/// `batch move`: one member after another, or to the front.
pub fn move_member(
    call: &Call,
    id: &str,
    task: &str,
    after: Option<&str>,
    first: bool,
) -> Result<Done, Failure> {
    if after.is_some() == first {
        return Err(Failure::new(
            Code::UsageInvalid,
            "batch move takes one of --after <TSK> or --first",
        ));
    }
    if after == Some(task) {
        return Err(Failure::new(
            Code::InputInvalid,
            format!("{task} cannot move after itself"),
        ));
    }
    let write = Write::open(call, "batch move")?;
    let mut batch = write.load(id)?;
    let from = member(&batch, task)?;
    if let Some(after) = after {
        member(&batch, after)?;
    }
    let moved = batch.tasks.remove(from);
    let (at, note) = match after {
        Some(after) => (member(&batch, after)? + 1, format!("after {after}")),
        None => (0, "first".to_string()),
    };
    batch.tasks.insert(at, moved);
    write.check(&batch)?;
    let events = vec![(
        task.to_string(),
        NewEvent::note(EventKind::BatchMoved, note),
    )];
    write.commit(call, batch, events)
}

/// `batch cancel`: the overlay; the members are untouched and free.
///
/// The order and one-open-batch rules are not checked: cancelling frees the
/// members, and a batch whose order went stale must still be cancellable.
pub fn cancel(call: &Call, id: &str, reason: &str) -> Result<Done, Failure> {
    let reason = required_text("--reason", reason)?;
    let write = Write::open(call, "batch cancel")?;
    let mut batch = write.load(id)?;
    batch.overlays.cancelled = Some(Overlay {
        reason: reason.clone(),
        by: call.actor.id.clone(),
        at: write.now.clone(),
        ..Overlay::default()
    });
    let events = vec![(
        String::new(),
        NewEvent::note(EventKind::BatchCancelled, reason),
    )];
    write.commit(call, batch, events)
}

/// `batch show`: the file as stored, its derived status and its members.
pub fn show(project: &Project, id: &str) -> Result<Done, Failure> {
    let batch = load_one(&project.store, id)?;
    let tasks = tasks(&project.store)?;
    let now = coding_crew_core::now_rfc3339();
    let done = |dependency: &str| {
        tasks
            .get(dependency)
            .is_some_and(|task| task.status == Status::Done)
    };
    let members: Vec<Value> = batch
        .tasks
        .iter()
        .map(|id| match tasks.get(id) {
            Some(task) => json!({
                "id": id,
                "title": task.title,
                "status": task.status.as_str(),
                "overlays": task.overlays,
                "claimable": claim_failures(task, Some(&done), &now).is_empty(),
            }),
            None => json!({ "id": id, "title": null, "status": null, "overlays": {}, "claimable": false }),
        })
        .collect();
    Ok(Done::data(json!({
        "batch": batch,
        "derived": {
            "status": batch.status(&tasks, &now).as_str(),
            "done": batch.done_count(&tasks),
            "total": batch.tasks.len(),
            "members": members,
        },
    })))
}

fn parse_status(value: &str) -> Result<BatchStatus, Failure> {
    serde_json::from_value(json!(value)).map_err(|_| {
        Failure::new(
            Code::InputInvalid,
            format!("status `{value}` is not one of draft, ready, running, stuck, done, cancelled"),
        )
    })
}

/// `batch list`: summaries in id order; a file that does not parse is named.
pub fn list(project: &Project, statuses: &[String]) -> Result<Done, Failure> {
    let statuses = statuses
        .iter()
        .map(|value| parse_status(value))
        .collect::<Result<Vec<_>, _>>()?;
    let tasks = tasks(&project.store)?;
    let now = coding_crew_core::now_rfc3339();
    let rows: Vec<Value> = project
        .store
        .list_batches()?
        .iter()
        .map(|batch| (batch, batch.status(&tasks, &now)))
        .filter(|(_, status)| statuses.is_empty() || statuses.contains(status))
        .map(|(batch, status)| {
            json!({
                "id": batch.id,
                "title": batch.title,
                "status": status.as_str(),
                "done": batch.done_count(&tasks),
                "total": batch.tasks.len(),
                "tasks": batch.tasks,
            })
        })
        .collect();
    let unreadable: Vec<Value> = project
        .store
        .unreadable_batches()?
        .into_iter()
        .map(|(id, path, error)| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            json!({
                "id": id,
                "file": format!("{BATCHES_DIR}/{name}"),
                "error": error,
                "remedy": unreadable_remedy(&path, &error.to_string()),
            })
        })
        .collect();
    Ok(Done::data(
        json!({ "batches": rows, "unreadable": unreadable }),
    ))
}
