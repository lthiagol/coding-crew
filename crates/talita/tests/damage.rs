//! Damaged files and their repair: every `store.unreadable` refusal names a
//! remedy, the test runs it, and the next write succeeds.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use coding_crew_core::Store;
use serde_json::{Value, json};

const ENVS: [&str; 7] = [
    "TALITA_PROJECT",
    "TALITA_ACTOR",
    "TALITA_ROLE",
    "TALITA_SESSION",
    "TALITA_NOW",
    "TALITA_LOCK_WAIT",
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

const ORCH: [(&str, &str); 3] = [
    ("TALITA_ACTOR", "orchestrator-1"),
    ("TALITA_ROLE", "orchestrator"),
    (
        "TALITA_SESSION",
        "ses-orchestrator-orchestrator-1-tk2ufc5wz7ea",
    ),
];

const HUMAN: [(&str, &str); 2] = [("TALITA_ACTOR", "luiz"), ("TALITA_ROLE", "human")];

/// A fresh scratch project for one test.
fn project(name: &str) -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::Builder::new()
        .prefix(&format!("talita-damage-{name}-"))
        .tempdir()
        .expect("scratch dir");
    let dir = fs::canonicalize(scratch.path()).expect("canonical scratch dir");
    applied(talita(&dir, &CREATOR, &["project", "init"]), "project init");
    (scratch, dir)
}

fn talita(cwd: &Path, env: &[(&str, &str)], args: &[&str]) -> (Value, i32) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_talita"));
    command.current_dir(cwd).args(args).stdin(Stdio::null());
    for name in ENVS {
        command.env_remove(name);
    }
    command.envs(env.iter().copied());
    let output = command.output().expect("talita runs");
    let stdout = String::from_utf8(output.stdout).expect("utf-8");
    assert!(output.stderr.is_empty(), "{args:?}: stderr");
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

fn remedy(envelope: &Value) -> String {
    envelope["error"]["remedy"]
        .as_str()
        .unwrap_or_else(|| panic!("a remedy: {envelope}"))
        .to_string()
}

fn store(dir: &Path) -> Store {
    Store::for_project(dir)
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

/// A draft task's write that touches the task, the journal and the record.
fn describe(dir: &Path, id: &str) -> (Value, i32) {
    talita(
        dir,
        &CREATOR,
        &["task", "describe", id, "--outcome", "it works"],
    )
}

/// `draft` → `approved`, depending on `on`.
fn ready(dir: &Path, title: &str, on: &str) -> String {
    let id = create(dir, title);
    let steps: [&[&str]; 7] = [
        &["task", "describe", &id, "--outcome", "it works"],
        &["task", "depend", &id, "--on", on],
        &["scope", "exclude", &id, "--item", "not this"],
        &[
            "criterion",
            "add",
            &id,
            "--description",
            "it works",
            "--verification",
            "true",
        ],
        &["task", "groom", &id],
        &[
            "step",
            "add",
            &id,
            "--action",
            "do the work",
            "--done-when",
            "the work is done",
            "--covers",
            "ACCEPT-01",
        ],
        &["task", "approve", &id],
    ];
    for args in steps {
        let (envelope, status) = talita(dir, &CREATOR, args);
        assert_eq!(status, 0, "{args:?}: {envelope}");
    }
    id
}

/// The files beside `name` in `coding-crew/` whose names start with it.
fn moved_aside(dir: &Path, name: &str) -> Vec<PathBuf> {
    let prefix = format!("{name}.bad-");
    fs::read_dir(dir.join("coding-crew"))
        .expect("the data folder")
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix))
        })
        .collect()
}

/// `project check`'s unreadable entry for `file`.
fn checked(dir: &Path, file: &str) -> Value {
    let check = applied(talita(dir, &[], &["project", "check"]), "project check");
    assert_eq!(check["data"]["clean"], false, "{check}");
    check["data"]["unreadable"]
        .as_array()
        .expect("unreadable")
        .iter()
        .find(|entry| entry["file"] == file)
        .unwrap_or_else(|| panic!("{file} is reported: {check}"))
        .clone()
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?}");
}

/// Run a remedy as the caller would, in the project.
fn run_remedy(dir: &Path, remedy: &str) {
    let status = Command::new("sh")
        .current_dir(dir)
        .args(["-c", remedy])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("sh runs");
    assert!(status.success(), "{remedy}");
}

