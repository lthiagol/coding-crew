use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Who acts on a task. Humans carry no role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    pub id: String,
    pub kind: ActorKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

impl Actor {
    pub fn agent(id: impl Into<String>, role: Role) -> Self {
        Self {
            id: id.into(),
            kind: ActorKind::Agent,
            role: Some(role),
            session: None,
        }
    }

    pub fn human(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: ActorKind::Human,
            role: None,
            session: None,
        }
    }

    pub fn in_session(mut self, session: impl Into<String>) -> Self {
        self.session = Some(session.into());
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActorKind {
    Human,
    Agent,
}

/// The actor roles of the task model: the words a task file holds. `runner` is
/// the role that claims and executes a task; the flow names it `builder`
/// (see [`FlowRole`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Creator,
    Runner,
    Reviewer,
    Orchestrator,
}

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::Creator => "creator",
            Role::Runner => "runner",
            Role::Reviewer => "reviewer",
            Role::Orchestrator => "orchestrator",
        }
    }
}

/// A role in the flow: the seat an agent fills in the crew, or the role an
/// order step names. The flow's code-writing role is the **builder**; the task
/// model calls the same role `runner` in task files, and `runner` is still read
/// here so an older configuration or runtime record loads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FlowRole {
    Creator,
    #[serde(alias = "runner")]
    Builder,
    Reviewer,
    Orchestrator,
}

impl FlowRole {
    /// The word the flow writes and the screens show.
    pub fn as_str(self) -> &'static str {
        match self {
            FlowRole::Creator => "creator",
            FlowRole::Builder => "builder",
            FlowRole::Reviewer => "reviewer",
            FlowRole::Orchestrator => "orchestrator",
        }
    }
}

/// A fresh working session, minted as `talita session new` mints it: writes
/// nothing, and the id is `ses-<role>-<actor>-<12 random base32>` (ADR 0015).
pub fn mint_session(role: &str, actor: &str) -> String {
    format!("ses-{role}-{actor}-{}", random_base32())
}

/// Twelve base32 characters (RFC 4648 alphabet, lower case): 60 random bits.
/// The seventh is kept a letter: it opens the run tag, the last six characters
/// of the session, and herdr refuses a name that starts with a digit.
fn random_base32() -> String {
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    // `RandomState` is seeded from the OS's randomness.
    let mut hasher = RandomState::new().build_hasher();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    hasher.write_u128(nanos);
    hasher.write_u32(std::process::id());
    hasher.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    let mut bits = hasher.finish();
    let mut tail: Vec<u8> = (0..12)
        .map(|_| {
            let c = ALPHABET[(bits & 31) as usize];
            bits >>= 5;
            c
        })
        .collect();
    if tail[6].is_ascii_digit() {
        tail[6] = b'a' + (tail[6] - b'2');
    }
    String::from_utf8(tail).expect("the base32 alphabet is ASCII")
}

/// herdr's limit on an agent name, in characters.
pub const HERDR_NAME_MAX: usize = 32;

/// Whether `name` is an agent name herdr takes: `[a-z][a-z0-9_-]{0,31}` — a
/// letter first, then letters, digits, `_` and `-`, at most 32 characters.
pub fn is_agent_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some('a'..='z'))
        && name.len() <= HERDR_NAME_MAX
        && chars.all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-'))
}

/// The run tag: the last six characters of the orchestrator's session, which
/// lead every agent name. `mint_session` puts a letter in the seat it starts
/// with; a session minted before that rule had a digit there, mapped to the
/// letter it stands for (`2`→`a` … `7`→`f`).
pub fn run_tag(session: &str) -> String {
    let start = session.chars().count().saturating_sub(6);
    tag_part(&session.chars().skip(start).collect::<String>())
}

/// A builder's agent name: `<tag>-b-<tsk>-<k>`, the task id lowercased with
/// every character herdr refuses mapped to `-` (a child's `.` included), and
/// `-<attempt>` after the first try at a name that is taken
/// (`k3f9ds-b-tsk04-0-2`). The task id is shortened when the name would pass
/// herdr's limit, so every name the rule forms is one herdr takes.
pub fn builder_name(tag: &str, task: &str, k: u32, attempt: u32) -> String {
    let tag = tag_part(tag);
    let task = name_part(task);
    let suffix = suffix(attempt);
    let k = k.to_string();
    // What the name spends besides the task: `-b-`, `-<k>` and the suffix.
    let spare = 3 + 1 + k.len() + suffix.len();
    let room = HERDR_NAME_MAX.saturating_sub(tag.len() + spare);
    cut(
        &format!("{tag}-b-{}-{k}{suffix}", cut(&task, room)),
        HERDR_NAME_MAX,
    )
}

/// A reviewer's agent name: `<tag>-r`, with `-<attempt>` after the first try
/// at a name that is taken (`k3f9ds-r-2`).
pub fn reviewer_name(tag: &str, attempt: u32) -> String {
    let suffix = suffix(attempt);
    let room = HERDR_NAME_MAX.saturating_sub(2 + suffix.len());
    cut(
        &format!("{}-r{suffix}", cut(&tag_part(tag), room)),
        HERDR_NAME_MAX,
    )
}

/// The suffix an attempt takes: none for the first, `-<n>` above it.
fn suffix(attempt: u32) -> String {
    if attempt > 1 {
        format!("-{attempt}")
    } else {
        String::new()
    }
}

/// `raw` as one part of a name: lower case, every character herdr refuses
/// mapped to `-`. The `.` of a child task id is such a character.
fn name_part(raw: &str) -> String {
    raw.chars()
        .map(|c| match c {
            'A'..='Z' => c.to_ascii_lowercase(),
            'a'..='z' | '0'..='9' | '_' | '-' => c,
            _ => '-',
        })
        .collect()
}

/// A run tag, made able to open a name: no character herdr refuses survives,
/// and a leading digit becomes the letter it stands for.
fn tag_part(tag: &str) -> String {
    let mut tag = name_part(tag);
    if tag.is_empty() {
        return "a".to_string();
    }
    let first = tag.as_bytes()[0];
    let letter = match first {
        b'a'..=b'z' => first,
        b'2'..=b'7' => b'a' + (first - b'2'),
        _ => b'a',
    };
    tag.replace_range(0..1, &(letter as char).to_string());
    tag
}

/// `part` cut to `max` characters, at least one.
fn cut(part: &str, max: usize) -> String {
    part.chars().take(max.max(1)).collect()
}
