//! What every task write shares: identity, the lock, the revision check,
//! cancellation, ownership, the frozen sections, text values and durations.

use std::collections::BTreeMap;
use std::io::Read;
use std::time::{Duration, Instant};

use coding_crew_core::ownership::{authorize, owner};
use coding_crew_core::store::{ACTIVITY_FILE, RUNTIME_FILE, WORK_DIR};
use coding_crew_core::{
    Activity, ActivityError, ActivityEvent, Actor, EventKind, OwnershipError, ProjectLock, Section,
    SessionEntry, Status, Store, StoreError, Task,
};
use serde_json::{Value, json};

use crate::envelope::Done;
use crate::error::{Code, Failure};
use crate::project::Project;
use crate::runtime::{self, SideEffect};

/// The model and the harness that ran a call; both optional (ADR 0018).
#[derive(Debug, Clone, Default)]
pub struct Ran {
    pub model: Option<String>,
    pub harness: Option<String>,
    /// The harness's own session id (ADR 0021).
    pub native: Option<String>,
}

/// One write call: the project, the writer, what ran it, and
/// `--expect-revision`.
pub struct Call<'a> {
    pub project: &'a Project,
    pub actor: Actor,
    pub ran: Ran,
    pub expect_revision: Option<u32>,
}

/// An event a verb appends, before the write path stamps its task, actor and
/// instant.
#[derive(Debug, Clone)]
pub struct NewEvent {
    pub kind: EventKind,
    pub note: Option<String>,
}

impl NewEvent {
    /// An event with no note.
    pub fn new(kind: EventKind) -> Self {
        Self { kind, note: None }
    }

    /// An event with the note ADR 0018 names.
    pub fn note(kind: EventKind, note: impl Into<String>) -> Self {
        Self {
            kind,
            note: Some(note.into()),
        }
    }
}