#[test]
fn an_unparseable_runtime_is_rebuilt_and_the_next_write_succeeds() {
    let (_scratch, dir) = project("runtime");
    let id = create(&dir, "Runs");
    applied(
        talita(&dir, &ORCH, &["run", "start", "--task", &id]),
        "run start",
    );
    let runtime = store(&dir).runtime_path();
    fs::write(&runtime, "{ not a record").expect("break the record");

    let refusal = refused(describe(&dir, &id), "task describe", "store.unreadable", 7);
    assert_eq!(remedy(&refusal), "talita run refresh --rebuild");
    assert_eq!(
        checked(&dir, "runtime.json")["remedy"],
        "talita run refresh --rebuild"
    );

    // Without --rebuild the record is still refused, naming the same remedy.
    let plain = refused(
        talita(&dir, &ORCH, &["run", "refresh"]),
        "run refresh",
        "store.unreadable",
        7,
    );
    assert_eq!(remedy(&plain), "talita run refresh --rebuild");
    // Another agent role may not rebuild; the human may.
    refused(
        talita(&dir, &RUNNER, &["run", "refresh", "--rebuild"]),
        "run refresh",
        "role.wrong",
        5,
    );
    let rebuilt = applied(
        talita(&dir, &HUMAN, &["run", "refresh", "--rebuild"]),
        "run refresh",
    );
    let record = &rebuilt["data"]["runtime"];
    assert_eq!(record["stamp"], json!({ "runs": false, "why": "rebuilt" }));
    assert_eq!(record["crew"], json!([]));
    assert_eq!(record["queue"], json!([]));

    // The broken record stays for the human, byte for byte.
    let aside = moved_aside(&dir, "runtime.json");
    assert_eq!(aside.len(), 1, "{aside:?}");
    assert_eq!(
        fs::read_to_string(&aside[0]).unwrap(),
        "{ not a record",
        "nothing is deleted"
    );
    assert_eq!(
        rebuilt["data"]["moved_aside"],
        aside[0].file_name().unwrap().to_str().unwrap()
    );

    let wrote = applied(describe(&dir, &id), "task describe");
    assert!(
        wrote["wrote"]
            .as_array()
            .unwrap()
            .contains(&json!("runtime.json")),
        "{wrote}"
    );
}

#[test]
fn a_journal_with_an_unknown_kind_and_a_garbage_line_is_repaired() {
    let (_scratch, dir) = project("journal");
    let id = create(&dir, "Journaled");
    create(&dir, "Also journaled");
    let path = store(&dir).activity_path();
    let journal: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let events = journal["events"].as_array().unwrap();
    assert_eq!(events.len(), 2);
    let unknown =
        json!({"at": "2026-11-29T10:00:00Z", "kind": "teleported", "task": id, "by": "human"});
    let broken = format!(
        "{{\n  \"events\": [\n    {},\n    {unknown},\nthis line is not json\n    {}\n  ]\n}}\n",
        events[0], events[1]
    );
    fs::write(&path, &broken).expect("break the journal");

    let refusal = refused(describe(&dir, &id), "task describe", "store.unreadable", 7);
    assert_eq!(remedy(&refusal), "talita journal repair");
    assert_eq!(
        checked(&dir, "activity.json")["remedy"],
        "talita journal repair"
    );

    refused(
        talita(&dir, &RUNNER, &["journal", "repair"]),
        "journal repair",
        "role.wrong",
        5,
    );
    let repaired = applied(
        talita(&dir, &ORCH, &["journal", "repair"]),
        "journal repair",
    );
    assert_eq!(repaired["data"]["kept"], 3, "{repaired}");
    assert_eq!(repaired["data"]["moved"], 1, "{repaired}");

    let aside = moved_aside(&dir, "activity.json");
    assert_eq!(aside.len(), 1, "{aside:?}");
    let bad: Value = serde_json::from_str(&fs::read_to_string(&aside[0]).unwrap()).unwrap();
    assert_eq!(bad["events"], json!([]), "{bad}");
    assert_eq!(bad["fragments"], json!(["this line is not json"]), "{bad}");
    assert_eq!(bad["original"], broken, "the whole file is kept");

    applied(describe(&dir, &id), "task describe");
    let written: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(written["events"][1], unknown, "{written}");
    let shown = applied(talita(&dir, &[], &["journal", "show"]), "journal show");
    assert_eq!(shown["data"]["unreadable"], 0, "{shown}");
    let kinds: Vec<&str> = shown["data"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["created", "created"]);
}

