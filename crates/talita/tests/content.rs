//! Task content (T6) through the real binary, against scratch projects under
//! the temp dir: `task`, `scope`, `criterion`, `step`, `question`, `note`.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use coding_crew_core::lifecycle::{TransitionContext, check};
use coding_crew_core::{Actor, Event, Role, Store};
use serde_json::{Value, json};

const ENVS: [&str; 5] = [
    "TALITA_PROJECT",
    "TALITA_ACTOR",
    "TALITA_ROLE",
    "TALITA_SESSION",
    "TALITA_NATIVE_SESSION",
];

const CREATOR: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "creator-1"),
    ("TALITA_ROLE", "planner"),
    ("TALITA_SESSION", "ses-planner-creator-1-hc3d6ygafk2m"),
];

const RUNNER: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "runner-1"),
    ("TALITA_ROLE", "builder"),
    ("TALITA_SESSION", "ses-builder-runner-1-vt4ybmqe7zja"),
];

const HUMAN: [(&str, &str); 2] = [("TALITA_ACTOR", "luiz"), ("TALITA_ROLE", "human")];

/// A fresh scratch project for one test.
fn project(name: &str) -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::Builder::new()
        .prefix(&format!("talita-content-{name}-"))
        .tempdir()
        .expect("scratch dir");
    let dir = fs::canonicalize(scratch.path()).expect("canonical scratch dir");
    applied(talita(&dir, &CREATOR, &["project", "init"]), "project init");
    (scratch, dir)
}

fn talita(cwd: &Path, env: &[(&str, &str)], args: &[&str]) -> (Value, i32) {
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    talita_os(cwd, env, &args)
}

/// [`talita`], for an argument that is not UTF-8: `--project` names any path
/// (A-F10).
fn talita_os(cwd: &Path, env: &[(&str, &str)], args: &[&OsStr]) -> (Value, i32) {
    let env: Vec<(&str, &OsStr)> = env
        .iter()
        .map(|(name, value)| (*name, OsStr::new(value)))
        .collect();
    talita_env_os(cwd, &env, args)
}

/// [`talita_os`], for an env value that is not UTF-8: `TALITA_PROJECT` names
/// any path, so its bytes must reach talita (A-F10).
fn talita_env_os(cwd: &Path, env: &[(&str, &OsStr)], args: &[&OsStr]) -> (Value, i32) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_talita"));
    command.current_dir(cwd).args(args).stdin(Stdio::null());
    for name in ENVS {
        command.env_remove(name);
    }
    command.envs(env.iter().copied());
    let output = command.output().expect("talita runs");
    let stdout = String::from_utf8(output.stdout).expect("utf-8");
    assert!(output.stderr.is_empty(), "{args:?}: stderr");
    assert_eq!(stdout.lines().count(), 1, "{args:?}: {stdout:?}");
    let envelope: Value = serde_json::from_str(&stdout).expect("JSON envelope");
    (envelope, output.status.code().expect("an exit code"))
}

fn applied(result: (Value, i32), command: &str) -> Value {
    let (envelope, status) = result;
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["command"], command);
    assert_eq!(status, 0);
    envelope
}

fn refused(result: (Value, i32), command: &str, code: &str, exit: i32) -> Value {
    let (envelope, status) = result;
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], command, "{envelope}");
    assert_eq!(envelope["error"]["code"], code, "{envelope}");
    assert_eq!(status, exit, "{envelope}");
    envelope
}

fn work(dir: &Path) -> PathBuf {
    dir.join("coding-crew").join("work")
}

/// The one file of `id` in the scratch project.
fn file_of(dir: &Path, id: &str) -> PathBuf {
    let prefix = format!("{id}-");
    let mut found: Vec<PathBuf> = fs::read_dir(work(dir))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".json"))
        })
        .collect();
    assert_eq!(found.len(), 1, "{id}: {found:?}");
    found.pop().unwrap()
}

/// Put a scratch task into a state talita's T6 verbs cannot reach.
fn set(dir: &Path, id: &str, change: impl FnOnce(&mut Value)) {
    let path = file_of(dir, id);
    let mut task: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    change(&mut task);
    fs::write(&path, serde_json::to_string_pretty(&task).unwrap()).unwrap();
}

