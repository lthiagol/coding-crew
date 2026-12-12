//! Whether the tools agents run resolve on PATH. Agents run `hugo --native-id`,
//! so `s` starts the orchestrator only when `hugo` resolves to this binary; they
//! run `talita --skill <role>`, so `talita` must resolve at all. A refusal names
//! the folder holding the running hugo, to add to PATH. A hugo the disk no
//! longer has is named as what it is: replaced by another on PATH — restart
//! it — or removed with none to restart — install it again.

use std::ffi::OsStr;
use std::path::Path;

/// The name agents run for the native id.
const NAME: &str = "hugo";

/// The name agents run for the skills.
const TALITA: &str = "talita";

/// The refusal when no `hugo` is on PATH.
pub const MISSING: &str = "hugo is not on PATH";

/// The refusal when another `hugo` comes first on PATH.
pub const SHADOWED: &str = "another hugo comes first on PATH";

/// The refusal when this hugo was replaced on disk while it runs: a
/// `brew upgrade` deletes the folder it was started from, so naming that
/// folder would name one that is gone.
pub const UPGRADED: &str = "hugo was upgraded: restart it";

/// The refusal when this hugo was removed on disk and no other `hugo` is on
/// PATH: there is none to restart, so hugo must be installed again.
pub const REMOVED: &str = "hugo was removed: install it again";

/// The refusal when no `talita` is on PATH.
pub const TALITA_MISSING: &str = "talita is not on PATH";

/// Check the PATH the window runs under against the running binary.
pub fn check_current() -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("hugo's own path is not known: {error}"))?;
    check(&std::env::var_os("PATH").unwrap_or_default(), &exe)
}

/// Check the PATH the window runs under for a `talita` to run.
pub fn check_talita_current() -> Result<(), String> {
    check_talita(&std::env::var_os("PATH").unwrap_or_default())
}

/// `Ok` when an executable `talita` resolves on `path`.
pub fn check_talita(path: &OsStr) -> Result<(), String> {
    let found = std::env::split_paths(path)
        .map(|dir| dir.join(TALITA))
        .any(|candidate| is_executable(&candidate));
    if found {
        Ok(())
    } else {
        Err(format!(
            "{TALITA_MISSING}: add the folder holding talita to PATH"
        ))
    }
}

/// `Ok` when the first executable `hugo` on `path` is `exe`, by file or by
/// symlink. Otherwise the refusal names the folder holding `exe`, unless the
/// running `hugo` was replaced on disk: its folder is gone, so the refusal
/// says it was upgraded and must be restarted — or, with no `hugo` on PATH,
/// that it was removed and must be installed again.
pub fn check(path: &OsStr, exe: &Path) -> Result<(), String> {
    let folder = exe.parent().unwrap_or(exe).display();
    let found = std::env::split_paths(path)
        .map(|dir| dir.join(NAME))
        .find(|candidate| is_executable(candidate));
    if let Some(found) = &found
        && same_file(found, exe)
    {
        return Ok(());
    }
    // Linux names a binary replaced on disk `<path> (deleted)`, and a
    // `brew upgrade` removes the folder of the binary that runs on: either
    // way, no PATH leads back to it. Another hugo on PATH is its replacement;
    // none is no hugo at all.
    if started_from(exe) != exe || !exe.exists() {
        return Err(match found {
            None => REMOVED.to_string(),
            Some(_) => UPGRADED.to_string(),
        });
    }
    match found {
        None => Err(format!("{MISSING}: add {folder} to PATH")),
        Some(found) => Err(format!(
            "{SHADOWED} ({}): put {folder} ahead of it",
            found.display()
        )),
    }
}

/// Whether two paths name one file, once symlinks are followed.
fn same_file(found: &Path, exe: &Path) -> bool {
    let exe = started_from(exe);
    match (found.canonicalize(), exe.canonicalize()) {
        (Ok(found), Ok(exe)) => found == exe,
        _ => found == exe,
    }
}

