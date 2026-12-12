//! `hugo --render --plain` through the real binary, swept over the widths the
//! sweep covers.
//!
//! Every line is measured in terminal columns by the sweep's own reader, so a
//! line that ratatui would clip or that a terminal draws wider than its width
//! fails here. The render runs in the mock project, whose runtime record is
//! the one hugo's fixtures read.

#[path = "support/fake_talita.rs"]
mod fake_talita;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The widths the sweep covers, as raul's sweep does.
const FIRST_WIDTH: u16 = 40;
const LAST_WIDTH: u16 = 120;

/// talita's `task list` for the sweep: the mock queue's tasks, each title
/// wider than any queue row has room for, with wide glyphs, so every width
/// cuts a title.
const SWEEP_LIST: &str = r#"{"ok":true,"data":{"tasks":[
  {"id":"TSK22","title":"The terminal column table is generated from its rules, and 日本語の題名 🙂 runs on past any row's room so that every width cuts it","status":"done","claimable":false},
  {"id":"TSK25","title":"The settings announcement names its hidden groups, and 日本語の題名 🙂 runs on past any row's room so that every width cuts it","status":"done","claimable":false},
  {"id":"TSK14","title":"The Needs you row cuts on a grapheme boundary, and 日本語の題名 🙂 runs on past any row's room so that every width cuts it","status":"code-review","claimable":false},
  {"id":"TSK29","title":"The fixtures keep their gates, and 日本語の題名 🙂 runs on past any row's room so that every width cuts it","status":"approved","claimable":true},
  {"id":"TSK07","title":"The review nests under its round, and 日本語の題名 🙂 runs on past any row's room so that every width cuts it","status":"approved","claimable":false}
]}}"#;

/// A short window, where the footer has one row, and the render default.
const HEIGHTS: [u16; 2] = [12, 40];

/// The icon sets hugo draws, each swept on its own.
const ICON_SETS: [&str; 2] = ["nerd", "unicode"];

/// The variable that names an icon set when no flag does.
const ICONS_ENV: &str = "CODING_CREW_ICONS";

/// The closing chips the footer keeps at every width: they are the keys that
/// answer wherever the help opens, so the footer never drops them.
const CLOSING_CHIPS: [&str; 2] = ["? help", "q quit"];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

/// The configuration home a render reads, removed when the guard drops. A
/// developer's own file must not change what is measured, so the renders
/// never read `$HOME`.
fn render_home() -> (tempfile::TempDir, PathBuf) {
    let guard = tempfile::Builder::new()
        .prefix("hugo-render-home-")
        .tempdir()
        .expect("a scratch home");
    let home = guard.path().to_path_buf();
    (guard, home)
}

/// One plain render of the window at `width` by `height` in `icons`.
fn render(width: u16, height: u16, icons: &str) -> String {
    render_with(width, height, icons, &[])
}

/// One plain render of the window at `width` by `height` in `icons`, with the
/// flags that open a mode of its own. The audit's runs come from the fake
/// talita, so a render does not depend on the journal a machine has.
fn render_with(width: u16, height: u16, icons: &str, flags: &[&str]) -> String {
    let (_fake, fake) = fake_talita::listed("render_sweep", SWEEP_LIST);
    fake_talita::answer(&fake, "journal-show", fake_talita::AUDIT_JOURNAL);
    let (_home, home) = render_home();
    let width = width.to_string();
    let height = height.to_string();
    let mut args = vec![
        "--render", "--plain", "--icons", icons, "--width", &width, "--height", &height,
    ];
    args.extend_from_slice(flags);
    let output = Command::new(env!("CARGO_BIN_EXE_hugo"))
        .current_dir(repo_root().join("mock-data"))
        .env("PATH", fake_talita::path(&fake))
        .env_remove(ICONS_ENV)
        .env("HOME", &home)
        .args(&args)
        .output()
        .expect("running hugo");
    assert!(
        output.status.success(),
        "{icons} {width}x{height}: hugo exited {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("the render is UTF-8")
}

/// The terminal columns of each line of `text`, measured by the sweep's own
/// reader, the one `make sweep` runs.
fn sweep_widths(text: &str) -> Vec<usize> {
    let mut child = Command::new("python3")
        .arg(repo_root().join("scripts/pty-sweep.py"))
        .arg("--measure")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("running the sweep's measure");
    child
        .stdin
        .as_mut()
        .expect("the sweep's stdin")
        .write_all(text.as_bytes())
        .expect("writing the render");
    drop(child.stdin.take());
    let output = child.wait_with_output().expect("the sweep's measure");
    assert!(
        output.status.success(),
        "the sweep refused the render: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("the measurement is UTF-8")
        .lines()
        .map(|line| line.trim().parse().expect("a measured width"))
        .collect()
}

#[test]
fn the_window_and_its_footer_fit_every_width_the_sweep_covers() {
    for icons in ICON_SETS {
        for height in HEIGHTS {
            for width in FIRST_WIDTH..=LAST_WIDTH {
                let text = render(width, height, icons);
                let rows = text.lines().count();
                assert_eq!(rows, usize::from(height), "{icons} {width}x{height}");

                let measured = sweep_widths(&text);
                assert_eq!(measured.len(), rows, "{icons} {width}x{height}");
                for (number, (columns, row)) in measured.iter().zip(text.lines()).enumerate() {
                    assert!(
                        *columns <= usize::from(width),
                        "{icons} {width}x{height} row {}: {columns} columns: {row:?}",
                        number + 1
                    );
                }

                for chip in CLOSING_CHIPS {
                    assert!(
                        text.contains(chip),
                        "{icons} {width}x{height}: the footer drops {chip:?}\n{text}"
                    );
                }

                // The queue's titles are drawn at the tall height, so the fit
                // above measured them.
                if height == 40 {
                    assert!(
                        text.contains("TSK22  The terminal"),
                        "{icons} {width}x{height}: no queue title is drawn\n{text}"
                    );
                }
            }
        }
    }
}

#[test]
fn audit_fits_every_width() {
    // The audit mode is the main pane's list of the journal's runs, with the
    // newest run's agents under it: every width the sweep covers draws it
    // inside the pane, in both icon sets, and the footer keeps its keys.
    for icons in ICON_SETS {
        for width in FIRST_WIDTH..=LAST_WIDTH {
            let text = render_with(width, 40, icons, &["--audit"]);
            let rows = text.lines().count();
            assert_eq!(rows, 40, "{icons} {width}: the render is not 40 rows");

            let measured = sweep_widths(&text);
            assert_eq!(measured.len(), rows, "{icons} {width}");
            for (number, (columns, row)) in measured.iter().zip(text.lines()).enumerate() {
                assert!(
                    *columns <= usize::from(width),
                    "{icons} {width} row {}: {columns} columns: {row:?}",
                    number + 1
                );
            }
            for chip in CLOSING_CHIPS {
                assert!(
                    text.contains(chip),
                    "{icons} {width}: the footer drops {chip:?}\n{text}"
                );
            }
            // The mode draws its caption, its runs and the newest run's
            // agents: the pane is not an empty state at any width.
            assert!(
                text.contains("past runs, newest first"),
                "{icons} {width}\n{text}"
            );
            assert!(text.contains("run k3f9ds"), "{icons} {width}\n{text}");
            assert!(text.contains("orchestrator"), "{icons} {width}\n{text}");
        }
    }
}
