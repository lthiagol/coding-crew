//! The Tasks and Backlog tabs' filters: each one line of text, read as words
//! and `key:value` tokens.
//!
//! A plain word matches the id, the title or a tag on the Tasks tab, and the
//! id, the title or the body on the Backlog tab, as a substring, ignoring
//! case; every word must match. A token matches one field of a row. Different
//! keys combine with AND, the same key repeated with OR. A token with an
//! unknown key or value matches nothing, and says so: the footer names it.

use std::fmt;

use coding_crew_core::task::{Effort, Priority, TaskKind};
use coding_crew_core::{Status, Task};

use crate::backlog::Row as BacklogRow;
use crate::data::STATUSES;
use crate::tasks::{EFFORTS, PRIORITIES};

/// The kinds a task may be: the values `kind:` takes.
const KINDS: [TaskKind; 3] = [TaskKind::Task, TaskKind::Bug, TaskKind::Feature];

/// The kinds a backlog row may be: the values `kind:` takes on the Backlog.
const BACKLOG_KINDS: [&str; 4] = ["idea", "bug", "feature", "draft"];

/// The states a backlog row may be in: the values `state:` takes there.
const BACKLOG_STATES: [&str; 4] = ["open", "promoted", "dismissed", "draft"];

/// The text of a filter, read into its words and its tokens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    /// The plain words, in lower case: each must match a task.
    pub words: Vec<String>,
    /// The `key:value` tokens, in the order they were typed.
    pub tokens: Vec<Token>,
}

/// A `key:value` token, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    /// The status, by name or prefix: every status the value names.
    Status(Vec<Status>),
    /// The priority.
    Priority(Priority),
    /// The effort.
    Effort(Effort),
    /// The task kind.
    Kind(TaskKind),
    /// A tag, exactly.
    Tag(String),
    /// Whether a live claim is held: a claim whose lease has not expired.
    Claimed(bool),
    /// The subtasks of the task with this id.
    Parent(String),
    /// A token that is not one the filter knows: it matches nothing.
    Unknown(Error),
}

/// Why a token is not read: the key is unknown, or the value is not one the
/// key takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The key names no field.
    Key(String),
    /// The key takes no such value.
    Value { key: &'static str, value: String },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Key(key) => write!(f, "unknown key: {key}"),
            Error::Value { key, value } => write!(f, "unknown {key}: {value}"),
        }
    }
}

/// A piece of a filter line: a plain word, or the key and value of a
/// `key:value` token. A word with nothing before its colon is a plain word.
enum Part<'a> {
    Word(&'a str),
    Token { key: &'a str, value: &'a str },
}

/// Split a filter line into its words and its tokens. Text is separated by
/// whitespace; the first colon of a word splits key from value, unless the
/// key would be empty.
fn parts(text: &str) -> impl Iterator<Item = Part<'_>> {
    text.split_whitespace()
        .map(|word| match word.split_once(':') {
            Some((key, value)) if !key.is_empty() => Part::Token { key, value },
            _ => Part::Word(word),
        })
}

/// Whether every token passes: the tokens of one key combine with OR, and
/// different keys with AND. A token that passes for no member of its key
/// leaves the whole filter with nothing to pass.
fn tokens_match<T>(
    tokens: &[T],
    key: impl Fn(&T) -> &'static str,
    passes: impl Fn(&T) -> bool,
) -> bool {
    tokens.iter().all(|token| {
        tokens
            .iter()
            .filter(|other| key(*other) == key(token))
            .any(&passes)
    })
}

/// Whether a plain word, in lower case, is part of the text, ignoring case.
fn contains_word(text: &str, word: &str) -> bool {
    text.to_lowercase().contains(word)
}

/// The text of the Backlog's filter, read into its words and its tokens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BacklogFilter {
    /// The plain words, in lower case: each must match a row.
    pub words: Vec<String>,
    /// The `key:value` tokens, in the order they were typed.
    pub tokens: Vec<BacklogToken>,
}

/// A `key:value` token of the Backlog's filter, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BacklogToken {
    /// The row's kind: `idea`, `bug`, `feature` or `draft`.
    Kind(String),
    /// The row's state: `open`, `promoted`, `dismissed` or `draft`.
    State(String),
    /// A tag, exactly.
    Tag(String),
    /// The task an item was promoted to.
    Promoted(String),
    /// A token that is not one the filter knows: it matches nothing.
    Unknown(Error),
}

