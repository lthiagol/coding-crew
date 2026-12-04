//! Shared domain model for `coding-crew`.
//!
//! The model is specified in `docs/tasks/task-model.md`; this crate is its
//! code, and it also holds what both TUIs share — the screen's plumbing and
//! the words for a length of time — so there is one implementation of each.

pub mod activity;
pub mod actor;
pub mod batch;
pub mod bounded;
pub mod catalog;
pub mod claim;
pub mod clock;
pub mod config;
pub mod crew;
pub mod harness;
pub mod item;
pub mod lifecycle;
pub mod markdown;
pub mod native;
pub mod ownership;
pub mod runtime;
pub mod screen;
pub mod store;
pub mod task;

/// The fields of a file this version does not know, kept so a read-modify-save
/// carries them through unchanged.
pub type Extra = std::collections::BTreeMap<String, serde_json::Value>;

/// A `schema_version` as a reader judges it: a value that is not a u32
/// (`"2"`, `2.0`, one past `u32::MAX`) is one this reader cannot judge, and
/// counts as newer than any it knows.
pub fn judge_schema_version(value: &serde_json::Value) -> u32 {
    value
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(u32::MAX)
}

/// Deserializes a `schema_version` leniently, for a version a file may leave
/// out or set to `null`; see [`judge_schema_version`].
pub fn lenient_optional_schema_version<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<u32>, D::Error> {
    let value = <serde_json::Value as serde::Deserialize>::deserialize(d)?;
    Ok((!value.is_null()).then(|| judge_schema_version(&value)))
}

pub use activity::{Activity, ActivityError, ActivityEvent, EventKind};
pub use actor::{Actor, ActorKind, MIGRATE_REMEDY, Role};
pub use batch::{Batch, BatchError, BatchOverlays, BatchStatus};
pub use claim::{ClaimError, DEFAULT_LEASE};
pub use clock::{age_text, now_rfc3339, parse_rfc3339};
pub use config::{Agent, CONFIG_FILE, Config, ConfigError, Gate, OrderStep};
pub use harness::{Harness, Invocation, Models};
pub use item::{Item, ItemError, ItemKind, ItemStatus};
pub use lifecycle::{
    Event, GateFailure, Lane, Overlay, Overlays, Reason, ReviewState, Status, TransitionContext,
    TransitionError,
};
pub use markdown::{escape_literal, item_to_markdown, task_to_markdown};
pub use ownership::{Owner, OwnershipError, Section};
pub use runtime::{
    AgentState, Budget, Composition, CrewMember, QueueItem, Runtime, RuntimeError, RuntimeRound,
    Severities, Stamp,
};
pub use store::{ProjectLock, Store, StoreError};
pub use task::{
    AcceptanceCriterion, Claim, Comment, CriterionStatus, Deferral, Evidence, Finding,
    FindingStatus, Focus, Intent, Meta, Note, Question, QuestionStatus, ReReview, Review, Round,
    RoundKind, Scope, SessionEntry, Severity, Step, StepStatus, Task, TaskKind, Verdict,
};

#[cfg(test)]
mod schema_version_tests {
    use serde_json::json;

    #[test]
    fn a_version_this_reader_cannot_judge_reads_as_newer() {
        for version in [json!("2"), json!(2.0), json!(u64::from(u32::MAX) + 1)] {
            let task: crate::task::Task = serde_json::from_value(
                json!({ "schema_version": version, "id": "TSK01", "title": "T" }),
            )
            .unwrap();
            assert!(task.is_newer(), "task {version}");
            let item: crate::item::Item = serde_json::from_value(
                json!({ "schema_version": version, "id": "ITM01", "title": "I" }),
            )
            .unwrap();
            assert!(item.is_newer(), "item {version}");
            let activity = crate::activity::Activity::from_json(
                &json!({ "schema_version": version, "events": [] }).to_string(),
            )
            .unwrap();
            assert!(activity.is_newer(), "activity {version}");
            let runtime: crate::runtime::Runtime = serde_json::from_value(json!({
                "schema_version": version, "started_at": "2026-11-01T09:00Z", "stamp": {"runs": true}
            }))
            .unwrap();
            assert!(runtime.is_newer(), "runtime {version}");
        }
    }

    #[test]
    fn a_null_version_reads_as_the_current_one() {
        let task: crate::task::Task =
            serde_json::from_value(json!({ "schema_version": null, "id": "TSK01", "title": "T" }))
                .unwrap();
        assert_eq!(task.schema_version, crate::task::SCHEMA_VERSION);
        assert!(!task.is_newer(), "task");
        let item: crate::item::Item =
            serde_json::from_value(json!({ "schema_version": null, "id": "ITM01", "title": "I" }))
                .unwrap();
        assert_eq!(item.schema_version, crate::item::ITEM_SCHEMA_VERSION);
        assert!(!item.is_newer(), "item");
        let activity = crate::activity::Activity::from_json(
            &json!({ "schema_version": null, "events": [] }).to_string(),
        )
        .unwrap();
        assert!(!activity.is_newer(), "activity");
        let runtime: crate::runtime::Runtime = serde_json::from_value(json!({
            "schema_version": null, "started_at": "2026-11-01T09:00Z", "stamp": {"runs": true}
        }))
        .unwrap();
        assert!(!runtime.is_newer(), "runtime");
    }
}
