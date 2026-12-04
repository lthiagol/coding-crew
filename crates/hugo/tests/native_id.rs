//! `hugo --native-id` through the real binary.

use std::path::PathBuf;
use std::process::{Command, Output};

fn fresh_home(name: &str) -> (tempfile::TempDir, PathBuf) {
    let guard = tempfile::Builder::new()
        .prefix(&format!("hugo-native-{name}-"))
        .tempdir()
        .expect("a scratch home");
    let dir = guard.path().to_path_buf();
    (guard, dir)
}

fn run(home: Option<&std::path::Path>, args: &[&str]) -> Output {
    let cwd = tempfile::tempdir().expect("a scratch folder");
    let mut command = Command::new(env!("CARGO_BIN_EXE_hugo"));
    command.current_dir(cwd.path()).args(args);
    if let Some(home) = home {
        command.env("HOME", home);
    }
    command.output().expect("running hugo")
}

fn stdout_of(output: &Output) -> String {
    assert!(output.status.success(), "hugo failed: {output:?}");
    String::from_utf8(output.stdout.clone()).expect("the id is UTF-8")
}

/// Whether `id` is a uuid v4: 36 characters, with the version and variant
/// seats as RFC 4122 sets them.
fn is_uuid_v4(id: &str) -> bool {
    let bytes = id.as_bytes();
    let hyphens = [8, 13, 18, 23];
    bytes.len() == 36
        && hyphens.iter().all(|index| bytes[*index] == b'-')
        && bytes[14] == b'4'
        && matches!(bytes[19], b'8' | b'9' | b'a' | b'b')
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| hyphens.contains(&index) || byte.is_ascii_hexdigit())
}

#[test]
fn the_native_id_is_minted_for_a_harness_and_shaped_as_it_takes_it() {
    // hugo mints the harness's own session id, so the orchestrator's skill
    // needs no uuid tool (ADR 0021, TSK33).
    let (_scratch, home) = fresh_home("native-id");
    let claude = stdout_of(&run(Some(&home), &["--native-id", "--harness", "claude"]));
    let claude = claude.trim();
    assert!(is_uuid_v4(claude), "{claude}");

    let opencode = stdout_of(&run(Some(&home), &["--native-id", "--harness", "opencode"]));
    let opencode = opencode.trim();
    let uuid = opencode
        .strip_prefix("ses_")
        .unwrap_or_else(|| panic!("opencode's id is not a `ses` id: {opencode}"));
    assert!(is_uuid_v4(uuid), "{opencode}");

    // One mint per call: each agent's transcript is its own.
    let again = stdout_of(&run(Some(&home), &["--native-id", "--harness", "claude"]));
    assert_ne!(claude, again.trim());
}

#[test]
fn an_unknown_harness_is_refused_and_the_harnesses_are_named() {
    let (_scratch, home) = fresh_home("native-unknown");
    let output = run(Some(&home), &["--native-id", "--harness", "aider"]);
    assert!(!output.status.success(), "an unknown harness was taken");
    let stderr = String::from_utf8_lossy(&output.stderr);
    for name in ["aider", "claude", "opencode"] {
        assert!(stderr.contains(name), "{stderr}");
    }
}
