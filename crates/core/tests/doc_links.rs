//! Every relative link in the agent-facing markdown resolves to a file.
//!
//! Agents follow these links to find the spec; a moved or renamed doc must
//! not leave a dead pointer behind.

use std::fs;
use std::path::Path;

mod common;

use common::{repo_root, working_files};

/// Markdown that is a record or a fixture, not a pointer an agent follows.
const SKIPPED: [&str; 4] = [
    "DONE.md",
    "crates/core/tests/snapshots/",
    "examples/",
    "coding-crew/",
];

/// The relative link targets in one markdown text, outside code.
fn relative_links(text: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        // Drop inline code so `[a](b)` written as an example is not a link.
        let mut plain = String::new();
        for (index, part) in line.split('`').enumerate() {
            if index % 2 == 0 {
                plain.push_str(part);
            }
        }
        let mut rest = plain.as_str();
        while let Some(start) = rest.find("](") {
            let after = &rest[start + 2..];
            let Some(end) = after.find(')') else { break };
            let target = after[..end].split_whitespace().next().unwrap_or("");
            rest = &after[end..];
            let path = target.split('#').next().unwrap_or("");
            if path.is_empty() || path.contains("://") || path.starts_with("mailto:") {
                continue;
            }
            links.push(path.to_string());
        }
    }
    links
}

#[test]
fn every_relative_link_in_the_docs_resolves() {
    let root = repo_root();
    let mut dead = Vec::new();
    for path in working_files(&root) {
        if path.extension().is_none_or(|ext| ext != "md") {
            continue;
        }
        let name = path
            .strip_prefix(&root)
            .expect("a path under the repository")
            .to_string_lossy()
            .replace('\\', "/");
        if SKIPPED.iter().any(|skip| name.starts_with(skip)) {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
        let dir = path.parent().unwrap_or(Path::new(""));
        for link in relative_links(&text) {
            if !dir.join(&link).exists() {
                dead.push(format!("{name}: {link}"));
            }
        }
    }
    assert!(dead.is_empty(), "dead relative links:\n{}", dead.join("\n"));
}

#[test]
fn the_scan_skips_code_and_urls() {
    let text = "see [a](a.md#x) and `[b](b.md)`\n```\n[c](c.md)\n```\n[d](https://x/y)";
    assert_eq!(relative_links(text), vec!["a.md".to_string()]);
}
