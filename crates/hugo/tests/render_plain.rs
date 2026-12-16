//! `hugo --render --plain` through the real binary.
//!
//! The contract is raul's: the screen prints as plain text, deterministic,
//! so every screen can be pinned byte for byte. The screens are rendered in
//! the mock project, so the runtime record is the one the fixtures hold.

#[path = "support/fake_talita.rs"]
mod fake_talita;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use coding_crew_theme::text::text_width;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

/// The mock project: its `coding-crew/` folder holds the runtime record the
/// screens show, and the store's own discovery finds it from here.
fn mock_project() -> PathBuf {
    repo_root().join("mock-data")
}

/// A scratch folder whose name starts with `prefix`, removed when the guard
/// drops, a failed assertion included.
fn scratch(prefix: &str) -> (tempfile::TempDir, PathBuf) {
    let guard = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .expect("a scratch folder");
    let dir = guard.path().to_path_buf();
    (guard, dir)
}

/// A scratch home for one render: hugo writes its configuration home into it,
/// and the test's own home folder must not be where it lands.
fn scratch_home() -> (tempfile::TempDir, PathBuf) {
    scratch("hugo-render-home-")
}

fn run(args: &[&str]) -> Output {
    let (_scratch, home) = scratch_home();
    run_in(&mock_project(), &home, args)
}

fn run_in(dir: &Path, home: &Path, args: &[&str]) -> Output {
    let (_fake, talita) = fake_talita::quiet("render_plain");
    run_with(dir, home, &talita, args)
}

/// A render with `talita` as the talita on PATH.
fn run_with(dir: &Path, home: &Path, talita: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hugo"))
        .current_dir(dir)
        .env("PATH", fake_talita::path(talita))
        .env("HOME", home)
        // A developer's icon set must not change these renders.
        .env_remove("CODING_CREW_ICONS")
        .args(args)
        .output()
        .expect("running hugo")
}

/// The seven characters the header names the build's commit by, masked: the
/// pinned screens pin the layout, not the build they came from, since the
/// commit moves with every commit. It is the width the header draws, so the
/// masked screen is the screen of any build.
const MASK: &str = "0000000";

/// A render with the header's commit masked, row for row.
fn masked(text: &str) -> String {
    text.replace(
        &format!("({})", env!("BUILD_COMMIT_SHORT")),
        &format!("({MASK})"),
    )
}

fn snapshot_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/snapshots")
        .join(name)
}

fn screen(width: u16, height: u16) -> String {
    let (_fake, talita) = fake_talita::quiet("render_plain");
    screen_with(&talita, width, height)
}

/// The same screen with the mock queue's titles, as talita's list names them.
/// The pinned screens are titled, so a title is pinned too.
fn titled_screen(width: u16, height: u16) -> String {
    let (_fake, talita) = fake_talita::listed("render_plain_titled", fake_talita::MOCK_LIST);
    screen_with(&talita, width, height)
}

fn screen_with(talita: &Path, width: u16, height: u16) -> String {
    let (width, height) = (width.to_string(), height.to_string());
    let (_scratch, home) = scratch_home();
    let output = run_with(
        &mock_project(),
        &home,
        talita,
        &[
            "--render", "--plain", "--width", &width, "--height", &height,
        ],
    );
    assert!(output.status.success(), "hugo failed: {output:?}");
    String::from_utf8(output.stdout).expect("the plain render is UTF-8")
}

/// The screen at a canonical width, asserted against its snapshot.
fn assert_screen_at(width: u16, name: &str) {
    let text = masked(&titled_screen(width, 40));
    let path = snapshot_path(name);
    let snapshot =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    assert_eq!(text, snapshot, "the screen at {width} differs from {name}");
    assert!(!text.contains('\u{1b}'), "the render carries ANSI escapes");
    assert!(text.ends_with('\n'), "the render has no final newline");
    for (number, line) in text.lines().enumerate() {
        assert_eq!(
            line.trim_end_matches(' '),
            line,
            "row {number} ends in spaces that carry no information"
        );
        let measured = text_width(line);
        assert!(
            measured <= usize::from(width),
            "row {number} is {measured} columns wide, not at most {width}: {line:?}"
        );
    }
}

#[test]
fn the_screen_matches_the_snapshot_at_every_canonical_width() {
    // The narrow design width, the width where the sidebar is dropped, and
    // the default: the three screens the flow has.
    for (width, name) in [
        (40, "screen-40.txt"),
        (60, "screen-60.txt"),
        (100, "screen-100.txt"),
    ] {
        assert_screen_at(width, name);
    }
}

#[test]
fn two_runs_print_the_same_bytes() {
    let first = run(&["--render", "--plain", "--width", "100", "--height", "40"]);
    let second = run(&["--plain", "--height=40", "--render", "--width=100"]);
    assert!(first.status.success(), "the first run failed: {first:?}");
    assert!(second.status.success(), "the second run failed: {second:?}");
    assert_eq!(first.stdout, second.stdout, "two runs printed differently");
}

#[test]
fn the_default_size_is_100_by_40() {
    let default = run(&["--render", "--plain"]);
    let explicit = run(&["--render", "--plain", "--width", "100", "--height", "40"]);
    assert!(
        default.status.success(),
        "the default run failed: {default:?}"
    );
    assert!(
        explicit.status.success(),
        "the sized run failed: {explicit:?}"
    );
    assert_eq!(
        default.stdout, explicit.stdout,
        "the default size is not 100 by 40"
    );
}