impl Call<'_> {
    /// Load `id` under the project lock, run `change` on it, and save it.
    /// `change` returns the verb's `data`; `id` and `revision` are added.
    pub fn task(
        &self,
        id: &str,
        change: impl FnOnce(&mut Task, &Actor) -> Result<Value, Failure>,
    ) -> Result<Done, Failure> {
        self.task_journaled(id, |task, actor| Ok((change(task, actor)?, Vec::new())))
    }

    /// The same write, appending the given events to the journal in the same
    /// locked call (ADR 0018). `change` returns the verb's `data` and its
    /// events.
    pub fn task_journaled(
        &self,
        id: &str,
        change: impl FnOnce(&mut Task, &Actor) -> Result<(Value, Vec<NewEvent>), Failure>,
    ) -> Result<Done, Failure> {
        self.task_journaled_with(id, SideEffect::None, change)
    }

    /// The same write, leaving the crew-row side effect ADR 0018 names in the
    /// record, in the same locked call.
    pub fn task_journaled_with(
        &self,
        id: &str,
        effect: SideEffect,
        change: impl FnOnce(&mut Task, &Actor) -> Result<(Value, Vec<NewEvent>), Failure>,
    ) -> Result<Done, Failure> {
        self.task_with_items(id, effect, |task, actor, _lock| {
            let (data, events) = change(task, actor)?;
            Ok((data, events, Vec::new()))
        })
    }

    /// The same write again, with the project lock handed to `change`: a verb
    /// that writes records beside the task in one locked call, as `task
    /// settle` writes its items (ADR 0025). `change` also names those records,
    /// as paths relative to `coding-crew/` in the order it wrote them, so the
    /// envelope's `wrote` lists them before the task file (ADR 0014).
    pub fn task_with_items(
        &self,
        id: &str,
        effect: SideEffect,
        change: impl FnOnce(
            &mut Task,
            &Actor,
            &ProjectLock<'_>,
        ) -> Result<(Value, Vec<NewEvent>, Vec<String>), Failure>,
    ) -> Result<Done, Failure> {
        let lock = self.project.store.lock()?;
        let mut journal = read_journal(&lock)?;
        let record = runtime::before_write(&lock)?;
        let mut task = lock.load(id)?;
        lock.writable_task(&task)?;
        if let Some(expected) = self.expect_revision
            && expected != task.revision
        {
            return Err(Failure::new(
                Code::ConflictRevision,
                format!(
                    "task revision {expected} is stale; the file holds {}",
                    task.revision
                ),
            )
            .remedy(format!("talita task show {id}")));
        }
        refuse_cancelled(&task)?;
        let entry = self.session_entry(&task)?;
        let (mut data, events, written) = change(&mut task, &self.actor, &lock)?;
        if let Some((session, entry)) = entry {
            task.sessions.insert(session, entry);
        }
        let now = coding_crew_core::now_rfc3339();
        task.updated = now.clone();
        lock.save(&mut task)?;
        let mut wrote = written;
        wrote.push(work_file(&lock.task_path(&task)));
        let kinds = append_journal(
            &lock,
            &mut journal,
            &task.id,
            &self.actor,
            &self.ran,
            &now,
            events,
        )?;
        if !kinds.is_empty() {
            wrote.push(ACTIVITY_FILE.to_string());
        }
        if runtime::after_task_write(&lock, record, effect, &self.actor, &task.id, &now)? {
            wrote.push(RUNTIME_FILE.to_string());
        }
        if let Value::Object(map) = &mut data {
            map.insert("id".into(), json!(task.id));
            map.insert("revision".into(), json!(task.revision));
        }
        Ok(Done {
            data,
            wrote,
            journal: kinds,
            warnings: Vec::new(),
        })
    }

    /// The entry this call makes for its session on the task, when the actor is
    /// an agent in a session (ADR 0021). The entry is written once: an existing
    /// entry is kept, and a call that names a different native id for it is
    /// refused before anything is written. A human's session is not recorded.
    fn session_entry(&self, task: &Task) -> Result<Option<(String, SessionEntry)>, Failure> {
        let (Some(session), Some(role)) = (self.actor.session.as_deref(), self.actor.role) else {
            return Ok(None);
        };
        let native = self.ran.native.clone().unwrap_or_default();
        if let Some(existing) = task.sessions.get(session) {
            if !native.is_empty() && native != existing.native {
                return Err(Failure::new(
                    Code::IdentityConflict,
                    format!(
                        "session {session} on {} is recorded with native id `{}`; this call names `{native}`",
                        task.id, existing.native
                    ),
                )
                .remedy("a session keeps the native id of its first write"));
            }
            return Ok(None);
        }
        let mut entry = SessionEntry::new(&self.actor.id, role);
        entry.harness = self.ran.harness.clone().unwrap_or_default();
        entry.model = self.ran.model.clone().unwrap_or_default();
        entry.native = native;
        Ok(Some((session.to_string(), entry)))
    }
}

/// The project's journal under the lock.
///
/// A journal that does not parse, that holds events this reader cannot
/// read, or whose schema version is newer than talita knows, refuses the whole call before anything is written: rewriting it
/// would lose the events it cannot read (ADR 0018).
pub fn read_journal(lock: &ProjectLock<'_>) -> Result<Activity, Failure> {
    match Activity::read(&lock.activity_path()) {
        Ok(journal) if journal.unreadable > 0 => Err(Failure::from(StoreError::JournalUnreadable(
            journal.unreadable,
        ))),
        Ok(journal) => {
            lock.writable_activity(&journal)?;
            Ok(journal)
        }
        Err(ActivityError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(Activity::default())
        }
        Err(error) => Err(Failure::new(Code::StoreUnreadable, error.to_string())
            .remedy(crate::error::JOURNAL_REMEDY)),
    }
}