fn create(dir: &Path, title: &str) -> String {
    applied(
        talita(dir, &CREATOR, &["task", "create", "--title", title]),
        "task create",
    )["data"]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn a_task_is_groomed_end_to_end_through_talita() {
    let (_scratch, dir) = project("groom");
    let c = &CREATOR;
    let created = applied(
        talita(&dir, c, &["task", "create", "--title", "Parse the config"]),
        "task create",
    );
    assert_eq!(created["data"]["id"], "TSK01");
    assert_eq!(created["data"]["status"], "draft");
    assert_eq!(created["wrote"][0], "work/TSK01-parse-the-config.json");

    let outcome = dir.join("outcome.md");
    fs::write(&outcome, "The config parses.\n").unwrap();
    let at_outcome = format!("@{}", outcome.display());
    applied(
        talita(
            &dir,
            c,
            &[
                "task",
                "describe",
                "TSK01",
                "--outcome",
                &at_outcome,
                "--problem",
                "It does not.",
            ],
        ),
        "task describe",
    );
    applied(
        talita(
            &dir,
            c,
            &["scope", "include", "TSK01", "--item", "the parser"],
        ),
        "scope include",
    );
    applied(
        talita(&dir, c, &["scope", "include", "TSK01", "--item", "a typo"]),
        "scope include",
    );
    applied(
        talita(&dir, c, &["scope", "drop", "TSK01", "--in", "2"]),
        "scope drop",
    );
    applied(
        talita(
            &dir,
            c,
            &["scope", "exclude", "TSK01", "--item", "the writer"],
        ),
        "scope exclude",
    );
    let a1 = applied(
        talita(
            &dir,
            c,
            &[
                "criterion",
                "add",
                "TSK01",
                "--description",
                "parses",
                "--verification",
                "cargo test",
            ],
        ),
        "criterion add",
    );
    assert_eq!(a1["data"]["criterion"]["id"], "ACCEPT-01");
    assert_eq!(a1["data"]["criterion"]["status"], "pending");
    applied(
        talita(
            &dir,
            c,
            &[
                "criterion",
                "add",
                "TSK01",
                "--description",
                "drop me",
                "--verification",
                "true",
            ],
        ),
        "criterion add",
    );
    applied(
        talita(&dir, c, &["criterion", "remove", "TSK01", "ACCEPT-02"]),
        "criterion remove",
    );
    applied(
        talita(
            &dir,
            c,
            &[
                "criterion",
                "revise",
                "TSK01",
                "ACCEPT-01",
                "--verification",
                "cargo test config",
            ],
        ),
        "criterion revise",
    );
    let step = applied(
        talita(
            &dir,
            c,
            &[
                "step",
                "add",
                "TSK01",
                "--action",
                "write the parser",
                "--done-when",
                "tests pass",
                "--covers",
                "ACCEPT-01",
                "--files",
                "src/config.rs",
            ],
        ),
        "step add",
    );
    assert_eq!(step["data"]["step"]["id"], "STP-01");
    assert_eq!(step["data"]["step"]["order"], 1);
    applied(
        talita(
            &dir,
            c,
            &[
                "step",
                "add",
                "TSK01",
                "--action",
                "doc it",
                "--done-when",
                "x",
                "--after",
                "STP-01",
            ],
        ),
        "step add",
    );
    applied(
        talita(
            &dir,
            c,
            &[
                "step",
                "revise",
                "TSK01",
                "STP-02",
                "--done-when",
                "README names it",
            ],
        ),
        "step revise",
    );
    applied(
        talita(&dir, c, &["step", "remove", "TSK01", "STP-02"]),
        "step remove",
    );

    // Any role asks; the creator answers.
    let q = applied(
        talita(
            &dir,
            &RUNNER,
            &["question", "ask", "TSK01", "--question", "TOML or JSON?"],
        ),
        "question ask",
    );
    assert_eq!(q["data"]["question"]["id"], "QST-01");
    assert_eq!(q["data"]["question"]["raised_by"], "runner-1");
    let a = applied(
        talita(
            &dir,
            c,
            &[
                "question",
                "answer",
                "TSK01",
                "QST-01",
                "--answer",
                "TOML",
                "--instructed-by",
                "luiz",
            ],
        ),
        "question answer",
    );
    assert_eq!(a["data"]["question"]["status"], "resolved");
    assert_eq!(a["data"]["question"]["resolved_by"], "creator-1");
    let n = applied(
        talita(
            &dir,
            &HUMAN,
            &["note", "add", "TSK01", "--body", "serde has a toml crate"],
        ),
        "note add",
    );
    assert_eq!(n["data"]["note"]["id"], "NOTE-01");
    assert_eq!(n["data"]["note"]["author"], "luiz");

    applied(
        talita(
            &dir,
            c,
            &["task", "prioritize", "TSK01", "--priority", "high"],
        ),
        "task prioritize",
    );
    applied(
        talita(&dir, c, &["task", "estimate", "TSK01", "--effort", "S"]),
        "task estimate",
    );
    applied(
        talita(
            &dir,
            c,
            &[
                "task", "tag", "TSK01", "--add", "config", "--add", "x", "--remove", "x",
            ],
        ),
        "task tag",
    );
    let dep = create(&dir, "Read the config");
    applied(
        talita(&dir, c, &["task", "depend", "TSK01", "--on", &dep]),
        "task depend",
    );
    applied(
        talita(&dir, c, &["task", "undepend", "TSK01", "--on", &dep]),
        "task undepend",
    );
    let renamed = applied(
        talita(
            &dir,
            c,
            &[
                "task",
                "retitle",
                "TSK01",
                "--title",
                "Parse the TOML config",
            ],
        ),
        "task retitle",
    );
    assert_eq!(renamed["wrote"][0], "work/TSK01-parse-the-toml-config.json");
    assert!(!work(&dir).join("TSK01-parse-the-config.json").exists());

    let shown = applied(talita(&dir, &[], &["task", "show", "TSK01"]), "task show");
    let task = &shown["data"]["task"];
    assert_eq!(
        task["intent"]["outcome"], "The config parses.\n",
        "stored verbatim"
    );
    assert_eq!(task["scope"]["in_scope"], serde_json::json!(["the parser"]));
    assert_eq!(task["meta"]["priority"], "high");
    assert_eq!(task["meta"]["effort"], "S");
    assert_eq!(task["meta"]["tags"], serde_json::json!(["config"]));
    assert_eq!(shown["data"]["derived"]["criteria"]["ACCEPT-01"], "pending");
    assert_eq!(shown["data"]["derived"]["start_readiness"]["ok"], false);

    let listed = applied(
        talita(&dir, &[], &["task", "list", "--tag", "config"]),
        "task list",
    );
    assert_eq!(listed["data"]["tasks"].as_array().unwrap().len(), 1);
    let drafts = applied(
        talita(&dir, &[], &["task", "list", "--status", "draft"]),
        "task list",
    );
    assert_eq!(drafts["data"]["tasks"][0]["id"], "TSK01");
    assert_eq!(drafts["data"]["tasks"][1]["id"], "TSK02");

    // The groom and approve gates pass on what talita wrote.
    let store = Store::for_project(&dir);
    let task = store.load("TSK01").unwrap();
    let creator =
        Actor::agent("creator-1", Role::Planner).in_session("ses-planner-creator-1-hc3d6ygafk2m");
    let ctx = TransitionContext::default();
    let now = coding_crew_core::now_rfc3339();
    assert!(check(&task, Event::Groom, &creator, &ctx, &now).is_empty());
    assert!(check(&task, Event::Approve, &creator, &ctx, &now).is_empty());
    assert!(task.revision > 10, "each write moved the revision");
}

#[test]
fn a_frozen_section_is_refused_with_the_child_task_remedy() {
    let (_scratch, dir) = project("frozen");
    let c = &CREATOR;
    create(&dir, "Frozen");
    applied(
        talita(
            &dir,
            c,
            &[
                "criterion",
                "add",
                "TSK01",
                "--description",
                "d",
                "--verification",
                "v",
            ],
        ),
        "criterion add",
    );
    applied(
        talita(&dir, c, &["scope", "exclude", "TSK01", "--item", "x"]),
        "scope exclude",
    );
    set(&dir, "TSK01", |t| t["status"] = "approved".into());

    let frozen: [(&[&str], &str); 7] = [
        (
            &["task", "describe", "TSK01", "--outcome", "o"],
            "task describe",
        ),
        (
            &["scope", "include", "TSK01", "--item", "i"],
            "scope include",
        ),
        (
            &["scope", "exclude", "TSK01", "--item", "i"],
            "scope exclude",
        ),
        (&["scope", "drop", "TSK01", "--out", "1"], "scope drop"),
        (
            &[
                "criterion",
                "add",
                "TSK01",
                "--description",
                "d",
                "--verification",
                "v",
            ],
            "criterion add",
        ),
        (
            &[
                "criterion",
                "revise",
                "TSK01",
                "ACCEPT-01",
                "--description",
                "typo",
            ],
            "criterion revise",
        ),
        (
            &["criterion", "remove", "TSK01", "ACCEPT-01"],
            "criterion remove",
        ),
    ];
    for (args, command) in frozen {
        let e = refused(talita(&dir, c, args), command, "section.frozen", 4);
        assert_eq!(
            e["error"]["remedy"], "talita task create --parent TSK01 --title <t>",
            "{command}"
        );
    }

    // Not frozen, but pre-approval only.
    for (args, command) in [
        (
            &["task", "retitle", "TSK01", "--title", "t"][..],
            "task retitle",
        ),
        (
            &["task", "estimate", "TSK01", "--effort", "L"][..],
            "task estimate",
        ),
        (&["task", "tag", "TSK01", "--add", "t"][..], "task tag"),
    ] {
        refused(talita(&dir, c, args), command, "status.wrong", 4);
    }
    // Questions and notes stay open.
    applied(
        talita(
            &dir,
            &RUNNER,
            &["question", "ask", "TSK01", "--question", "q"],
        ),
        "question ask",
    );
    applied(
        talita(&dir, &RUNNER, &["note", "add", "TSK01", "--body", "b"]),
        "note add",
    );

    // The remedy works: a child task, linked both ways.
    let child = applied(
        talita(
            &dir,
            c,
            &[
                "task",
                "create",
                "--parent",
                "TSK01",
                "--title",
                "Fix the typo",
                "--kind",
                "bug",
            ],
        ),
        "task create",
    );
    assert_eq!(child["data"]["id"], "TSK01.1");
    assert_eq!(child["data"]["kind"], "bug");
    assert_eq!(
        child["wrote"],
        json!([
            "work/TSK01.1-fix-the-typo.json",
            "work/TSK01-frozen.json",
            "activity.json"
        ]),
        "the child, the parent, then the journal"
    );
    let second = applied(
        talita(
            &dir,
            c,
            &["task", "create", "--parent", "TSK01", "--title", "Another"],
        ),
        "task create",
    );
    assert_eq!(second["data"]["id"], "TSK01.2");
    let parent = Store::for_project(&dir).load("TSK01").unwrap();
    assert_eq!(parent.children, ["TSK01.1", "TSK01.2"]);
    assert_eq!(
        create(&dir, "Next plain"),
        "TSK02",
        "child ids are not plain numbers"
    );
}

#[test]
fn the_list_filters_on_the_overlays_and_cancelled_is_no_status() {
    let (_scratch, dir) = project("overlay-filter");
    let blocked = create(&dir, "Blocked");
    let deferred = create(&dir, "Deferred");
    let cancelled = create(&dir, "Cancelled");
    let plain = create(&dir, "Plain");
    applied(
        talita(
            &dir,
            &HUMAN,
            &["task", "block", &blocked, "--reason", "waiting on a key"],
        ),
        "task block",
    );
    applied(
        talita(
            &dir,
            &HUMAN,
            &["task", "defer", &deferred, "--reason", "later"],
        ),
        "task defer",
    );
    applied(
        talita(
            &dir,
            &HUMAN,
            &["task", "cancel", &cancelled, "--reason", "dropped"],
        ),
        "task cancel",
    );

    let ids = |envelope: &Value| -> Vec<String> {
        envelope["data"]["tasks"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|row| row["id"].as_str().expect("an id").to_string())
            .collect()
    };
    for (overlay, id) in [
        ("blocked", &blocked),
        ("deferred", &deferred),
        ("cancelled", &cancelled),
    ] {
        let listed = applied(
            talita(&dir, &[], &["task", "list", "--overlay", overlay]),
            "task list",
        );
        assert_eq!(ids(&listed), vec![id.clone()], "{listed}");
        assert!(
            !ids(&listed).contains(&plain),
            "{overlay}: the plain task stays out"
        );
        assert!(
            listed["data"]["tasks"][0]["overlays"][overlay].is_object(),
            "{listed}: the row carries its overlay"
        );
    }

    // Repeated, a task matches when it carries any of the named overlays.
    let either = applied(
        talita(
            &dir,
            &[],
            &[
                "task",
                "list",
                "--overlay",
                "blocked",
                "--overlay",
                "deferred",
            ],
        ),
        "task list",
    );
    assert_eq!(ids(&either), vec![blocked.clone(), deferred.clone()]);

    let unknown = refused(
        talita(&dir, &[], &["task", "list", "--overlay", "stuck"]),
        "task list",
        "input.invalid",
        2,
    );
    let remedy = unknown["error"]["remedy"].as_str().expect("a remedy");
    for word in ["blocked", "deferred", "cancelled"] {
        assert!(remedy.contains(word), "{remedy}");
    }

    // Cancellation is an overlay, not a status; its refusal names the filter.
    let cancelled_status = refused(
        talita(&dir, &[], &["task", "list", "--status", "cancelled"]),
        "task list",
        "input.invalid",
        2,
    );
    assert!(
        cancelled_status["error"]["remedy"]
            .as_str()
            .unwrap()
            .contains("talita task list --overlay cancelled"),
        "{cancelled_status}"
    );

    // The readiness names the overlay the claim stops on.
    let shown = applied(talita(&dir, &[], &["task", "show", &deferred]), "task show");
    let gates = shown["data"]["derived"]["start_readiness"]["gates"]
        .as_array()
        .expect("a gate list");
    assert!(
        gates
            .iter()
            .any(|gate| gate["gate"] == "overlay.clear"
                && gate["detail"] == "the task is deferred"),
        "{shown}"
    );
}

#[test]
fn steps_after_approval_need_the_working_runner_and_a_deviation() {
    let (_scratch, dir) = project("steps-after");
    create(&dir, "Work");
    set(&dir, "TSK01", |t| {
        t["status"] = "approved".into();
    });
    let add = [
        "step",
        "add",
        "TSK01",
        "--action",
        "a",
        "--done-when",
        "d",
        "--deviation",
        "found more",
    ];
    refused(
        talita(&dir, &CREATOR, &add),
        "step add",
        "section.not_owned",
        5,
    );
    refused(talita(&dir, &RUNNER, &add), "step add", "status.wrong", 4);

    set(&dir, "TSK01", |t| {
        t["status"] = "executing".into();
        t["claim"] = serde_json::json!({
            "by": "runner-1", "session": "ses-builder-runner-1-vt4ybmqe7zja", "at": "2026-11-23T00:00:00Z",
            "lease_expires_at": "2999-01-01T00:00:00Z"
        });
    });
    refused(
        talita(
            &dir,
            &RUNNER,
            &["step", "add", "TSK01", "--action", "a", "--done-when", "d"],
        ),
        "step add",
        "usage.invalid",
        2,
    );
    let other = [
        ("TALITA_ACTOR", "runner-1"),
        ("TALITA_ROLE", "builder"),
        ("TALITA_SESSION", "ses-builder-runner-1-p4wq7ejx2cvh"),
    ];
    refused(
        talita(&dir, &other, &add),
        "step add",
        "claim.not_holder",
        5,
    );
    let ok = applied(talita(&dir, &RUNNER, &add), "step add");
    assert_eq!(ok["data"]["step"]["deviation"], "found more");
    refused(
        talita(&dir, &RUNNER, &["step", "remove", "TSK01", "STP-01"]),
        "step remove",
        "status.wrong",
        4,
    );

    set(&dir, "TSK01", |t| t["status"] = "remediating".into());
    let e = refused(
        talita(
            &dir,
            &RUNNER,
            &[
                "step",
                "revise",
                "TSK01",
                "STP-01",
                "--action",
                "b",
                "--deviation",
                "y",
            ],
        ),
        "step revise",
        "gate.refused",
        4,
    );
    assert_eq!(
        e["error"]["gates"][0]["gate"],
        "remediation.session_distinct"
    );
    applied(
        talita(
            &dir,
            &other,
            &[
                "step",
                "revise",
                "TSK01",
                "STP-01",
                "--action",
                "b",
                "--deviation",
                "y",
            ],
        ),
        "step revise",
    );
}

#[test]
fn each_refusal_carries_its_code_and_exit() {
    let (_scratch, dir) = project("refusals");
    let c = &CREATOR;
    create(&dir, "One");
    create(&dir, "Two");

    // Identity and ownership.
    refused(
        talita(
            &dir,
            &[("TALITA_ACTOR", "a")],
            &["task", "describe", "TSK01", "--outcome", "o"],
        ),
        "task describe",
        "identity.missing",
        5,
    );
    refused(
        talita(
            &dir,
            &HUMAN,
            &["task", "describe", "TSK01", "--outcome", "o"],
        ),
        "task describe",
        "actor.not_agent",
        5,
    );
    refused(
        talita(&dir, &HUMAN, &["task", "create", "--title", "t"]),
        "task create",
        "actor.not_agent",
        5,
    );
    refused(
        talita(&dir, &RUNNER, &["task", "create", "--title", "t"]),
        "task create",
        "role.wrong",
        5,
    );
    refused(
        talita(
            &dir,
            &RUNNER,
            &[
                "criterion",
                "add",
                "TSK01",
                "--description",
                "d",
                "--verification",
                "v",
            ],
        ),
        "criterion add",
        "section.not_owned",
        5,
    );
    refused(
        talita(
            &dir,
            &RUNNER,
            &["question", "answer", "TSK01", "QST-01", "--answer", "a"],
        ),
        "question answer",
        "section.not_owned",
        5,
    );

    // Not found.
    refused(
        talita(&dir, &[], &["task", "show", "TSK09"]),
        "task show",
        "task.not_found",
        3,
    );
    refused(
        talita(
            &dir,
            c,
            &["task", "create", "--parent", "TSK09", "--title", "t"],
        ),
        "task create",
        "task.not_found",
        3,
    );
    refused(
        talita(&dir, c, &["task", "depend", "TSK01", "--on", "TSK09"]),
        "task depend",
        "task.not_found",
        3,
    );
    refused(
        talita(
            &dir,
            c,
            &[
                "criterion",
                "revise",
                "TSK01",
                "ACCEPT-09",
                "--description",
                "d",
            ],
        ),
        "criterion revise",
        "part.not_found",
        3,
    );
    refused(
        talita(
            &dir,
            c,
            &[
                "step",
                "add",
                "TSK01",
                "--action",
                "a",
                "--done-when",
                "d",
                "--covers",
                "ACCEPT-09",
            ],
        ),
        "step add",
        "part.not_found",
        3,
    );
    refused(
        talita(&dir, c, &["scope", "drop", "TSK01", "--in", "1"]),
        "scope drop",
        "part.not_found",
        3,
    );
    refused(
        talita(&dir, c, &["task", "undepend", "TSK01", "--on", "TSK02"]),
        "task undepend",
        "part.not_found",
        3,
    );
    let outside = tempfile::tempdir().expect("a folder outside any project");
    refused(
        talita(
            outside.path(),
            &[("TALITA_PROJECT", "/nonexistent-talita")],
            &["task", "list"],
        ),
        "task list",
        "project.not_found",
        3,
    );

    // Input and usage.
    refused(
        talita(&dir, c, &["task", "create", "--title", "two\nlines"]),
        "task create",
        "input.invalid",
        2,
    );
    refused(
        talita(
            &dir,
            c,
            &["task", "prioritize", "TSK01", "--priority", "now"],
        ),
        "task prioritize",
        "input.invalid",
        2,
    );
    refused(
        talita(
            &dir,
            c,
            &[
                "task",
                "describe",
                "TSK01",
                "--outcome",
                "@/nonexistent-file",
            ],
        ),
        "task describe",
        "input.invalid",
        2,
    );
    refused(
        talita(&dir, c, &["task", "describe", "TSK01"]),
        "task describe",
        "usage.invalid",
        2,
    );
    refused(
        talita(
            &dir,
            c,
            &["scope", "drop", "TSK01", "--in", "1", "--out", "1"],
        ),
        "scope drop",
        "usage.invalid",
        2,
    );

    // Rules.
    applied(
        talita(
            &dir,
            c,
            &[
                "criterion",
                "add",
                "TSK01",
                "--description",
                "d",
                "--verification",
                "v",
            ],
        ),
        "criterion add",
    );
    applied(
        talita(
            &dir,
            c,
            &[
                "step",
                "add",
                "TSK01",
                "--action",
                "a",
                "--done-when",
                "d",
                "--covers",
                "ACCEPT-01",
            ],
        ),
        "step add",
    );
    let e = refused(
        talita(&dir, c, &["criterion", "remove", "TSK01", "ACCEPT-01"]),
        "criterion remove",
        "criterion.covered",
        4,
    );
    assert!(e["error"]["remedy"].as_str().unwrap().contains("STP-01"));
    applied(
        talita(&dir, c, &["question", "ask", "TSK01", "--question", "q"]),
        "question ask",
    );
    applied(
        talita(
            &dir,
            c,
            &["question", "answer", "TSK01", "QST-01", "--answer", "a"],
        ),
        "question answer",
    );
    refused(
        talita(
            &dir,
            c,
            &["question", "answer", "TSK01", "QST-01", "--answer", "b"],
        ),
        "question answer",
        "question.resolved",
        4,
    );
    applied(
        talita(&dir, c, &["task", "depend", "TSK01", "--on", "TSK02"]),
        "task depend",
    );
    refused(
        talita(&dir, c, &["task", "depend", "TSK02", "--on", "TSK01"]),
        "task depend",
        "depends.cycle",
        4,
    );
    refused(
        talita(&dir, c, &["task", "depend", "TSK02", "--on", "TSK02"]),
        "task depend",
        "depends.cycle",
        4,
    );
    set(&dir, "TSK02", |t| {
        t["status"] = "approved".into();
        t["claim"] = serde_json::json!({"by": "runner-1", "at": "2026-11-23T00:00:00Z"});
    });
    refused(
        talita(&dir, c, &["task", "undepend", "TSK02", "--on", "TSK01"]),
        "task undepend",
        "status.wrong",
        4,
    );

    // Conflict.
    let revision = Store::for_project(&dir)
        .load("TSK01")
        .unwrap()
        .revision
        .to_string();
    let stale = (revision.parse::<u32>().unwrap() - 1).to_string();
    refused(
        talita(
            &dir,
            c,
            &[
                "--expect-revision",
                &stale,
                "note",
                "add",
                "TSK01",
                "--body",
                "b",
            ],
        ),
        "note add",
        "conflict.revision",
        6,
    );
    applied(
        talita(
            &dir,
            c,
            &[
                "--expect-revision",
                &revision,
                "note",
                "add",
                "TSK01",
                "--body",
                "b",
            ],
        ),
        "note add",
    );

    // Cancelled, then damaged.
    set(&dir, "TSK01", |t| {
        t["overlays"]["cancelled"] =
            serde_json::json!({"reason": "dropped", "by": "luiz", "at": "x"});
    });
    refused(
        talita(&dir, &HUMAN, &["note", "add", "TSK01", "--body", "b"]),
        "note add",
        "task.cancelled",
        4,
    );
    fs::write(file_of(&dir, "TSK01"), "{ not json").unwrap();
    refused(
        talita(&dir, c, &["note", "add", "TSK01", "--body", "b"]),
        "note add",
        "store.unreadable",
        7,
    );
}

#[test]
fn a_questions_answer_names_the_human_who_decided_it() {
    let (_scratch, dir) = project("question-human");
    let id = create(&dir, "Decide the config format");
    for question in ["TOML or JSON?", "One file or two?"] {
        applied(
            talita(
                &dir,
                &RUNNER,
                &["question", "ask", &id, "--question", question],
            ),
            "question ask",
        );
    }

    // No flag: the question names no human, and the file gains nothing.
    let bare = applied(
        talita(
            &dir,
            &CREATOR,
            &["question", "answer", &id, "QST-01", "--answer", "JSON"],
        ),
        "question answer",
    );
    assert!(bare["data"]["instructed_by"].is_null(), "{bare}");
    assert!(
        bare["data"]["question"].get("instructed_by").is_none(),
        "{bare}"
    );
    let text = fs::read_to_string(file_of(&dir, &id)).expect("the task file");
    assert!(!text.contains("instructed_by"), "{text}");

    // The flag: the question carries the human, and `task show` shows it.
    let named = applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "question",
                "answer",
                &id,
                "QST-02",
                "--answer",
                "One file",
                "--instructed-by",
                "hannah",
            ],
        ),
        "question answer",
    );
    assert_eq!(named["data"]["instructed_by"], "hannah", "{named}");
    assert_eq!(
        named["data"]["question"]["instructed_by"], "hannah",
        "{named}"
    );
    let shown = applied(talita(&dir, &[], &["task", "show", &id]), "task show");
    assert_eq!(
        shown["data"]["task"]["questions"][1]["instructed_by"], "hannah",
        "{shown}"
    );
    let task = Store::for_project(&dir).load(&id).expect("the task");
    assert_eq!(
        task.questions[1].instructed_by.as_deref(),
        Some("hannah"),
        "the file does not carry the name"
    );
    assert!(task.questions[0].instructed_by.is_none());

    // An empty flag is refused, and the question stays open.
    applied(
        talita(
            &dir,
            &RUNNER,
            &["question", "ask", &id, "--question", "And?"],
        ),
        "question ask",
    );
    refused(
        talita(
            &dir,
            &CREATOR,
            &[
                "question",
                "answer",
                &id,
                "QST-03",
                "--answer",
                "x",
                "--instructed-by",
                "",
            ],
        ),
        "question answer",
        "input.invalid",
        2,
    );
    assert!(
        Store::for_project(&dir)
            .load(&id)
            .expect("the task")
            .questions[2]
            .status
            == coding_crew_core::QuestionStatus::Open
    );
}

