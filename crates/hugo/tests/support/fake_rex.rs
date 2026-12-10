#![allow(dead_code)]
//! A scripted rex for the mux verbs: hugo runs `rex` from PATH, so a test puts
//! a stand-in first on PATH and the verbs answer from its files.
//!
//! The script logs every call and answers a command from its own folder:
//! `<command>.out` on stdout, `.err` on stderr, and `.code` as the exit code.
//! The command is `window new` and `window close` for the window verbs, the
//! api method for `api call` — whose method follows `-s SESSION`, as hugo
//! calls it — the block method for `block call`, which follows `-b BLOCK` the
//! same way, and the bare command for the rest, so `block ls`, `send` and
//! `send-key` answer each in their own file. A numbered answer
//! `<command>.<n>.out` answers that command's n-th call instead, so a verb
//! that asks again can be answered in turn. A call with no file answers
//! nothing and exits 0, so a verb that asks for something the fake was not
//! told about is visible in the log.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >> "$here/calls"
case "$1" in
  window) base="$here/$1-$2" ;;
  api) base="$here/$1-$2-$5" ;;
  block) case "$2" in
           call) base="$here/$1-$2-$5" ;;
           *) base="$here/$1-$2" ;;
         esac ;;
  *) base="$here/$1" ;;
esac
n=$(cat "$base.n" 2>/dev/null || echo 0)
n=$((n + 1))
echo "$n" > "$base.n"
if [ -f "$base.$n.out" ]; then cat "$base.$n.out"; elif [ -f "$base.out" ]; then cat "$base.out"; fi
if [ -f "$base.$n.err" ]; then cat "$base.$n.err" >&2; elif [ -f "$base.err" ]; then cat "$base.err" >&2; fi
if [ -f "$base.$n.code" ]; then exit "$(cat "$base.$n.code")"; fi
if [ -f "$base.code" ]; then exit "$(cat "$base.code")"; fi
exit 0
"#;

/// A folder holding the fake rex, named `rex` as hugo looks for it. The guard
/// removes the folder when it drops: it must live as long as the processes
/// that run the fake. Each folder is the caller's own: tests run in parallel.
pub fn folder(name: &str) -> (tempfile::TempDir, PathBuf) {
    let guard = tempfile::Builder::new()
        .prefix(&format!("hugo-fake-rex-{name}-"))
        .tempdir()
        .expect("a folder for the fake");
    let dir = guard.path().to_path_buf();
    let script = dir.join("rex");
    fs::write(&script, SCRIPT).expect("the fake rex");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("executable");
    (guard, dir)
}

/// The answer the fake gives to `command` — `window new`, `api call
/// target.resolve`, `send` — on stdout, with exit 0.
pub fn answers(dir: &Path, command: &str, stdout: &str) {
    fs::write(answer_path(dir, command, "out"), stdout).expect("the fake's answer");
}

/// The answers the fake gives the first calls to `command`, one on stdout each
/// with exit 0, in turn; a call past them takes the un-numbered answer, if
/// the fake was told one.
pub fn answers_in_turn(dir: &Path, command: &str, stdout: &[&str]) {
    for (index, reply) in stdout.iter().enumerate() {
        // The extension is joined as text, not set as one: an api method
        // carries a dot of its own (`api-call-target.resolve`).
        fs::write(
            dir.join(format!("{}.{}.out", command.replace(' ', "-"), index + 1)),
            reply,
        )
        .expect("the fake's answers in turn");
    }
}

/// The refusal the fake gives to `command`: rex's own words on stderr, with
/// exit 1.
pub fn refuses(dir: &Path, command: &str, stderr: &str) {
    fs::write(answer_path(dir, command, "err"), stderr).expect("the fake's refusal");
    fs::write(answer_path(dir, command, "code"), "1").expect("the fake's exit code");
}

/// The refusal the fake gives the `n`-th call to `command`: rex's own words on
/// stderr, with exit 1. The other calls take the un-numbered answer, so a verb
/// that asks again can be answered in turn.
pub fn refuses_at(dir: &Path, command: &str, n: usize, stderr: &str) {
    // The extension is joined as text, not set as one: an api method carries
    // a dot of its own (`api-call-target.resolve`).
    let base = command.replace(' ', "-");
    fs::write(dir.join(format!("{base}.{n}.err")), stderr).expect("the fake's refusal in turn");
    fs::write(dir.join(format!("{base}.{n}.code")), "1").expect("the fake's exit code in turn");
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

/// The path of one of a command's answer files. The extension is joined as
/// text, not set as one: an api method carries a dot of its own, so
/// `api call target.resolve` answers from `api-call-target.resolve.out`.
fn answer_path(dir: &Path, command: &str, extension: &str) -> PathBuf {
    dir.join(format!("{}.{}", command.replace(' ', "-"), extension))
}