impl BacklogFilter {
    /// The filter the text makes. Text with no words and no tokens matches
    /// every row.
    pub fn parse(text: &str) -> BacklogFilter {
        let mut filter = BacklogFilter::default();
        for part in parts(text) {
            match part {
                Part::Word(word) => filter.words.push(word.to_lowercase()),
                Part::Token { key, value } => filter.tokens.push(backlog_token(key, value)),
            }
        }
        filter
    }

    /// Whether the filter has no words and no tokens: it is not in force.
    pub fn is_empty(&self) -> bool {
        self.words.is_empty() && self.tokens.is_empty()
    }

    /// The first token that is not read, as the error that names it.
    pub fn unknown(&self) -> Option<&Error> {
        self.tokens.iter().find_map(|token| match token {
            BacklogToken::Unknown(error) => Some(error),
            _ => None,
        })
    }

    /// Whether the filter names a closed state: matching closed rows are
    /// shown even when the fold hides closed work.
    pub fn names_closed_state(&self) -> bool {
        self.tokens.iter().any(|token| {
            matches!(
                token,
                BacklogToken::State(state) if state == "promoted" || state == "dismissed"
            )
        })
    }

    /// Whether the row passes the filter.
    pub fn matches(&self, row: &BacklogRow) -> bool {
        self.words
            .iter()
            .all(|word| backlog_word_matches(row, word))
            && tokens_match(
                &self.tokens,
                |token| token.key(),
                |token| token.matches(row),
            )
    }
}

impl BacklogToken {
    /// The key the token names. An unknown token has none of its own, so it
    /// shares no key with a token that could pass.
    fn key(&self) -> &'static str {
        match self {
            BacklogToken::Kind(_) => "kind",
            BacklogToken::State(_) => "state",
            BacklogToken::Tag(_) => "tag",
            BacklogToken::Promoted(_) => "promoted",
            BacklogToken::Unknown(_) => "",
        }
    }

    /// Whether the row has the field the token names.
    fn matches(&self, row: &BacklogRow) -> bool {
        match self {
            BacklogToken::Kind(kind) => row.kind == kind.as_str(),
            BacklogToken::State(state) => row.state == state.as_str(),
            BacklogToken::Tag(tag) => row.tags.iter().any(|other| other == tag),
            BacklogToken::Promoted(task) => row.promoted_to.as_deref() == Some(task.as_str()),
            BacklogToken::Unknown(_) => false,
        }
    }
}

impl Filter {
    /// The filter the text makes. Text with no words and no tokens matches
    /// every task.
    pub fn parse(text: &str) -> Filter {
        let mut filter = Filter::default();
        for part in parts(text) {
            match part {
                Part::Word(word) => filter.words.push(word.to_lowercase()),
                Part::Token { key, value } => filter.tokens.push(token(key, value)),
            }
        }
        filter
    }

    /// Whether the filter has no words and no tokens: it is not in force.
    pub fn is_empty(&self) -> bool {
        self.words.is_empty() && self.tokens.is_empty()
    }

    /// The first token that is not read, as the error that names it.
    pub fn unknown(&self) -> Option<&Error> {
        self.tokens.iter().find_map(|token| match token {
            Token::Unknown(error) => Some(error),
            _ => None,
        })
    }

    /// Whether the task passes the filter. `now` is the frame's instant: the
    /// clock a claim's lease is read at.
    pub fn matches(&self, task: &Task, now: &str) -> bool {
        self.words.iter().all(|word| word_matches(task, word))
            && tokens_match(
                &self.tokens,
                |token| token.key(),
                |token| token.matches(task, now),
            )
    }
}