#[test]
fn criterion_add_warns_when_the_verification_is_not_a_command() {
    let (_scratch, dir) = project("criterion-warns");
    let id = create(&dir, "Warned");
    let added = applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "criterion",
                "add",
                &id,
                "--description",
                "both files parse",
                "--verification",
                "read both files",
            ],
        ),
        "criterion add",
    );
    // The criterion is still written: a warning never refuses.
    assert_eq!(added["data"]["criterion"]["id"], "ACCEPT-01", "{added}");
    let warning = &added["warnings"][0];
    assert_eq!(
        warning["code"], "criterion.verification_not_command",
        "{added}"
    );
    assert!(
        warning["message"].as_str().unwrap().contains("'read'"),
        "{added}"
    );
}

#[test]
fn criterion_revise_warns_on_a_path_verification() {
    let (_scratch, dir) = project("criterion-revise-warns");
    let id = create(&dir, "Revised");
    applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "criterion",
                "add",
                &id,
                "--description",
                "it holds",
                "--verification",
                "true",
            ],
        ),
        "criterion add",
    );
    let revised = applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "criterion",
                "revise",
                &id,
                "ACCEPT-01",
                "--verification",
                "./check.sh",
            ],
        ),
        "criterion revise",
    );
    let warning = &revised["warnings"][0];
    assert_eq!(
        warning["code"], "criterion.verification_not_command",
        "{revised}"
    );
    assert!(
        warning["message"].as_str().unwrap().contains("./check.sh"),
        "{revised}"
    );

    // A revise that leaves the verification alone says nothing about it.
    let described = applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "criterion",
                "revise",
                &id,
                "ACCEPT-01",
                "--description",
                "it holds, still",
            ],
        ),
        "criterion revise",
    );
    assert!(described.get("warnings").is_none(), "{described}");
}