/// The path a running binary was started from. Linux names a binary replaced
/// on disk `<path> (deleted)`; `<path>` then holds the replacement.
fn started_from(exe: &Path) -> &Path {
    exe.to_str()
        .and_then(|text| text.strip_suffix(" (deleted)"))
        .map_or(exe, Path::new)
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A fresh folder for a test, empty, removed when the guard drops.
    fn scratch(name: &str) -> (tempfile::TempDir, PathBuf) {
        let scratch = tempfile::Builder::new()
            .prefix(&format!("hugo-on-path-{name}-"))
            .tempdir()
            .expect("a scratch folder");
        let dir = scratch.path().to_path_buf();
        (scratch, dir)
    }

    /// A `hugo` file in `dir`, executable as a binary is.
    fn binary(dir: &Path) -> PathBuf {
        fs::create_dir_all(dir).expect("a folder");
        let file = dir.join(NAME);
        fs::write(&file, "").expect("a file");
        set_mode(&file, 0o755);
        file
    }

    #[cfg(unix)]
    fn set_mode(file: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(file, fs::Permissions::from_mode(mode)).expect("a mode");
    }

    #[cfg(not(unix))]
    fn set_mode(_file: &Path, _mode: u32) {}

    fn path_of(dirs: &[&Path]) -> std::ffi::OsString {
        std::env::join_paths(dirs).expect("a PATH")
    }

    #[test]
    fn refuses_when_no_hugo_is_on_path_and_names_the_running_hugos_folder() {
        let (_scratch, root) = scratch("missing");
        let bin = root.join("bin");
        let exe = binary(&bin);
        let empty = root.join("empty");
        fs::create_dir_all(&empty).expect("a folder");
        let why = check(&path_of(&[&empty]), &exe).expect_err("no hugo on PATH");
        assert!(why.starts_with(MISSING), "{why}");
        assert!(
            why.contains(&format!("add {} to PATH", bin.display())),
            "{why}"
        );
    }

    #[test]
    fn refuses_when_another_hugo_comes_first_and_names_the_running_hugos_folder() {
        let (_scratch, root) = scratch("shadowed");
        let bin = root.join("bin");
        let exe = binary(&bin);
        let other = binary(&root.join("other"));
        let why = check(&path_of(&[other.parent().unwrap(), &bin]), &exe)
            .expect_err("another hugo first");
        assert!(why.starts_with(SHADOWED), "{why}");
        assert!(why.contains(&other.display().to_string()), "{why}");
        assert!(
            why.contains(&format!("put {} ahead", bin.display())),
            "{why}"
        );
    }

    #[test]
    fn starts_when_the_path_holds_this_hugo() {
        let (_scratch, root) = scratch("this");
        let bin = root.join("bin");
        let exe = binary(&bin);
        assert_eq!(check(&path_of(&[&bin]), &exe), Ok(()));
    }

    #[test]
    fn starts_when_the_path_reaches_this_hugo_through_a_symlink() {
        let (_scratch, root) = scratch("symlink");
        let bin = root.join("bin");
        let exe = binary(&bin);
        let links = root.join("links");
        fs::create_dir_all(&links).expect("a folder");
        std::os::unix::fs::symlink(&exe, links.join(NAME)).expect("a symlink");
        assert_eq!(check(&path_of(&[&links]), &exe), Ok(()));
    }

    #[test]
    fn starts_when_this_hugo_was_replaced_on_disk_while_running() {
        let (_scratch, root) = scratch("replaced");
        let bin = root.join("bin");
        binary(&bin);
        // Linux reports the old file of a running binary with this suffix.
        let exe = bin.join(format!("{NAME} (deleted)"));
        assert_eq!(check(&path_of(&[&bin]), &exe), Ok(()));
    }

    #[test]
    fn upgraded_hugo_says_restart() {
        // A `brew upgrade` replaces the folder the running hugo was started
        // from: Linux names the old binary `<path> (deleted)`, and the PATH
        // holds the new one. The refusal says to restart rather than naming
        // the folder that is gone.
        let (_scratch, root) = scratch("upgraded");
        let old = root.join("old/bin");
        binary(&old);
        let exe = old.join(format!("{NAME} (deleted)"));
        let new = binary(&root.join("new/bin"));
        assert_eq!(
            check(&path_of(&[new.parent().unwrap()]), &exe),
            Err(UPGRADED.to_string())
        );
    }

    #[test]
    fn a_removed_hugo_says_to_install_it_again() {
        // The running hugo is gone, and no hugo is on PATH: there is none to
        // restart, so the refusal names the real cause.
        let (_scratch, root) = scratch("removed");
        let old = root.join("old/bin");
        binary(&old);
        let exe = old.join(format!("{NAME} (deleted)"));
        let empty = root.join("empty");
        fs::create_dir_all(&empty).expect("a folder");
        assert_eq!(check(&path_of(&[&empty]), &exe), Err(REMOVED.to_string()));
        // A binary that vanished without Linux's `(deleted)` marker is gone
        // the same way.
        let gone = root.join("gone/bin").join(NAME);
        assert_eq!(check(&path_of(&[&empty]), &gone), Err(REMOVED.to_string()));
    }

    #[test]
    fn refuses_when_no_talita_is_on_path() {
        let (_scratch, root) = scratch("talita-missing");
        let empty = root.join("empty");
        fs::create_dir_all(&empty).expect("a folder");
        let why = check_talita(&path_of(&[&empty])).expect_err("no talita on PATH");
        assert!(why.starts_with(TALITA_MISSING), "{why}");
    }

    #[test]
    fn starts_when_an_executable_talita_is_on_path() {
        let (_scratch, root) = scratch("talita-present");
        let bin = root.join("bin");
        binary(&bin);
        fs::rename(bin.join(NAME), bin.join(TALITA)).expect("a talita");
        assert_eq!(check_talita(&path_of(&[&bin])), Ok(()));
    }

    #[test]
    fn a_hugo_that_is_not_executable_does_not_shadow_this_one() {
        let (_scratch, root) = scratch("inert");
        let bin = root.join("bin");
        let exe = binary(&bin);
        let inert = root.join("inert");
        let file = binary(&inert);
        set_mode(&file, 0o644);
        assert_eq!(check(&path_of(&[&inert, &bin]), &exe), Ok(()));
    }
}
