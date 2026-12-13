//! `hugo --version` through the real binary: it prints the workspace version
//! and the commit this build came from, and exits. The build script is run in
//! a scratch checkout too, whose git names four characters: the stamp is the
//! seven the header's field draws whatever `core.abbrev` says.
//!
//! Every git these tests run is pinned off the environment and the signing
//! defaults a shell hands it: a `GIT_DIR` outranks the folder the command runs
//! in, and a repository that signs its commits has no key for the test's
//! identity.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The workspace version: the `version` under `[workspace.package]` in the
/// root manifest.
fn workspace_version() -> String {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let text = std::fs::read_to_string(&manifest).expect("the root manifest");
    let mut in_package = false;
    for line in text.lines() {
        if line.starts_with('[') {
            in_package = line == "[workspace.package]";
        } else if in_package
            && let Some(value) = line
                .strip_prefix("version = \"")
                .and_then(|rest| rest.strip_suffix('"'))
        {
            return value.to_string();
        }
    }
    panic!("the root manifest names no workspace version");
}

#[test]
fn version_prints_the_workspace_version_and_the_build_commit() {
    // The build script's stamp, `+dirty` included: a binary older than the
    // checkout says so here.
    let want = format!("hugo {} ({})\n", workspace_version(), env!("BUILD_COMMIT"));
    for flag in ["--version", "-V"] {
        let output = Command::new(env!("CARGO_BIN_EXE_hugo"))
            .arg(flag)
            .output()
            .expect("hugo runs");
        assert!(output.status.success(), "{flag}: {:?}", output.status);
        assert_eq!(String::from_utf8_lossy(&output.stdout), want, "{flag}");
    }
}

/// The scratch crate whose build is stamped: its binary prints the whole stamp
/// and the field the header draws, which is the script's two outputs.
const SCRATCH_MAIN: &str = r#"fn main() {
    print!(
        "{}|{}",
        env!("BUILD_COMMIT"),
        env!("BUILD_COMMIT_SHORT")
    );
}
"#;

/// The git environment a command may inherit: each of these names a repository
/// or its parts outright, and outranks the folder the command runs in.
const GIT_ENVIRONMENT: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
];

/// Pin `command`'s git to the folder it runs in: no inherited repository.
fn pin_git(command: &mut Command) {
    for name in GIT_ENVIRONMENT {
        command.env_remove(name);
    }
}

/// `git` in `dir`, which must succeed, and its first line.
fn git(dir: &Path, args: &[&str]) -> String {
    git_with(dir, args, &[])
}

/// `git` in `dir` under `ambient`, the environment a shell hands it, which the
/// pins drop or outrank; it must succeed, and its first line says what it did.
fn git_with(dir: &Path, args: &[&str], ambient: &[(&str, &str)]) -> String {
    let mut command = Command::new("git");
    command
        .current_dir(dir)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            // Whatever the user's configuration says about signing, the
            // test's commits are not signed: it has no key for this identity.
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args);
    for (name, value) in ambient {
        command.env(name, value);
    }
    pin_git(&mut command);
    let output = command.output().expect("git runs");
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// Build the scratch crate under `ambient` and run it: the whole stamp and the
/// header's field. The environment is dropped from cargo too: the build script
/// runs git, and must not inherit a shell's repository.
fn build_the_stamp(dir: &Path, target: &Path, ambient: &[(&str, &str)]) -> (String, String) {
    let mut command = Command::new(env!("CARGO"));
    command
        .current_dir(dir)
        .args(["build", "--quiet", "--offline", "--target-dir"])
        .arg(target);
    for (name, value) in ambient {
        command.env(name, value);
    }
    pin_git(&mut command);
    let output = command.output().expect("cargo runs");
    assert!(output.status.success(), "the scratch build: {output:?}");
    the_stamp(target)
}