#[test]
fn criterion_verification_on_an_executable_path_gets_no_warning() {
    use std::os::unix::fs::PermissionsExt;

    let (_scratch, dir) = project("criterion-executable");
    let id = create(&dir, "Executable");
    fs::create_dir_all(dir.join("scripts")).expect("scripts folder");
    let script = dir.join("scripts/check.sh");
    fs::write(&script, "#!/bin/sh\nexit 0\n").expect("script");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("executable");
    let added = applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "criterion",
                "add",
                &id,
                "--description",
                "holds",
                "--verification",
                "./scripts/check.sh",
            ],
        ),
        "criterion add",
    );
    assert!(added.get("warnings").is_none(), "{added}");

    // Without the execute bit `sh -c` exits 126: a warning.
    fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).expect("not executable");
    let revised = applied(
        talita(
            &dir,
            &CREATOR,
            &[
                "criterion",
                "revise",
                &id,
                "ACCEPT-01",
                "--verification",
                "./scripts/check.sh",
            ],
        ),
        "criterion revise",
    );
    assert_eq!(
        revised["warnings"][0]["code"], "criterion.verification_not_command",
        "{revised}"
    );
}

#[test]
fn criterion_verifications_that_are_commands_get_no_warning() {
    let (_scratch, dir) = project("criterion-silent");
    let id = create(&dir, "Silent");
    for (n, verification) in [
        "make check",
        "grep -q x file",
        "test -f x",
        "[ -f x ]",
        "! grep -q x file",
        "(cd crates && make check)",
        "NO_COLOR=1 make check",
    ]
    .into_iter()
    .enumerate()
    {
        let added = applied(
            talita(
                &dir,
                &CREATOR,
                &[
                    "criterion",
                    "add",
                    &id,
                    "--description",
                    "holds",
                    "--verification",
                    verification,
                ],
            ),
            "criterion add",
        );
        assert_eq!(
            added["data"]["criterion"]["id"],
            format!("ACCEPT-{:02}", n + 1),
            "{added}"
        );
        assert!(added.get("warnings").is_none(), "{verification}: {added}");
    }
}