#[test]
fn repair_keeps_an_event_of_an_unknown_kind() {
    let (_scratch, dir) = project("unknown-kind");
    let id = create(&dir, "Journaled");
    let path = store(&dir).activity_path();
    let mut journal: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let unknown = json!({
        "at": "2026-11-29T10:00:00Z",
        "kind": "teleported",
        "task": id,
        "by": "human",
        "context": "from a newer talita",
    });
    journal["events"]
        .as_array_mut()
        .unwrap()
        .insert(0, unknown.clone());
    fs::write(&path, journal.to_string()).unwrap();

    // The reader skips the unknown kind without counting it unreadable.
    let shown = applied(talita(&dir, &[], &["journal", "show"]), "journal show");
    assert_eq!(shown["data"]["unreadable"], 0, "{shown}");
    let kinds: Vec<&str> = shown["data"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["created"], "{shown}");

    // A later write keeps it in place, unchanged.
    create(&dir, "Also journaled");
    let written: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(written["events"][0], unknown, "{written}");
    let kinds: Vec<&str> = written["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["teleported", "created", "created"]);

    // Repair leaves it in place and writes nothing for a clean journal.
    let repaired = applied(
        talita(&dir, &HUMAN, &["journal", "repair"]),
        "journal repair",
    );
    assert_eq!(repaired["data"]["kept"], 3, "{repaired}");
    assert_eq!(repaired["data"]["moved"], 0, "{repaired}");
    assert_eq!(repaired["wrote"], json!([]), "{repaired}");
    assert!(moved_aside(&dir, "activity.json").is_empty());
    let after: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(after, written, "repair rewrote a clean journal");
}

#[test]
fn repair_moves_aside_an_unknown_kind_it_cannot_carry_unchanged() {
    let (_scratch, dir) = project("hostile-kind");
    let path = store(&dir).activity_path();
    let hostile = r#"{"events": [
      {"kind":"future_x","seq":12345678901234567890123,"dup":1,"dup":2}
    ]}"#;
    fs::write(&path, hostile).expect("a hostile journal");

    let shown = applied(talita(&dir, &[], &["journal", "show"]), "journal show");
    assert_eq!(shown["data"]["unreadable"], 1, "{shown}");
    assert_eq!(shown["data"]["events"], json!([]), "{shown}");

    let refusal = refused(
        talita(&dir, &CREATOR, &["task", "create", "--title", "Blocked"]),
        "task create",
        "store.unreadable",
        7,
    );
    assert_eq!(remedy(&refusal), "talita journal repair");
    assert_eq!(fs::read_to_string(&path).unwrap(), hostile);

    let repaired = applied(
        talita(&dir, &HUMAN, &["journal", "repair"]),
        "journal repair",
    );
    assert_eq!(repaired["data"]["moved"], 1, "{repaired}");
    let aside = moved_aside(&dir, "activity.json");
    let bad: Value = serde_json::from_str(&fs::read_to_string(&aside[0]).unwrap()).unwrap();
    assert_eq!(bad["original"], hostile, "the whole file is kept");
    create(&dir, "After repair");
}

#[test]
fn journal_repair_help_says_unknown_kinds_stay_in_place() {
    let mut command = Command::new(env!("CARGO_BIN_EXE_talita"));
    command
        .args(["journal", "repair", "--help"])
        .stdin(Stdio::null());
    for name in ENVS {
        command.env_remove(name);
    }
    let output = command.output().expect("talita runs");
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("utf-8");
    assert!(stdout.contains("malformed events"), "{stdout}");
    assert!(stdout.contains("non-JSON fragments"), "{stdout}");
    assert!(stdout.contains("activity.json.bad-<stamp>"), "{stdout}");
    assert!(stdout.contains("unknown kind stay in place"), "{stdout}");
}

