//! A cancelled, blocked or deferred task in flight, through the real binary.
//!
//! The fixture is a work folder of six tasks in flight: three cancelled, one
//! of them blocked as well, one blocked, one deferred and one plain. Path's
//! live branches and the Overview's counts are read from the render itself,
//! so the rule is pinned where the reader meets it.

use std::fs;
use std::path::Path;
use std::process::Command;

/// The variable that names the icon set when no flag does.
const ICONS_ENV: &str = "CODING_CREW_ICONS";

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
            .prefix(&format!("raul-held-{name}-"))
            .tempdir()
            .expect("a scratch folder"),
    )
}

/// One task file's contents: a status, and the overlays it carries when it
/// carries them.
fn task(id: &str, title: &str, status: &str, overlays: &[&str]) -> String {
    let overlays: serde_json::Map<String, serde_json::Value> = overlays
        .iter()
        .map(|kind| {
            (
                (*kind).to_string(),
                serde_json::json!({
                    "reason": "held on purpose", "by": "human", "at": "2026-11-02T09:00Z"
                }),
            )
        })
        .collect();
    serde_json::json!({
        "schema_version": 1,
        "id": id,
        "title": title,
        "slug": id.to_lowercase(),
        "created": "2026-11-02T09:00Z",
        "updated": "2026-11-02T09:00Z",
        "status": status,
        "status_since": "2026-11-02T09:00Z",
        "depends_on": [],
        "overlays": overlays,
    })
    .to_string()
}

/// The fixture: six tasks in flight, three of them cancelled.
fn held_overlay_project() -> Scratch {
    let project = scratch("overlays");
    let dir = project.join("work");
    fs::create_dir_all(&dir).expect("a work folder");
    for (id, title, status, overlays) in [
        (
            "TSK01",
            "cancelled while executing",
            "executing",
            vec!["cancelled"],
        ),
        (
            "TSK02",
            "blocked while executing",
            "executing",
            vec!["blocked"],
        ),
        (
            "TSK03",
            "deferred in review",
            "code-review",
            vec!["deferred"],
        ),
        (
            "TSK04",
            "cancelled after an escalation",
            "needs-human",
            vec!["cancelled"],
        ),
        (
            "TSK05",
            "running with nothing holding it",
            "executing",
            vec![],
        ),
        (
            "TSK06",
            "blocked then cancelled while executing",
            "executing",
            vec!["blocked", "cancelled"],
        ),
    ] {
        fs::write(
            dir.join(format!("{id}-task.json")),
            task(id, title, status, &overlays),
        )
        .expect("a task");
    }
    project
}

/// A tab of the fixture, rendered as plain text at 100 by 40.
fn render(project: &Path, tab: &str) -> String {
    let home = scratch("home");
    let output = Command::new(env!("CARGO_BIN_EXE_raul"))
        .current_dir(project)
        .env_remove(ICONS_ENV)
        .env("HOME", home.as_os_str())
        .args([
            "--render", "--plain", "--tab", tab, "--width", "100", "--height", "40", "work",
        ])
        .output()
        .expect("running raul");
    assert!(output.status.success(), "raul failed for {tab}: {output:?}");
    String::from_utf8(output.stdout).expect("the plain render is UTF-8")
}

#[test]
fn cancelled_task_leaves_live_tree_and_counts() {
    let project = held_overlay_project();

    // Path: a cancelled task is in no live group, and the counts say so. A
    // blocked or deferred one is drawn, and its row says that it is held.
    let path = render(&project, "path");
    assert!(path.contains("RUNNING  2"), "the running count: {path}");
    assert!(path.contains("REVIEW  1"), "the review count: {path}");
    assert!(
        !path.contains("ESCALATED"),
        "a cancelled escalated task is drawn: {path}"
    );
    for id in ["TSK01", "TSK04", "TSK06"] {
        assert!(
            !path.contains(id),
            "the cancelled {id} is still in the tree: {path}"
        );
    }
    for (id, title) in [
        ("TSK02", "blocked while executing"),
        ("TSK03", "deferred in review"),
        ("TSK05", "running with nothing holding it"),
    ] {
        let row = path
            .lines()
            .find(|row| row.contains(id))
            .unwrap_or_else(|| panic!("{id} is not drawn: {path}"));
        assert!(row.contains(title), "{id}: the row names no title: {row}");
        assert_eq!(
            row.contains("overlay"),
            id != "TSK05",
            "{id}: the row does not say what holds it: {row}"
        );
    }

    // The Overview: the counts are of the live work, so the cancelled tasks are
    // not in them, and the held ones are named.
    let overview = render(&project, "overview");
    assert!(
        overview.contains("3 tasks by status"),
        "the counts still hold the cancelled tasks: {overview}"
    );
    for (status, count) in [("executing", 2), ("code-review", 1), ("needs-human", 0)] {
        let row = overview
            .lines()
            .find(|row| row.contains(status))
            .unwrap_or_else(|| panic!("the {status} row is not drawn: {overview}"));
        assert_eq!(
            count_after(row, status),
            Some(count),
            "the {status} count: {row}"
        );
    }
    // The held line names the tasks an overlay holds. The task that was
    // blocked and then cancelled is not one of them: it left the live work
    // with its status, so no overlay holds it.
    assert_eq!(
        held_count(&overview),
        Some(2),
        "the held line names a task that left the live work: {overview}"
    );
    for id in ["TSK01", "TSK04", "TSK06"] {
        assert!(
            !overview.contains(id),
            "the cancelled {id} is named on the Overview: {overview}"
        );
    }
}

/// The count the held line shows, when it shows one.
fn held_count(overview: &str) -> Option<usize> {
    let line = overview
        .lines()
        .find(|line| line.contains("held by an overlay"))?;
    line.split_whitespace()
        .find(|token| token.chars().all(|char| char.is_ascii_digit()))
        .and_then(|token| token.parse().ok())
}

/// The count a counts row shows after its status, when it shows one.
fn count_after(row: &str, status: &str) -> Option<usize> {
    let rest = &row[row.find(status)? + status.len()..];
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    (!digits.is_empty()).then(|| digits.parse::<usize>().expect("a count"))
}
