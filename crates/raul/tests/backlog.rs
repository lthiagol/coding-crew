//! The Backlog tab through the real binary: its order, title, right column,
//! configuration and folded closed work.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use coding_crew_core::config::{Config, config_path, home_at};
use coding_crew_theme::text::text_width;

const ICONS_ENV: &str = "CODING_CREW_ICONS";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

fn scratch(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("raul-backlog-{tag}-"))
        .tempdir()
        .expect("a scratch folder")
}

fn write_config(home: &Path, text: &str) {
    fs::create_dir_all(home_at(home)).expect("the config folder");
    fs::write(config_path(home), text).expect("the configuration file");
}

fn run(home: &Path, work: &str, width: u16, height: u16) -> Output {
    Command::new(env!("CARGO_BIN_EXE_raul"))
        .current_dir(repo_root())
        .env_remove(ICONS_ENV)
        .env("HOME", home)
        .args([
            "--render",
            "--plain",
            "--tab",
            "backlog",
            "--width",
            &width.to_string(),
            "--height",
            &height.to_string(),
            work,
        ])
        .output()
        .expect("running raul")
}

fn render(home: &Path, work: &str, width: u16, height: u16) -> String {
    let output = run(home, work, width, height);
    assert!(output.status.success(), "raul failed: {output:?}");
    String::from_utf8(output.stdout).expect("the plain render is UTF-8")
}

fn row<'a>(text: &'a str, id: &str) -> &'a str {
    text.lines()
        .find(|line| line.contains(id))
        .unwrap_or_else(|| panic!("no {id} row: {text}"))
}

/// A row's own text, with the pane border and outer padding off.
fn row_cell(text: &str, id: &str) -> String {
    row(text, id).trim().trim_matches('│').trim().to_string()
}

fn position(text: &str, needle: &str) -> usize {
    text.find(needle)
        .unwrap_or_else(|| panic!("{needle} is missing: {text}"))
}

/// A project whose Backlog holds every kind, state and date.
fn fixture_project(tag: &str) -> (tempfile::TempDir, PathBuf) {
    let project = scratch(tag);
    let dir = project.path().join("work");
    fs::create_dir_all(&dir).expect("a work folder");
    let items = [
        (
            "ITM01",
            "idea",
            "open",
            "2026-01-01T09:00:00Z",
            "2026-01-03T09:00:00Z",
            "null",
        ),
        (
            "ITM02",
            "bug",
            "promoted",
            "2026-01-02T09:00:00Z",
            "2026-01-05T09:00:00Z",
            "\"TSK09\"",
        ),
        (
            "ITM03",
            "feature",
            "dismissed",
            "2026-01-03T09:00:00Z",
            "2026-01-01T09:00:00Z",
            "null",
        ),
        (
            "ITM04",
            "feature",
            "open",
            "2026-01-04T09:00:00Z",
            "2026-01-02T09:00:00Z",
            "null",
        ),
    ];
    for (id, kind, status, created, updated, promoted) in items {
        let item = format!(
            r#"{{"schema_version":1,"id":"{id}","title":"Title of {id}","slug":"title-of-{id}","kind":"{kind}","status":"{status}","body":"Body of {id}.","scope":["the fixture"],"tags":[],"created":"{created}","updated":"{updated}","promoted_to":{promoted},"dismissed_reason":""}}"#
        );
        fs::write(dir.join(format!("{id}-item.json")), item).expect("an item");
    }
    let draft = r#"{"schema_version":1,"id":"TSK01","title":"A draft task","slug":"a-draft-task","revision":1,"created":"2026-01-05T09:00:00Z","updated":"2026-01-04T09:00:00Z","status":"draft","status_since":"2026-01-05T09:00:00Z","depends_on":[]}"#;
    fs::write(dir.join("TSK01-draft.json"), draft).expect("a draft");
    (project, dir)
}

#[test]
fn the_backlog_opens_sorted_by_state_with_closed_groups_folded() {
    let home = scratch("default");
    let work = "mock-data/coding-crew/work";
    let text = render(home.path(), work, 100, 40);
    assert!(text.contains("backlog · sorted by state ↓"), "{text}");
    let open = position(&text, "OPEN  3");
    let draft = position(&text, "DRAFT  6");
    let promoted = position(&text, "▸ PROMOTED  1");
    let dismissed = position(&text, "▸ DISMISSED  1");
    assert!(
        open < draft && draft < promoted && promoted < dismissed,
        "{text}"
    );
    assert!(
        !text.contains("ITM04"),
        "a dismissed item is folded: {text}"
    );
    assert!(!text.contains("ITM05"), "a promoted item is folded: {text}");
}

