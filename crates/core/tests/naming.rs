//! The project's name, pinned across the working tree.
//!
//! A rename is only done when no file still carries the old name. The test
//! walks the working tree, tracked or not and ignored or not, so a half-done
//! rename fails the gate while it is still in flight.

use std::fs;

mod common;

use common::{repo_root, working_files};

/// The parts of the project's former name.
const OLD_PARTS: [&str; 2] = ["coding", "lanes"];

/// The project's former name, in both spellings, built from its parts so that
/// this test does not itself contain the strings it forbids.
fn old_names() -> [String; 2] {
    [OLD_PARTS.join("-"), OLD_PARTS.join("_")]
}

/// The GitHub remote keeps its name by decision, so the URL that records it is
/// not a use of the old project name.
fn allowed_remote() -> String {
    format!("https://github.com/lthiagol/{}.git", OLD_PARTS.join("-"))
}

#[test]
fn no_file_in_the_working_tree_still_says_the_old_project_name() {
    let root = repo_root();
    let olds = old_names();
    let allowed = allowed_remote();

    let mut offenders: Vec<String> = Vec::new();
    for path in working_files(&root) {
        let name = path
            .strip_prefix(&root)
            .expect("a path under the repository")
            .display()
            .to_string();
        let bytes = fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let text = String::from_utf8_lossy(&bytes).replace(&allowed, "");
        for (number, line) in text.lines().enumerate() {
            if olds.iter().any(|old| line.contains(old.as_str())) {
                offenders.push(format!("{name}:{}: {}", number + 1, line.trim()));
                break;
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "the old project name is still in the working tree:\n{}",
        offenders.join("\n")
    );
}

/// The only binaries the project ships, by the names AGENTS.md defines.
const BINARIES: [&str; 3] = ["talita", "raul", "hugo"];

#[test]
fn every_crate_and_binary_carries_a_defined_name() {
    let root = repo_root();
    let mut offenders = Vec::new();
    let crates = fs::read_dir(root.join("crates")).expect("the crates folder");
    for entry in crates {
        let dir = entry.expect("a crate folder").path();
        let manifest = dir.join("Cargo.toml");
        if !manifest.is_file() {
            continue;
        }
        let folder = dir
            .file_name()
            .expect("a folder name")
            .to_string_lossy()
            .into_owned();
        let text = fs::read_to_string(&manifest).expect("a manifest");
        let doc: toml::Table = text.parse().expect("a valid manifest");
        let package = doc["package"]["name"].as_str().expect("a package name");
        if package != format!("coding-crew-{folder}") {
            offenders.push(format!(
                "crates/{folder}: package `{package}`, not `coding-crew-{folder}`"
            ));
        }
        for bin in doc
            .get("bin")
            .and_then(|b| b.as_array())
            .into_iter()
            .flatten()
        {
            let name = bin["name"].as_str().expect("a binary name");
            if !BINARIES.contains(&name) || name != folder {
                offenders.push(format!(
                    "crates/{folder}: binary `{name}` is not a defined name"
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "names outside AGENTS.md's Naming:\n{}",
        offenders.join("\n")
    );
}
