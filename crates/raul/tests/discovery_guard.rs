//! raul finds the project through the store's discovery, never its own walk.
//!
//! The nearest-project rule lives once, in `crates/core/src/store.rs`:
//! `Store::discover_work` and `Store::discover` walk up from a path, stop at
//! the nearest `coding-crew/`, and name what is missing. A second walk in raul
//! — `.ancestors()`, a `.parent()` loop, a probe for the data folder — is a
//! second rule for the same fact, and the two drift. This guard scans the
//! production source of every file under `crates/raul/src`, so an uncompiled
//! walk is caught all the same.

use std::fs;
use std::path::{Path, PathBuf};

#[path = "../../core/tests/common/mod.rs"]
mod common;

use common::{repo_root, working_files};

/// The text a hand-rolled walk carries: a step up the tree, or a probe for
/// the project's data folder by name.
const MARKS: &[&str] = &[
    ".ancestors(",
    ".parent()",
    "Path::parent",
    "DATA_DIR",
    "\"coding-crew\"",
];

/// The production lines that carry a mark and are not a walk, by file and
/// trimmed text. Each is checked to still be there, so the list stays exact.
const ALLOWED: &[(&str, &str)] = &[
    // The project talita is called on: two fixed steps from the work folder
    // the store already found, not a search.
    ("crates/raul/src/app.rs", "root.parent()"),
    (
        "crates/raul/src/app.rs",
        ".and_then(std::path::Path::parent)",
    ),
    // The path shown when discovery found no project at all.
    (
        "crates/raul/src/main.rs",
        "use coding_crew_core::store::{DATA_DIR, WORK_DIR, absolute};",
    ),
    (
        "crates/raul/src/main.rs",
        "Ok((start.join(DATA_DIR).join(WORK_DIR), Missing::NoFolder))",
    ),
    // The shape of the path given on the command line — whether it names a
    // project root, its `coding-crew/` folder or its work folder. It reads
    // the path itself and never above it, so the walk stays the store's.
    ("crates/raul/src/main.rs", "let data = path.join(DATA_DIR);"),
    ("crates/raul/src/main.rs", "|| path.ends_with(DATA_DIR)"),
    (
        "crates/raul/src/main.rs",
        "|| path.ends_with(Path::new(DATA_DIR).join(WORK_DIR)))",
    ),
];

/// Every `.rs` file under `dir`, from the working tree's own walk.
fn sources(root: &Path, dir: &Path) -> Vec<PathBuf> {
    let dir = root.join(dir);
    working_files(root)
        .into_iter()
        .filter(|path| path.starts_with(&dir))
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("rs"))
        .collect()
}

/// The production part of a source: everything before its unit tests.
fn production(source: &str) -> &str {
    source
        .find("\nmod tests {")
        .map_or(source, |end| &source[..end])
}

/// The `(line number, trimmed line)` pairs of a source that carry a mark,
/// outside comments and unit tests.
fn marked(source: &str) -> Vec<(usize, &str)> {
    production(source)
        .lines()
        .enumerate()
        .map(|(index, line)| (index + 1, line.trim()))
        .filter(|(_, line)| !line.starts_with("//"))
        .filter(|(_, line)| MARKS.iter().any(|mark| line.contains(mark)))
        .collect()
}

/// The marked lines of a source that the allowlist does not name.
fn walks_in(name: &str, source: &str) -> Vec<String> {
    marked(source)
        .into_iter()
        .filter(|(_, line)| !ALLOWED.contains(&(name, *line)))
        .map(|(number, line)| format!("{name}:{number}: {line}"))
        .collect()
}

#[test]
fn raul_does_not_walk_up_the_tree_itself() {
    let root = repo_root();
    let files = sources(&root, Path::new("crates/raul/src"));
    // The scan covers the whole tree, not a hand-picked list.
    assert!(
        files.len() > 4,
        "the scan found no sources to read: {files:?}"
    );
    let mut walks = Vec::new();
    for path in &files {
        let relative = path.strip_prefix(&root).expect("a path under the root");
        let source = fs::read_to_string(path).expect("a source file");
        walks.extend(walks_in(&relative.display().to_string(), &source));
    }
    assert!(
        walks.is_empty(),
        "raul looks for the project itself. Find it with \
         `Store::discover_work` or `Store::discover` (crates/core/src/store.rs) \
         instead of a second ancestor walk; a line that is truly not a walk \
         goes in ALLOWED in crates/raul/tests/discovery_guard.rs:\n  {}",
        walks.join("\n  ")
    );
}

#[test]
fn every_allowed_line_is_still_there() {
    // A stale entry would let a walk through on a line that once meant
    // something else.
    let root = repo_root();
    for (name, line) in ALLOWED {
        let source =
            fs::read_to_string(root.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(
            marked(&source).iter().any(|(_, found)| found == line),
            "{name} no longer carries the allowed line `{line}`: drop it from ALLOWED"
        );
    }
}

#[test]
fn both_ways_in_call_the_store_discovery() {
    // The folder from the current directory and the path given on the command
    // line both go through the store's walk.
    let name = "crates/raul/src/main.rs";
    let source = fs::read_to_string(repo_root().join(name))
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    let calls = production(&source).matches("Store::discover_work(").count();
    assert!(
        calls >= 2,
        "{name} calls Store::discover_work {calls} times; locate and given_root both should"
    );
}

#[test]
fn a_planted_walk_is_caught() {
    // The walk is a source string, compiled by nothing: the guard must catch
    // it without the linker.
    let ancestors = r#"
        fn find(start: &Path) -> Option<PathBuf> {
            start.ancestors().map(|dir| dir.join("coding-crew")).find(|dir| dir.is_dir())
        }
    "#;
    assert!(
        !walks_in("crates/raul/src/main.rs", ancestors).is_empty(),
        "an ancestors walk passed"
    );
    let parents = r#"
        fn find(start: &Path) -> Option<PathBuf> {
            let mut dir = start.to_path_buf();
            loop {
                if dir.join(DATA_DIR).is_dir() {
                    return Some(dir);
                }
                dir = dir.parent()?.to_path_buf();
            }
        }
    "#;
    assert!(
        !walks_in("crates/raul/src/main.rs", parents).is_empty(),
        "a parent loop passed"
    );
}