#[test]
fn the_render_takes_the_requested_dimensions() {
    let (width, height) = (73, 23);
    let text = screen(width, height);
    let rows: Vec<&str> = text.lines().collect();
    assert_eq!(
        rows.len(),
        usize::from(height),
        "the render did not take --height"
    );
    for (number, row) in rows.iter().enumerate() {
        assert!(
            text_width(row) <= usize::from(width),
            "row {number} is wider than {width}: {row:?}"
        );
    }
}

#[test]
fn the_sidebar_is_shown_wide_and_announced_where_it_is_dropped() {
    // The two panes, side by side: the configuration on the left and the
    // flow on the right.
    let wide = screen(100, 40);
    assert!(wide.contains("configuration"), "{wide}");
    assert!(wide.contains("flow"), "{wide}");
    for group in ["AGENTS", "ROUNDS", "ORDER"] {
        assert!(
            wide.contains(group),
            "{group} is not on the sidebar: {wide}"
        );
    }
    assert!(
        !wide.contains("sidebar not shown"),
        "a shown sidebar is announced as gone: {wide}"
    );
    // Narrow: the sidebar is dropped whole, the flow keeps the window, and
    // the drop is said out loud.
    for width in [40u16, 60, 79] {
        let narrow = screen(width, 40);
        assert!(
            narrow.contains("sidebar not shown"),
            "{width}: the drop is silent: {narrow}"
        );
        assert!(
            narrow.contains("configuration"),
            "{width}: the line does not name what is not shown: {narrow}"
        );
        assert!(
            !narrow.contains("AGENTS"),
            "{width}: the sidebar is still drawn: {narrow}"
        );
    }
}

#[test]
fn the_crew_leads_the_main_pane_the_shell_has_content() {
    // The runtime record is read from the mock project's coding-crew folder,
    // discovered from the current directory like the store is.
    let text = screen(100, 40);
    assert!(text.contains("2 of 6 done · 1 running"), "{text}");
    let runtime = coding_crew_core::Runtime::read(&mock_project().join("coding-crew/runtime.json"))
        .expect("the runtime record");
    let mut facts = vec![
        "crew".to_string(),
        "orchestrator".to_string(),
        "builder".to_string(),
        "reviewer".to_string(),
        "one per role · the reviewer reviews".to_string(),
        "rounds ".to_string(),
        format!("{} of {}", runtime.budget.spent, runtime.budget.total),
        format!(
            "{} open {}",
            runtime.findings,
            if runtime.findings == 1 {
                "finding"
            } else {
                "findings"
            }
        ),
        "running since".to_string(),
    ];
    for member in &runtime.crew {
        if let Some(id) = &member.holds {
            facts.push(id.clone());
        }
    }
    for fact in facts {
        assert!(
            text.contains(fact.as_str()),
            "{fact} is not on screen: {text}"
        );
    }
    assert!(!text.contains("nothing is running"), "{text}");
    // The crew is the first block under the flow's title.
    let rows: Vec<&str> = text.lines().collect();
    let crew = rows
        .iter()
        .position(|row| row.contains("crew"))
        .expect("crew");
    let queue = rows
        .iter()
        .position(|row| row.contains("queue"))
        .expect("queue");
    assert!(crew < queue, "{crew} {queue}");
}

#[test]
fn a_project_without_a_record_shows_the_named_empty_state() {
    // A folder with no coding-crew folder above it is not a project: there is
    // nothing to read and the pane says so.
    let (_scratch, home) = scratch_home();
    let (_outside, outside) = outside_any_project("no-project");
    let text = screen_in(&outside, &home);
    assert!(text.contains("nothing is running"), "{text}");
    // The configuration is the tool's, not the project's: a project without a
    // record still shows the configuration the tool wrote.
    assert!(text.contains("build-and-fix rounds"), "{text}");

    // The same through a project whose coding-crew folder holds no record.
    let (_project, dir) = project_with("no-record", None);
    let text = screen_in(&dir, &home);
    assert!(text.contains("nothing is running"), "{text}");
    assert!(text.contains("build-and-fix rounds"), "{text}");
}

