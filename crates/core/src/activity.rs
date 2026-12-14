//! The project's activity journal: what happened, in the record's order.
//!
//! The kinds are provisional: nothing writes the file yet, and the writer
//! settles them. The home is `coding-crew/activity.json`, beside `work/`.

use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Deserialize, Serialize, Serializer};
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

    /// The kind a stored word names, or `None` when this build does not know
    /// it. An unknown word is a pass-through event (ADR 0018).
    pub fn from_word(word: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::String(word.to_string())).ok()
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

/// An event of a kind this build does not know, kept verbatim so a save
/// carries it through in its place (ADR 0018).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassThrough {
    /// The index of the known event that followed it. A trailing pass-through
    /// is anchored at `events.len()`, the index the next appended event takes,
    /// so the appended event stays at the end of the journal.
    pub before: Option<usize>,
    /// The event as the file held it.
    pub event: serde_json::Value,
}

/// Whether a JSON journal entry is an event of a kind this build does not
/// know: an object with a string `kind` that is not one of this build's
/// words. Such an entry is a pass-through: the reader skips it and a save
/// keeps it in place (ADR 0018).
pub fn is_pass_through(value: &serde_json::Value) -> bool {
    value
        .as_object()
        .and_then(|object| object.get("kind"))
        .and_then(|kind| kind.as_str())
        .is_some_and(|kind| EventKind::from_word(kind).is_none())
}

/// Whether a journal entry's JSON value round-trips its raw text unchanged
/// through `serde_json::Value`: no duplicate object keys, and no number or
/// string token `serde_json` would re-spell. An entry that would be altered
/// on a rewrite is unreadable, so the write guard refuses the journal.
pub fn entry_round_trips(raw: &str) -> bool {
    serde_json::from_str::<Faithful>(raw).is_ok() && tokens_round_trip(raw)
}

/// The raw text of each entry in the journal's top-level `events` array.
/// `None` when `text` is not a JSON object with that array.
pub fn raw_event_entries(text: &str) -> Option<Vec<&str>> {
    let bytes = text.as_bytes();
    let mut i = skip_ws(bytes, 0);
    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    i += 1;
    loop {
        i = skip_ws(bytes, i);
        if bytes.get(i) != Some(&b'"') {
            return None;
        }
        let key_start = i;
        let key_end = skip_json_string(bytes, i)?;
        let key: String = serde_json::from_str(&text[key_start..key_end]).ok()?;
        i = skip_ws(bytes, key_end);
        if bytes.get(i) != Some(&b':') {
            return None;
        }
        i = skip_ws(bytes, i + 1);
        let value_end = skip_json_value(bytes, i)?;
        if key == "events" {
            if bytes.get(i) != Some(&b'[') {
                return None;
            }
            return Some(split_json_array(&text[i + 1..value_end - 1]));
        }
        i = skip_ws(bytes, value_end);
        match bytes.get(i) {
            Some(b',') => i += 1,
            Some(b'}') => return None,
            _ => return None,
        }
    }
}

fn split_json_array(inner: &str) -> Vec<&str> {
    let bytes = inner.as_bytes();
    let mut entries = Vec::new();
    let mut i = skip_ws(bytes, 0);
    while i < bytes.len() {
        let Some(end) = skip_json_value(bytes, i) else {
            break;
        };
        entries.push(&inner[i..end]);
        i = skip_ws(bytes, end);
        if bytes.get(i) == Some(&b',') {
            i = skip_ws(bytes, i + 1);
        } else {
            break;
        }
    }
    entries
}

fn skip_ws(bytes: &[u8], mut at: usize) -> usize {
    while at < bytes.len() && bytes[at].is_ascii_whitespace() {
        at += 1;
    }
    at
}

fn skip_json_string(bytes: &[u8], at: usize) -> Option<usize> {
    if bytes.get(at) != Some(&b'"') {
        return None;
    }
    let mut i = at + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

fn skip_json_value(bytes: &[u8], at: usize) -> Option<usize> {
    match bytes.get(at)? {
        b'"' => skip_json_string(bytes, at),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut i = at;
            while i < bytes.len() {
                match bytes[i] {
                    b'"' => i = skip_json_string(bytes, i)?,
                    b'{' | b'[' => {
                        depth += 1;
                        i += 1;
                    }
                    b'}' | b']' => {
                        depth -= 1;
                        i += 1;
                        if depth == 0 {
                            return Some(i);
                        }
                    }
                    _ => i += 1,
                }
            }
            None
        }
        _ => {
            let mut i = at;
            while i < bytes.len()
                && !matches!(bytes[i], b',' | b']' | b'}' | b' ' | b'\n' | b'\r' | b'\t')
            {
                i += 1;
            }
            (i > at).then_some(i)
        }
    }
}

