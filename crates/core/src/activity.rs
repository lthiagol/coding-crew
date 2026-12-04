//! The project's activity journal: what happened, in the record's order.
//!
//! The kinds are provisional: nothing writes the file yet, and the writer
//! settles them. The home is `coding-crew/activity.json`, beside `work/`.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// What happened to a task, or to a batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Created,
    Groomed,
    Approved,
    Claimed,
    Released,
    Started,
    RoundFiled,
    ReviewRequested,
    FindingRaised,
    FindingResolved,
    /// An item was raised from a finding the orchestrator settled (ADR 0025).
    ItemRaised,
    ChangesRequested,
    Remediated,
    /// The last review round's low and medium findings became items and the
    /// task is done (ADR 0025).
    Settled,
    Escalated,
    Completed,
    Resumed,
    Reopened,
    Blocked,
    Unblocked,
    Deferred,
    Undeferred,
    Cancelled,
    Commented,
    BatchCreated,
    BatchRetitled,
    BatchAdded,
    BatchRemoved,
    BatchMoved,
    BatchCancelled,
}

impl EventKind {
    /// A `batch_*` kind: it names a batch, and may name no task.
    pub fn is_batch(self) -> bool {
        matches!(
            self,
            EventKind::BatchCreated
                | EventKind::BatchRetitled
                | EventKind::BatchAdded
                | EventKind::BatchRemoved
                | EventKind::BatchMoved
                | EventKind::BatchCancelled
        )
    }

    /// The word the journal stores and the Overview shows.
    pub fn as_str(self) -> &'static str {
        match self {
            EventKind::Created => "created",
            EventKind::Groomed => "groomed",
            EventKind::Approved => "approved",
            EventKind::Claimed => "claimed",
            EventKind::Released => "released",
            EventKind::Started => "started",
            EventKind::RoundFiled => "round_filed",
            EventKind::ReviewRequested => "review_requested",
            EventKind::FindingRaised => "finding_raised",
            EventKind::FindingResolved => "finding_resolved",
            EventKind::ItemRaised => "item_raised",
            EventKind::ChangesRequested => "changes_requested",
            EventKind::Remediated => "remediated",
            EventKind::Settled => "settled",
            EventKind::Escalated => "escalated",
            EventKind::Completed => "completed",
            EventKind::Resumed => "resumed",
            EventKind::Reopened => "reopened",
            EventKind::Blocked => "blocked",
            EventKind::Unblocked => "unblocked",
            EventKind::Deferred => "deferred",
            EventKind::Undeferred => "undeferred",
            EventKind::Cancelled => "cancelled",
            EventKind::Commented => "commented",
            EventKind::BatchCreated => "batch_created",
            EventKind::BatchRetitled => "batch_retitled",
            EventKind::BatchAdded => "batch_added",
            EventKind::BatchRemoved => "batch_removed",
            EventKind::BatchMoved => "batch_moved",
            EventKind::BatchCancelled => "batch_cancelled",
        }
    }
}

/// One line of the journal. Reading one refuses a non-batch kind that names
/// no task (TM § 11.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawEvent")]
pub struct ActivityEvent {
    /// When it happened, RFC 3339.
    pub at: String,
    pub kind: EventKind,
    /// The task id it happened to. A batch event that names no member
    /// carries none, and reads as empty (TM § 11.1).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub task: String,
    /// The actor's role or kind: `runner`, `reviewer`, `human`, `orchestrator`.
    pub by: String,
    /// The model that ran it, when the call named one (ADR 0018).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The harness that ran it, when the call named one (ADR 0018).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    /// The acting agent's session, when the actor is an agent (ADR 0018). A
    /// human's session is not recorded (ADR 0015).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// One line of free text, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Fields this version does not know, carried through a save.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// An event as written, before the task rule is checked.
#[derive(Deserialize)]
struct RawEvent {
    at: String,
    kind: EventKind,
    #[serde(default)]
    task: String,
    by: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    harness: Option<String>,
    #[serde(default)]
    session: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(flatten)]
    extra: crate::Extra,
}

impl TryFrom<RawEvent> for ActivityEvent {
    type Error = String;

    fn try_from(raw: RawEvent) -> Result<Self, Self::Error> {
        // Only a batch event may name no task.
        if raw.task.is_empty() && !raw.kind.is_batch() {
            return Err(format!("a {} event names no task", raw.kind.as_str()));
        }
        Ok(ActivityEvent {
            at: raw.at,
            kind: raw.kind,
            task: raw.task,
            by: raw.by,
            model: raw.model,
            harness: raw.harness,
            session: raw.session,
            note: raw.note,
            extra: raw.extra,
        })
    }
}

