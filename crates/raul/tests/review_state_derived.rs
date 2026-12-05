//! The row's review state is the one `docs/tui/screens.md` § Derived lists.
//!
//! `coding_crew_core::lifecycle::review_state` derives three states —
//! `open-findings`, `pending-review`, `clean` — and the rows that carry a
//! review state must tell them apart. The pin is a render: a task that waits
//! for a reviewer is drawn apart from one whose review came back clean, which
//! the rounds alone did not say.
//!
//! The fixture is a project folder of its own, so the states are the ones the
//! model derives from the records, not the mock folder's.

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::json;

/// The instant the fixture's tasks entered `code-review`.
const ENTERED: &str = "2026-11-20T10:00:00Z";
/// An instant after the entry: a round filed then belongs to this review.
const AFTER: &str = "2026-11-21T10:00:00Z";
/// An instant before the entry: a round filed then is a verdict on an earlier
/// review.
const BEFORE: &str = "2026-11-19T10:00:00Z";

/// A scratch folder, removed when the guard drops, even on a failed test.
struct Scratch(tempfile::TempDir);

impl std::ops::Deref for Scratch {
    type Target = Path;
    fn deref(&self) -> &Path {
        self.0.path()
    }
}

fn scratch(name: &str) -> Scratch {
    Scratch(
        tempfile::Builder::new()
            .prefix(&format!("raul-review-state-{name}-"))
            .tempdir()
            .expect("a scratch folder"),
    )
}

/// An external round filed at `at`.
fn round(n: u32, at: &str) -> serde_json::Value {
    json!({
        "n": n,
        "kind": "external",
        "focus": "spec-compliance",
        "reviewer": "reviewer-01",
        "verdict": "ok",
        "at": at,
    })
}

/// A task in `code-review`, with the rounds and findings given.
fn task(id: &str, rounds: Vec<serde_json::Value>, findings: Vec<serde_json::Value>) -> String {
    json!({
        "schema_version": 1,
        "id": id,
        "title": format!("the review of {id}"),
        "slug": id.to_lowercase(),
        "created": "2026-11-02T09:00:00Z",
        "updated": "2026-11-21T10:00:00Z",
        "status": "code-review",
        "status_since": ENTERED,
        "review": { "max_rounds": 5, "rounds": rounds, "findings": findings },
    })
    .to_string()
}

/// A project folder whose work folder holds one task per review state: the
/// three the model derives, and a task outside review.
fn review_state_project() -> Scratch {
    let project = scratch("project");
    let work = project.join("work");
    fs::create_dir_all(&work).expect("a work folder");
    let open = json!({
        "id": "FIND-01",
        "severity": "high",
        "status": "open",
        "description": "the row does not say what it waits for",
    });
    for (id, contents) in [
        // No external round filed since the entry: pending review.
        ("TSK01", task("TSK01", vec![], vec![])),
        // A round filed since the entry, no open finding: clean.
        ("TSK02", task("TSK02", vec![round(1, AFTER)], vec![])),
        // A round from before the entry: the task still waits for a reviewer.
        ("TSK03", task("TSK03", vec![round(1, BEFORE)], vec![])),
        // An open finding is the state whatever the rounds say.
        ("TSK04", task("TSK04", vec![round(1, AFTER)], vec![open])),
    ] {
        fs::write(work.join(format!("{id}-task.json")), contents).expect("a task");
    }
    project
}

/// raul's plain render of a tab, from `dir`, with a home of its own so a
/// developer's configuration cannot change it.
fn render_in(dir: &Path, tab: &str, width: u16) -> String {
    let home = scratch("home");
    let output = Command::new(env!("CARGO_BIN_EXE_raul"))
        .current_dir(dir)
        .env_remove("CODING_CREW_ICONS")
        .env("HOME", home.as_os_str())
        .args([
            "--render",
            "--plain",
            "--tab",
            tab,
            "--width",
            &width.to_string(),
            "--height",
            "40",
            "work",
        ])
        .output()
        .expect("running raul");
    assert!(output.status.success(), "raul failed: {output:?}");
    String::from_utf8(output.stdout).expect("the plain render is UTF-8")
}

/// The line of a render that names `id`.
fn row_of<'a>(text: &'a str, id: &str) -> &'a str {
    text.lines()
        .find(|line| line.contains(id))
        .unwrap_or_else(|| panic!("no row for {id}: {text}"))
}

#[test]
fn review_state_matches_the_derived_doc() {
    // § Derived: `open-findings` · `pending-review` · `clean`, the first that
    // holds. Every row of the review group carries the state it derives, and a
    // task waiting for a reviewer is never drawn as one that came back clean.
    let project = review_state_project();
    for (tab, width) in [("needs-you", 100u16), ("path", 100)] {
        let text = render_in(&project, tab, width);

        let pending = row_of(&text, "TSK01");
        assert!(
            pending.contains("pending review"),
            "{tab}: a task with no round filed is not drawn as pending: {pending}"
        );
        assert!(
            !pending.contains("rounds"),
            "{tab}: a task with no round says a round count: {pending}"
        );

        let clean = row_of(&text, "TSK02");
        assert!(
            clean.contains("1/5 rounds"),
            "{tab}: a clean review does not say its rounds: {clean}"
        );
        assert!(
            !clean.contains("pending review"),
            "{tab}: a clean review is drawn as pending: {clean}"
        );

        let stale = row_of(&text, "TSK03");
        assert!(
            stale.contains("pending review"),
            "{tab}: a round from before the entry ends the wait: {stale}"
        );

        let open = row_of(&text, "TSK04");
        assert!(
            open.contains("1 open finding (1 high)"),
            "{tab}: an open finding is not drawn: {open}"
        );
    }
}