#[test]
fn a_record_that_cannot_be_read_is_named_not_swallowed_as_no_run() {
    // The files a writer bug leaves behind: malformed JSON, and a record
    // without its required stamp. Both are unreadable, never "no run".
    let (_scratch, home) = scratch_home();
    for (name, record) in [
        ("broken", "{ not json"),
        ("no-stamp", r#"{"started_at": "2026-11-19T09:00:00Z"}"#),
    ] {
        let (_project, dir) = project_with(&format!("{name}-record"), None);
        fs::write(dir.join("coding-crew/runtime.json"), record).expect("a broken record");
        let output = run_in(
            &dir,
            &home,
            &["--render", "--plain", "--width", "100", "--height", "12"],
        );
        assert!(output.status.success(), "{name}: hugo failed: {output:?}");
        let text = String::from_utf8(output.stdout).expect("the plain render is UTF-8");
        assert!(text.contains("cannot be read"), "{name}: {text}");
        assert!(text.contains("runtime.json"), "{name}: {text}");
        assert!(
            !text.contains("nothing is running"),
            "{name}: an unreadable record reads as no run: {text}"
        );
    }
}

#[test]
fn the_window_has_a_title_line_a_footer_and_no_tabs() {
    let text = screen(100, 40);
    let rows: Vec<&str> = text.lines().collect();
    // The icon, then the name and the commit this build came from; the
    // project is the mock folder, which the render names from the working
    // directory it runs in. The pill on the right says the automation runs.
    assert!(
        rows[0].starts_with(&format!(
            " 󰚩 hugo ({}) · mock-data",
            env!("BUILD_COMMIT_SHORT")
        )) && rows[0].ends_with("󰑮 running"),
        "the title line names the tool, its build and whether it runs: {:?}",
        rows[0]
    );
    assert!(rows.last().expect("a footer").contains("quit"), "{text}");
    // The shell is one sidebar and one main pane: no tab bar, no tab key.
    assert!(!text.contains("Overview"), "{text}");
    assert!(!text.contains("Needs you"), "{text}");
    assert!(!text.contains("Backlog"), "{text}");
    assert!(!text.contains("Settings"), "{text}");
    assert!(!text.contains("1-5"), "{text}");
    assert!(!text.contains("switch tab"), "{text}");
}

#[test]
fn the_footer_names_the_keys_that_work_and_no_key_that_does_nothing() {
    // The render starts with the cursor on the builder's harness row, where
    // enter opens its choice: the footer names choose, reload, the crew size
    // selector, the queue, help and quit, in that order, centred under a rule.
    let text = screen(100, 40);
    let footer = text.lines().last().expect("a footer").trim();
    assert_eq!(
        footer, "enter choose · r reload · c crew size · h audit · tab queue · ? help · q quit",
        "{footer}"
    );
    for dead in ["open", "esc", "pick", "↑↓", "move", "mark"] {
        assert!(!footer.contains(dead), "{footer}: {dead}");
    }
    // The movement keys are the help's, at every width the sidebar is shown
    // or dropped.
    let narrow = screen(60, 40);
    let narrow_footer = narrow.lines().last().expect("a footer").trim();
    assert!(!narrow_footer.contains("move"), "{narrow_footer}");
    assert!(text.contains("reload"), "{text}");
}

#[test]
fn a_theme_changes_the_paint_and_not_the_words() {
    // The theme crate is shared, so the same screen says the same thing in
    // every preset; the paint is what moves.
    let dark = screen(100, 40);
    for preset in [
        "nord",
        "catppuccin",
        "dracula",
        "light",
        "latte",
        "alucard",
        "terminal",
    ] {
        let text = screen_with_theme(preset, 100, 40);
        assert_eq!(text, dark, "{preset} changes the words of the shell");
    }
}

fn screen_with_theme(preset: &str, width: u16, height: u16) -> String {
    let output = run(&[
        "--render",
        "--plain",
        "--theme",
        preset,
        "--width",
        &width.to_string(),
        "--height",
        &height.to_string(),
    ]);
    assert!(output.status.success(), "{preset}: hugo failed: {output:?}");
    String::from_utf8(output.stdout).expect("the plain render is UTF-8")
}

#[test]
fn an_unknown_theme_is_refused_before_rendering() {
    let output = run(&["--render", "--plain", "--theme", "mocha"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "an unknown theme did not exit 1: {output:?}"
    );
    assert!(output.stdout.is_empty(), "a screen was printed: {output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("mocha"));
}

#[test]
fn either_flag_alone_is_refused() {
    for flag in ["--render", "--plain"] {
        let output = run(&[flag]);
        assert!(!output.status.success(), "{flag} alone exited 0");
        assert!(output.stdout.is_empty(), "{flag} alone printed a screen");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("go together"),
            "{flag}: {output:?}"
        );
    }
}

#[test]
fn a_dimension_is_bounded_before_rendering() {
    for (flag, value) in [
        ("--width", "1001"),
        ("--height", "1001"),
        ("--width", "65535"),
        ("--height", "65535"),
        ("--width", "0"),
        ("--height", "wide"),
    ] {
        let output = run(&["--render", "--plain", flag, value]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{flag} {value} did not exit 1: {output:?}"
        );
        assert!(
            output.stdout.is_empty(),
            "{flag} {value} printed a screen before refusing"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(flag), "{flag} {value}: {stderr}");
    }
}

#[test]
fn with_a_temporary_home_running_hugo_leaves_the_configuration_folder_there() {
    // The tool creates its home rather than failing: the home does not exist
    // at all before the run, and the run makes it.
    let (_scratch, scratch_dir) = scratch_home();
    let home = scratch_dir.join("home");
    let config = home.join(".config").join("coding-crew");
    assert!(!config.exists(), "the test home is not fresh");
    let output = run_in(&mock_project(), &home, &["--render", "--plain"]);
    assert!(output.status.success(), "hugo failed: {output:?}");
    assert!(
        config.is_dir(),
        "hugo did not create {}: {output:?}",
        config.display()
    );
}

#[test]
fn the_shell_runs_without_a_home_folder() {
    // A machine with no home has nowhere for hugo to write, and that is not
    // a reason to fail: the flow still shows, and the sidebar says there is
    // no configuration.
    let (_outside, outside) = outside_any_project("no-home");
    let (_fake, fake) = fake_talita::quiet("no-home");
    let output = Command::new(env!("CARGO_BIN_EXE_hugo"))
        .current_dir(outside)
        .env("PATH", fake_talita::path(&fake))
        .env_remove("HOME")
        .args(["--render", "--plain", "--width", "100", "--height", "20"])
        .output()
        .expect("running hugo");
    assert!(output.status.success(), "hugo failed: {output:?}");
    let text = String::from_utf8(output.stdout).expect("the plain render is UTF-8");
    assert!(text.contains("nothing is running"), "{text}");
    assert!(text.contains("no configuration yet"), "{text}");
}

#[test]
fn an_absent_configuration_is_written_with_the_defaults() {
    // The tool writes the defaults into the home it creates, and the sidebar
    // shows them. The agents are the project's own flow.
    let (_scratch, home) = fresh_home("defaults");
    let config = home.join(".config").join("coding-crew").join("config.toml");
    assert!(!config.exists(), "the test home is not fresh");
    let text = screen_in(&mock_project(), &home);
    for fact in [
        "builder",
        "claude-haiku-5-5",
        "claude-opus-5-5",
        "5 build-and-fix rounds",
        "1 groom · planner",
    ] {
        assert!(text.contains(fact), "{fact} is not on screen: {text}");
    }
    assert!(config.is_file(), "hugo did not write {}", config.display());
    // The format a human opens is TOML, and it explains itself.
    let written = fs::read_to_string(&config).expect("the configuration");
    assert!(written.contains("[agents.builder]"), "{written}");
    assert!(
        written.lines().any(|line| line.starts_with('#')),
        "the written defaults carry no comment: {written}"
    );
    assert!(written.contains("[raul.tasks]"), "{written}");
    assert!(
        !written.contains("sort = "),
        "the written defaults name a Tasks sort: {written}"
    );
    assert_eq!(
        coding_crew_core::Config::read(&config).expect("the configuration parses"),
        coding_crew_core::Config::default()
    );
}

#[test]
fn a_configuration_that_is_there_is_read_and_never_overwritten() {
    // A human's configuration is the one the pane shows, and the tool writes
    // nothing over it — not even when it differs from the defaults.
    let (_scratch, home) = fresh_home("kept");
    let config = home.join(".config").join("coding-crew").join("config.toml");
    fs::create_dir_all(config.parent().expect("the home")).expect("the configuration home");
    let mut mine = coding_crew_core::Config {
        round_limit: 2,
        ..coding_crew_core::Config::default()
    };
    mine.agents[0].harness = "opencode".to_string();
    mine.agents[0].model = "opencode-go/glm-5.3".to_string();
    mine.write(&config).expect("a configuration");
    let before = fs::read_to_string(&config).expect("the configuration");

    let text = screen_in(&mock_project(), &home);
    assert!(text.contains("2 build-and-fix rounds"), "{text}");
    assert!(text.contains("harness opencode"), "{text}");
    assert!(!text.contains("5 build-and-fix rounds"), "{text}");
    assert_eq!(
        fs::read_to_string(&config).expect("the configuration"),
        before,
        "hugo overwrote a configuration that was there"
    );
}

#[test]
fn a_configuration_that_cannot_be_read_is_named_and_left_alone() {
    // Absent and unreadable are different states: a file that does not parse
    // is named with its error, the defaults are shown beside it, and the tool
    // does not replace it.
    let (_scratch, home) = fresh_home("broken");
    let config = home.join(".config").join("coding-crew").join("config.toml");
    fs::create_dir_all(config.parent().expect("the home")).expect("the configuration home");
    fs::write(&config, "round_limit = \n").expect("a broken configuration");

    let text = screen_in(&mock_project(), &home);
    assert!(text.contains("configuration is unreadable"), "{text}");
    assert!(text.contains("syntax error"), "{text}");
    assert!(!text.contains("no configuration yet"), "{text}");
    assert!(
        text.contains("using the defaults:"),
        "the defaults are not shown beside the error: {text}"
    );
    assert!(text.contains("5 build-and-fix rounds"), "{text}");
    assert_eq!(
        fs::read_to_string(&config).expect("the configuration"),
        "round_limit = \n",
        "hugo overwrote a configuration it could not read"
    );
}

#[test]
fn an_old_json_configuration_is_named_and_not_read() {
    // The old file is not converted and not silently ignored: hugo names it
    // and uses the defaults, which it writes beside it.
    let (_scratch, home) = fresh_home("legacy");
    let dir = home.join(".config").join("coding-crew");
    fs::create_dir_all(&dir).expect("the configuration home");
    let old = dir.join("config.json");
    let old_text = r#"{"round_limit": 9}"#;
    fs::write(&old, old_text).expect("an old configuration");

    let text = screen_in(&mock_project(), &home);
    assert!(text.contains("config.json"), "{text}");
    assert!(text.contains("not read"), "{text}");
    assert!(text.contains("5 build-and-fix rounds"), "{text}");
    assert!(!text.contains("9 build-and-fix rounds"), "{text}");
    assert!(
        dir.join("config.toml").is_file(),
        "no defaults were written"
    );
    assert_eq!(
        fs::read_to_string(&old).expect("the old file"),
        old_text,
        "hugo converted the old configuration"
    );
}

/// A scratch folder under the system's temporary folder, which has no
/// coding-crew folder above it: a run from here is not inside any project.
fn outside_any_project(name: &str) -> (tempfile::TempDir, PathBuf) {
    scratch(&format!("hugo-{name}-outside-"))
}

/// A scratch home of this test's own: the configuration is written into it.
fn fresh_home(name: &str) -> (tempfile::TempDir, PathBuf) {
    scratch(&format!("hugo-{name}-home-"))
}

/// The 100-by-40 screen, in a project and a home of the caller's choosing.
fn screen_in(dir: &Path, home: &Path) -> String {
    let output = run_in(
        dir,
        home,
        &["--render", "--plain", "--width", "100", "--height", "40"],
    );
    assert!(output.status.success(), "hugo failed: {output:?}");
    String::from_utf8(output.stdout).expect("the plain render is UTF-8")
}

/// A project with a work folder and, when given, a runtime record.
fn project_with(name: &str, record: Option<&str>) -> (tempfile::TempDir, PathBuf) {
    let (guard, dir) = scratch(&format!("hugo-hq-{name}-"));
    fs::create_dir_all(dir.join("coding-crew/work")).expect("a project");
    if let Some(record) = record {
        fs::write(dir.join("coding-crew/runtime.json"), record).expect("a record");
    }
    (guard, dir)
}

/// A plain render in `dir`, with `fake` as the talita on PATH, under a
/// scratch home of its own.
fn render_with_talita(dir: &Path, fake: &Path) -> String {
    let (_scratch, home) = scratch_home();
    render_under(dir, fake, &home)
}

/// A plain render in `dir`, under `home`, with `fake` as the talita on PATH.
fn render_under(dir: &Path, fake: &Path, home: &Path) -> String {
    render_under_icons(dir, fake, home, None)
}

/// A plain render in `dir`, under `home`, with `fake` as the talita on PATH
/// and, when `icons` names a set, that set in the environment. `None` leaves
/// the set to the default, whatever the developer's shell holds.
fn render_under_icons(dir: &Path, fake: &Path, home: &Path, icons: Option<&str>) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hugo"));
    command
        .current_dir(dir)
        .env("HOME", home)
        .env("PATH", fake_talita::path(fake))
        .args(["--render", "--plain", "--width", "100", "--height", "40"]);
    let output = match icons {
        Some(icons) => command.env(coding_crew_theme::icons::ENV, icons),
        None => command.env_remove(coding_crew_theme::icons::ENV),
    }
    .output()
    .expect("running hugo");
    assert!(output.status.success(), "hugo failed: {output:?}");
    String::from_utf8(output.stdout).expect("the plain render is UTF-8")
}

/// A scratch home whose configuration holds a model and a round limit: the
/// home hugo reads at launch, whatever the project is.
fn home_with(name: &str, model: &str, rounds: u32) -> (tempfile::TempDir, PathBuf) {
    let (guard, home) = scratch(&format!("hugo-home-{name}-"));
    let dir = home.join(".config").join("coding-crew");
    fs::create_dir_all(&dir).expect("the configuration home");
    fs::write(
        dir.join("config.toml"),
        format!(
            "round_limit = {rounds}\norder = []\n\n\
             [agents.orchestrator]\nharness = \"claude\"\nmodel = \"{model}\"\n"
        ),
    )
    .expect("the configuration");
    (guard, home)
}

/// talita's `task list`: an approved claimable task, a draft, an approved
/// task that is not claimable, and another approved claimable one.
const LISTED: &str = r#"{"ok":true,"command":"task list","data":{"tasks":[
  {"id":"TSK01","status":"approved","claimable":true,"title":"First","kind":"task","overlays":{}},
  {"id":"TSK02","status":"draft","claimable":false,"title":"Draft","kind":"task","overlays":{}},
  {"id":"TSK03","status":"approved","claimable":false,"title":"Waits","kind":"task","overlays":{}},
  {"id":"TSK10","status":"approved","claimable":true,"title":"Tenth","kind":"task","overlays":{}}
],"unreadable":[]}}"#;

