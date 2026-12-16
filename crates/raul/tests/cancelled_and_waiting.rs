//! A cancelled task in the Tasks tab, and a dependency wait in Path.
//!
//! Both rules are read from the render itself, so they are pinned where the
//! reader meets them: a cancelled task is closed work, folded away and
//! counted, and a task that waits on a dependency that is not done is not
//! filed under BLOCKED — the word of an overlay hold.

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

/// A tab of the project, rendered as plain text at 100 by 40, over a
/// configuration file the render writes itself.
fn render(project: &Path, tab: &str) -> String {
    render_with(project, tab, None)
}

/// A tab of the project, rendered as plain text at 100 by 40, over the
/// configuration file given.
fn render_with(project: &Path, tab: &str, config: Option<&str>) -> String {
    let home = scratch("home");
    if let Some(config) = config {
        let dir = home.join(".config/coding-crew");
        fs::create_dir_all(&dir).expect("the configuration folder");
        fs::write(dir.join("config.toml"), config).expect("the configuration file");
    }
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

/// A configuration file that names no sort: the Tasks tab opens on the
/// status order.
fn status_config() -> String {
    coding_crew_core::config::Config::default()
        .to_toml()
        .replace("[raul.tasks]\nsort = \"id\"\n", "[raul.tasks]\n")
}

/// The line of a render that names the id.
fn row_of<'a>(render: &'a str, id: &str) -> &'a str {
    render
        .lines()
        .find(|line| line.contains(id))
        .unwrap_or_else(|| panic!("{id} is not drawn: {render}"))
}

#[test]
fn cancelled_task_is_folded_and_counted_in_the_tasks_tab() {
    // A task cancelled before it started is closed work: it is not drawn
    // beside the task that is moving. Under the id order the pane says how
    // many rows the fold hides; sorted by status the cancelled task sits
    // under a folded CANCELLED header, not in the group its status names.
    // Its row reads its status with the overlay beside it when the fold
    // shows it: the tab's own unit test pins that.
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

    let id_config = coding_crew_core::config::Config::default().to_toml();
    let tasks = render_with(&project, "tasks", Some(&id_config));
    let plain = row_of(&tasks, "TSK02");
    assert!(plain.contains("approved"), "TSK02: {plain}");
    assert!(
        !plain.contains("cancelled"),
        "TSK02 carries an overlay it does not have: {plain}"
    );
    assert!(
        !tasks.contains("TSK01"),
        "the cancelled task is drawn beside the one that moves: {tasks}"
    );
    assert!(tasks.contains("1 closed hidden"), "{tasks}");

    let by_status = render_with(&project, "tasks", Some(&status_config()));
    assert!(by_status.contains("▸ CANCELLED  1"), "{by_status}");
    assert!(by_status.contains("APPROVED  1"), "{by_status}");
    assert!(
        !by_status.contains("TSK01"),
        "the cancelled task is drawn under its status: {by_status}"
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