/// Run the built scratch binary: the whole stamp and the header's field.
fn the_stamp(target: &Path) -> (String, String) {
    let ran = Command::new(target.join("debug/stamp"))
        .output()
        .expect("the scratch binary runs");
    assert!(ran.status.success(), "{ran:?}");
    let text = String::from_utf8(ran.stdout).expect("the stamp is UTF-8");
    let (stamp, field) = text.split_once('|').expect("the stamp and the field");
    (stamp.to_string(), field.to_string())
}

/// The scratch crate under `scratch`, committed in a repository of its own: the
/// crate's folder and its `HEAD`.
fn a_scratch_checkout(scratch: &Path) -> (PathBuf, String) {
    let dir = scratch.join("stamp");
    fs::create_dir_all(dir.join("src")).expect("the crate's src");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("build.rs"),
        dir.join("build.rs"),
    )
    .expect("hugo's build script");
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"stamp\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .expect("the scratch manifest");
    fs::write(dir.join(".gitignore"), "target\nCargo.lock\n").expect("the scratch gitignore");
    fs::write(dir.join("src/main.rs"), SCRATCH_MAIN).expect("the scratch main");
    git(&dir, &["init", "--quiet"]);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "the scratch crate"]);
    let head = git(&dir, &["rev-parse", "HEAD"]);
    (dir, head)
}

/// A checkout beside the scratch, one a shell might export: one commit. Its
/// folder and `HEAD`.
fn an_exported_checkout(scratch: &Path) -> (PathBuf, String) {
    let dir = scratch.join("exported");
    fs::create_dir_all(&dir).expect("the exported checkout's folder");
    fs::write(dir.join("f.txt"), "committed\n").expect("its file");
    git(&dir, &["init", "--quiet"]);
    git(&dir, &["add", "-A"]);
    git(
        &dir,
        &["commit", "-q", "-m", "the exported checkout's work"],
    );
    let head = git(&dir, &["rev-parse", "HEAD"]);
    (dir, head)
}

#[test]
fn the_stamp_is_seven_characters_whatever_the_repository_abbreviates() {
    // A checkout may name its commits by fewer characters than the seven the
    // header's field and the pinned screens' mask assume (`core.abbrev 4`).
    // The script must ask git for the field's length, not the repository's:
    // the stamp is then seven hex characters, clean and `+dirty` alike.
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let (dir, head) = a_scratch_checkout(scratch.path());
    git(&dir, &["config", "core.abbrev", "4"]);
    let target = scratch.path().join("target");

    let (stamp, field) = build_the_stamp(&dir, &target, &[]);
    assert_eq!(
        stamp.len(),
        7,
        "the stamp is seven characters, not the repository's four: {stamp:?}"
    );
    assert!(
        stamp.chars().all(|digit| digit.is_ascii_hexdigit()),
        "the stamp is a short sha: {stamp:?}"
    );
    assert!(head.starts_with(&stamp), "{stamp:?} names {head:?}");
    assert_eq!(field, stamp, "a clean stamp is the field whole: {field:?}");

    fs::write(
        dir.join("src/main.rs"),
        format!("{SCRATCH_MAIN}// an edit\n"),
    )
    .expect("the changed source");
    let (dirty, dirty_field) = build_the_stamp(&dir, &target, &[]);
    assert_eq!(
        dirty,
        format!("{stamp}+dirty"),
        "a changed tree names its seven characters and the mark"
    );
    assert_eq!(
        dirty_field, stamp,
        "the field is the seven characters: the mark does not fit it"
    );
}

