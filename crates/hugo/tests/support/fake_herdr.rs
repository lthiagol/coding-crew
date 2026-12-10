#![allow(dead_code)]
//! A scripted herdr for the mux verbs: hugo runs `herdr` from PATH, so a test
//! puts a stand-in first on PATH and the verbs answer from its files.
//!
//! The script logs every call and answers a `<noun> <verb>` from its own
//! folder: `<noun>-<verb>.out` on stdout, `.err` on stderr, and `.code` as the
//! exit code. A numbered answer `<noun>-<verb>.<n>.out` answers that verb's
//! n-th call instead, so a verb that asks again can be answered in turn. A
//! call with no file answers nothing and exits 0, so a verb that asks for
//! something the fake was not told about is visible in the log.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >> "$here/calls"
base="$here/$1-$2"
n=$(cat "$base.n" 2>/dev/null || echo 0)
n=$((n + 1))
echo "$n" > "$base.n"
if [ -f "$base.$n.out" ]; then cat "$base.$n.out"; elif [ -f "$base.out" ]; then cat "$base.out"; fi
if [ -f "$base.$n.err" ]; then cat "$base.$n.err" >&2; elif [ -f "$base.err" ]; then cat "$base.err" >&2; fi
if [ -f "$base.$n.code" ]; then exit "$(cat "$base.$n.code")"; fi
if [ -f "$base.code" ]; then exit "$(cat "$base.code")"; fi
exit 0
"#;

/// A folder holding the fake herdr, named `herdr` as hugo looks for it. The
/// guard removes the folder when it drops: it must live as long as the
/// processes that run the fake. Each folder is the caller's own: tests run in
/// parallel.
pub fn folder(name: &str) -> (tempfile::TempDir, PathBuf) {
    let guard = tempfile::Builder::new()
        .prefix(&format!("hugo-fake-herdr-{name}-"))
        .tempdir()
        .expect("a folder for the fake");
    let dir = guard.path().to_path_buf();
    let script = dir.join("herdr");
    fs::write(&script, SCRIPT).expect("the fake herdr");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("executable");
    (guard, dir)
}

/// The answer the fake gives to `verb` — `agent get`, `agent list` — on
/// stdout, with exit 0.
pub fn answers(dir: &Path, verb: &str, stdout: &str) {
    let base = base(dir, verb);
    fs::write(base.with_extension("out"), stdout).expect("the fake's answer");
}

/// The answers the fake gives the first calls to `verb`, one on stdout each
/// with exit 0, in turn; a call past them takes the un-numbered answer, if
/// the fake was told one.
pub fn answers_in_turn(dir: &Path, verb: &str, stdout: &[&str]) {
    let base = base(dir, verb);
    for (index, reply) in stdout.iter().enumerate() {
        fs::write(base.with_extension(format!("{}.out", index + 1)), reply)
            .expect("the fake's answers in turn");
    }
}

/// The refusal the fake gives to `verb`: herdr's own JSON error on stderr,
/// with exit 1.
pub fn refuses(dir: &Path, verb: &str, stderr: &str) {
    let base = base(dir, verb);
    fs::write(base.with_extension("err"), stderr).expect("the fake's refusal");
    fs::write(base.with_extension("code"), "1").expect("the fake's exit code");
}

/// PATH with the fake's folder first.
pub fn path(dir: &Path) -> OsString {
    let mut paths = vec![dir.to_path_buf()];
    if let Some(rest) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&rest));
    }
    std::env::join_paths(paths).expect("a PATH")
}

/// The calls the fake was asked, each as its arguments.
pub fn calls(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join("calls"))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// The path of a verb's answers, without its extension: `agent get` is
/// `agent-get`.
fn base(dir: &Path, verb: &str) -> PathBuf {
    dir.join(verb.replace(' ', "-"))
}