impl ActivityEvent {
    /// The harness's own session id the call named, when it named one
    /// (ADR 0021). It rides in the event's extra fields, so an event built by a
    /// reader that predates the field keeps its shape on a save.
    pub fn native(&self) -> Option<&str> {
        self.extra
            .get(NATIVE_FIELD)
            .and_then(|value| value.as_str())
    }

    /// Names the harness's own session id, or clears it when `native` is none.
    pub fn set_native(&mut self, native: Option<&str>) {
        match native {
            Some(native) => {
                self.extra.insert(
                    NATIVE_FIELD.to_string(),
                    serde_json::Value::String(native.to_string()),
                );
            }
            None => {
                self.extra.remove(NATIVE_FIELD);
            }
        }
    }
}

impl ActivityEvent {
    /// The batch a batch event happened to (TM § 11.1). It rides in the
    /// event's extra fields, so a reader that predates it keeps its shape.
    pub fn batch(&self) -> Option<&str> {
        self.extra.get(BATCH_FIELD).and_then(|value| value.as_str())
    }

    /// Names the batch, or clears it when `batch` is none.
    pub fn set_batch(&mut self, batch: Option<&str>) {
        match batch {
            Some(batch) => {
                self.extra.insert(
                    BATCH_FIELD.to_string(),
                    serde_json::Value::String(batch.to_string()),
                );
            }
            None => {
                self.extra.remove(BATCH_FIELD);
            }
        }
    }
}

/// The event field that carries a batch event's batch id (TM § 11.1).
pub const BATCH_FIELD: &str = "batch";

/// The event field that carries the harness's own session id (ADR 0021).
pub const NATIVE_FIELD: &str = "native";

/// The journal's schema version this code knows. A journal without one reads
/// as this version.
pub const ACTIVITY_SCHEMA_VERSION: u32 = 1;

/// The journal, as the file holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    /// The file's schema version, when it names one.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::lenient_optional_schema_version"
    )]
    pub schema_version: Option<u32>,
    #[serde(default)]
    pub events: Vec<ActivityEvent>,
    /// The events the journal holds that this reader could not read: an
    /// unknown kind, or a missing field. They are counted, not fatal.
    #[serde(default, skip)]
    pub unreadable: usize,
    /// Top-level fields this version does not know, carried through a save.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// The journal before its events are read: the file's own list.
#[derive(Deserialize)]
struct RawActivity {
    #[serde(default, deserialize_with = "crate::lenient_optional_schema_version")]
    schema_version: Option<u32>,
    #[serde(default)]
    events: Vec<serde_json::Value>,
    #[serde(flatten)]
    extra: crate::Extra,
}

impl Activity {
    /// Read a journal from a file.
    ///
    /// One bad event does not blank the history: the reader keeps the events
    /// it can read and counts the ones it cannot.
    pub fn read(path: &std::path::Path) -> Result<Self, ActivityError> {
        let text = std::fs::read_to_string(path)?;
        Self::from_json(&text)
    }

    /// Read a journal from its JSON text.
    pub fn from_json(text: &str) -> Result<Self, ActivityError> {
        let raw: RawActivity = serde_json::from_str(text)?;
        let mut events = Vec::new();
        let mut unreadable = 0;
        for value in raw.events {
            match serde_json::from_value::<ActivityEvent>(value) {
                Ok(event) => events.push(event),
                Err(_) => unreadable += 1,
            }
        }
        Ok(Activity {
            schema_version: raw.schema_version,
            events,
            unreadable,
            extra: raw.extra,
        })
    }

    /// Whether the file names a schema version newer than this code knows.
    pub fn is_newer(&self) -> bool {
        self.schema_version
            .is_some_and(|version| version > ACTIVITY_SCHEMA_VERSION)
    }

    /// Whether the journal holds no events.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Whether the history is there to read.
    pub fn has_events(&self) -> bool {
        !self.events.is_empty() || self.unreadable > 0
    }
}