/// Answer talita's `task list` with LISTED, and each task's `task show` as
/// normal priority.
fn answer_listed(fake: &std::path::Path) {
    fake_talita::answer(fake, "task-list", LISTED);
    fake_talita::answer(
        fake,
        "task-show",
        r#"{"ok":true,"data":{"task":{"meta":{"priority":"normal"}}}}"#,
    );
}

#[test]
fn with_no_record_the_queue_is_talitas_approved_claimable_tasks() {
    let (_project, dir) = project_with("fresh", None);
    let (_fake, fake) = fake_talita::folder("fresh");
    answer_listed(&fake);
    let text = render_with_talita(&dir, &fake);
    assert!(!text.contains("nothing is running"), "{text}");
    let first = text.find("TSK01").expect("TSK01 is queued");
    let tenth = text.find("TSK10").expect("TSK10 is queued");
    assert!(first < tenth, "the queue is in id order: {text}");
    assert!(!text.contains("TSK02"), "a draft is not queued: {text}");
    assert!(
        !text.contains("TSK03"),
        "a task no one can claim is not queued: {text}"
    );
    assert!(text.contains("no run is open"), "{text}");
    assert!(
        text.lines().last().expect("a footer").contains("tab queue"),
        "{text}"
    );
}

#[test]
fn with_no_record_and_no_task_to_queue_nothing_is_running() {
    let (_project, dir) = project_with("none-approved", None);
    let (_fake, fake) = fake_talita::quiet("none-approved");
    let text = render_with_talita(&dir, &fake);
    assert!(text.contains("nothing is running"), "{text}");
    assert!(
        !text.lines().last().expect("a footer").contains("tab queue"),
        "{text}"
    );
}

