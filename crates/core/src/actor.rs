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

/// The four agent roles, one word each: what a task file, the runtime record
/// and the flow configuration store, and what `--role` takes. Humans carry no
/// role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Planner,
    Builder,
    Reviewer,
    Orchestrator,
}

/// The remedy for a stored role word from before the rename.
pub const MIGRATE_REMEDY: &str = "talita project migrate";

impl Role {
    pub const ALL: [Role; 4] = [
        Role::Planner,
        Role::Builder,
        Role::Reviewer,
        Role::Orchestrator,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Planner => "planner",
            Role::Builder => "builder",
            Role::Reviewer => "reviewer",
            Role::Orchestrator => "orchestrator",
        }
    }

    /// The role a word names, or why not. An old word (`creator`, `runner`)
    /// names the word that replaced it.
    pub fn parse(word: &str) -> Result<Role, String> {
        if let Some(role) = Role::ALL.into_iter().find(|r| r.as_str() == word) {
            return Ok(role);
        }
        Err(match Role::renamed(word) {
            Some(new) => format!("role `{word}` was renamed `{}`", new.as_str()),
            None => format!("role `{word}` is not one of planner, builder, reviewer, orchestrator"),
        })
    }

    /// The role an old word was renamed to: `creator` → planner, `runner` →
    /// builder.
    pub fn renamed(word: &str) -> Option<Role> {
        match word {
            "creator" => Some(Role::Planner),
            "runner" => Some(Role::Builder),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for Role {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let word = String::deserialize(de)?;
        Role::parse(&word).map_err(|why| match Role::renamed(&word) {
            Some(_) => serde::de::Error::custom(format!("{why}; run `{MIGRATE_REMEDY}`")),
            None => serde::de::Error::custom(why),
        })
    }
}

/// A fresh working session, minted as `talita session new` mints it: writes
/// nothing, and the id is `ses-<role>-<actor>-<12 random base32>` (ADR 0015).
pub fn mint_session(role: &str, actor: &str) -> String {
    format!("ses-{role}-{actor}-{}", random_base32())
}

/// Twelve base32 characters (RFC 4648 alphabet, lower case): 60 random bits.
/// The seventh is kept a letter: it opens the run tag, the last six characters
/// of the session, and the name rule refuses a name that starts with a digit.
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

/// The limit on an agent name, in characters: the one rule, which both herdr
/// and rex take (ADR 0027).
pub const AGENT_NAME_MAX: usize = 32;

/// Whether `name` is an agent name the rule takes — the one rule both herdr
/// and rex take: `[a-z][a-z0-9_-]{0,31}`, a letter first, then letters,
/// digits, `_` and `-`, at most 32 characters.
pub fn is_agent_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some('a'..='z'))
        && name.len() <= AGENT_NAME_MAX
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
/// every character the rule refuses mapped to `-` (a child's `.` included), and
/// `-<attempt>` after the first try at a name that is taken
/// (`k3f9ds-b-tsk04-0-2`). The task id is shortened when the name would pass
/// the limit, so every name the rule forms is one both muxes take.
pub fn builder_name(tag: &str, task: &str, k: u32, attempt: u32) -> String {
    let tag = tag_part(tag);
    let task = name_part(task);
    let suffix = suffix(attempt);
    let k = k.to_string();
    // What the name spends besides the task: `-b-`, `-<k>` and the suffix.
    let spare = 3 + 1 + k.len() + suffix.len();
    let room = AGENT_NAME_MAX.saturating_sub(tag.len() + spare);
    cut(
        &format!("{tag}-b-{}-{k}{suffix}", cut(&task, room)),
        AGENT_NAME_MAX,
    )
}

/// A reviewer's agent name: `<tag>-r`, with `-<attempt>` after the first try
/// at a name that is taken (`k3f9ds-r-2`).
pub fn reviewer_name(tag: &str, attempt: u32) -> String {
    let suffix = suffix(attempt);
    let room = AGENT_NAME_MAX.saturating_sub(2 + suffix.len());
    cut(
        &format!("{}-r{suffix}", cut(&tag_part(tag), room)),
        AGENT_NAME_MAX,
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

/// `raw` as one part of a name: lower case, every character the rule refuses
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

/// A run tag, made able to open a name: no character the rule refuses
/// survives, and a leading digit becomes the letter it stands for.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_role_type_holds_the_four_words() {
        let words: Vec<&str> = Role::ALL.iter().map(|role| role.as_str()).collect();
        assert_eq!(words, ["planner", "builder", "reviewer", "orchestrator"]);
        for role in Role::ALL {
            let json = serde_json::to_string(&role).unwrap();
            assert_eq!(json, format!("\"{}\"", role.as_str()));
            assert_eq!(serde_json::from_str::<Role>(&json).unwrap(), role);
            assert_eq!(Role::parse(role.as_str()), Ok(role));
        }
    }

    #[test]
    fn an_old_word_is_refused_with_the_migrate_remedy() {
        for (old, new) in [("creator", "planner"), ("runner", "builder")] {
            let error = serde_json::from_str::<Role>(&format!("\"{old}\"")).unwrap_err();
            let message = error.to_string();
            assert!(message.contains(MIGRATE_REMEDY), "{message}");
            assert!(message.contains(new), "{message}");
            assert!(Role::parse(old).unwrap_err().contains(new));
        }
        let error = serde_json::from_str::<Role>("\"human\"").unwrap_err();
        assert!(!error.to_string().contains(MIGRATE_REMEDY), "{error}");
    }

    #[test]
    fn the_agent_name_rule_is_the_one_both_muxes_take() {
        // The rule of ADR 0027: `[a-z][a-z0-9_-]{0,31}`, which herdr and rex
        // both take. The limit is the crew's, and neither mux names it.
        assert_eq!(AGENT_NAME_MAX, 32);
        assert!(is_agent_name(&"a".repeat(AGENT_NAME_MAX)));
        assert!(!is_agent_name(&"a".repeat(AGENT_NAME_MAX + 1)));
        // A letter leads: a digit-led name of the same length is refused.
        assert!(!is_agent_name(&format!(
            "1{}",
            "a".repeat(AGENT_NAME_MAX - 1)
        )));
    }
}