/// A-F8: a timeout no deadline holds is a refused input, not a panic in the
/// wait. Before the fix the started run panicked here (exit 101, no envelope).
#[test]
fn timeout_overflow_is_input_invalid() {
    let (_scratch, dir) = project("timeout-overflow");
    let c = &CREATOR;
    let id = create(&dir, "Slow");
    applied(
        talita(&dir, c, &["task", "describe", &id, "--outcome", "it runs"]),
        "task describe",
    );
    applied(
        talita(&dir, c, &["scope", "exclude", &id, "--item", "not this"]),
        "scope exclude",
    );
    applied(
        talita(
            &dir,
            c,
            &[
                "criterion",
                "add",
                &id,
                "--description",
                "it runs",
                "--verification",
                "true",
            ],
        ),
        "criterion add",
    );
    applied(talita(&dir, c, &["task", "groom", &id]), "task groom");
    applied(
        talita(
            &dir,
            c,
            &[
                "step",
                "add",
                &id,
                "--action",
                "run it",
                "--done-when",
                "it ran",
                "--covers",
                "ACCEPT-01",
            ],
        ),
        "step add",
    );
    applied(
        talita(
            &dir,
            c,
            &["task", "approve", &id, "--instructed-by", "luiz"],
        ),
        "task approve",
    );
    applied(talita(&dir, &RUNNER, &["claim", "take", &id]), "claim take");
    applied(talita(&dir, &RUNNER, &["task", "start", &id]), "task start");

    let envelope = refused(
        talita(
            &dir,
            &RUNNER,
            &[
                "evidence",
                "run",
                &id,
                "ACCEPT-01",
                "--timeout",
                "200000000000000d",
            ],
        ),
        "evidence run",
        "input.invalid",
        2,
    );
    assert!(envelope["error"]["remedy"].is_string(), "{envelope}");
    let shown = applied(talita(&dir, &[], &["task", "show", &id]), "task show");
    assert_eq!(
        shown["data"]["task"]["acceptance_criteria"][0]["evidence"],
        json!([]),
        "a refused input records no evidence"
    );
}