impl Token {
    /// The key the token names. An unknown token has none of its own, so it
    /// shares no key with a token that could pass.
    fn key(&self) -> &'static str {
        match self {
            Token::Status(_) => "status",
            Token::Priority(_) => "priority",
            Token::Effort(_) => "effort",
            Token::Kind(_) => "kind",
            Token::Tag(_) => "tag",
            Token::Claimed(_) => "claimed",
            Token::Parent(_) => "parent",
            Token::Unknown(_) => "",
        }
    }

    /// Whether the task has the field the token names. `now` is the instant
    /// a claim's lease is read at.
    fn matches(&self, task: &Task, now: &str) -> bool {
        match self {
            Token::Status(statuses) => statuses.contains(&task.status),
            Token::Priority(priority) => task.meta.priority == *priority,
            Token::Effort(effort) => task.meta.effort == *effort,
            Token::Kind(kind) => task.kind == *kind,
            Token::Tag(tag) => task.meta.tags.iter().any(|other| other == tag),
            // A claim on record is not a claim held: its lease expires on the
            // instant it names, and an expired claim frees the task.
            Token::Claimed(claimed) => {
                task.claim
                    .as_ref()
                    .is_some_and(|claim| !claim.lease_expired(now))
                    == *claimed
            }
            Token::Parent(parent) => task.parent.as_deref() == Some(parent.as_str()),
            Token::Unknown(_) => false,
        }
    }
}

/// Whether a plain word, in lower case, is part of the task's id, title or a
/// tag.
fn word_matches(task: &Task, word: &str) -> bool {
    contains_word(&task.id, word)
        || contains_word(&task.title, word)
        || task.meta.tags.iter().any(|tag| contains_word(tag, word))
}

/// Whether a plain word, in lower case, is part of the row's id, title or
/// body.
fn backlog_word_matches(row: &BacklogRow, word: &str) -> bool {
    contains_word(&row.id, word)
        || contains_word(&row.title, word)
        || row
            .body
            .as_deref()
            .is_some_and(|body| contains_word(body, word))
}

/// The token a `key:value` word is. The key is read without case; a value
/// the key does not take is an unknown value.
fn token(key: &str, value: &str) -> Token {
    let key = key.to_lowercase();
    let value_error = |key: &'static str| {
        Token::Unknown(Error::Value {
            key,
            value: value.to_string(),
        })
    };
    let lower = value.to_lowercase();
    match key.as_str() {
        "status" => {
            let statuses: Vec<Status> = STATUSES
                .into_iter()
                .filter(|status| status_named(status.as_str(), &lower))
                .collect();
            if statuses.is_empty() {
                value_error("status")
            } else {
                Token::Status(statuses)
            }
        }
        // The spec names `medium`: the model's middle value is `normal`.
        "priority" if lower == "medium" => Token::Priority(Priority::Normal),
        "priority" => PRIORITIES
            .into_iter()
            .find(|priority| priority.as_str() == lower)
            .map_or_else(|| value_error("priority"), Token::Priority),
        "effort" => EFFORTS
            .into_iter()
            .find(|effort| effort.as_str().to_lowercase() == lower)
            .map_or_else(|| value_error("effort"), Token::Effort),
        "kind" => KINDS
            .into_iter()
            .find(|kind| kind.as_str() == lower)
            .map_or_else(|| value_error("kind"), Token::Kind),
        "tag" if !value.is_empty() => Token::Tag(value.to_string()),
        "parent" if !value.is_empty() => Token::Parent(value.to_string()),
        "tag" => value_error("tag"),
        "parent" => value_error("parent"),
        "claimed" => match lower.as_str() {
            "yes" => Token::Claimed(true),
            "no" => Token::Claimed(false),
            _ => value_error("claimed"),
        },
        _ => Token::Unknown(Error::Key(key)),
    }
}

/// The token a Backlog `key:value` word is. The key is read without case; a
/// value the key does not take is an unknown value.
fn backlog_token(key: &str, value: &str) -> BacklogToken {
    let key = key.to_lowercase();
    let value_error = |key: &'static str| {
        BacklogToken::Unknown(Error::Value {
            key,
            value: value.to_string(),
        })
    };
    let lower = value.to_lowercase();
    match key.as_str() {
        "kind" => {
            if BACKLOG_KINDS.contains(&lower.as_str()) {
                BacklogToken::Kind(lower)
            } else {
                value_error("kind")
            }
        }
        "state" => {
            if BACKLOG_STATES.contains(&lower.as_str()) {
                BacklogToken::State(lower)
            } else {
                value_error("state")
            }
        }
        "tag" if !value.is_empty() => BacklogToken::Tag(value.to_string()),
        "promoted" if !value.is_empty() => BacklogToken::Promoted(value.to_string()),
        "tag" => value_error("tag"),
        "promoted" => value_error("promoted"),
        _ => BacklogToken::Unknown(Error::Key(key)),
    }
}