#[test]
fn the_backlog_order_keys_set_the_title_groups_and_right_column() {
    let (_project, dir) = fixture_project("orders");
    let work = dir.to_str().expect("a UTF-8 path");
    let base = Config::default().to_toml();
    let with_sort = |sort: &str, reverse: bool| {
        base.replace(
            "[raul.backlog]\nreverse = false",
            &format!("[raul.backlog]\nsort = \"{sort}\"\nreverse = {reverse}"),
        )
    };
    let home = scratch("orders-home");
    let set = |sort: &str, reverse: bool| {
        write_config(home.path(), &with_sort(sort, reverse));
    };

    // id: flat, closed work hidden and counted, state in the right column.
    set("id", false);
    let text = render(home.path(), work, 120, 40);
    assert!(text.contains("backlog · sorted by id ↓"), "{text}");
    assert!(!text.contains("OPEN  "), "an id sort is flat: {text}");
    let (a, b, c) = (
        position(&text, "ITM01"),
        position(&text, "ITM04"),
        position(&text, "TSK01"),
    );
    assert!(a < b && b < c, "{text}");
    assert!(row_cell(&text, "ITM01").ends_with("open"), "{text}");
    assert!(row_cell(&text, "ITM04").ends_with("open"), "{text}");
    assert!(row_cell(&text, "TSK01").ends_with("draft"), "{text}");
    assert!(text.contains("2 closed hidden"), "{text}");

    // created: flat, the date in the right column.
    set("created", false);
    let text = render(home.path(), work, 120, 40);
    assert!(text.contains("backlog · sorted by created ↓"), "{text}");
    assert!(!text.contains("OPEN  "), "{text}");
    let (a, b, c) = (
        position(&text, "ITM01"),
        position(&text, "ITM04"),
        position(&text, "TSK01"),
    );
    assert!(a < b && b < c, "{text}");
    assert!(row_cell(&text, "ITM01").ends_with("2026-01-01"), "{text}");
    assert!(row_cell(&text, "ITM04").ends_with("2026-01-04"), "{text}");
    assert!(row_cell(&text, "TSK01").ends_with("2026-01-05"), "{text}");

    // updated: flat, the date in the right column.
    set("updated", false);
    let text = render(home.path(), work, 120, 40);
    assert!(text.contains("backlog · sorted by updated ↓"), "{text}");
    let (a, b, c) = (
        position(&text, "ITM04"),
        position(&text, "ITM01"),
        position(&text, "TSK01"),
    );
    assert!(a < b && b < c, "{text}");
    assert!(row_cell(&text, "ITM04").ends_with("2026-01-02"), "{text}");
    assert!(row_cell(&text, "ITM01").ends_with("2026-01-03"), "{text}");
    assert!(row_cell(&text, "TSK01").ends_with("2026-01-04"), "{text}");

    // kind: the Backlog's kind groups, the kind in the right column.
    set("kind", false);
    let text = render(home.path(), work, 120, 40);
    assert!(text.contains("backlog · sorted by kind ↓"), "{text}");
    let ideas = position(&text, "IDEAS  1");
    let small = position(&text, "SMALL TASKS  1");
    let drafts = position(&text, "DRAFTS  1");
    assert!(ideas < small && small < drafts, "{text}");
    let (a, b, c) = (
        position(&text, "ITM01"),
        position(&text, "ITM04"),
        position(&text, "TSK01"),
    );
    assert!(a < b && b < c, "{text}");
    assert!(row_cell(&text, "ITM01").ends_with("idea"), "{text}");
    assert!(row_cell(&text, "ITM04").ends_with("feature"), "{text}");
    assert!(row_cell(&text, "TSK01").ends_with("draft"), "{text}");
    assert!(text.contains("2 closed hidden"), "{text}");

    // state: the default groups, the state in the right column.
    set("state", true);
    let text = render(home.path(), work, 120, 40);
    assert!(text.contains("backlog · sorted by state ↑"), "{text}");
    let dismissed = position(&text, "▸ DISMISSED  1");
    let promoted = position(&text, "▸ PROMOTED  1");
    let draft_pos = position(&text, "DRAFT  1");
    let open = position(&text, "OPEN  2");
    assert!(
        dismissed < promoted && promoted < draft_pos && draft_pos < open,
        "{text}"
    );
}

#[test]
fn a_file_names_the_backlog_sort_and_an_unknown_key_is_named() {
    let home = scratch("config-sort");
    let work = "mock-data/coding-crew/work";
    let base = Config::default().to_toml();
    write_config(
        home.path(),
        &base.replace(
            "[raul.backlog]\nreverse = false",
            "[raul.backlog]\nsort = \"id\"\nreverse = true",
        ),
    );
    let text = render(home.path(), work, 100, 40);
    assert!(text.contains("backlog · sorted by id ↑"), "{text}");
    assert!(!text.contains("OPEN  "), "an id sort is flat: {text}");
    assert!(
        text.contains("TSK30"),
        "the reverse id order starts at TSK30: {text}"
    );
    assert!(text.contains("2 closed hidden"), "{text}");

    write_config(
        home.path(),
        &base.replace(
            "[raul.backlog]\nreverse = false",
            "[raul.backlog]\nsort = \"colour\"\nreverse = false",
        ),
    );
    let output = run(home.path(), work, 100, 40);
    assert!(output.status.success(), "raul failed: {output:?}");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert!(
        stderr.contains("[raul.backlog] sort") && stderr.contains("colour"),
        "{stderr}"
    );
    let text = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    assert!(text.contains("backlog · sorted by state ↓"), "{text}");
}

#[test]
fn the_backlog_title_narrows_and_every_line_fits_its_width() {
    let home = scratch("widths");
    let work = "mock-data/coding-crew/work";
    for width in [30u16, 40, 100] {
        let text = render(home.path(), work, width, 40);
        assert!(text.contains("backlog ·"), "width {width}: {text}");
        if width >= 40 {
            assert!(text.contains("backlog · sorted by state ↓"), "{text}");
        } else {
            assert!(
                text.contains("backlog · state ↓"),
                "width {width}: the title did not narrow: {text}"
            );
            assert!(!text.contains("backlog · sorted by"), "{text}");
        }
        for line in text.lines() {
            assert!(
                text_width(line) <= usize::from(width),
                "width {width}: {} columns: {line:?}",
                text_width(line)
            );
        }
    }
}