#[test]
fn a_talita_that_fails_is_named_and_nothing_is_queued() {
    // The fake answers only `batch list`: every other call is refused.
    let (_project, dir) = project_with("talita-fails", None);
    let (_fake, fake) = fake_talita::folder("talita-fails");
    let text = render_with_talita(&dir, &fake);
    assert!(text.contains("talita cannot list the tasks"), "{text}");
    assert!(
        text.contains("talita task list: the fake has no task list"),
        "{text}"
    );
    assert!(
        !text.lines().last().expect("a footer").contains("tab queue"),
        "{text}"
    );
}

#[test]
fn a_talita_not_on_path_is_named() {
    let (_project, dir) = project_with("no-talita", None);
    let (_scratch, home) = scratch_home();
    let output = Command::new(env!("CARGO_BIN_EXE_hugo"))
        .current_dir(&dir)
        .env("HOME", &home)
        .env("PATH", "/nonexistent")
        .args(["--render", "--plain", "--width", "100", "--height", "20"])
        .output()
        .expect("running hugo");
    let text = String::from_utf8(output.stdout).expect("the plain render is UTF-8");
    assert!(text.contains("talita is not on PATH"), "{text}");
}

#[test]
fn a_stopped_or_stale_run_keeps_its_stack_and_queues_talitas_tasks() {
    let stopped = r#"{"started_at":"2026-11-19T09:00:00Z","crew":[],
        "queue":[{"id":"TSK99","status":"approved","claimable":true}],
        "stamp":{"runs":false,"why":"the queue is done"}}"#;
    let running = r#"{"started_at":"2026-11-19T09:00:00Z","crew":[],
        "queue":[{"id":"TSK99","status":"approved","claimable":true}],
        "stamp":{"runs":true}}"#;
    for (name, record, stale, why) in [
        ("stopped", stopped, false, "the queue is done"),
        ("stale", running, true, "the run's record is stale"),
    ] {
        let (_project, dir) = project_with(name, Some(record));
        let (_fake, fake) = fake_talita::folder(name);
        answer_listed(&fake);
        fake_talita::answer(
            &fake,
            "run-show",
            &format!(r#"{{"ok":true,"data":{{"stale":{stale}}}}}"#),
        );
        let text = render_with_talita(&dir, &fake);
        // The record's stack stays, and talita's offer follows it.
        assert!(
            text.contains("TSK99"),
            "{name}: the stack is not drawn: {text}"
        );
        // talita no longer offers TSK99, so it is drawn and never picked.
        let row = text
            .lines()
            .find(|line| line.contains("TSK99"))
            .unwrap_or_default();
        assert!(row.contains("not claimable"), "{name}: {row}");
        assert!(text.contains("TSK01"), "{name}: {text}");
        assert!(text.contains(why), "{name}: {text}");
    }
}

