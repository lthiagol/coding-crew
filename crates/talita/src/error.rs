//! The error codes and their exit codes (ADR 0014). The table is pinned to
//! `docs/talita/commands.md` by a test.

use coding_crew_core::{MIGRATE_REMEDY, StoreError};
use serde::Serialize;

/// A stable, dotted error code. Codes are added, never renamed.
// Later units raise the codes T5 does not.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    Internal,
    UsageInvalid,
    InputInvalid,
    ProjectNotFound,
    TaskNotFound,
    PartNotFound,
    RunAbsent,
    CrewUnknown,
    QueueNotQueued,
    StatusWrong,
    GateRefused,
    SectionFrozen,
    TaskCancelled,
    ReviewVerdictMismatch,
    ReviewBudgetSpent,
    ReviewRoundFiled,
    FindingClosed,
    QuestionResolved,
    ClaimHeld,
    ClaimNotClaimable,
    CriterionCovered,
    CriterionNotFailed,
    CriterionDeferred,
    DependsCycle,
    OverlayAbsent,
    ItemNotOpen,
    ItemIsIdea,
    ItemAlreadyShaped,
    ItemNotFound,
    EvidenceTimeout,
    ProjectExists,
    RunActive,
    CrewExists,
    BatchNotFound,
    BatchNotMember,
    BatchOrder,
    BatchMemberOpen,
    BatchMemberStatus,
    BatchCancelled,
    IdentityMissing,
    IdentityInvalid,
    IdentityConflict,
    RoleWrong,
    ActorNotAgent,
    SectionNotOwned,
    ClaimNotHolder,
    ConflictLock,
    ConflictRevision,
    StoreUnreadable,
}

impl Code {
    #[cfg(test)]
    pub const ALL: [Code; 49] = [
        Code::Internal,
        Code::UsageInvalid,
        Code::InputInvalid,
        Code::ProjectNotFound,
        Code::TaskNotFound,
        Code::PartNotFound,
        Code::RunAbsent,
        Code::CrewUnknown,
        Code::QueueNotQueued,
        Code::StatusWrong,
        Code::GateRefused,
        Code::SectionFrozen,
        Code::TaskCancelled,
        Code::ReviewVerdictMismatch,
        Code::ReviewBudgetSpent,
        Code::ReviewRoundFiled,
        Code::FindingClosed,
        Code::QuestionResolved,
        Code::ClaimHeld,
        Code::ClaimNotClaimable,
        Code::CriterionCovered,
        Code::CriterionNotFailed,
        Code::CriterionDeferred,
        Code::DependsCycle,
        Code::OverlayAbsent,
        Code::ItemNotOpen,
        Code::ItemIsIdea,
        Code::ItemAlreadyShaped,
        Code::ItemNotFound,
        Code::EvidenceTimeout,
        Code::ProjectExists,
        Code::RunActive,
        Code::CrewExists,
        Code::BatchNotFound,
        Code::BatchNotMember,
        Code::BatchOrder,
        Code::BatchMemberOpen,
        Code::BatchMemberStatus,
        Code::BatchCancelled,
        Code::IdentityMissing,
        Code::IdentityInvalid,
        Code::IdentityConflict,
        Code::RoleWrong,
        Code::ActorNotAgent,
        Code::SectionNotOwned,
        Code::ClaimNotHolder,
        Code::ConflictLock,
        Code::ConflictRevision,
        Code::StoreUnreadable,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Code::Internal => "internal",
            Code::UsageInvalid => "usage.invalid",
            Code::InputInvalid => "input.invalid",
            Code::ProjectNotFound => "project.not_found",
            Code::TaskNotFound => "task.not_found",
            Code::PartNotFound => "part.not_found",
            Code::RunAbsent => "run.absent",
            Code::CrewUnknown => "crew.unknown",
            Code::QueueNotQueued => "queue.not_queued",
            Code::StatusWrong => "status.wrong",
            Code::GateRefused => "gate.refused",
            Code::SectionFrozen => "section.frozen",
            Code::TaskCancelled => "task.cancelled",
            Code::ReviewVerdictMismatch => "review.verdict_mismatch",
            Code::ReviewBudgetSpent => "review.budget_spent",
            Code::ReviewRoundFiled => "review.round_filed",
            Code::FindingClosed => "finding.closed",
            Code::QuestionResolved => "question.resolved",
            Code::ClaimHeld => "claim.held",
            Code::ClaimNotClaimable => "claim.not_claimable",
            Code::CriterionCovered => "criterion.covered",
            Code::CriterionNotFailed => "criterion.not_failed",
            Code::CriterionDeferred => "criterion.deferred",
            Code::DependsCycle => "depends.cycle",
            Code::OverlayAbsent => "overlay.absent",
            Code::ItemNotOpen => "item.not_open",
            Code::ItemIsIdea => "item.is_idea",
            Code::ItemAlreadyShaped => "item.already_shaped",
            Code::ItemNotFound => "item.not_found",
            Code::EvidenceTimeout => "evidence.timeout",
            Code::ProjectExists => "project.exists",
            Code::RunActive => "run.active",
            Code::CrewExists => "crew.exists",
            Code::BatchNotFound => "batch.not_found",
            Code::BatchNotMember => "batch.not_member",
            Code::BatchOrder => "batch.order",
            Code::BatchMemberOpen => "batch.member_open",
            Code::BatchMemberStatus => "batch.member_status",
            Code::BatchCancelled => "batch.cancelled",
            Code::IdentityMissing => "identity.missing",
            Code::IdentityInvalid => "identity.invalid",
            Code::IdentityConflict => "identity.conflict",
            Code::RoleWrong => "role.wrong",
            Code::ActorNotAgent => "actor.not_agent",
            Code::SectionNotOwned => "section.not_owned",
            Code::ClaimNotHolder => "claim.not_holder",
            Code::ConflictLock => "conflict.lock",
            Code::ConflictRevision => "conflict.revision",
            Code::StoreUnreadable => "store.unreadable",
        }
    }

    /// The process exit code of this code's class.
    pub fn exit(self) -> i32 {
        match self {
            Code::Internal => 1,
            Code::UsageInvalid | Code::InputInvalid => 2,
            Code::ProjectNotFound
            | Code::TaskNotFound
            | Code::PartNotFound
            | Code::ItemNotFound
            | Code::RunAbsent
            | Code::CrewUnknown
            | Code::QueueNotQueued
            | Code::BatchNotFound
            | Code::BatchNotMember => 3,
            Code::StatusWrong
            | Code::GateRefused
            | Code::SectionFrozen
            | Code::TaskCancelled
            | Code::ReviewVerdictMismatch
            | Code::ReviewBudgetSpent
            | Code::ReviewRoundFiled
            | Code::FindingClosed
            | Code::QuestionResolved
            | Code::ClaimHeld
            | Code::ClaimNotClaimable
            | Code::CriterionCovered
            | Code::CriterionNotFailed
            | Code::CriterionDeferred
            | Code::DependsCycle
            | Code::OverlayAbsent
            | Code::ItemNotOpen
            | Code::ItemIsIdea
            | Code::ItemAlreadyShaped
            | Code::EvidenceTimeout
            | Code::ProjectExists
            | Code::RunActive
            | Code::CrewExists
            | Code::BatchOrder
            | Code::BatchMemberOpen
            | Code::BatchMemberStatus
            | Code::BatchCancelled => 4,
            Code::IdentityMissing
            | Code::IdentityInvalid
            | Code::IdentityConflict
            | Code::RoleWrong
            | Code::ActorNotAgent
            | Code::SectionNotOwned
            | Code::ClaimNotHolder => 5,
            Code::ConflictLock | Code::ConflictRevision => 6,
            Code::StoreUnreadable => 7,
        }
    }
}

