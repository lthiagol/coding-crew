//! `journal show`: the project's record of moves, oldest first.
//! `journal repair`: moves malformed events aside and leaves unknown kinds in
//! place.

use std::io::Write;

use coding_crew_core::activity::{
    PassThrough, entry_round_trips, is_pass_through, raw_event_entries,
};
use coding_crew_core::store::ACTIVITY_FILE;
use coding_crew_core::{Activity, ActivityError, ActivityEvent, ActorKind, EventKind, Role};
use serde_json::{Value, json};

use crate::envelope::Done;
use crate::error::{Code, Failure, JOURNAL_REMEDY};
use crate::project::Project;
use crate::runtime::aside_path;
use crate::write::Call;

/// The filters of `journal show`. An empty `kinds` keeps every kind.
pub struct Filter<'a> {
    pub task: Option<&'a str>,
    pub kinds: &'a [String],
    pub since: Option<&'a str>,
    pub limit: Option<usize>,
}

/// `journal show`: the events oldest first, and how many this reader could
/// not read. A project with no journal has an empty one.
pub fn show(project: &Project, filter: &Filter<'_>) -> Result<Done, Failure> {
    let kinds = filter
        .kinds
        .iter()
        .map(|kind| parse_kind(kind))
        .collect::<Result<Vec<_>, _>>()?;
    let since = filter.since.map(parse_since).transpose()?;
    let journal = read(project)?;
    let unreadable = journal.unreadable;
    let mut events: Vec<ActivityEvent> = journal
        .events
        .into_iter()
        .filter(|event| filter.task.is_none_or(|task| event.task == task))
        .filter(|event| kinds.is_empty() || kinds.contains(&event.kind))
        .filter(|event| {
            since.is_none_or(|since| {
                coding_crew_core::parse_rfc3339(&event.at).is_some_and(|at| at >= since)
            })
        })
        .collect();
    if let Some(limit) = filter.limit
        && events.len() > limit
    {
        events.drain(..events.len() - limit);
    }
    Ok(Done::data(json!({
        "events": events,
        "unreadable": unreadable,
    })))
}

/// The journal, or an empty one when the project has none.
fn read(project: &Project) -> Result<Activity, Failure> {
    match Activity::read(&project.store.activity_path()) {
        Ok(journal) => Ok(journal),
        Err(ActivityError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(Activity::default())
        }
        Err(error) => {
            Err(Failure::new(Code::StoreUnreadable, error.to_string()).remedy(JOURNAL_REMEDY))
        }
    }
}

/// `journal repair`: every malformed event, and every fragment of a journal
/// that does not parse, goes to `activity.json.bad-<stamp>`; an event of an
/// unknown kind stays in place (ADR 0018). The journal is rewritten with the
/// readable and pass-through events in their order. Nothing is deleted: a
/// journal that did not parse is also kept whole in the `.bad` file. A clean
/// journal is left untouched. The human's or the orchestrator's.
pub fn repair(call: &Call) -> Result<Done, Failure> {
    let actor = &call.actor;
    if actor.kind != ActorKind::Human && actor.role != Some(Role::Orchestrator) {
        return Err(Failure::new(
            Code::RoleWrong,
            "journal repair is the human's or the orchestrator's",
        )
        .remedy("act as --role orchestrator"));
    }
    let lock = call.project.store.lock()?;
    let path = lock.activity_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Done::data(json!({ "kept": 0, "moved": 0 })));
        }
        Err(error) => return Err(Failure::internal(format!("reading the journal: {error}"))),
    };
    let sorted = sort(&text);
    lock.writable_activity(&Activity {
        schema_version: sorted.schema_version,
        ..Activity::default()
    })?;
    let kept = sorted.kept.len() + sorted.pass_through.len();
    let moved = sorted.bad_events.len() + sorted.fragments.len();
    if moved == 0 && sorted.parsed {
        return Ok(Done::data(json!({ "kept": kept, "moved": 0 })));
    }
    let now = coding_crew_core::now_rfc3339();
    let aside = aside_path(&path, &now);
    let bad = json!({
        "from": ACTIVITY_FILE,
        "at": now,
        "events": sorted.bad_events,
        "fragments": sorted.fragments,
        "original": text,
    });
    let body = serde_json::to_string_pretty(&bad).map_err(Failure::internal)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&aside)
        .and_then(|mut file| {
            file.write_all(body.as_bytes())?;
            file.write_all(b"\n")?;
            file.sync_all()
        })
        .map_err(|e| Failure::internal(format!("writing {}: {e}", aside.display())))?;
    lock.write_activity(&Activity {
        extra: sorted.extra,
        schema_version: sorted.schema_version,
        events: sorted.kept,
        pass_through: sorted.pass_through,
        unreadable: 0,
    })?;
    let name = aside
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    Ok(Done {
        data: json!({ "kept": kept, "moved": moved, "moved_aside": name }),
        wrote: vec![name, ACTIVITY_FILE.to_string()],
        journal: Vec::new(),
        warnings: Vec::new(),
    })
}