/// A-F11: `project init` writes no task and no journal, so it needs no
/// identity (ADR 0015) and a bad role does not refuse it.
#[test]
fn project_init_ignores_a_bad_identity() {
    let scratch = tempfile::Builder::new()
        .prefix("talita-content-init-")
        .tempdir()
        .expect("scratch dir");
    let dir = fs::canonicalize(scratch.path()).expect("canonical scratch dir");
    let envelope = applied(
        talita(&dir, &[("TALITA_ROLE", "bogus")], &["project", "init"]),
        "project init",
    );
    assert_eq!(
        envelope["data"]["project"].as_str(),
        dir.to_str(),
        "{envelope}"
    );
}

/// A-F10: `--project` stays the path it was given, so a non-UTF-8 root is the
/// project answered for, not the current directory's.
#[cfg(unix)]
#[test]
fn non_utf8_project_is_kept_as_a_path() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let (scratch, dir) = project("non-utf8");
    let elsewhere = scratch.path().join("elsewhere");
    fs::create_dir(&elsewhere).expect("the elsewhere dir");
    applied(
        talita(&elsewhere, &CREATOR, &["project", "init"]),
        "project init",
    );
    create(&elsewhere, "Elsewhere");

    // A `--project` a `Path::to_str` cannot hold: only the bytes name it.
    let outside = scratch
        .path()
        .join(OsString::from_vec(b"outside-\xFF".to_vec()));
    std::os::unix::fs::symlink(&elsewhere, &outside).expect("the non-UTF-8 link");

    let shown = applied(
        talita_os(
            &dir,
            &CREATOR,
            &[
                OsStr::new("--project"),
                outside.as_os_str(),
                OsStr::new("task"),
                OsStr::new("show"),
                OsStr::new("TSK01"),
            ],
        ),
        "task show",
    );
    assert_eq!(shown["data"]["task"]["title"], "Elsewhere", "{shown}");
}