#[test]
fn a_corrupt_dependency_is_refused_by_name_until_restored_from_git() {
    let (_scratch, dir) = project("dependency");
    let dependency = create(&dir, "Dependency");
    let id = ready(&dir, "Dependent", &dependency);
    let file = store(&dir).load(&dependency).unwrap();
    let path = store(&dir).task_path(&file);
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "coding-crew"]);
    git(&dir, &["commit", "-q", "-m", "tasks"]);
    let good = fs::read(&path).unwrap();
    fs::write(&path, "{ broken").expect("break the dependency");

    // No run is active, so the dependency gate is what reads the file.

    let take = refused(
        talita(&dir, &RUNNER, &["claim", "take", &id]),
        "claim take",
        "store.unreadable",
        7,
    );
    let message = take["error"]["message"].as_str().unwrap();
    assert!(message.contains(&name), "{take}");
    let restore = remedy(&take);
    assert_eq!(restore, format!("git checkout -- {}", path.display()));
    let start = refused(
        talita(&dir, &RUNNER, &["task", "start", &id]),
        "task start",
        "store.unreadable",
        7,
    );
    assert_eq!(remedy(&start), restore);
    // The record's `claimable` reads the dependency too.
    fs::write(&path, &good).unwrap();
    applied(
        talita(&dir, &ORCH, &["run", "start", "--task", &id]),
        "run start",
    );
    fs::write(&path, "{ broken").expect("break the dependency");
    let record = refused(
        talita(&dir, &ORCH, &["run", "refresh"]),
        "run refresh",
        "store.unreadable",
        7,
    );
    assert_eq!(remedy(&record), restore);

    let listed = applied(talita(&dir, &[], &["task", "list"]), "task list");
    assert_eq!(listed["data"]["tasks"].as_array().unwrap().len(), 1);
    let unreadable = &listed["data"]["unreadable"];
    assert_eq!(unreadable[0]["id"], dependency.as_str(), "{listed}");
    assert_eq!(unreadable[0]["file"], format!("work/{name}"));
    assert_eq!(unreadable[0]["remedy"], restore.as_str());
    assert_eq!(
        checked(&dir, &format!("work/{name}"))["remedy"],
        restore.as_str()
    );

    run_remedy(&dir, &restore);

    // The damage is gone: the take meets the ordinary dependency gate, and
    // the restored task takes a write.
    refused(
        talita(&dir, &RUNNER, &["claim", "take", &id]),
        "claim take",
        "claim.not_claimable",
        4,
    );
    applied(talita(&dir, &ORCH, &["run", "refresh"]), "run refresh");
    applied(describe(&dir, &dependency), "task describe");
    let listed = applied(talita(&dir, &[], &["task", "list"]), "task list");
    assert_eq!(listed["data"]["unreadable"], json!([]));
}

#[test]
fn a_depend_through_a_corrupt_task_is_refused_by_name() {
    let (_scratch, dir) = project("depend");
    let first = create(&dir, "First");
    let second = create(&dir, "Second");
    let third = create(&dir, "Third");
    for (id, on) in [(&first, &second), (&second, &third)] {
        applied(
            talita(&dir, &CREATOR, &["task", "depend", id, "--on", on]),
            "task depend",
        );
    }
    let path = store(&dir).task_path(&store(&dir).load(&second).unwrap());
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    let good = fs::read(&path).unwrap();
    fs::write(&path, "{ broken").unwrap();

    // `first` reaches `second`, whose edges cannot be read.
    let refusal = refused(
        talita(&dir, &CREATOR, &["task", "depend", &third, "--on", &first]),
        "task depend",
        "store.unreadable",
        7,
    );
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains(&name),
        "{refusal}"
    );
    assert_eq!(
        remedy(&refusal),
        format!("git checkout -- {}", path.display())
    );
    assert!(
        !store(&dir)
            .load(&third)
            .unwrap()
            .depends_on
            .contains(&first)
    );

    fs::write(&path, good).unwrap();
    refused(
        talita(&dir, &CREATOR, &["task", "depend", &third, "--on", &first]),
        "task depend",
        "depends.cycle",
        4,
    );
}

#[test]
fn a_task_file_that_is_not_utf8_is_refused_by_name() {
    let (_scratch, dir) = project("utf8");
    let id = create(&dir, "Bytes");
    let path = store(&dir).task_path(&store(&dir).load(&id).unwrap());
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    fs::write(&path, b"{\"id\":\"TSK01\"\xff\xfe").unwrap();
    let restore = format!("git checkout -- {}", path.display());

    let shown = refused(
        talita(&dir, &[], &["task", "show", &id]),
        "task show",
        "store.unreadable",
        7,
    );
    assert!(
        shown["error"]["message"].as_str().unwrap().contains(&name),
        "{shown}"
    );
    assert_eq!(remedy(&shown), restore);
    assert_eq!(
        checked(&dir, &format!("work/{name}"))["remedy"],
        restore.as_str()
    );
}

#[test]
fn a_corrupt_item_is_refused_by_name_until_restored_from_git() {
    let (_scratch, dir) = project("item");
    let id = applied(
        talita(
            &dir,
            &CREATOR,
            &["item", "create", "--kind", "idea", "--title", "Spare"],
        ),
        "item create",
    )["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "coding-crew"]);
    git(&dir, &["commit", "-q", "-m", "items"]);
    let path = fs::read_dir(dir.join("coding-crew/work"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&id))
        })
        .expect("the item file");
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    fs::write(&path, "{ broken").unwrap();

    let shown = refused(
        talita(&dir, &[], &["item", "show", &id]),
        "item show",
        "store.unreadable",
        7,
    );
    assert!(
        shown["error"]["message"].as_str().unwrap().contains(&name),
        "{shown}"
    );
    let restore = remedy(&shown);
    assert_eq!(restore, format!("git checkout -- {}", path.display()));

    run_remedy(&dir, &restore);
    applied(talita(&dir, &[], &["item", "show", &id]), "item show");
}