/// A journal's text sorted into the events this reader reads and the rest.
#[derive(Debug, Default)]
struct Sorted {
    /// Whether the whole file parsed as a journal.
    parsed: bool,
    kept: Vec<ActivityEvent>,
    /// Events of an unknown kind, kept verbatim in their place.
    pass_through: Vec<PassThrough>,
    /// Entries that are JSON but malformed events.
    bad_events: Vec<Value>,
    /// Text that is not JSON at all.
    fragments: Vec<String>,
    /// The file's schema version and other top-level fields, when it parsed.
    schema_version: Option<u32>,
    extra: coding_crew_core::Extra,
}

fn sort(text: &str) -> Sorted {
    let mut sorted = Sorted::default();
    if let Ok(Value::Object(mut file)) = serde_json::from_str::<Value>(text)
        && let Some(Value::Array(events)) = file.remove("events").or(Some(Value::Array(vec![])))
    {
        sorted.parsed = true;
        sorted.schema_version = file
            .remove("schema_version")
            .filter(|v| !v.is_null())
            .map(|v| coding_crew_core::judge_schema_version(&v));
        sorted.extra = file.into_iter().collect();
        let raw_entries = raw_event_entries(text);
        let entries_match = raw_entries
            .as_ref()
            .is_some_and(|entries| entries.len() == events.len());
        for (index, value) in events.into_iter().enumerate() {
            let raw = raw_entries.as_ref().map(|entries| {
                if entries_match {
                    entries.get(index).copied().unwrap_or("")
                } else {
                    ""
                }
            });
            sorted.take(value, raw);
        }
        return sorted;
    }
    salvage(text, &mut sorted);
    sorted
}

impl Sorted {
    fn take(&mut self, value: Value, raw: Option<&str>) {
        if raw.is_some_and(|raw| !entry_round_trips(raw)) {
            self.bad_events.push(value);
            return;
        }
        if is_pass_through(&value) {
            self.pass_through.push(PassThrough {
                before: Some(self.kept.len()),
                event: value,
            });
            return;
        }
        match serde_json::from_value::<ActivityEvent>(value.clone()) {
            Ok(event) => self.kept.push(event),
            Err(_) => self.bad_events.push(value),
        }
    }

    fn fragment(&mut self, piece: &str) {
        let piece = piece.trim().trim_matches(',').trim();
        if !piece.is_empty() {
            self.fragments.push(piece.to_string());
        }
    }
}

/// Recover the events of a journal that does not parse: each balanced
/// `{…}` inside the `events` array is tried on its own; the text between
/// them that is not a separator is a fragment.
fn salvage(text: &str, sorted: &mut Sorted) {
    let start = text
        .find("\"events\"")
        .and_then(|at| text[at..].find('[').map(|open| at + open + 1));
    let Some(start) = start else {
        sorted.fragment(text);
        return;
    };
    let body = &text[start..];
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut object_at = 0usize;
    let mut loose_at = 0usize;
    for (at, c) in body.char_indices() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' if depth > 0 => in_string = true,
            '{' => {
                if depth == 0 {
                    sorted.fragment(&body[loose_at..at]);
                    object_at = at;
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let piece = &body[object_at..=at];
                    match serde_json::from_str::<Value>(piece) {
                        Ok(value) => sorted.take(value, Some(piece)),
                        Err(_) => sorted.fragment(piece),
                    }
                    loose_at = at + 1;
                }
            }
            ']' if depth == 0 => {
                sorted.fragment(&body[loose_at..at]);
                return;
            }
            _ => {}
        }
    }
    let rest = if depth > 0 { object_at } else { loose_at };
    sorted.fragment(&body[rest..]);
}

fn parse_kind(value: &str) -> Result<EventKind, Failure> {
    serde_json::from_value(json!(value)).map_err(|_| {
        Failure::new(
            Code::InputInvalid,
            format!("kind `{value}` is not a journal kind"),
        )
    })
}

fn parse_since(value: &str) -> Result<i64, Failure> {
    coding_crew_core::parse_rfc3339(value).ok_or_else(|| {
        Failure::new(
            Code::InputInvalid,
            format!("--since `{value}` is not an RFC 3339 instant"),
        )
    })
}
