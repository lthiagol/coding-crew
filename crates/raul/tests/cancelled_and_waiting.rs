//! A cancelled task in the Tasks tab, and a dependency wait in Path.
//!
//! Both rules are read from the render itself, so they are pinned where the
//! reader meets them: a cancelled task's status reads with its overlay, and a
//! task that waits on a dependency that is not done is not filed under
//! BLOCKED — the word of an overlay hold.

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
            .prefix(&format!("raul-wait-{name}-"))
            .tempdir()
            .expect("a scratch folder"),
    )
}

/// One task file's contents: a status, the dependencies it waits on, and the
/// overlays it carries when it carries them.
fn task(id: &str, title: &str, status: &str, depends_on: &[&str], overlays: &[&str]) -> String {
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
        "depends_on": depends_on,
        "overlays": overlays,
    })
    .to_string()
}

/// One task of a fixture: its id, its title, its status, the dependencies it
/// waits on and the overlays it carries.
type Fixture<'a> = (&'a str, &'a str, &'a str, &'a [&'a str], &'a [&'a str]);

/// A work folder of the given tasks.
fn project_of(name: &str, tasks: &[Fixture<'_>]) -> Scratch {
    let project = scratch(name);
    let dir = project.join("work");
    fs::create_dir_all(&dir).expect("a work folder");
    for (id, title, status, depends_on, overlays) in tasks {
        fs::write(
            dir.join(format!("{id}-task.json")),
            task(id, title, status, depends_on, overlays),
        )
        .expect("a task");
    }
    project
}

/// A tab of the project, rendered as plain text at 100 by 40.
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

/// The line of a render that names the id.
fn row_of<'a>(render: &'a str, id: &str) -> &'a str {
    render
        .lines()
        .find(|line| line.contains(id))
        .unwrap_or_else(|| panic!("{id} is not drawn: {render}"))
}

#[test]
fn cancelled_task_reads_status_with_overlay() {
    // A task cancelled before it started still says `approved`: its status
    // reads with the overlay beside it, so the row cannot be taken for a task
    // that is moving.
    let project = project_of(
        "cancelled",
        &[
            (
                "TSK01",
                "cancelled before it started",
                "approved",
                &[],
                &["cancelled"],
            ),
            ("TSK02", "approved and moving", "approved", &[], &[]),
        ],
    );

    let tasks = render(&project, "tasks");
    let cancelled = row_of(&tasks, "TSK01");
    assert!(
        cancelled.contains("approved · cancelled"),
        "TSK01 reads as plain approved: {cancelled}"
    );
    // A task with no overlay is the row it was.
    let plain = row_of(&tasks, "TSK02");
    assert!(plain.contains("approved"), "TSK02: {plain}");
    assert!(
        !plain.contains("cancelled"),
        "TSK02 carries an overlay it does not have: {plain}"
    );
}

#[test]
fn dependency_wait_reads_waiting_not_blocked() {
    // TSK02 waits on TSK01, which is not done; TSK03 is held by a blocked
    // overlay. A wait is not a hold: each reads in its own branch, and the
    // wait is forked under the dependency it waits on.
    let project = project_of(
        "waiting",
        &[
            ("TSK01", "the dependency", "executing", &[], &[]),
            (
                "TSK02",
                "waits for the dependency",
                "approved",
                &["TSK01"],
                &[],
            ),
            ("TSK03", "held by an overlay", "approved", &[], &["blocked"]),
        ],
    );

    let path = render(&project, "path");
    assert!(
        path.contains("WAITING  1"),
        "the waiting branch is not drawn: {path}"
    );
    assert!(
        path.contains("waiting on TSK01"),
        "the wait is not forked under what it waits on: {path}"
    );
    assert!(
        !path.contains("blocked-by"),
        "the wait still reads as a blocker: {path}"
    );
    // The branch that names a hold holds the task an overlay holds, and only
    // that one.
    assert!(
        path.contains("BLOCKED  1"),
        "the blocked branch is not drawn: {path}"
    );
    let waiting = row_of(&path, "TSK02");
    assert!(
        waiting.contains("waits on TSK01"),
        "TSK02 names no dependency: {waiting}"
    );
    assert!(
        !waiting.contains("overlay") && !waiting.contains("BLOCKED"),
        "TSK02 reads as a hold: {waiting}"
    );
    let held = row_of(&path, "TSK03");
    assert!(
        held.contains("overlay"),
        "TSK03 says nothing of its hold: {held}"
    );
}