impl Serialize for Code {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// One failing gate, by its task-model name.
#[derive(Debug, Clone, Serialize)]
pub struct GateDetail {
    pub gate: String,
    pub detail: String,
}

/// Why a call was refused: the envelope's `error`.
#[derive(Debug, Clone, Serialize)]
pub struct Failure {
    pub code: Code,
    pub message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gates: Vec<GateDetail>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remedy: Option<String>,
}

impl Failure {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            gates: Vec::new(),
            remedy: None,
        }
    }

    pub fn remedy(mut self, remedy: impl Into<String>) -> Self {
        self.remedy = Some(remedy.into());
        self
    }

    pub fn internal(error: impl std::fmt::Display) -> Self {
        Self::new(Code::Internal, error.to_string())
    }
}

impl From<StoreError> for Failure {
    fn from(error: StoreError) -> Self {
        let code = match &error {
            StoreError::Io(_) | StoreError::Item(_) => Code::Internal,
            StoreError::Parse(_)
            | StoreError::JournalUnreadable(_)
            | StoreError::TaskUnreadable { .. }
            | StoreError::PromotionStranded { .. }
            | StoreError::Newer { .. } => Code::StoreUnreadable,
            StoreError::NotFound(_) => Code::TaskNotFound,
            StoreError::NoDataFolder | StoreError::NoWorkFolder(_) => Code::ProjectNotFound,
            StoreError::InvalidStart(_) => Code::InputInvalid,
            StoreError::Locked => Code::ConflictLock,
            StoreError::Revision { .. } => Code::ConflictRevision,
        };
        let failure = Failure::new(code, error.to_string());
        if failure.message.contains(MIGRATE_REMEDY) {
            return failure.remedy(MIGRATE_REMEDY);
        }
        match &error {
            StoreError::NoDataFolder | StoreError::NoWorkFolder(_) => {
                failure.remedy("talita project init")
            }
            StoreError::JournalUnreadable(_) => failure.remedy(JOURNAL_REMEDY),
            StoreError::TaskUnreadable { path, .. } => failure.remedy(task_remedy(path)),
            StoreError::PromotionStranded { item, .. } => failure.remedy(task_remedy(item)),
            StoreError::Locked => failure.remedy(LOCK_REMEDY),
            StoreError::Newer { .. } => failure.remedy(NEWER_REMEDY),
            _ => failure,
        }
    }
}

