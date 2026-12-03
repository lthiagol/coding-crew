//! The model catalogue, as the window reads it: the core's, with the test
//! helper that stands a tool in for a harness.

#[cfg(test)]
pub(crate) use coding_crew_core::catalog::READ_BOUND;
pub use coding_crew_core::catalog::{Catalog, is_model_id};

/// A scratch folder holding an executable tool that answers with the script's
/// own words. The folder is removed when the guard drops.
#[cfg(test)]
pub(crate) fn scratch_tool(name: &str, script: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let scratch = tempfile::Builder::new()
        .prefix(&format!("hugo-catalog-{name}-"))
        .tempdir()
        .expect("a scratch folder");
    let path = write_tool(scratch.path(), script);
    (scratch, path)
}

/// The same tool, under `base`, a folder the caller holds: a test can hold it
/// under a path long enough to fill the choice's line.
#[cfg(test)]
pub(crate) fn scratch_tool_under(
    base: &std::path::Path,
    name: &str,
    script: &str,
) -> std::path::PathBuf {
    let dir = base.join(format!("hugo-catalog-{name}"));
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    write_tool(&dir, script)
}

/// Writes the tool into `dir`.
#[cfg(test)]
fn write_tool(dir: &std::path::Path, script: &str) -> std::path::PathBuf {
    let path = dir.join("a-tool");
    // A short-lived `sh` writes the tool, so this process never holds it open
    // for writing: a test thread forking meanwhile would carry that handle into
    // its child, and running the tool would fail with "Text file busy".
    let status = std::process::Command::new("sh")
        .args([
            "-c",
            "printf '%s' \"$1\" > \"$2\" && chmod 755 \"$2\"",
            "sh",
        ])
        .arg(script)
        .arg(&path)
        .status()
        .expect("sh writes the tool");
    assert!(status.success(), "the tool is written");
    path
}