#[test]
fn a_live_run_keeps_its_record_as_the_queue() {
    let running = r#"{"started_at":"2026-11-19T09:00:00Z","crew":[],
        "queue":[{"id":"TSK99","status":"approved","claimable":true}],
        "stamp":{"runs":true}}"#;
    let (_project, dir) = project_with("live", Some(running));
    let (_fake, fake) = fake_talita::folder("live");
    answer_listed(&fake);
    fake_talita::answer(&fake, "run-show", r#"{"ok":true,"data":{"stale":false}}"#);
    let text = render_with_talita(&dir, &fake);
    assert!(text.contains("TSK99"), "{text}");
    assert!(!text.contains("TSK01"), "{text}");
}

/// A plain render of `width` by 40 in `dir`, with `fake` as the talita on PATH.
fn render_sized(dir: &Path, fake: &Path, width: u16) -> String {
    render_sized_icons(dir, fake, width, None)
}

/// A plain render of `width` by 40 in `dir`, with `fake` as the talita on PATH
/// and, when `icons` names a set, that set in the environment. `None` leaves
/// the set to the default, whatever the developer's shell holds.
fn render_sized_icons(dir: &Path, fake: &Path, width: u16, icons: Option<&str>) -> String {
    let width = width.to_string();
    let (_scratch, home) = scratch_home();
    let mut command = Command::new(env!("CARGO_BIN_EXE_hugo"));
    command
        .current_dir(dir)
        .env("HOME", &home)
        .env("PATH", fake_talita::path(fake))
        .args(["--render", "--plain", "--width", &width, "--height", "40"]);
    let output = match icons {
        Some(icons) => command.env(coding_crew_theme::icons::ENV, icons),
        None => command.env_remove("CODING_CREW_ICONS"),
    }
    .output()
    .expect("running hugo");
    assert!(output.status.success(), "hugo failed: {output:?}");
    String::from_utf8(output.stdout).expect("the plain render is UTF-8")
}

/// A fake listing BAT01 (ready) and BAT02 (draft) beside one loose task.
fn batch_fake(name: &str) -> (tempfile::TempDir, PathBuf) {
    let (guard, fake) = fake_talita::folder(name);
    fake_talita::answer(&fake, "task-list", fake_talita::BATCH_TASKS);
    fake_talita::answer(&fake, "batch-list", fake_talita::BATCH_LIST);
    (guard, fake)
}

#[test]
fn a_batch_is_one_queue_row_before_a_run_at_every_canonical_width() {
    // A fixed leaf under a folder of the run's own: the title line names the
    // leaf, so the snapshots are the same bytes on every run.
    let (_parent, parent) = scratch("hugo-batches-");
    let (_fake, fake) = batch_fake("batches");
    let dir = parent.join("hugo-batches");
    fs::create_dir_all(dir.join("coding-crew/work")).expect("a project");
    for (width, name) in [
        (40, "batches-40.txt"),
        (80, "batches-80.txt"),
        (120, "batches-120.txt"),
    ] {
        let text = masked(&render_sized(&dir, &fake, width));
        let path = snapshot_path(name);
        let snapshot =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert_eq!(text, snapshot, "the screen at {width} differs from {name}");
        for line in text.lines() {
            assert!(text_width(line) <= usize::from(width), "{line:?}");
        }
        assert!(text.contains("BAT01"), "{text}");
        assert!(text.contains("BAT02"), "{text}");
        for member in ["TSK41", "TSK42", "TSK43", "TSK44", "TSK45"] {
            assert!(!text.contains(member), "a member is no row: {text}");
        }
    }
    let text = render_sized(&dir, &fake, 120);
    assert!(
        text.contains("BAT01  The Batches tab  ready · 0 of 3 done"),
        "{text}"
    );
    assert!(
        text.contains("BAT02  The batch queue row  draft · 0 of 2 done"),
        "{text}"
    );
    assert!(
        text.contains("0 of 6 done"),
        "the tally counts tasks: {text}"
    );
    let (bat01, bat02, loose) = (
        text.find("BAT01").expect("BAT01"),
        text.find("BAT02").expect("BAT02"),
        text.find("TSK29").expect("TSK29"),
    );
    assert!(
        bat01 < bat02 && bat02 < loose,
        "batches lead, in id order: {text}"
    );
}