/// Why a journal could not be read.
///
/// A file that cannot be read and a file that does not parse are different
/// failures, as they are for the runtime record.
#[derive(Debug, Error)]
pub enum ActivityError {
    #[error("failed to read the journal: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to parse the journal: {0}")]
    Parse(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_event_without_a_task_does_not_deserialize() {
        for text in [
            r#"{"at": "2026-12-02T09:00Z", "kind": "created", "by": "runner"}"#,
            r#"{"at": "2026-12-02T09:00Z", "kind": "created", "task": "", "by": "runner"}"#,
        ] {
            assert!(
                serde_json::from_str::<ActivityEvent>(text).is_err(),
                "{text}"
            );
        }
        let text =
            r#"{"events": [{"at": "2026-12-02T09:00Z", "kind": "created", "by": "runner"}]}"#;
        let activity = Activity::from_json(text).expect("a journal");
        assert_eq!((activity.events.len(), activity.unreadable), (0, 1));
    }

    #[test]
    fn a_batch_event_carries_its_batch_and_may_name_no_task() {
        let text = r#"{"events": [
            {"at": "2026-12-02T09:00Z", "kind": "batch_created", "batch": "BAT01", "by": "creator"},
            {"at": "2026-12-02T09:01Z", "kind": "batch_added", "task": "TSK01", "batch": "BAT01", "by": "creator"}
        ]}"#;
        let activity = Activity::from_json(text).expect("a journal");
        assert_eq!(activity.unreadable, 0);
        let created = &activity.events[0];
        assert_eq!(created.kind.as_str(), "batch_created");
        assert_eq!(
            (created.task.as_str(), created.batch()),
            ("", Some("BAT01"))
        );
        assert_eq!(activity.events[1].task, "TSK01");
        let json = serde_json::to_value(created).expect("an event");
        assert!(json.get("task").is_none());
        assert_eq!(json["batch"], "BAT01");
        let mut event = activity.events[1].clone();
        event.set_batch(None);
        assert!(event.batch().is_none());
        event.set_batch(Some("BAT02"));
        assert_eq!(serde_json::to_value(&event).unwrap()["batch"], "BAT02");
    }

    #[test]
    fn unknown_fields_round_trip_at_the_top_and_on_events() {
        let text = r#"{"schema_version": 2, "future": 1, "events": [
            {"at": "2026-11-01T09:00Z", "kind": "created", "task": "TSK01", "by": "human", "context": "x"}
        ]}"#;
        let activity = Activity::from_json(text).expect("a journal");
        assert!(activity.is_newer());
        let json = serde_json::to_value(&activity).expect("a journal");
        assert_eq!(json["future"], 1);
        assert_eq!(json["events"][0]["context"], "x");
        assert!(!Activity::from_json(r#"{"events": []}"#).unwrap().is_newer());
    }

    #[test]
    fn a_journal_reads_its_events_in_file_order() {
        let text = r#"{
          "events": [
            {"at": "2026-11-01T09:00Z", "kind": "created", "task": "TSK01", "by": "human"},
            {"at": "2026-11-02T09:00Z", "kind": "finding_raised", "task": "TSK01", "by": "reviewer", "note": "raised FIND-01"}
          ]
        }"#;
        let activity: Activity = serde_json::from_str(text).expect("a journal");
        assert_eq!(activity.events.len(), 2);
        assert_eq!(activity.events[0].kind, EventKind::Created);
        assert!(activity.events[0].note.is_none());
        assert_eq!(activity.events[1].note.as_deref(), Some("raised FIND-01"));
        assert_eq!(activity.events[1].kind.as_str(), "finding_raised");
    }

    #[test]
    fn an_event_without_a_model_a_harness_or_a_session_reads_and_keys_none() {
        let event: ActivityEvent = serde_json::from_str(
            r#"{"at": "2026-11-01T09:00Z", "kind": "created", "task": "TSK01", "by": "human"}"#,
        )
        .expect("an event");
        assert!(event.model.is_none());
        assert!(event.harness.is_none());
        assert!(event.session.is_none());
        let json = serde_json::to_value(&event).expect("an event");
        assert!(json.get("model").is_none(), "{json}");
        assert!(json.get("harness").is_none(), "{json}");
        assert!(json.get("session").is_none(), "{json}");
    }

    #[test]
    fn an_event_with_a_model_a_harness_and_a_session_round_trips() {
        let event = ActivityEvent {
            extra: Default::default(),
            at: "2026-11-01T09:00Z".to_string(),
            kind: EventKind::Completed,
            task: "TSK01".to_string(),
            by: "runner".to_string(),
            model: Some("deepseek-v4.1-flash".to_string()),
            harness: Some("opencode".to_string()),
            session: Some("ses-runner-runner-1-abcdefghijkl".to_string()),
            note: None,
        };
        let text = serde_json::to_string(&event).expect("an event");
        let read: ActivityEvent = serde_json::from_str(&text).expect("an event");
        assert_eq!(read, event);
        let json = serde_json::to_value(&event).expect("an event");
        assert_eq!(
            json["session"], "ses-runner-runner-1-abcdefghijkl",
            "{json}"
        );
    }

    #[test]
    fn an_event_carries_the_native_id_at_the_top_level() {
        let mut event = ActivityEvent {
            extra: Default::default(),
            at: "2026-11-01T09:00Z".to_string(),
            kind: EventKind::Started,
            task: "TSK01".to_string(),
            by: "orchestrator".to_string(),
            model: Some("claude-opus-5-5".to_string()),
            harness: Some("claude".to_string()),
            session: Some("ses-runner-builder-1".to_string()),
            note: None,
        };
        event.set_native(Some("ses-claude-native"));
        let json = serde_json::to_value(&event).expect("an event");
        assert_eq!(json["native"], "ses-claude-native", "{json}");
        let read: ActivityEvent = serde_json::from_value(json).expect("an event");
        assert_eq!(read.native(), Some("ses-claude-native"));
        event.set_native(None);
        let json = serde_json::to_value(&event).expect("an event");
        assert!(json.get("native").is_none(), "{json}");
    }

    #[test]
    fn an_empty_journal_has_no_events() {
        let activity: Activity = serde_json::from_str("{}").expect("a journal");
        assert!(activity.is_empty());
    }

    #[test]
    fn every_kind_keeps_its_stored_word() {
        let words = [
            (EventKind::Created, "created"),
            (EventKind::Groomed, "groomed"),
            (EventKind::Approved, "approved"),
            (EventKind::Claimed, "claimed"),
            (EventKind::Released, "released"),
            (EventKind::Started, "started"),
            (EventKind::RoundFiled, "round_filed"),
            (EventKind::ReviewRequested, "review_requested"),
            (EventKind::FindingRaised, "finding_raised"),
            (EventKind::FindingResolved, "finding_resolved"),
            (EventKind::ItemRaised, "item_raised"),
            (EventKind::ChangesRequested, "changes_requested"),
            (EventKind::Remediated, "remediated"),
            (EventKind::Settled, "settled"),
            (EventKind::Escalated, "escalated"),
            (EventKind::Completed, "completed"),
            (EventKind::Resumed, "resumed"),
            (EventKind::Reopened, "reopened"),
            (EventKind::Blocked, "blocked"),
            (EventKind::Unblocked, "unblocked"),
            (EventKind::Deferred, "deferred"),
            (EventKind::Undeferred, "undeferred"),
            (EventKind::Cancelled, "cancelled"),
            (EventKind::Commented, "commented"),
        ];
        for (kind, word) in words {
            assert_eq!(kind.as_str(), word);
            let json = serde_json::to_string(&kind).expect("a kind");
            assert_eq!(json, format!("\"{word}\""));
        }
    }

    #[test]
    fn a_journal_that_does_not_parse_is_a_parse_failure() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let dir = scratch.path();
        let path = dir.join("activity.json");
        std::fs::write(&path, "{ not json").expect("a broken journal");
        let error = Activity::read(&path).expect_err("a broken journal");
        assert!(matches!(&error, ActivityError::Parse(_)), "{error:?}");
        assert!(error.to_string().contains("parse"), "{error}");
    }

    #[test]
    fn a_bad_event_is_counted_and_the_readable_events_stay() {
        let text = r#"{
          "events": [
            {"at": "2026-11-01T09:00Z", "kind": "created", "task": "TSK01", "by": "human"},
            {"at": "2026-11-02T09:00Z", "kind": "not_a_kind", "task": "TSK01", "by": "human"},
            {"at": "2026-11-03T09:00Z", "kind": "claimed", "by": "runner"},
            {"at": "2026-11-04T09:00Z", "kind": "completed", "task": "TSK01", "by": "reviewer"}
          ]
        }"#;
        let activity = Activity::from_json(text).expect("a journal with bad events");
        assert_eq!(activity.events.len(), 2);
        assert_eq!(activity.events[0].kind, EventKind::Created);
        assert_eq!(activity.events[1].kind, EventKind::Completed);
        assert_eq!(activity.unreadable, 2);
        assert!(activity.has_events());
        assert!(!activity.is_empty());
    }

    #[test]
    fn a_journal_whose_events_are_not_a_list_does_not_parse() {
        let error = Activity::from_json(r#"{"events": "not a list"}"#)
            .expect_err("the journal has no list of events");
        assert!(matches!(&error, ActivityError::Parse(_)), "{error:?}");
    }

    #[test]
    fn a_journal_that_is_not_there_is_an_io_failure() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let path = scratch.path().join("no-journal").join("activity.json");
        let error = Activity::read(&path).expect_err("no journal");
        assert!(matches!(&error, ActivityError::Io(_)), "{error:?}");
        assert!(error.to_string().contains("read"), "{error}");
    }

    #[test]
    fn a_parse_failure_is_a_parse_failure_in_both_readers() {
        // The journal's reader and the runtime record's reader agree in
        // kind: a file that does not parse is a parse failure in both.
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let dir = scratch.path();
        let journal = dir.join("activity.json");
        let record = dir.join("runtime.json");
        std::fs::write(&journal, "{").expect("a broken journal");
        std::fs::write(&record, "{").expect("a broken record");
        let journal = Activity::read(&journal).expect_err("a broken journal");
        let record = crate::runtime::Runtime::read(&record).expect_err("a broken runtime record");
        assert!(matches!(&journal, ActivityError::Parse(_)), "{journal:?}");
        assert!(
            matches!(&record, crate::RuntimeError::Parse(_)),
            "{record:?}"
        );
    }
}