/// Whether a status, by name, is named by the value: the name itself, a
/// prefix of it, or one of its hyphen-separated words. `review` names
/// `code-review`; `d` names `draft` and `done`.
fn status_named(name: &str, value: &str) -> bool {
    !value.is_empty() && (name.starts_with(value) || name.split('-').any(|part| part == value))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A task with an id, a title, a status, a priority, an effort and a kind.
    fn task(id: &str, title: &str, status: Status) -> Task {
        let mut task = Task::new(id, title);
        task.status = status;
        task
    }

    fn parsed(text: &str) -> Filter {
        Filter::parse(text)
    }

    /// The instant every test reads a lease at.
    const NOW: &str = "2026-11-19T08:00:00Z";

    fn matches(text: &str, task: &Task) -> bool {
        parsed(text).matches(task, NOW)
    }

    #[test]
    fn empty_text_is_no_filter_and_matches_every_task() {
        let filter = parsed("");
        assert!(filter.is_empty());
        assert!(filter.unknown().is_none());
        assert!(filter.matches(&task("TSK01", "anything", Status::Draft), NOW));
        assert!(parsed("   \t ").is_empty(), "blank text is no filter");
    }

    #[test]
    fn a_plain_word_matches_the_id_the_title_or_a_tag_in_any_case() {
        let mut tagged = task("TSK02", "Nothing to see", Status::Draft);
        tagged.meta.tags = vec!["Parser".to_string()];
        assert!(matches("tsk02", &tagged), "the id, in lower case");
        assert!(matches("NOTHING", &tagged), "the title, in capitals");
        assert!(matches("parser", &tagged), "a tag, in lower case");
        assert!(matches("ser", &tagged), "a substring of a tag");
        assert!(!matches("colour", &tagged));
    }

    #[test]
    fn every_word_must_match() {
        let task = task("TSK03", "render the footer", Status::Groomed);
        assert!(matches("render footer", &task));
        assert!(!matches("render colour", &task), "one word missed");
    }

    #[test]
    fn the_status_token_takes_a_name_a_prefix_or_a_word_of_one() {
        let review = task("TSK04", "a", Status::CodeReview);
        assert!(matches("status:code-review", &review));
        assert!(matches("status:review", &review), "a word of the name");
        assert!(matches("status:code", &review), "a prefix");
        assert!(matches("status:CODE", &review), "any case");
        assert!(!matches("status:draft", &review));
        assert_eq!(
            parsed("status:d").tokens,
            vec![Token::Status(vec![Status::Draft, Status::Done])],
            "an ambiguous prefix names every status it starts"
        );
    }

    #[test]
    fn the_priority_token_takes_the_model_values() {
        let mut urgent = task("TSK05", "a", Status::Draft);
        urgent.meta.priority = Priority::Urgent;
        assert!(matches("priority:urgent", &urgent));
        assert!(matches("priority:URGENT", &urgent));
        assert!(!matches("priority:low", &urgent));
        assert_eq!(
            parsed("priority:high").tokens,
            vec![Token::Priority(Priority::High)]
        );
        assert_eq!(
            parsed("priority:normal").tokens,
            vec![Token::Priority(Priority::Normal)]
        );
    }

    #[test]
    fn the_priority_token_takes_medium_as_the_middle_value() {
        // The spec table lists `medium`; the model has `normal` in its place.
        let mut normal = task("TSK22", "a", Status::Draft);
        normal.meta.priority = Priority::Normal;
        assert!(matches("priority:medium", &normal));
        assert!(matches("priority:MEDIUM", &normal));
        assert!(!matches("priority:high", &normal));
        assert_eq!(parsed("priority:medium").unknown(), None);
    }

    #[test]
    fn the_effort_token_takes_the_letters() {
        let mut large = task("TSK06", "a", Status::Draft);
        large.meta.effort = Effort::Large;
        assert!(matches("effort:L", &large));
        assert!(matches("effort:l", &large));
        assert!(!matches("effort:S", &large));
    }

    #[test]
    fn the_kind_token_takes_the_task_kinds() {
        let mut bug = task("TSK07", "a", Status::Draft);
        bug.kind = TaskKind::Bug;
        assert!(matches("kind:bug", &bug));
        assert!(!matches("kind:feature", &bug));
        assert!(!matches("kind:task", &bug));
    }

    #[test]
    fn the_tag_token_matches_a_tag_exactly() {
        let mut task = task("TSK08", "a", Status::Draft);
        task.meta.tags = vec!["parser".to_string()];
        assert!(matches("tag:parser", &task));
        assert!(!matches("tag:pars", &task), "a tag is not a substring");
        assert!(!matches("tag:parser:x", &task), "the value keeps its colon");
    }

    #[test]
    fn the_claimed_token_says_whether_a_claim_is_held() {
        // The claim names no lease, and an empty lease never expires, so it
        // is live at any instant.
        let mut claimed = task("TSK09", "a", Status::Executing);
        claimed.claim = Some(coding_crew_core::task::Claim {
            by: "builder".to_string(),
            ..Default::default()
        });
        let free = task("TSK10", "a", Status::Approved);
        assert!(matches("claimed:yes", &claimed));
        assert!(!matches("claimed:no", &claimed));
        assert!(matches("claimed:no", &free));
        assert!(!matches("claimed:yes", &free));
    }

    #[test]
    fn claimed_yes_means_a_live_claim() {
        // A claim on record is not a claim held: the lease expires on the
        // instant it names, and an expired claim frees the task. The clock is
        // named here, so the pin does not wait for a lease to run out.
        let claimed = |id: &str, lease_expires_at: &str| {
            let mut task = task(id, "a", Status::Executing);
            task.claim = Some(coding_crew_core::task::Claim {
                by: "builder".to_string(),
                lease_expires_at: lease_expires_at.to_string(),
                ..Default::default()
            });
            task
        };
        let live = claimed("TSK23", "2026-11-19T10:00:00Z");
        let expired = claimed("TSK24", "2026-11-19T07:00:00Z");
        let free = task("TSK25", "a", Status::Approved);

        let yes = parsed("claimed:yes");
        assert!(yes.matches(&live, NOW), "a live lease is a claim");
        assert!(
            !yes.matches(&expired, NOW),
            "an expired lease is not a claim"
        );
        assert!(!yes.matches(&free, NOW), "no claim at all");

        let no = parsed("claimed:no");
        assert!(!no.matches(&live, NOW));
        assert!(no.matches(&expired, NOW), "an expired lease frees it");
        assert!(no.matches(&free, NOW));
    }

    #[test]
    fn the_parent_token_matches_the_subtasks_of_a_task() {
        let mut child = task("TSK11", "a", Status::Draft);
        child.parent = Some("TSK03".to_string());
        assert!(matches("parent:TSK03", &child));
        assert!(!matches("parent:TSK04", &child));
        assert!(!matches("parent:TSK03", &task("TSK03", "a", Status::Draft)));
    }

    #[test]
    fn different_keys_combine_with_and() {
        let mut high = task("TSK12", "a", Status::CodeReview);
        high.meta.priority = Priority::High;
        assert!(matches("status:review priority:high", &high));
        assert!(!matches("status:review priority:low", &high));
        assert!(!matches("status:done priority:high", &high));
    }

    #[test]
    fn the_same_key_repeated_combines_with_or() {
        let review = task("TSK13", "a", Status::CodeReview);
        let remediating = task("TSK14", "a", Status::Remediating);
        let done = task("TSK15", "a", Status::Done);
        let text = "status:review status:remediating priority:normal";
        assert!(matches(text, &review));
        assert!(matches(text, &remediating));
        assert!(!matches(text, &done));
    }

    #[test]
    fn the_spec_example_reads_as_the_spec_says() {
        // status:review status:remediating priority:high: review or
        // remediating, and high.
        let mut high = task("TSK16", "a", Status::Remediating);
        high.meta.priority = Priority::High;
        let mut normal = task("TSK17", "a", Status::Remediating);
        normal.meta.priority = Priority::Normal;
        let text = "status:review status:remediating priority:high";
        assert!(matches(text, &high));
        assert!(!matches(text, &normal));
    }

    #[test]
    fn words_and_tokens_combine() {
        let mut task = task("TSK18", "the parser", Status::Approved);
        task.meta.priority = Priority::Low;
        assert!(matches("parser priority:low", &task));
        assert!(!matches("parser priority:high", &task));
    }

    #[test]
    fn an_unknown_key_is_named_and_matches_nothing() {
        let filter = parsed("colour:red");
        assert_eq!(
            filter.unknown().map(ToString::to_string).as_deref(),
            Some("unknown key: colour")
        );
        assert!(!filter.matches(&task("TSK19", "a", Status::Draft), NOW));
    }

    #[test]
    fn an_unknown_value_is_named_and_matches_nothing() {
        let filter = parsed("priority:huge");
        assert_eq!(
            filter.unknown().map(ToString::to_string).as_deref(),
            Some("unknown priority: huge")
        );
        assert!(!filter.matches(&task("TSK20", "a", Status::Draft), NOW));
        assert_eq!(
            parsed("status:nowhere")
                .unknown()
                .map(ToString::to_string)
                .as_deref(),
            Some("unknown status: nowhere")
        );
        assert_eq!(
            parsed("claimed:maybe")
                .unknown()
                .map(ToString::to_string)
                .as_deref(),
            Some("unknown claimed: maybe")
        );
    }

    #[test]
    fn an_unknown_token_takes_the_whole_filter_down() {
        // A token that matches nothing leaves the AND with nothing to pass,
        // whatever the other tokens and words say.
        let task = task("TSK21", "a", Status::Draft);
        assert!(matches("status:draft", &task));
        assert!(!matches("status:draft colour:red", &task));
        assert!(!matches("a status:draft priority:huge", &task));
    }

    #[test]
    fn an_empty_value_is_an_unknown_value() {
        assert!(parsed("status:").unknown().is_some());
        assert!(parsed("tag:").unknown().is_some());
        assert!(parsed("parent:").unknown().is_some());
    }

    #[test]
    fn a_word_with_a_colon_at_its_start_is_a_plain_word() {
        // Nothing before the colon names a key: the word is text.
        let filter = parsed(":x");
        assert!(filter.tokens.is_empty());
        assert_eq!(filter.words, [":x"]);
    }

    #[test]
    fn the_key_is_read_without_case() {
        assert_eq!(
            parsed("Status:Done").tokens,
            vec![Token::Status(vec![Status::Done])]
        );
    }

    fn backlog_row(
        id: &str,
        kind: &str,
        state: &str,
        title: &str,
        body: Option<&str>,
        tags: &[&str],
        promoted_to: Option<&str>,
    ) -> BacklogRow {
        BacklogRow {
            id: id.to_string(),
            kind: kind.to_string(),
            title: title.to_string(),
            scope: None,
            state: state.to_string(),
            value: String::new(),
            body: body.map(str::to_string),
            settled: matches!(state, "draft" | "promoted" | "dismissed"),
            closed: matches!(state, "promoted" | "dismissed"),
            created: String::new(),
            updated: String::new(),
            promoted_to: promoted_to.map(str::to_string),
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
        }
    }

    fn backlog_fixture() -> [BacklogRow; 4] {
        [
            backlog_row(
                "ITM01",
                "idea",
                "open",
                "An idea about parsing",
                Some("Something about a parser."),
                &["mock"],
                None,
            ),
            backlog_row(
                "ITM02",
                "bug",
                "promoted",
                "A promoted bug",
                None,
                &["raul"],
                Some("TSK09"),
            ),
            backlog_row(
                "ITM03",
                "feature",
                "dismissed",
                "A dismissed feature",
                None,
                &[],
                None,
            ),
            backlog_row(
                "TSK01",
                "draft",
                "draft",
                "A draft task",
                None,
                &["mock", "raul"],
                None,
            ),
        ]
    }

    fn backlog_matches(text: &str, row: &BacklogRow) -> bool {
        BacklogFilter::parse(text).matches(row)
    }

    #[test]
    fn backlog_filter_narrows_by_kind_state_tag_and_promoted() {
        let rows = backlog_fixture();
        for (token, wanted) in [
            ("kind:idea", vec!["ITM01"]),
            ("kind:bug", vec!["ITM02"]),
            ("kind:feature", vec!["ITM03"]),
            ("kind:draft", vec!["TSK01"]),
            ("state:open", vec!["ITM01"]),
            ("state:promoted", vec!["ITM02"]),
            ("state:dismissed", vec!["ITM03"]),
            ("state:draft", vec!["TSK01"]),
            ("tag:mock", vec!["ITM01", "TSK01"]),
            ("tag:raul", vec!["ITM02", "TSK01"]),
            ("promoted:TSK09", vec!["ITM02"]),
        ] {
            let got: Vec<&str> = rows
                .iter()
                .filter(|row| backlog_matches(token, row))
                .map(|row| row.id.as_str())
                .collect();
            assert_eq!(got, wanted, "{token}");
        }
        // A tag is exact and a promoted task is named whole.
        assert!(!backlog_matches("tag:moc", &rows[0]));
        assert!(!backlog_matches("promoted:TSK0", &rows[1]));
        assert!(!backlog_matches("promoted:TSK09", &rows[0]));
    }

    #[test]
    fn backlog_filter_plain_word_matches_id_title_or_body_in_any_case() {
        let rows = backlog_fixture();
        let idea = &rows[0];
        assert!(backlog_matches("itm01", idea), "the id, in lower case");
        assert!(backlog_matches("PARSING", idea), "the title, in capitals");
        assert!(backlog_matches("someth", idea), "the body, as a substring");
        assert!(!backlog_matches("mock", idea), "a tag is not a plain word");
        assert!(backlog_matches("idea parsing parser", idea));
        assert!(
            !backlog_matches("idea parser parserx", idea),
            "one word missed"
        );
    }

    #[test]
    fn backlog_filter_combines_the_same_key_with_or_and_different_keys_with_and() {
        let rows = backlog_fixture();
        let ids = |text: &str| -> Vec<&str> {
            rows.iter()
                .filter(|row| backlog_matches(text, row))
                .map(|row| row.id.as_str())
                .collect()
        };
        assert_eq!(ids("kind:idea kind:bug"), ["ITM01", "ITM02"]);
        assert_eq!(ids("state:open state:promoted"), ["ITM01", "ITM02"]);
        assert_eq!(ids("kind:bug state:promoted"), ["ITM02"]);
        assert_eq!(ids("tag:raul state:draft"), ["TSK01"]);
        assert!(ids("kind:bug state:open").is_empty());
        assert_eq!(ids("TSK01 draft"), ["TSK01"], "words combine with tokens");
    }

    #[test]
    fn backlog_filter_names_an_unknown_key_or_value_and_matches_nothing() {
        let rows = backlog_fixture();
        for (text, named) in [
            ("colour:red", "unknown key: colour"),
            ("kind:task", "unknown kind: task"),
            ("state:done", "unknown state: done"),
            ("tag:", "unknown tag: "),
            ("promoted:", "unknown promoted: "),
        ] {
            let filter = BacklogFilter::parse(text);
            assert_eq!(
                filter.unknown().map(ToString::to_string).as_deref(),
                Some(named),
                "{text}"
            );
            assert!(
                rows.iter().all(|row| !filter.matches(row)),
                "{text} matched a row"
            );
            // An unknown token takes the whole filter down.
            let with_valid = format!("kind:idea {text}");
            assert!(
                rows.iter()
                    .all(|row| !BacklogFilter::parse(&with_valid).matches(row)),
                "{with_valid}"
            );
        }
    }

    #[test]
    fn backlog_filter_knows_when_it_names_a_closed_state() {
        for text in [
            "state:promoted",
            "state:dismissed",
            "state:open state:promoted",
        ] {
            assert!(BacklogFilter::parse(text).names_closed_state(), "{text}");
        }
        for text in [
            "",
            "kind:promoted",
            "state:open",
            "state:draft",
            "colour:red",
        ] {
            assert!(!BacklogFilter::parse(text).names_closed_state(), "{text}");
        }
        assert!(BacklogFilter::parse("State:PROMOTED").names_closed_state());
    }

    #[test]
    fn backlog_filter_reads_keys_without_case_and_keeps_values_whole() {
        assert_eq!(
            BacklogFilter::parse("Kind:IDEA State:PROMOTED").tokens,
            vec![
                BacklogToken::Kind("idea".to_string()),
                BacklogToken::State("promoted".to_string()),
            ]
        );
        assert_eq!(
            BacklogFilter::parse("TAG:a:b PROMOTED:TSK09").tokens,
            vec![
                BacklogToken::Tag("a:b".to_string()),
                BacklogToken::Promoted("TSK09".to_string()),
            ]
        );
    }
}