#[test]
fn a_held_lock_names_its_remedy() {
    let (_scratch, dir) = project("lock");
    let held = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(store(&dir).lock_path())
        .expect("the lock file");
    held.try_lock().expect("the test holds the lock");
    let mut env = CREATOR.to_vec();
    env.push(("TALITA_LOCK_WAIT", "200ms"));
    let refusal = refused(
        talita(&dir, &env, &["task", "create", "--title", "Blocked"]),
        "task create",
        "conflict.lock",
        6,
    );
    assert_eq!(remedy(&refusal), "retry the same call");

    drop(held);
    applied(
        talita(&dir, &env, &["task", "create", "--title", "Blocked"]),
        "task create",
    );
}

#[test]
fn an_old_role_word_on_the_command_line_is_refused_with_the_new_one() {
    let (_scratch, dir) = project("old-flag");
    for (old, new) in [("runner", "builder"), ("creator", "planner")] {
        let (envelope, status) = talita(
            &dir,
            &[("TALITA_ACTOR", "a")],
            &["session", "new", "--role", old],
        );
        assert_ne!(status, 0, "{envelope}");
        assert_eq!(envelope["error"]["code"], "input.invalid", "{envelope}");
        assert_eq!(remedy(&envelope), format!("--role {new}"));
    }
}

#[test]
fn project_migrate_renames_the_stored_role_words_and_the_config_order() {
    let (scratch, dir) = project("migrate");
    let id = create(&dir, "Migrated");
    applied(describe(&dir, &id), "task describe");
    let path = fs::read_dir(store(&dir).root())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().contains(&id))
        .expect("the task file");
    let new = fs::read_to_string(&path).unwrap();
    assert!(new.contains(r#""role": "planner""#), "{new}");
    let old = new.replace(r#""role": "planner""#, r#""role": "creator""#);
    fs::write(&path, &old).unwrap();
    let journal = fs::read_to_string(store(&dir).activity_path()).unwrap();

    let refusal = refused(describe(&dir, &id), "task describe", "store.unreadable", 7);
    assert_eq!(remedy(&refusal), "talita project migrate");
    let listed = applied(talita(&dir, &[], &["task", "list"]), "task list");
    let unreadable = &listed["data"]["unreadable"];
    assert_eq!(unreadable[0]["id"], id.as_str(), "{listed}");
    assert_eq!(
        unreadable[0]["remedy"], "talita project migrate",
        "{listed}"
    );

    let home = scratch.path().join("home");
    let config_dir = home.join(".config/coding-crew");
    fs::create_dir_all(&config_dir).unwrap();
    let config = config_dir.join("config.toml");
    let text = "round_limit = 5\n\n[agents.orchestrator]\nharness = \"claude\"\nmodel = \"claude-opus-5-5\"\n\n# grooming\n[[order]]\nstep = \"groom\"\nrole = \"creator\" # the human's session\ngates = []\n";
    fs::write(&config, text).unwrap();
    let home_env = home.to_str().unwrap();
    let as_human = [HUMAN[0], HUMAN[1], ("HOME", home_env)];

    let runner = [RUNNER[0], RUNNER[1], RUNNER[2], ("HOME", home_env)];
    refused(
        talita(&dir, &runner, &["project", "migrate"]),
        "project migrate",
        "role.wrong",
        5,
    );

    let migrated = applied(
        talita(&dir, &as_human, &["project", "migrate"]),
        "project migrate",
    );
    assert_eq!(
        migrated["data"]["migrated"],
        json!({"files": 1, "roles": 1}),
        "{migrated}"
    );
    assert_eq!(migrated["data"]["config"]["roles"], 1, "{migrated}");
    // Only the role field changed: actor ids, sessions and the journal stay.
    assert_eq!(fs::read_to_string(&path).unwrap(), new);
    assert_eq!(
        fs::read_to_string(store(&dir).activity_path()).unwrap(),
        journal
    );
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        text.replace("\"creator\" #", "\"planner\" #")
    );

    let again = applied(
        talita(&dir, &as_human, &["project", "migrate"]),
        "project migrate",
    );
    assert_eq!(
        again["data"]["migrated"],
        json!({"files": 0, "roles": 0}),
        "{again}"
    );
    assert_eq!(again["data"]["config"]["roles"], 0, "{again}");
    assert_eq!(again["wrote"], json!([]));

    applied(describe(&dir, &id), "task describe");
}