#[test]
fn the_scratch_git_ignores_the_repository_a_shell_exports() {
    // `make check` run from a git hook inherits `GIT_DIR`, and often
    // `GIT_WORK_TREE`: they outrank the folder a command runs in, so an
    // unpinned helper initialises, stages and commits the checkout that
    // exported them instead of its scratch. The scratch git must touch only
    // the scratch, and leave the checkout's work uncommitted.
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let (victim, head) = an_exported_checkout(scratch.path());
    fs::write(victim.join("wip.txt"), "uncommitted\n").expect("the victim's work in progress");

    let dir = scratch.path().join("scratch");
    fs::create_dir_all(&dir).expect("the scratch folder");
    fs::write(dir.join("a.txt"), "the scratch's work\n").expect("the scratch's file");
    let git_dir = victim.join(".git");
    let ambient = [
        ("GIT_DIR", git_dir.to_str().expect("a UTF-8 path")),
        ("GIT_WORK_TREE", victim.to_str().expect("a UTF-8 path")),
    ];
    git_with(&dir, &["init", "--quiet"], &ambient);
    git_with(&dir, &["add", "-A"], &ambient);
    git_with(&dir, &["commit", "-q", "-m", "the scratch crate"], &ambient);
    git_with(&dir, &["config", "core.abbrev", "4"], &ambient);

    assert_eq!(
        git(&victim, &["rev-parse", "HEAD"]),
        head,
        "the scratch git commits nothing into the repository that exported it"
    );
    assert_eq!(
        git(&victim, &["status", "--porcelain"]),
        "?? wip.txt",
        "the victim's work stays uncommitted"
    );
    assert!(
        !fs::read_to_string(victim.join(".git/config"))
            .expect("the victim's config")
            .contains("abbrev"),
        "the exported checkout's config is untouched"
    );
    assert_eq!(
        git(&dir, &["log", "-1", "--format=%s"]),
        "the scratch crate",
        "the commit names the scratch"
    );
}

#[test]
fn the_scratch_git_does_not_sign_its_commit() {
    // A developer whose configuration signs every commit has no key for the
    // test's identity, so an unpinned `git commit` is red on a subject that has
    // nothing to do with signing. The helper's pins must outrank the ambient
    // configuration.
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let home = scratch.path().join("home");
    fs::create_dir_all(&home).expect("the scratch home");
    // `false` stands in for gpg, so signing fails here whether or not this
    // machine could sign as the test's identity.
    fs::write(
        home.join(".gitconfig"),
        "[commit]\n\tgpgsign = true\n[gpg]\n\tprogram = false\n",
    )
    .expect("the signing configuration");
    let dir = scratch.path().join("repo");
    fs::create_dir_all(&dir).expect("the repository's folder");
    fs::write(dir.join("a.txt"), "work\n").expect("the file");
    let home = home.to_str().expect("a UTF-8 home");
    let ambient = [("HOME", home), ("XDG_CONFIG_HOME", home)];
    git_with(&dir, &["init", "--quiet"], &ambient);
    git_with(&dir, &["add", "-A"], &ambient);
    git_with(&dir, &["commit", "-q", "-m", "the scratch crate"], &ambient);
    assert_eq!(
        git_with(&dir, &["log", "-1", "--format=%s"], &ambient),
        "the scratch crate",
        "the commit is made under a configuration that signs"
    );
}

#[test]
fn the_scratch_build_names_its_own_checkout_not_the_one_a_shell_exports() {
    // The script runs git while cargo builds the crate: an exported `GIT_DIR`
    // outranks the crate's folder, so a script that did not drop it would
    // stamp another checkout. The environment is left on this build's cargo on
    // purpose — the script's own pins are what the test is for.
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let (dir, head) = a_scratch_checkout(scratch.path());
    let (victim, _) = an_exported_checkout(scratch.path());
    let git_dir = victim.join(".git");
    let ambient = [
        ("GIT_DIR", git_dir.to_str().expect("a UTF-8 path")),
        ("GIT_WORK_TREE", victim.to_str().expect("a UTF-8 path")),
    ];

    let target = scratch.path().join("target");
    let mut command = Command::new(env!("CARGO"));
    command
        .current_dir(&dir)
        .args(["build", "--quiet", "--offline", "--target-dir"])
        .arg(&target);
    for (name, value) in ambient {
        command.env(name, value);
    }
    let output = command.output().expect("cargo runs");
    assert!(output.status.success(), "the scratch build: {output:?}");

    let (stamp, field) = the_stamp(&target);
    assert_eq!(
        stamp,
        &head[..7],
        "the stamp names the checkout that holds the crate, not the one that exported GIT_DIR"
    );
    assert_eq!(field, stamp, "a clean stamp is the field whole: {field:?}");
}