/// A JSON value whose visitor refuses duplicate keys in any object.
struct Faithful;

impl<'de> Deserialize<'de> for Faithful {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct FaithfulVisitor;

        impl<'de> serde::de::Visitor<'de> for FaithfulVisitor {
            type Value = Faithful;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a JSON value with no duplicate keys")
            }

            fn visit_bool<E>(self, _: bool) -> Result<Faithful, E> {
                Ok(Faithful)
            }

            fn visit_i64<E>(self, _: i64) -> Result<Faithful, E> {
                Ok(Faithful)
            }

            fn visit_u64<E>(self, _: u64) -> Result<Faithful, E> {
                Ok(Faithful)
            }

            fn visit_f64<E>(self, _: f64) -> Result<Faithful, E> {
                Ok(Faithful)
            }

            fn visit_str<E>(self, _: &str) -> Result<Faithful, E> {
                Ok(Faithful)
            }

            fn visit_unit<E>(self) -> Result<Faithful, E> {
                Ok(Faithful)
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Faithful, A::Error>
            where
                A: serde::de::SeqAccess<'de>,
            {
                while seq.next_element::<Faithful>()?.is_some() {}
                Ok(Faithful)
            }

            fn visit_map<A>(self, mut map: A) -> Result<Faithful, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut keys = std::collections::BTreeSet::new();
                while let Some(key) = map.next_key::<String>()? {
                    if !keys.insert(key) {
                        return Err(serde::de::Error::custom("duplicate object key"));
                    }
                    let _: Faithful = map.next_value()?;
                }
                Ok(Faithful)
            }
        }

        deserializer.deserialize_any(FaithfulVisitor)
    }
}

/// Whether every string and number token in `raw` is spelled the way
/// `serde_json::Value` would spell it on a rewrite.
fn tokens_round_trip(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let Some(end) = skip_json_string(bytes, i) else {
                    return false;
                };
                let token = &raw[i..end];
                let Ok(decoded) = serde_json::from_str::<String>(token) else {
                    return false;
                };
                if serde_json::to_string(&decoded).ok().as_deref() != Some(token) {
                    return false;
                }
                i = end;
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && matches!(bytes[i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    i += 1;
                }
                let token = &raw[start..i];
                let Ok(number) = serde_json::from_str::<serde_json::Number>(token) else {
                    return false;
                };
                if number.to_string() != token {
                    return false;
                }
            }
            _ => i += 1,
        }
    }
    true
}

/// The journal, as the file holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity {
    /// The file's schema version, when it names one.
    pub schema_version: Option<u32>,
    pub events: Vec<ActivityEvent>,
    /// The events the journal holds that this reader could not read: a
    /// missing field, or a known kind that does not read. They are counted,
    /// not fatal.
    pub unreadable: usize,
    /// Events of a kind this build does not know, kept verbatim in place.
    /// The reader skips them and does not count them unreadable (ADR 0018).
    pub pass_through: Vec<PassThrough>,
    /// Top-level fields this version does not know, carried through a save.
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
        Ok(Self::from_raw(raw, Some(text)))
    }

    fn from_raw(raw: RawActivity, text: Option<&str>) -> Self {
        let raw_entries = text.map(raw_event_entries);
        let entries_match = raw_entries.as_ref().is_none_or(|entries| {
            entries
                .as_ref()
                .is_some_and(|entries| entries.len() == raw.events.len())
        });
        let mut events = Vec::new();
        let mut pass_through = Vec::new();
        let mut pending = Vec::new();
        let mut unreadable = 0;
        for (index, value) in raw.events.into_iter().enumerate() {
            let raw_entry = raw_entries.as_ref().map(|entries| {
                if entries_match {
                    entries
                        .as_ref()
                        .and_then(|entries| entries.get(index).copied())
                        .unwrap_or("")
                } else {
                    ""
                }
            });
            if raw_entry.is_some_and(|raw| !entry_round_trips(raw)) {
                unreadable += 1;
                continue;
            }
            if is_pass_through(&value) {
                pending.push(value);
                continue;
            }
            match serde_json::from_value::<ActivityEvent>(value) {
                Ok(event) => {
                    for event in pending.drain(..) {
                        pass_through.push(PassThrough {
                            before: Some(events.len()),
                            event,
                        });
                    }
                    events.push(event);
                }
                Err(_) => unreadable += 1,
            }
        }
        for event in pending {
            pass_through.push(PassThrough {
                before: Some(events.len()),
                event,
            });
        }
        Activity {
            schema_version: raw.schema_version,
            events,
            unreadable,
            pass_through,
            extra: raw.extra,
        }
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

impl<'de> Deserialize<'de> for Activity {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawActivity::deserialize(deserializer)?;
        Ok(Self::from_raw(raw, None))
    }
}