/// A-F10/FIND-02: `TALITA_PROJECT` keeps the bytes it was given too, so a
/// non-UTF-8 one is the project answered for, not the current directory's.
#[cfg(unix)]
#[test]
fn non_utf8_env_project_is_kept_as_a_path() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let (scratch, dir) = project("non-utf8-env");
    let elsewhere = scratch.path().join("elsewhere");
    fs::create_dir(&elsewhere).expect("the elsewhere dir");
    applied(
        talita(&elsewhere, &CREATOR, &["project", "init"]),
        "project init",
    );
    create(&elsewhere, "Elsewhere");

    let outside = scratch
        .path()
        .join(OsString::from_vec(b"outside-\xFF".to_vec()));
    std::os::unix::fs::symlink(&elsewhere, &outside).expect("the non-UTF-8 link");

    // From the other project, with no flag: the env names the link's project.
    let shown = applied(
        talita_env_os(
            &dir,
            &[("TALITA_PROJECT", outside.as_os_str())],
            &[OsStr::new("task"), OsStr::new("show"), OsStr::new("TSK01")],
        ),
        "task show",
    );
    assert_eq!(shown["data"]["task"]["title"], "Elsewhere", "{shown}");
}
/// reaches `project init` and `project show`, which print it. The printed paths
/// are display strings, so `serde_json` never refuses a `PathBuf`: an envelope,
/// not a panic.
#[cfg(unix)]
#[test]
fn non_utf8_root_prints_on_project_init_and_show() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let (scratch, _dir) = project("non-utf8-output");
    let root = scratch
        .path()
        .join(OsString::from_vec(b"root-\xFF".to_vec()));
    fs::create_dir(&root).expect("the non-UTF-8 root");
    let printed = root.to_string_lossy().into_owned();

    let inited = applied(
        talita_os(
            scratch.path(),
            &CREATOR,
            &[
                OsStr::new("--project"),
                root.as_os_str(),
                OsStr::new("project"),
                OsStr::new("init"),
            ],
        ),
        "project init",
    );
    assert_eq!(inited["data"]["project"].as_str(), Some(printed.as_str()));
    let data = root.join("coding-crew").to_string_lossy().into_owned();
    assert_eq!(inited["data"]["data"].as_str(), Some(data.as_str()));
    assert!(
        root.join("coding-crew/work").is_dir(),
        "init wrote the work"
    );

    let shown = applied(
        talita_os(
            scratch.path(),
            &CREATOR,
            &[
                OsStr::new("--project"),
                root.as_os_str(),
                OsStr::new("project"),
                OsStr::new("show"),
            ],
        ),
        "project show",
    );
    assert_eq!(shown["data"]["project"].as_str(), Some(printed.as_str()));
    assert_eq!(shown["data"]["data"].as_str(), Some(data.as_str()));
    assert!(shown["data"]["work"].is_string(), "{shown}");
    assert!(shown["data"]["journal"]["path"].is_string(), "{shown}");
    assert!(shown["data"]["runtime"]["path"].is_string(), "{shown}");
    assert_eq!(shown["data"]["tasks"]["total"], 0, "{shown}");
}