/// The statuses of a task's dependencies, read one by one. A dependency the
/// project does not hold has none; one whose file does not parse refuses the
/// call by name, as a silent "not done" would hide the damage.
pub fn dependency_statuses(
    store: &Store,
    task: &Task,
) -> Result<BTreeMap<String, Status>, Failure> {
    let mut statuses = BTreeMap::new();
    for dependency in &task.depends_on {
        match store.load(dependency) {
            Ok(found) => {
                statuses.insert(dependency.clone(), found.status);
            }
            Err(StoreError::NotFound(_)) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(statuses)
}

/// Append a call's events to the journal and write it, atomically. Returns
/// the kinds appended, oldest first. Every event carries the call's model and
/// harness when it named them, and the acting agent's session (ADR 0018).
pub fn append_journal(
    lock: &ProjectLock<'_>,
    journal: &mut Activity,
    task: &str,
    actor: &Actor,
    ran: &Ran,
    at: &str,
    events: Vec<NewEvent>,
) -> Result<Vec<String>, Failure> {
    if events.is_empty() {
        return Ok(Vec::new());
    }
    let events = events
        .into_iter()
        .map(|event| (task.to_string(), event))
        .collect();
    append_events(lock, journal, None, actor, ran, at, events)
}

/// Append a batch write's events, each naming `batch` and its member when it
/// names one (an empty task), and write the journal (TM § 11.1).
pub fn append_batch_journal(
    lock: &ProjectLock<'_>,
    journal: &mut Activity,
    batch: &str,
    actor: &Actor,
    ran: &Ran,
    at: &str,
    events: Vec<(String, NewEvent)>,
) -> Result<Vec<String>, Failure> {
    append_events(lock, journal, Some(batch), actor, ran, at, events)
}

fn append_events(
    lock: &ProjectLock<'_>,
    journal: &mut Activity,
    batch: Option<&str>,
    actor: &Actor,
    ran: &Ran,
    at: &str,
    events: Vec<(String, NewEvent)>,
) -> Result<Vec<String>, Failure> {
    if events.is_empty() {
        return Ok(Vec::new());
    }
    let by = by(actor);
    let mut kinds = Vec::with_capacity(events.len());
    for (task, event) in events {
        kinds.push(event.kind.as_str().to_string());
        let mut appended = ActivityEvent {
            extra: Default::default(),
            at: at.to_string(),
            kind: event.kind,
            task,
            by: by.clone(),
            model: ran.model.clone(),
            harness: ran.harness.clone(),
            session: actor.session.clone(),
            note: event.note,
        };
        appended.set_native(ran.native.as_deref());
        appended.set_batch(batch);
        journal.events.push(appended);
    }
    lock.write_activity(journal)?;
    Ok(kinds)
}

/// The word the journal stores as `by`: the actor's role, or `human`
/// (ADR 0018).
fn by(actor: &Actor) -> String {
    actor
        .role
        .map(|role| role.as_str().to_string())
        .unwrap_or_else(|| "human".to_string())
}

/// A work file's path relative to `coding-crew/`.
pub fn work_file(path: &std::path::Path) -> String {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    format!("{WORK_DIR}/{name}")
}

/// A cancelled task refuses every later write.
pub fn refuse_cancelled(task: &Task) -> Result<(), Failure> {
    if let Some(cancelled) = &task.overlays.cancelled {
        return Err(Failure::new(
            Code::TaskCancelled,
            format!("{} is cancelled: {}", task.id, cancelled.reason),
        ));
    }
    Ok(())
}

/// Section ownership (roles.md), as talita's codes.
pub fn own(section: Section, actor: &Actor, task: &Task) -> Result<(), Failure> {
    authorize(section, actor, task.status).map_err(|error| match error {
        OwnershipError::NoOwner(_) => Failure::new(Code::Internal, error.to_string()),
        OwnershipError::NotAnAgent(_) => {
            let remedy = owner(section, task.status)
                .and_then(|owning| owning.role())
                .map(|role| format!("act as --role {}", role.as_str()))
                .unwrap_or_else(|| "an agent with the owning role writes it".to_string());
            Failure::new(Code::ActorNotAgent, error.to_string()).remedy(remedy)
        }
        OwnershipError::NotOwned { role, .. } => {
            Failure::new(Code::SectionNotOwned, error.to_string())
                .remedy(format!("act as --role {}", role.as_str()))
        }
    })
}

/// Whether the task is before approval: `draft` or `groomed`.
pub fn pre_approval(task: &Task) -> bool {
    matches!(task.status, Status::Draft | Status::Groomed)
}

/// Intent, scope and criteria are frozen from `approved` on (ADR 0013); the
/// remedy is a child task.
pub fn refuse_frozen(task: &Task, section: Section) -> Result<(), Failure> {
    if pre_approval(task) {
        return Ok(());
    }
    Err(Failure::new(
        Code::SectionFrozen,
        format!(
            "{} of {} is frozen: the task is {}",
            section.as_str(),
            task.id,
            task.status.as_str()
        ),
    )
    .remedy(format!(
        "talita task create --parent {} --title <t>",
        task.id
    )))
}

/// A verb that runs only before approval, on a section that is not frozen.
pub fn require_pre_approval(task: &Task, verb: &str) -> Result<(), Failure> {
    if pre_approval(task) {
        return Ok(());
    }
    Err(Failure::new(
        Code::StatusWrong,
        format!(
            "{verb} runs in draft or groomed; {} is {}",
            task.id,
            task.status.as_str()
        ),
    ))
}

/// A text value: `@<path>` reads a file, `@-` stdin, `@@` escapes a literal
/// `@`, anything else is itself. Stored verbatim (ADR 0009).
pub fn text(flag: &str, value: &str) -> Result<String, Failure> {
    let read = if let Some(literal) = value.strip_prefix("@@") {
        Ok(format!("@{literal}"))
    } else if value == "@-" {
        let mut buffer = String::new();
        std::io::stdin()
            .read_to_string(&mut buffer)
            .map(|_| buffer)
            .map_err(|e| format!("reading stdin: {e}"))
    } else if let Some(path) = value.strip_prefix('@') {
        std::fs::read_to_string(path).map_err(|e| format!("reading {path}: {e}"))
    } else {
        Ok(value.to_string())
    };
    read.map_err(|message| Failure::new(Code::InputInvalid, format!("{flag}: {message}")))
}

/// A text value that must not be empty.
pub fn required_text(flag: &str, value: &str) -> Result<String, Failure> {
    let text = text(flag, value)?;
    if text.trim().is_empty() {
        return Err(Failure::new(Code::InputInvalid, format!("{flag} is empty")));
    }
    Ok(text)
}

/// A duration: a whole number above zero and a unit, `30s`, `5m`, `2h` or
/// `1d`. A lease or a timeout that is zero would already be over.
pub fn duration(flag: &str, value: &str) -> Result<Duration, Failure> {
    let seconds = [("s", 1u64), ("m", 60), ("h", 3_600), ("d", 86_400)]
        .iter()
        .find_map(|(unit, seconds)| value.strip_suffix(unit).map(|count| (count, *seconds)));
    let Some((count, seconds)) = seconds else {
        return Err(not_a_duration(flag, value));
    };
    let count: u64 = count.parse().map_err(|_| not_a_duration(flag, value))?;
    if count == 0 {
        return Err(Failure::new(
            Code::InputInvalid,
            format!(
                "{flag} `{value}` is zero; write a duration above zero, such as 30s, 5m, 2h or 1d"
            ),
        ));
    }
    let seconds = count
        .checked_mul(seconds)
        .ok_or_else(|| too_long(flag, value))?;
    let duration = Duration::from_secs(seconds);
    // A duration the wait's deadline cannot hold (A-F8): refused here, at the
    // flag, rather than at the deadline that would overflow.
    if Instant::now().checked_add(duration).is_none() {
        return Err(too_long(flag, value));
    }
    Ok(duration)
}

fn too_long(flag: &str, value: &str) -> Failure {
    Failure::new(
        Code::InputInvalid,
        format!("{flag} `{value}` is too long: no deadline holds it"),
    )
    .remedy("write a shorter one, such as 30s, 5m, 2h or 1d")
}

fn not_a_duration(flag: &str, value: &str) -> Failure {
    Failure::new(
        Code::InputInvalid,
        format!("{flag} `{value}` is not a duration; write 30s, 5m, 2h or 1d"),
    )
}

/// A title: one non-empty line.
pub fn title(value: &str) -> Result<String, Failure> {
    let title = required_text("--title", value)?;
    let title = title.strip_suffix('\n').unwrap_or(&title).to_string();
    if title.contains(['\n', '\r']) {
        return Err(Failure::new(Code::InputInvalid, "--title is one line"));
    }
    Ok(title)
}

/// The next per-task part id: `<prefix>-nn`, one past the highest held.
pub fn next_part_id<'a>(prefix: &str, held: impl Iterator<Item = &'a str>) -> String {
    let highest = held
        .filter_map(|id| {
            id.strip_prefix(prefix)?
                .strip_prefix('-')?
                .parse::<u32>()
                .ok()
        })
        .max()
        .unwrap_or(0);
    format!("{prefix}-{:02}", highest + 1)
}

/// A part the task does not hold.
pub fn part_not_found(task: &Task, part: &str) -> Failure {
    Failure::new(Code::PartNotFound, format!("{} has no {part}", task.id))
        .remedy(format!("talita task show {}", task.id))
}