/// The remedy for a runtime record that does not parse: a role word from
/// before the rename is migrated, anything else rebuilt.
pub fn runtime_remedy(message: &str) -> &'static str {
    if message.contains(MIGRATE_REMEDY) {
        MIGRATE_REMEDY
    } else {
        RUNTIME_REMEDY
    }
}

/// The remedy for a journal holding events this reader cannot read.
pub const JOURNAL_REMEDY: &str = "talita journal repair";

/// The remedy for a runtime record that does not parse.
pub const RUNTIME_REMEDY: &str = "talita run refresh --rebuild";

/// The remedy for a file whose schema version is newer than this talita
/// knows: a newer talita writes it.
pub const NEWER_REMEDY: &str = "upgrade talita";

/// The remedy for a held lock: another writer finishes within the wait.
pub const LOCK_REMEDY: &str = "retry the same call";

/// The remedy for a task or item file that does not parse, or holds a state
/// the store cannot repair: task and item files are committed, so git holds
/// the last good copy.
pub fn task_remedy(path: &std::path::Path) -> String {
    format!(
        "git checkout -- {}",
        shell_quote(&path.display().to_string())
    )
}

/// The remedy for an unreadable file: the migrate when its error names it,
/// else the git restore.
pub fn unreadable_remedy(path: &std::path::Path, error: &str) -> String {
    if error.contains(coding_crew_core::MIGRATE_REMEDY) {
        coding_crew_core::MIGRATE_REMEDY.to_string()
    } else {
        task_remedy(path)
    }
}

/// `text` as one shell word: bare when it holds only safe characters,
/// single-quoted otherwise.
fn shell_quote(text: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "._/-".contains(c);
    if !text.is_empty() && text.chars().all(safe) {
        return text.to_string();
    }
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::Code;

    #[test]
    fn a_stranded_promotion_names_the_item_file_for_git() {
        let error = coding_crew_core::StoreError::PromotionStranded {
            item: std::path::PathBuf::from("/a/ITM01-x.json"),
            task: "TSK01".to_string(),
            cause: "stale".to_string(),
            restore: "full".to_string(),
        };
        let failure = super::Failure::from(error);
        assert_eq!(failure.code, Code::StoreUnreadable);
        assert_eq!(
            failure.remedy.as_deref(),
            Some("git checkout -- /a/ITM01-x.json")
        );
    }

    #[test]
    fn the_git_remedy_quotes_a_path_with_a_space() {
        let path = std::path::Path::new("/home/u/My Projects/it's/TSK01-x.json");
        assert_eq!(
            super::task_remedy(path),
            r"git checkout -- '/home/u/My Projects/it'\''s/TSK01-x.json'"
        );
        assert_eq!(
            super::task_remedy(std::path::Path::new("/a/TSK01-x.json")),
            "git checkout -- /a/TSK01-x.json"
        );
    }
    use std::collections::BTreeMap;

    fn commands_md() -> String {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/talita/commands.md");
        std::fs::read_to_string(path).expect("docs/talita/commands.md")
    }

    /// The rows of the `| Exit | Class | Codes |` table: code → exit.
    fn table(doc: &str) -> BTreeMap<String, i32> {
        let mut codes = BTreeMap::new();
        let mut inside = false;
        for line in doc.lines() {
            if line.starts_with("| Exit | Class | Codes |") {
                inside = true;
                continue;
            }
            if !inside || line.starts_with("|--") || line.starts_with("|---") {
                continue;
            }
            if !line.starts_with('|') {
                break;
            }
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            let exit: i32 = cells[1].parse().expect("an exit code");
            for code in cells[3].split('`').skip(1).step_by(2) {
                assert!(
                    codes.insert(code.to_string(), exit).is_none(),
                    "{code} is listed twice"
                );
            }
        }
        codes
    }

    #[test]
    fn the_code_table_matches_commands_md() {
        let doc = commands_md();
        let documented = table(&doc);
        assert!(!documented.is_empty(), "commands.md has no code table");
        let built: BTreeMap<String, i32> = Code::ALL
            .iter()
            .map(|code| (code.as_str().to_string(), code.exit()))
            .collect();
        assert_eq!(built, documented);
    }

    /// Every "`code` (n)" mention in commands.md agrees with the table.
    #[test]
    fn every_mentioned_exit_code_matches() {
        let doc = commands_md();
        let built: BTreeMap<&str, i32> = Code::ALL.iter().map(|c| (c.as_str(), c.exit())).collect();
        let mut checked = 0;
        for piece in doc.split('`').collect::<Vec<_>>().windows(2) {
            let (code, after) = (piece[0], piece[1]);
            let Some(exit) = after
                .strip_prefix(" (")
                .and_then(|rest| rest.split([')', ',']).next())
                .and_then(|n| n.parse::<i32>().ok())
            else {
                continue;
            };
            if let Some(want) = built.get(code) {
                assert_eq!(*want, exit, "commands.md gives `{code}` exit {exit}");
                checked += 1;
            }
        }
        assert!(checked > 10, "only {checked} mentions found");
    }

    #[test]
    fn codes_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for code in Code::ALL {
            assert!(seen.insert(code.as_str()), "{} twice", code.as_str());
        }
    }
}
