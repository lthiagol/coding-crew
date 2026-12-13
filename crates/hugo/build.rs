//! Stamp the build with the commit it came from: `BUILD_COMMIT` is the short
//! sha of the checkout's `HEAD`, `+dirty` when the tree has changes, and
//! `unknown` where git cannot say — a build outside a checkout, or on a
//! machine without git, still succeeds. `BUILD_COMMIT_SHORT` is that stamp in
//! the seven characters a short commit is drawn by, for a line that cannot
//! move with the build.
//!
//! Kept the same as `crates/talita/build.rs`: a build script cannot reach
//! another crate's, and both binaries print the same stamp.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("the crate's folder"));
    watch_commit(&root);
    let stamp = commit(&root);
    println!("cargo:rustc-env=BUILD_COMMIT={stamp}");
    // `--version` names the whole stamp. A line that draws the commit has the
    // seven characters a short commit is named by, so its columns do not move
    // with the build: the script asks git for seven (`core.abbrev` may name
    // fewer), and a `+dirty` stamp, or a checkout where seven are ambiguous and
    // git names more, is cut to them.
    let short: String = stamp.chars().take(7).collect();
    println!("cargo:rustc-env=BUILD_COMMIT_SHORT={short}");
}

/// Tell cargo what a build moves: the git state — `HEAD`, the ref it names,
/// the packed refs, and the index, which `git add` moves — and the sources and
/// manifests whose edit moves the tree without a commit. The git folder may be
/// a file's (a worktree's owns one), so git is what names those paths.
///
/// The flag the stamp draws is the whole tree's, but the watch cannot be: an
/// edit outside these paths — a document, an example, the project's records —
/// makes the tree dirty without rerunning this script, so a build that only
/// such an edit precedes keeps the stamp of its last run. A commit, a staged
/// change and an edit to the sources all re-stamp it.
///
/// A path that is not there is not watched: cargo reruns a script for a
/// watched path it cannot find on every build.
fn watch_commit(root: &Path) {
    if let Some(head) = git_path(root, "HEAD") {
        watch(root, &head);
    }
    let reference = git(root, &["symbolic-ref", "--quiet", "HEAD"]);
    for name in [reference.as_deref(), Some("packed-refs"), Some("index")]
        .into_iter()
        .flatten()
    {
        if let Some(path) = git_path(root, name) {
            watch(root, &path);
        }
    }
    // The crate's own sources and manifest, whatever the layout, and the
    // workspace's beside them, when the checkout holds one.
    for path in ["src", "Cargo.toml"] {
        watch(root, path);
    }
    let Some(toplevel) = git(root, &["rev-parse", "--show-toplevel"]) else {
        return;
    };
    for path in ["src", "crates", "Cargo.toml", "Cargo.lock"] {
        let path = Path::new(&toplevel).join(path);
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}

/// Watch `path`, which git names relative to the crate's folder.
fn watch(root: &Path, path: &str) {
    if root.join(path).exists() {
        println!("cargo:rerun-if-changed={path}");
    }
}

/// The short sha of `HEAD` in the seven characters the header's field draws —
/// a repository's `core.abbrev` may name fewer, so the length is asked for —
/// `+dirty` when the tree has changes, `unknown` where git cannot name a
/// commit.
fn commit(root: &Path) -> String {
    let Some(sha) = git(root, &["rev-parse", "--short=7", "HEAD"]) else {
        return "unknown".to_string();
    };
    // `status` says nothing at all when it cannot read the tree, and that is
    // still a tree the commit names.
    match git(root, &["status", "--porcelain"]) {
        Some(changes) if !changes.is_empty() => format!("{sha}+dirty"),
        _ => sha,
    }
}

/// The path git gives `name` in the checkout that holds `root`, as git prints
/// it: relative to `root`.
fn git_path(root: &Path, name: &str) -> Option<String> {
    git(root, &["rev-parse", "--git-path", name])
}

/// The first line git prints for `args` in `root`, or None when git is absent
/// or refuses. Optional locks stay off: `status` then cannot refresh the index
/// this script watches, which would rerun it on every build. The checkout's
/// environment is dropped: a shell's `GIT_DIR` or `GIT_WORK_TREE` outranks the
/// folder a command runs in, and the stamp must name the checkout that holds
/// the crate, not the one that exported them.
fn git(root: &Path, args: &[&str]) -> Option<String> {
    let mut command = Command::new("git");
    command
        .current_dir(root)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args);
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_COMMON_DIR",
    ] {
        command.env_remove(name);
    }
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    Some(text.lines().next().unwrap_or("").trim().to_string())
}
