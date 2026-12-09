//! Every skill a doc tells an agent to load is one talita serves.
//!
//! `talita --skill <role>` is the only way an agent gets its skill (ADR 0026);
//! `hugo --skill` is gone. A doc that names a role talita does not serve, or
//! the old command, sends the agent to nothing.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where the live agent-facing text is: the root rules, the docs, the skills.
const ROOTS: [&str; 4] = ["AGENTS.md", "docs", "crates/talita/skills", ".claude"];

/// Records of what was, which may name the old command on purpose.
const HISTORY: [&str; 2] = ["docs/plan.md", "docs/decisions/"];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

fn markdown(path: &Path, found: &mut Vec<PathBuf>) {
    if path.is_dir() {
        for entry in fs::read_dir(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())) {
            markdown(&entry.expect("a directory entry").path(), found);
        }
    } else if path.extension().is_some_and(|ext| ext == "md") {
        found.push(path.to_path_buf());
    }
}

/// The role words after each `talita --skill` on a line; placeholders such as
/// `<role>` and alternations such as `[a|b]` are not roles.
fn skill_roles(line: &str) -> Vec<&str> {
    line.match_indices("talita --skill ")
        .filter_map(|(at, needle)| {
            let word: &str = line[at + needle.len()..]
                .split(|c: char| !(c.is_ascii_lowercase() || c == '-'))
                .next()
                .unwrap_or("");
            (!word.is_empty()).then_some(word)
        })
        .collect()
}

#[test]
fn every_named_skill_is_one_talita_serves() {
    let root = repo_root();
    let mut files = Vec::new();
    for dir in ROOTS {
        markdown(&root.join(dir), &mut files);
    }
    let mut problems = Vec::new();
    let mut checked = std::collections::BTreeMap::new();
    for path in files {
        let name = path
            .strip_prefix(&root)
            .expect("under the root")
            .display()
            .to_string();
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        let history = HISTORY.iter().any(|h| name.starts_with(h));
        for (number, line) in text.lines().enumerate() {
            if !history && line.contains("hugo --skill") {
                problems.push(format!(
                    "{name}:{}: names the removed `hugo --skill`",
                    number + 1
                ));
            }
            for role in skill_roles(line) {
                let served = *checked.entry(role.to_string()).or_insert_with(|| {
                    Command::new(env!("CARGO_BIN_EXE_talita"))
                        .args(["--skill", role])
                        .output()
                        .expect("running talita")
                        .status
                        .success()
                });
                if !served {
                    problems.push(format!(
                        "{name}:{}: talita serves no skill `{role}`",
                        number + 1
                    ));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_scan_reads_a_role_and_skips_a_placeholder() {
    assert_eq!(
        skill_roles("run `talita --skill builder` first"),
        vec!["builder"]
    );
    assert!(skill_roles("run `talita --skill <role>`").is_empty());
    assert!(skill_roles("talita --skill [orchestrator|builder]").is_empty());
}