impl Serialize for Activity {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(None)?;
        if let Some(version) = &self.schema_version {
            map.serialize_entry("schema_version", version)?;
        }
        map.serialize_entry("events", &EventsWithPassThrough { activity: self })?;
        for (key, value) in &self.extra {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

/// The journal's `events` array, with its pass-through entries in place.
struct EventsWithPassThrough<'a> {
    activity: &'a Activity,
}

impl Serialize for EventsWithPassThrough<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let activity = self.activity;
        let mut seq = serializer.serialize_seq(None)?;
        let mut pass_through = activity.pass_through.iter().peekable();
        for (index, event) in activity.events.iter().enumerate() {
            while pass_through
                .peek()
                .is_some_and(|entry| entry.before.is_some_and(|before| before <= index))
            {
                if let Some(entry) = pass_through.next() {
                    seq.serialize_element(&entry.event)?;
                }
            }
            seq.serialize_element(event)?;
        }
        for entry in pass_through {
            seq.serialize_element(&entry.event)?;
        }
        seq.end()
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
        // The unknown kind is a pass-through, not damage; the taskless
        // `claimed` event is damage.
        assert_eq!(activity.unreadable, 1);
        assert_eq!(activity.pass_through.len(), 1);
        assert_eq!(activity.pass_through[0].before, Some(1));
        assert_eq!(activity.pass_through[0].event["kind"], "not_a_kind");
        assert!(activity.has_events());
        assert!(!activity.is_empty());
    }

    #[test]
    fn an_unknown_kind_is_a_pass_through_and_keeps_its_place() {
        let text = r#"{
          "events": [
            {"at": "2026-11-01T09:00Z", "kind": "created", "task": "TSK01", "by": "human"},
            {"at": "2026-11-02T09:00Z", "kind": "not_a_kind", "task": "TSK01", "by": "human", "context": "x"},
            {"kind": "future_without_fields"},
            {"at": "2026-11-04T09:00Z", "kind": "completed", "task": "TSK01", "by": "reviewer"},
            {"at": "2026-11-05T09:00Z", "kind": "also_unknown", "task": "TSK01", "by": "reviewer"}
          ]
        }"#;
        let activity = Activity::from_json(text).expect("a journal with pass-through events");
        assert_eq!(activity.unreadable, 0);
        assert_eq!(activity.events.len(), 2);
        assert_eq!(activity.pass_through.len(), 3);
        assert_eq!(activity.pass_through[0].before, Some(1));
        assert_eq!(activity.pass_through[1].before, Some(1));
        assert_eq!(activity.pass_through[2].before, Some(2));

        let round_trip = serde_json::to_value(&activity).expect("a journal");
        let original: serde_json::Value = serde_json::from_str(text).expect("a journal");
        assert_eq!(round_trip["events"], original["events"]);
        let read: Activity =
            serde_json::from_value(round_trip).expect("the serialized journal reads back");
        assert_eq!(read, activity);

        // A later known event is appended after every pass-through event,
        // including one at the end of the journal.
        let mut grown = activity;
        grown.events.push(ActivityEvent {
            extra: Default::default(),
            at: "2026-11-06T09:00Z".to_string(),
            kind: EventKind::Commented,
            task: "TSK01".to_string(),
            by: "human".to_string(),
            model: None,
            harness: None,
            session: None,
            note: None,
        });
        let json = serde_json::to_value(&grown).expect("a journal");
        let kinds: Vec<&str> = json["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| event["kind"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            [
                "created",
                "not_a_kind",
                "future_without_fields",
                "completed",
                "also_unknown",
                "commented"
            ]
        );
    }

    #[test]
    fn an_entry_a_rewrite_would_alter_is_unreadable() {
        let text = r#"{
          "events": [
            {"at": "2026-11-01T09:00Z", "kind": "created", "task": "TSK01", "by": "human"},
            {"kind": "future_x", "seq": 12345678901234567890123, "dup": 1, "dup": 2},
            {"kind": "future_y", "dup": 1, "dup": 2},
            {"at": "2026-11-02T09:00Z", "kind": "future_z", "task": "TSK01", "by": "human", "note": "\u0061"}
          ]
        }"#;
        let activity = Activity::from_json(text).expect("a journal");
        assert_eq!(activity.events.len(), 1);
        assert_eq!(activity.unreadable, 3);
        assert!(activity.pass_through.is_empty());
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