#[test]
fn a_batch_list_talita_refuses_is_named_on_the_note_row_and_the_tasks_still_queue() {
    let (_project, dir) = project_with("batch-refused", None);
    let (_fake, fake) = fake_talita::folder("batch-refused");
    answer_listed(&fake);
    fs::remove_file(fake.join("batch-list.json")).expect("no batch list");
    let text = render_with_talita(&dir, &fake);
    assert!(
        text.contains("talita batch list: the fake has no batch list"),
        "{text}"
    );
    assert!(text.contains("TSK01"), "{text}");
}

/// The window sketch in `docs/hugo/screens.md` says it is the pinned
/// 100-column screen; the two must not drift apart.
#[test]
fn the_screens_doc_window_is_the_pinned_screen() {
    let doc = fs::read_to_string(repo_root().join("docs/hugo/screens.md")).expect("the doc");
    let after = doc.split_once("## The window").expect("a window section").1;
    let block = after
        .split_once("```text\n")
        .expect("a text block in the window section")
        .1
        .split_once("\n```")
        .expect("a closed text block")
        .0;
    let snapshot = fs::read_to_string(snapshot_path("screen-100.txt")).expect("the snapshot");
    let trim = |text: &str| -> Vec<String> {
        text.lines()
            .map(|line| line.trim_end().to_string())
            .collect()
    };
    assert_eq!(
        trim(block),
        trim(snapshot.trim_end_matches('\n')),
        "docs/hugo/screens.md's window sketch differs from tests/snapshots/screen-100.txt"
    );
}

/// One section of `docs/hugo/screens.md`, from its heading to the next.
fn doc_section<'a>(doc: &'a str, heading: &str) -> &'a str {
    let start = doc
        .find(heading)
        .unwrap_or_else(|| panic!("{heading} is not in the doc"));
    let after = &doc[start..];
    match after[heading.len()..].find("\n## ") {
        Some(end) => &after[..heading.len() + end + 1],
        None => after,
    }
}

/// The render's dependency is the doc's, and the doc says it: a render is
/// not the record alone. It asks talita on PATH for the queue, the titles,
/// the waits and the batches, as the window does, reads the configuration
/// home it was launched under, names the project from the working directory it
/// runs in, draws in the icon set it was launched with, and draws at the fixed
/// instant; the same project from the same working directory, under the same
/// configuration, with the same answer and the same icon set prints the same
/// bytes.
#[test]
fn plain_render_matches_its_doc() {
    let doc = fs::read_to_string(repo_root().join("docs/hugo/screens.md")).expect("the doc");
    let section = doc_section(&doc, "## The render mode");
    for fact in [
        "talita",
        "PATH",
        "runtime record",
        "configuration home",
        "working directory",
        "icon set",
        "2026-11-19T09:00:00Z",
    ] {
        assert!(
            section.contains(fact),
            "the render mode does not name {fact}: {section}"
        );
    }
    // The code does ask talita: a project with no record queues the list
    // talita answers, and the same answer renders the same bytes.
    let (_project, dir) = project_with("render-doc", None);
    let (_fake, fake) = fake_talita::folder("render-doc");
    answer_listed(&fake);
    let text = render_with_talita(&dir, &fake);
    assert!(
        text.contains("TSK01"),
        "the render does not draw talita's queue: {text}"
    );
    assert_eq!(
        text,
        render_with_talita(&dir, &fake),
        "two renders of one project and one answer differ"
    );
    // The configuration home is a source of the bytes too: two homes whose
    // configurations differ print different screens, so the doc scopes its
    // claim to the configuration as well.
    let (_one, one) = home_with("render-doc", "claude-haiku-5-5", 5);
    let (_same, same) = home_with("render-doc-same", "claude-haiku-5-5", 5);
    let (_two, two) = home_with("render-doc-other", "some-other-model", 9);
    let first = render_under(&dir, &fake, &one);
    assert_eq!(
        first,
        render_under(&dir, &fake, &same),
        "two homes of one configuration print different bytes"
    );
    assert_ne!(
        first,
        render_under(&dir, &fake, &two),
        "two configurations print the same bytes: {first}"
    );
    // The working directory is a source of the bytes too: the same project,
    // home and answer, launched from a subfolder, print the project's whole
    // path on the title line instead of the folder's name. A pinned screen
    // from a subfolder would carry the machine's own path, so the doc names
    // the working directory as well.
    let (_home_guard, home) = scratch_home();
    let from_root = render_under(&dir, &fake, &home);
    assert_eq!(
        from_root,
        render_under(&dir, &fake, &home),
        "two runs of one project, one folder and one icon set differ"
    );
    let leaf = dir
        .file_name()
        .expect("the project's folder name")
        .to_string_lossy();
    assert!(
        from_root.contains(&format!("· {leaf}")),
        "the title line does not name the project from its root: {from_root}"
    );
    let from_subfolder = render_under(&dir.join("coding-crew"), &fake, &home);
    assert!(
        from_subfolder.contains(&format!("· {}", dir.display())),
        "the title line does not carry the whole path from a subfolder: {from_subfolder}"
    );
    assert_ne!(
        from_root, from_subfolder,
        "the working directory does not change the bytes: {from_root}"
    );
    // The icon set is a source of the bytes too: the same run under the other
    // set draws other glyphs, as `--icons unicode` does.
    let unicode = render_under_icons(&dir, &fake, &home, Some("unicode"));
    assert!(
        unicode.contains("◇ hugo") && unicode.contains("■ not running"),
        "the unicode set does not draw its own glyphs: {unicode}"
    );
    assert_ne!(
        from_root, unicode,
        "the icon set does not change the bytes: {from_root}"
    );
}

