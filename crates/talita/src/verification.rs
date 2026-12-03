//! A criterion's verification is a shell command that exits 0 when the
//! criterion holds: `evidence run` runs it with `sh -c` (ADR 0019). `criterion
//! add|revise` warns, never refuses, when its first word cannot be that command.

use std::path::Path;

use crate::envelope::Warning;

/// Words `sh` reads as syntax rather than as a program on PATH.
const KEYWORDS: &[&str] = &[
    "!", "{", "}", "case", "do", "done", "elif", "else", "esac", "fi", "for", "if", "in", "then",
    "until", "while",
];

/// Shell builtins `sh` runs itself. `read` is not among them: `evidence run`
/// closes the command's stdin, so a verification that starts with `read` has
/// no input to read and cannot exit 0 on its own.
const BUILTINS: &[&str] = &[
    ".", ":", "[", "alias", "bg", "break", "cd", "command", "continue", "echo", "eval", "exec",
    "exit", "export", "false", "fc", "fg", "getopts", "hash", "jobs", "kill", "local", "printf",
    "pwd", "readonly", "return", "set", "shift", "test", "times", "trap", "true", "type", "ulimit",
    "umask", "unalias", "unset", "wait",
];

/// The warning for a verification whose first word is not a command, or
/// nothing when it is one. A path is resolved against `root`, where
/// `evidence run` runs the command.
pub fn warnings(root: &Path, verification: &str) -> Vec<Warning> {
    let Some(word) = first_word(verification) else {
        return Vec::new();
    };
    let message = if word.contains('/') {
        if is_executable(&root.join(word)) {
            return Vec::new();
        }
        format!(
            "the verification starts with the path '{word}', which is not an executable file; evidence run executes it with sh -c, so it must be an executable that exits 0 when the criterion holds"
        )
    } else if is_command(word) {
        return Vec::new();
    } else {
        format!(
            "the verification starts with '{word}', which is not on PATH, a shell builtin or a keyword; evidence run executes it with sh -c, so it must be a command that exits 0 when the criterion holds"
        )
    };
    vec![Warning {
        code: "criterion.verification_not_command",
        message,
    }]
}

/// The verification's first word, past any `(` that opens a subshell and any
/// leading `NAME=value` assignment.
fn first_word(verification: &str) -> Option<&str> {
    verification
        .split_whitespace()
        .map(|word| word.trim_start_matches('('))
        .find(|word| !word.is_empty() && !is_assignment(word))
}

/// Whether a word is `NAME=value`, which `sh` sets before it runs the command.
fn is_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// Words that are never a verification, whatever PATH holds: macOS ships
/// `/usr/bin/read`, but `evidence run` closes stdin, so `read` cannot exit 0.
const NEVER: &[&str] = &["read"];

fn is_command(word: &str) -> bool {
    is_command_on(word, std::env::var_os("PATH").as_deref())
}

fn is_command_on(word: &str, path: Option<&std::ffi::OsStr>) -> bool {
    !NEVER.contains(&word)
        && (KEYWORDS.contains(&word) || BUILTINS.contains(&word) || on_path(word, path))
}

/// Whether `path` is a file `sh -c` can run: a file with an execute bit set.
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

/// Whether a file named `word` sits in a folder on `path`.
fn on_path(word: &str, path: Option<&std::ffi::OsStr>) -> bool {
    path.is_some_and(|path| std::env::split_paths(path).any(|dir| dir.join(word).is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The crate's folder: it holds `Cargo.toml`, a file with no execute bit.
    fn root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn a_command_on_path_or_a_builtin_is_no_warning() {
        assert!(warnings(root(), "grep -q x file").is_empty());
        assert!(warnings(root(), "test -f x").is_empty());
        assert!(warnings(root(), "[ -f x ]").is_empty());
        assert!(warnings(root(), "! grep -q x file").is_empty());
        assert!(warnings(root(), "(cd crates && make check)").is_empty());
    }

    #[test]
    fn leading_assignments_are_skipped() {
        assert!(warnings(root(), "NO_COLOR=1 cargo test -p x").is_empty());
        assert!(warnings(root(), "FOO=1 make check").is_empty());
        assert!(warnings(root(), "(FOO=1 make check)").is_empty());
        assert!(warnings(root(), "FOO=/x/y true").is_empty());
        let prose = warnings(root(), "FOO=1 read both files");
        assert!(prose[0].message.contains("'read'"), "{}", prose[0].message);
    }

    #[test]
    fn prose_is_warned_by_its_first_word() {
        let prose = warnings(root(), "read both files");
        assert_eq!(prose[0].code, "criterion.verification_not_command");
        assert!(prose[0].message.contains("'read'"), "{}", prose[0].message);
    }

    /// A scratch folder holding an executable file named `name`, removed when
    /// the guard drops.
    #[cfg(unix)]
    fn executable(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let scratch = tempfile::Builder::new()
            .prefix("talita-verification-")
            .tempdir()
            .expect("a scratch folder");
        let dir = scratch.path().to_path_buf();
        let file = dir.join(name);
        std::fs::write(&file, "#!/bin/sh\nexit 0\n").expect("the file");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))
            .expect("an executable mode");
        (scratch, dir)
    }

    #[cfg(unix)]
    #[test]
    fn read_is_warned_even_when_on_path() {
        let (_scratch, dir) = executable("read");
        assert!(!is_command_on("read", Some(dir.as_os_str())));
        assert!(
            on_path("read", Some(dir.as_os_str())),
            "the scratch read is on PATH"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_path_is_warned_unless_it_is_an_executable_file() {
        let (_scratch, dir) = executable("ok.sh");
        let ok = dir.join("ok.sh");
        assert!(warnings(root(), ok.to_str().expect("a utf-8 path")).is_empty());

        let missing = warnings(root(), "./check.sh");
        assert_eq!(missing[0].code, "criterion.verification_not_command");
        assert!(
            missing[0].message.contains("'./check.sh'"),
            "{}",
            missing[0].message
        );

        let not_executable = warnings(root(), "./Cargo.toml");
        assert!(
            not_executable[0].message.contains("not an executable file"),
            "{}",
            not_executable[0].message
        );
    }
}