/// A-F19: a value starting with `@@` is the literal text after it, so no text
/// flag becomes a file it did not mean.
#[test]
fn double_at_escapes_a_literal_at() {
    let (_scratch, dir) = project("double-at");
    let c = &CREATOR;
    fs::write(dir.join("TODO.md"), "the file's text\n").expect("the TODO file");
    let title_of = |id: &str| -> String {
        let text = fs::read_to_string(file_of(&dir, id)).expect("the task file");
        let task: Value = serde_json::from_str(&text).expect("task JSON");
        task["title"].as_str().unwrap_or_default().to_string()
    };

    let escaped = applied(
        talita(&dir, c, &["task", "create", "--title", "@@TODO.md"]),
        "task create",
    );
    let id = escaped["data"]["id"].as_str().expect("an id").to_string();
    assert_eq!(title_of(&id), "@TODO.md", "the file must not be read");

    let looked = applied(
        talita(&dir, c, &["task", "create", "--title", "@@builder-2 look"]),
        "task create",
    );
    let id = looked["data"]["id"].as_str().expect("an id").to_string();
    assert_eq!(title_of(&id), "@builder-2 look");

    let at_file = format!("@{}", dir.join("TODO.md").display());
    let read = applied(
        talita(&dir, c, &["task", "create", "--title", &at_file]),
        "task create",
    );
    let id = read["data"]["id"].as_str().expect("an id").to_string();
    assert_eq!(title_of(&id), "the file's text");
}