/// The round's timeline is the doc's: the prose names the glyph the build
/// carries in each state, and the mock's rows are the rows a render of the
/// state it shows prints.
#[test]
fn round_timeline_matches_its_doc() {
    let doc = fs::read_to_string(repo_root().join("docs/hugo/screens.md")).expect("the doc");
    let section = doc_section(&doc, "**The round is a timeline.**");
    let (prose, mock) = section
        .split_once("```text\n")
        .expect("the timeline's mock");
    let mock = mock.split_once("\n```").expect("a closed text block").0;
    // The prose's rule: the build is the spinner until the task reaches
    // code-review, and the built glyph from code-review on.
    let spinning = prose
        .find("⠋ build")
        .expect("the timeline does not say the build spins");
    let code_review = prose
        .find("code-review")
        .expect("the timeline does not name code-review");
    let built = prose
        .find("✓ build")
        .expect("the timeline does not say the build is done");
    assert!(
        spinning < code_review && code_review < built,
        "the timeline does not read the build spinning until code-review and built from it on: {prose}"
    );
    for fact in ["⠋ review", "✓ review", "○ review"] {
        assert!(
            prose.contains(fact),
            "the timeline does not name {fact}: {prose}"
        );
    }
    // The mock's rows are rows the pane prints: its second round is the fix
    // remediating, which draws the build's spinner and a review still to come.
    let rows: Vec<&str> = mock.lines().filter(|row| !row.trim().is_empty()).collect();
    assert_eq!(rows.len(), 3, "the mock is not the timeline's rows: {mock}");
    let (_project, dir) = project_with(
        "round-timeline",
        Some(&timeline_record("remediating", "idle")),
    );
    let (_fake, fake) = fake_talita::folder("round-timeline");
    answer_listed(&fake);
    fake_talita::answer(&fake, "run-show", r#"{"ok":true,"data":{"stale":false}}"#);
    // The mock is drawn in the unicode set's glyphs, so the render is too.
    let text = render_sized_icons(&dir, &fake, 40, Some("unicode"));
    for row in rows {
        assert!(
            text.contains(row),
            "the mock row {row:?} is not a row the pane prints: {text}"
        );
    }
    // Once the task reaches code-review, the same round is built and the
    // review is the turning thing, as the section says.
    let (_project, dir) = project_with(
        "round-timeline-review",
        Some(&timeline_record("code-review", "reviewing")),
    );
    let (_fake, fake) = fake_talita::folder("round-timeline-review");
    answer_listed(&fake);
    fake_talita::answer(&fake, "run-show", r#"{"ok":true,"data":{"stale":false}}"#);
    let text = render_sized_icons(&dir, &fake, 40, Some("unicode"));
    assert!(
        text.contains("› round 2 ✓ build · ⠋ review"),
        "the code-review round is not built with its review turning: {text}"
    );
}

/// The record the timeline's mock draws: TSK14's second round with its first
/// round's review behind it, the round's task in `status` and the reviewer in
/// `reviewer`'s state.
fn timeline_record(status: &str, reviewer: &str) -> String {
    format!(
        r#"{{"started_at":"2026-11-19T09:00:00Z","crew":[
            {{"role":"orchestrator","model":"claude-opus-5-5","state":"idle"}},
            {{"role":"builder","model":"claude-haiku-5-5","state":"idle"}},
            {{"role":"reviewer","model":"claude-opus-5-5","state":"{reviewer}"}}],
            "queue":[{{"id":"TSK22","status":"done","claimable":false}},
                {{"id":"TSK25","status":"done","claimable":false}},
                {{"id":"TSK14","status":"{status}","claimable":false}},
                {{"id":"TSK29","status":"approved","claimable":false}},
                {{"id":"TSK07","status":"approved","claimable":false}}],
            "round":{{"task":"TSK14","stage":"external","number":2,
                "earlier":[{{"number":1,"raised":3}}]}},
            "stamp":{{"runs":true}}}}"#
    )
}

/// The no-run stamp is one sentence, the same in the doc and in the code,
/// and the render draws it whole at 40 and at 80 columns.
#[test]
fn no_run_stamp_matches_the_docs_uncut() {
    let doc = fs::read_to_string(repo_root().join("docs/hugo/screens.md")).expect("the doc");
    let stamp = "not running: no run is open";
    assert!(
        doc.contains("no run is open"),
        "the doc does not name the no-run stamp"
    );
    assert!(
        !doc.contains("no run is open;"),
        "the doc still says two things in one stamp"
    );
    let (_project, dir) = project_with("no-run-stamp", None);
    let (_fake, fake) = fake_talita::folder("no-run-stamp");
    answer_listed(&fake);
    for width in [40u16, 80] {
        let text = render_sized(&dir, &fake, width);
        let line = text
            .lines()
            .find(|line| line.contains("not running:"))
            .unwrap_or_else(|| panic!("{width}: no stamp: {text}"));
        assert!(
            line.contains(stamp),
            "{width}: the stamp is not whole: {line:?}"
        );
        assert!(!line.contains('…'), "{width}: the stamp is cut: {line:?}");
        assert!(
            !text.contains("no run is open;"),
            "{width}: the stamp says two things: {text}"
        );
    }
}
