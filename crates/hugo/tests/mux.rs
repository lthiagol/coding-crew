//! `hugo mux check`, `hugo mux tab open`, `hugo mux agent start`,
//! `hugo mux agent list`, `hugo mux agent get <name>`,
//! `hugo mux agent prompt <name> <text>` and `hugo mux tab close <tab>` through
//! the real binary, against a fake herdr or a fake rex on PATH.
//!
//! The verbs read no configuration and no runtime record: they answer in
//! talita's envelope and exit, so nothing of the machine's is touched.

#[path = "support/fake_herdr.rs"]
mod fake_herdr;
#[path = "support/fake_rex.rs"]
mod fake_rex;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

/// herdr's answer to `agent get builder`: a working agent whose harness
/// reported its own session id.
const BUILDER: &str = r#"{"result":{"agent":{"name":"builder","agent_status":"working","pane_id":"w1:p9","agent_session":{"agent":"opencode","kind":"id","source":"herdr:opencode","value":"ses_1"}}},"type":"agent_info"}"#;
/// herdr's answer to `tab create`: the tab, and its root pane.
const TAB: &str = r#"{"result":{"tab":{"tab_id":"w1:t3"},"root_pane":{"pane_id":"w1:p9"}}}"#;
/// herdr's answer to `tab create` that names no pane.
const TAB_WITHOUT_PANE: &str = r#"{"result":{"tab":{"tab_id":"w1:t3"}}}"#;
/// herdr's answer to `pane get`: the pane, and the tab that holds it.
const PANE: &str = r#"{"result":{"pane":{"pane_id":"w1:p2","tab_id":"w1:t1"}},"type":"pane_info"}"#;
/// herdr's refusal of `agent get builder`: no agent has that name.
const NOT_FOUND: &str = r#"{"error":{"code":"agent_not_found","message":"agent target builder not found"},"id":"cli:agent:get"}"#;
/// herdr's answer to `agent get builder`: an agent that took no prompt.
const IDLE: &str =
    r#"{"result":{"agent":{"name":"builder","agent_status":"idle","pane_id":"w1:p9"}}}"#;
/// herdr's answer to `agent get builder`: an agent waiting on a dialog.
const BLOCKED_AGENT: &str =
    r#"{"result":{"agent":{"name":"builder","agent_status":"blocked","pane_id":"w1:p9"}}}"#;
/// herdr's refusal of `agent prompt`: the agent was seen neither working nor
/// blocked within herdr's own wait.
const STALLED: &str =
    r#"{"error":{"code":"agent_prompt_stalled","message":"no activity"},"id":"cli:agent:prompt"}"#;
/// herdr's refusal of `agent prompt` to an agent already blocked: the prompt
/// is rejected before any input is sent.
const BLOCKED: &str =
    r#"{"error":{"code":"agent_blocked","message":"busy"},"id":"cli:agent:prompt"}"#;
/// The workspace herdr opens a tab in: `tab create` is refused without it.
const WORKSPACE: &[(&str, &str)] = &[("HERDR_WORKSPACE_ID", "w1")];
/// A rex `target.resolve` answer that pins the label to one block.
const PINNED: &str = r#"{"results":[{"query":"builder","status":"resolved","target":{"kind":"block","session_id":"session:1","window_id":"window:3","block_id":"block:9","label":"builder","where":"window 1"}}]}"#;
/// A rex `program_status` answer: the pane's program reported itself working.
const REPORTED_WORKING: &str =
    r#"{"records":[{"state":"working","updated_at":"2026-12-10T10:00:00Z"}]}"#;
/// A rex `program_status` answer: the pane's program waits at its prompt.
const REPORTED_IDLE: &str = r#"{"records":[{"state":"idle","updated_at":"2026-12-10T10:00:00Z"}]}"#;
/// A rex `capture` of opencode at its prompt, its turn done; a footer below
/// the box shows a background shell still running.
const OPENCODE_AT_PROMPT: &str = "  done.\n   ┃  Ask anything…\n   ┃\n   ┃  Reviewer auto · M4 Builder MiniMax\n   ╹▀▀▀▀\n                     ↓ 1 shell  ctrl+p commands\n";
/// A rex `program_resume_records` answer for an opencode pane.
const OPENCODE_RECORDS: &str = r#"{"records":[{"owner":{"pid":9,"name":"opencode"},"program":"opencode","command":["opencode","--standalone"]}]}"#;
/// A rex `capture` of opencode mid-turn: `esc interrupt` under the box.
const OPENCODE_WORKING: &str = "   ┃  Ask anything…\n   ┃\n   ┃  Reviewer auto · M4 Builder MiniMax\n   ╹▀▀▀▀\n   ⬝⬝■■  esc interrupt   ↓ 1 shell  ctrl+p commands\n";
/// A rex `program_resume_records` answer: claude's chosen record, its native
/// id after `--resume`.
const CLAUDE_RESUMED: &str = r#"{"records":[{"owner":{"pid":9,"name":"claude"},"program":"claude","reported_at":"2026-12-10T10:00:00Z","command":["claude","--resume","575a886c-72d5-4f52-9a29-393f3089886e","--model","claude-sonnet-5-5"],"chosen":true}]}"#;

/// A scratch home, and the folder the call runs in: the verbs read neither,
/// so the test touches nothing of the machine's.
fn scratch(name: &str) -> (tempfile::TempDir, PathBuf) {
    let guard = tempfile::Builder::new()
        .prefix(&format!("hugo-mux-{name}-"))
        .tempdir()
        .expect("a scratch folder");
    let dir = guard.path().to_path_buf();
    (guard, dir)
}

/// `hugo <args>` with `path` first on PATH and no mux in the environment,
/// unless `mux` names one through HUGO_MUX; `env` is set beside it.
fn run_with(
    path: OsString,
    home: &Path,
    mux: Option<&str>,
    env: &[(&str, &str)],
    args: &[&str],
) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hugo"));
    command
        .current_dir(home)
        .args(args)
        .env("HOME", home)
        .env("PATH", path);
    for name in [
        "HUGO_MUX",
        "HERDR_ENV",
        "HERDR_PANE_ID",
        "HERDR_WORKSPACE_ID",
        "REX_BLOCK",
    ] {
        command.env_remove(name);
    }
    if let Some(mux) = mux {
        command.env("HUGO_MUX", mux);
    }
    for (name, value) in env {
        command.env(name, value);
    }
    command.output().expect("running hugo")
}

/// `hugo <args>` with the fake herdr first on PATH.
fn run(home: &Path, fake: &Path, mux: Option<&str>, env: &[(&str, &str)], args: &[&str]) -> Output {
    run_with(fake_herdr::path(fake), home, mux, env, args)
}

/// `hugo <args>` with the fake rex first on PATH.
fn run_rex(
    home: &Path,
    fake: &Path,
    mux: Option<&str>,
    env: &[(&str, &str)],
    args: &[&str],
) -> Output {
    run_with(fake_rex::path(fake), home, mux, env, args)
}

/// The envelope hugo printed: one JSON object on stdout.
fn envelope(output: &Output) -> Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(stdout.trim()).unwrap_or_else(|error| panic!("{error}: {stdout}"))
}

#[test]
fn mux_refuses_outside_a_mux() {
    // Outside a mux, with HUGO_MUX naming none, the verbs refuse with
    // mux.absent — and no mux is run.
    let (_scratch, home) = scratch("absent");
    let (_fake, fake) = fake_herdr::folder("absent");
    for args in [
        &["mux", "check"][..],
        &[
            "mux",
            "tab",
            "open",
            "--label",
            "builder",
            "--cwd",
            "/work/project",
        ][..],
        &[
            "mux",
            "agent",
            "start",
            "builder",
            "--harness",
            "claude",
            "--pane",
            "w1:p9",
            "--",
            "--model",
            "opus",
        ][..],
        &["mux", "agent", "list"][..],
        &["mux", "agent", "get", "builder"][..],
        &[
            "mux",
            "agent",
            "prompt",
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "5000",
        ][..],
        &["mux", "tab", "close", "w1:t3"][..],
    ] {
        let output = run(&home, &fake, None, &[], args);
        assert_eq!(output.status.code(), Some(3), "{args:?}: {output:?}");
        let envelope = envelope(&output);
        assert_eq!(envelope["ok"], false, "{args:?}: {envelope}");
        assert_eq!(
            envelope["error"]["code"], "mux.absent",
            "{args:?}: {envelope}"
        );
        assert!(
            envelope["error"]["remedy"].as_str().is_some(),
            "{args:?}: {envelope}"
        );
        // stderr carries nothing on a normal run, and a refusal is one.
        assert!(output.stderr.is_empty(), "{args:?}: {output:?}");
    }
    assert!(
        fake_herdr::calls(&fake).is_empty(),
        "a mux was run outside a mux: {:?}",
        fake_herdr::calls(&fake)
    );
}

#[test]
fn mux_check_answers_the_callers_own_pane() {
    // `hugo mux check` names the caller's own pane (TSK101 FIND-02): the
    // orchestrator's Preflight tells itself apart by pane, as the old
    // HERDR_PANE_ID rule did, never by native id. herdr names the caller's
    // pane in HERDR_PANE_ID, and the check answers it. Its tab is read from
    // herdr itself, so that is the one call the check makes.
    let (_scratch, home) = scratch("check-pane");
    let (_fake, fake) = fake_herdr::folder("check-pane");
    fake_herdr::answers(&fake, "pane get", PANE);
    let hosted = run(
        &home,
        &fake,
        Some("herdr"),
        &[("HERDR_ENV", "1"), ("HERDR_PANE_ID", "w1:p2")],
        &["mux", "check"],
    );
    assert_eq!(hosted.status.code(), Some(0), "{hosted:?}");
    let hosted_envelope = envelope(&hosted);
    assert_eq!(hosted_envelope["ok"], true, "{hosted_envelope}");
    assert_eq!(hosted_envelope["command"], "mux check");
    assert_eq!(hosted_envelope["data"]["mux"], "herdr");
    assert_eq!(hosted_envelope["data"]["hosted"], true);
    assert_eq!(hosted_envelope["data"]["pane"], "w1:p2");
    assert!(hosted.stderr.is_empty(), "{hosted:?}");
    // A mux that names no pane answers null, not an empty string, and runs no
    // herdr call: there is no pane to ask about.
    let bare = run(&home, &fake, Some("herdr"), &[], &["mux", "check"]);
    assert_eq!(bare.status.code(), Some(0), "{bare:?}");
    let bare_envelope = envelope(&bare);
    assert_eq!(bare_envelope["data"]["hosted"], false, "{bare_envelope}");
    assert_eq!(
        bare_envelope["data"]["pane"],
        Value::Null,
        "{bare_envelope}"
    );
    assert_eq!(fake_herdr::calls(&fake), vec!["pane get w1:p2"]);
}

#[test]
fn mux_check_answers_the_callers_tab_under_herdr() {
    // The caller's tab is the one `herdr pane get <pane>` names, at
    // `result.pane.tab_id`: the id `tab close` takes, and not the pane id,
    // which differs from it.
    let (_scratch, home) = scratch("check-tab-herdr");
    let (_fake, fake) = fake_herdr::folder("check-tab-herdr");
    fake_herdr::answers(&fake, "pane get", PANE);
    let output = run(
        &home,
        &fake,
        Some("herdr"),
        &[("HERDR_ENV", "1"), ("HERDR_PANE_ID", "w1:p2")],
        &["mux", "check"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["data"]["pane"], "w1:p2", "{envelope}");
    assert_eq!(envelope["data"]["tab"], "w1:t1", "{envelope}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(fake_herdr::calls(&fake), vec!["pane get w1:p2"]);
}

#[test]
fn mux_check_answers_the_callers_tab_under_rex() {
    // In rex a tab is a window: the caller's tab is the window
    // `rex block ls --json` puts REX_BLOCK's block in.
    let (_scratch, home) = scratch("check-tab-rex");
    let (_fake, fake) = fake_rex::folder("check-tab-rex");
    fake_rex::answers(
        &fake,
        "block ls",
        r#"{"blocks":[{"block_id":"block:1","label":"shell","window_id":"window:1"}]}"#,
    );
    let output = run_rex(
        &home,
        &fake,
        None,
        &[("REX_BLOCK", "block:1")],
        &["mux", "check"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["data"]["mux"], "rex", "{envelope}");
    assert_eq!(envelope["data"]["pane"], "block:1", "{envelope}");
    assert_eq!(envelope["data"]["tab"], "window:1", "{envelope}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(fake_rex::calls(&fake), vec!["block ls --json"]);
}

#[test]
fn mux_check_answers_tab_null_when_the_mux_cannot_say() {
    // The pane is named and the mux cannot say which tab holds it: the check
    // answers tab null and still answers ok — the pane it names is a true
    // answer, and the caller can open a tab of its own.
    let (_scratch, home) = scratch("check-tab-unsaid");
    let (_fake, fake) = fake_herdr::folder("check-tab-unsaid");
    fake_herdr::refuses(
        &fake,
        "pane get",
        r#"{"error":{"code":"pane_not_found","message":"pane w1:p2 not found"}}"#,
    );
    let output = run(
        &home,
        &fake,
        Some("herdr"),
        &[("HERDR_ENV", "1"), ("HERDR_PANE_ID", "w1:p2")],
        &["mux", "check"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let herdr_envelope = envelope(&output);
    assert_eq!(herdr_envelope["ok"], true, "{herdr_envelope}");
    assert_eq!(herdr_envelope["data"]["pane"], "w1:p2", "{herdr_envelope}");
    assert_eq!(
        herdr_envelope["data"]["tab"],
        Value::Null,
        "{herdr_envelope}"
    );
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(fake_herdr::calls(&fake), vec!["pane get w1:p2"]);
    // Under rex the block names no window when rex cannot answer for it.
    let (_rex_scratch, rex_home) = scratch("check-tab-unsaid-rex");
    let (_rex_fake, rex) = fake_rex::folder("check-tab-unsaid-rex");
    fake_rex::refuses(&rex, "block ls", "Error: no server");
    let rex_output = run_rex(
        &rex_home,
        &rex,
        None,
        &[("REX_BLOCK", "block:1")],
        &["mux", "check"],
    );
    assert_eq!(rex_output.status.code(), Some(0), "{rex_output:?}");
    let rex_envelope = envelope(&rex_output);
    assert_eq!(rex_envelope["ok"], true, "{rex_envelope}");
    assert_eq!(rex_envelope["data"]["pane"], "block:1", "{rex_envelope}");
    assert_eq!(rex_envelope["data"]["tab"], Value::Null, "{rex_envelope}");
    assert!(rex_output.stderr.is_empty(), "{rex_output:?}");
    assert_eq!(fake_rex::calls(&rex), vec!["block ls --json"]);
}

#[test]
fn mux_agent_get_reports_state_and_native() {
    // The fake herdr answers `agent get builder` as herdr does: through
    // HUGO_MUX the verb reads the state and the harness's own session id.
    let (_scratch, home) = scratch("agent-get");
    let (_fake, fake) = fake_herdr::folder("agent-get");
    fake_herdr::answers(&fake, "agent get", BUILDER);
    let output = run(
        &home,
        &fake,
        Some("herdr"),
        &[],
        &["mux", "agent", "get", "builder"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["command"], "mux agent get");
    let agent = &envelope["data"]["agent"];
    assert_eq!(agent["name"], "builder");
    assert_eq!(agent["pane"], "w1:p9");
    assert_eq!(agent["state"], "working");
    assert_eq!(agent["native"], "ses_1");
    assert_eq!(fake_herdr::calls(&fake), vec!["agent get builder"]);
}

#[test]
fn mux_tab_open_and_agent_start_name_the_pane() {
    // The tab open answers the tab and its pane; the agent start then starts
    // the harness in that pane, under the name the caller gave.
    let (_scratch, home) = scratch("tab-open");
    let (_fake, fake) = fake_herdr::folder("tab-open");
    fake_herdr::answers(&fake, "tab create", TAB);
    // The name is free: herdr's own "no such agent".
    fake_herdr::refuses(&fake, "agent get", NOT_FOUND);
    let cwd = home.display().to_string();
    let opened = run(
        &home,
        &fake,
        Some("herdr"),
        WORKSPACE,
        &[
            "mux",
            "tab",
            "open",
            "--label",
            "builder",
            "--cwd",
            &cwd,
            "--env",
            "TALITA_ACTOR=builder",
            "--env",
            "TALITA_ROLE=builder",
        ],
    );
    assert_eq!(opened.status.code(), Some(0), "{opened:?}");
    let opened_envelope = envelope(&opened);
    assert_eq!(opened_envelope["ok"], true, "{opened_envelope}");
    assert_eq!(opened_envelope["command"], "mux tab open");
    assert_eq!(opened_envelope["data"]["tab"], "w1:t3");
    assert_eq!(opened_envelope["data"]["pane"], "w1:p9");
    assert!(opened.stderr.is_empty(), "{opened:?}");
    // The pane the tab answered is the pane the agent is started in.
    let pane = opened_envelope["data"]["pane"]
        .as_str()
        .expect("the pane")
        .to_string();
    let started = run(
        &home,
        &fake,
        Some("herdr"),
        WORKSPACE,
        &[
            "mux",
            "agent",
            "start",
            "builder",
            "--harness",
            "opencode",
            "--pane",
            &pane,
            "--",
            "--standalone",
            "--auto",
        ],
    );
    assert_eq!(started.status.code(), Some(0), "{started:?}");
    let started_envelope = envelope(&started);
    assert_eq!(started_envelope["ok"], true, "{started_envelope}");
    assert_eq!(started_envelope["command"], "mux agent start");
    assert_eq!(started_envelope["data"]["name"], "builder");
    assert_eq!(started_envelope["data"]["pane"], pane);
    assert_eq!(started_envelope["data"]["harness"], "opencode");
    assert!(started.stderr.is_empty(), "{started:?}");
    assert_eq!(
        fake_herdr::calls(&fake),
        vec![
            format!(
                "tab create --workspace w1 --cwd {cwd} --label builder --env TALITA_ACTOR=builder --env TALITA_ROLE=builder"
            ),
            "agent get builder".to_string(),
            format!(
                "agent start builder --kind opencode --pane {pane} --timeout 30000 -- --standalone --auto"
            ),
        ]
    );
}

#[test]
fn mux_agent_start_refuses_a_taken_name() {
    // herdr already names the agent: the start is refused with
    // agent.name_taken, and herdr is asked for nothing else.
    let (_scratch, home) = scratch("name-taken");
    let (_fake, fake) = fake_herdr::folder("name-taken");
    fake_herdr::answers(&fake, "agent get", BUILDER);
    let output = run(
        &home,
        &fake,
        Some("herdr"),
        WORKSPACE,
        &[
            "mux",
            "agent",
            "start",
            "builder",
            "--harness",
            "opencode",
            "--pane",
            "w1:p9",
            "--",
            "--standalone",
            "--auto",
        ],
    );
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], "mux agent start");
    assert_eq!(envelope["error"]["code"], "agent.name_taken");
    assert!(
        envelope["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("builder")),
        "{envelope}"
    );
    assert_eq!(envelope["error"]["remedy"], "hugo mux agent get builder");
    assert!(output.stderr.is_empty(), "{output:?}");
    // The name was checked, and nothing was started under it.
    assert_eq!(fake_herdr::calls(&fake), vec!["agent get builder"]);
}

#[test]
fn mux_tab_close_refuses_a_flag_shaped_id_outside_a_mux() {
    // A tab id that reads as a flag is a usage refusal wherever the command
    // runs: the id is read before a mux is chosen, so outside a mux the answer
    // is not the mux-selection refusal, and no mux is run for the flag.
    let (_scratch, home) = scratch("tab-close-flag");
    let (_fake, fake) = fake_herdr::folder("tab-close-flag");
    let output = run(&home, &fake, None, &[], &["mux", "tab", "close", "--help"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], "mux tab close", "{envelope}");
    assert_eq!(envelope["error"]["code"], "usage.invalid", "{envelope}");
    assert!(
        envelope["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("--help")),
        "{envelope}"
    );
    assert!(output.stderr.is_empty(), "{output:?}");
    assert!(
        fake_herdr::calls(&fake).is_empty(),
        "a mux was run for a flag-shaped id: {:?}",
        fake_herdr::calls(&fake)
    );
}

#[test]
fn mux_tab_close_closes_the_tab_it_names() {
    let (_scratch, home) = scratch("tab-close");
    let (_fake, fake) = fake_herdr::folder("tab-close");
    let output = run(
        &home,
        &fake,
        Some("herdr"),
        &[],
        &["mux", "tab", "close", "w1:t3"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["command"], "mux tab close");
    assert_eq!(envelope["data"]["tab"], "w1:t3");
    assert_eq!(envelope["data"]["closed"], true);
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(fake_herdr::calls(&fake), vec!["tab close w1:t3"]);
}

#[test]
fn mux_tab_open_names_the_tab_it_left_open() {
    // herdr opened the tab and answered without its pane: the tab is open,
    // so the refusal names it, and the call that closes it.
    let (_scratch, home) = scratch("tab-left-open");
    let (_fake, fake) = fake_herdr::folder("tab-left-open");
    fake_herdr::answers(&fake, "tab create", TAB_WITHOUT_PANE);
    let output = run(
        &home,
        &fake,
        Some("herdr"),
        WORKSPACE,
        &[
            "mux",
            "tab",
            "open",
            "--label",
            "builder",
            "--cwd",
            "/work/project",
        ],
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], "mux tab open");
    assert_eq!(envelope["error"]["code"], "internal");
    assert!(
        envelope["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("w1:t3")),
        "{envelope}"
    );
    assert_eq!(envelope["error"]["remedy"], "hugo mux tab close w1:t3");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn mux_prompt_waits_until_working() {
    // The verb sends the prompt through herdr and answers once the agent is
    // seen in a state `--until` names. herdr's own wait sees nothing: the
    // prompt goes once more, and the verb reads the agent again and again
    // until it is working.
    let (_scratch, home) = scratch("prompt-working");
    let (_fake, fake) = fake_herdr::folder("prompt-working");
    fake_herdr::refuses(&fake, "agent prompt", STALLED);
    fake_herdr::answers_in_turn(&fake, "agent get", &[IDLE, IDLE, BUILDER]);
    let output = run(
        &home,
        &fake,
        Some("herdr"),
        &[],
        &[
            "mux",
            "agent",
            "prompt",
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "5000",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["command"], "mux agent prompt");
    assert_eq!(envelope["data"]["name"], "builder");
    assert_eq!(envelope["data"]["state"], "working");
    assert!(output.stderr.is_empty(), "{output:?}");
    let calls = fake_herdr::calls(&fake);
    // The mux's call waits with the verb's own states and budget, not a wait
    // of its own: a first send takes the whole of `--timeout`.
    assert_eq!(
        calls.first().map(String::as_str),
        Some("agent prompt builder run the skill --wait --until working --timeout 5000")
    );
    let prompts: Vec<&String> = calls
        .iter()
        .filter(|call| call.starts_with("agent prompt"))
        .collect();
    assert_eq!(prompts.len(), 2, "the prompt goes once more: {calls:?}");
    for call in prompts {
        let ms: u64 = call
            .rsplit_once("--timeout ")
            .expect("the call names its timeout")
            .1
            .parse()
            .expect("milliseconds");
        assert!(
            ms <= 5000,
            "no call waits longer than the verb's budget: {calls:?}"
        );
    }
    // The answer came from the third read of the agent, not the first.
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.as_str() == "agent get builder")
            .count(),
        3,
        "{calls:?}"
    );
}

#[test]
fn mux_prompt_answers_a_prompt_the_mux_took() {
    // herdr saw the agent working within the verb's wait, and the turn was
    // short: the agent is idle again by the read. The prompt was delivered and
    // ran, so the verb answers the state it was taken for, not
    // `prompt.timeout`, which would make the caller send the work twice.
    let (_scratch, home) = scratch("prompt-taken");
    let (_fake, fake) = fake_herdr::folder("prompt-taken");
    fake_herdr::answers(&fake, "agent prompt", "");
    fake_herdr::answers(&fake, "agent get", IDLE);
    let output = run(
        &home,
        &fake,
        Some("herdr"),
        &[],
        &[
            "mux",
            "agent",
            "prompt",
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "5000",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["command"], "mux agent prompt");
    assert_eq!(envelope["data"]["name"], "builder");
    assert_eq!(envelope["data"]["state"], "working");
    assert!(output.stderr.is_empty(), "{output:?}");
    let calls = fake_herdr::calls(&fake);
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.starts_with("agent prompt"))
            .count(),
        1,
        "a taken prompt is not sent again: {calls:?}"
    );
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.as_str() == "agent get builder")
            .count(),
        1,
        "{calls:?}"
    );
}

#[test]
fn mux_prompt_times_out_with_its_code() {
    // herdr stalls the prompt and the agent stays idle: the first send took
    // the whole of `--timeout 0`, so the prompt is not sent again — a resend
    // would go with nothing left to watch it in — and no state `--until`
    // names answers.
    let (_scratch, home) = scratch("prompt-timeout");
    let (_fake, fake) = fake_herdr::folder("prompt-timeout");
    fake_herdr::refuses(&fake, "agent prompt", STALLED);
    fake_herdr::answers(&fake, "agent get", IDLE);
    let output = run(
        &home,
        &fake,
        Some("herdr"),
        &[],
        &[
            "mux",
            "agent",
            "prompt",
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "0",
        ],
    );
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], "mux agent prompt");
    assert_eq!(envelope["error"]["code"], "prompt.timeout");
    assert!(
        envelope["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("working") && message.contains("idle")),
        "{envelope}"
    );
    assert_eq!(envelope["error"]["remedy"], "hugo mux agent get builder");
    assert!(output.stderr.is_empty(), "{output:?}");
    let calls = fake_herdr::calls(&fake);
    // Even `--timeout 0` reaches the mux's call: the verb's whole budget,
    // none of herdr's own wait.
    assert_eq!(
        calls.first().map(String::as_str),
        Some("agent prompt builder run the skill --wait --until working --timeout 0")
    );
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.starts_with("agent prompt"))
            .count(),
        1,
        "no budget is left to watch a resend in: {calls:?}"
    );
}

#[test]
fn mux_prompt_resends_once_while_the_budget_lasts() {
    // herdr stalls the prompt and the agent stays idle, but the fake answers
    // at once, so most of the budget is still there: the prompt goes once
    // more, the verb watches the resend, and no state `--until` names answers
    // within what is left.
    let (_scratch, home) = scratch("prompt-resend-budget");
    let (_fake, fake) = fake_herdr::folder("prompt-resend-budget");
    fake_herdr::refuses(&fake, "agent prompt", STALLED);
    fake_herdr::answers(&fake, "agent get", IDLE);
    let output = run(
        &home,
        &fake,
        Some("herdr"),
        &[],
        &[
            "mux",
            "agent",
            "prompt",
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "1000",
        ],
    );
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], "mux agent prompt");
    assert_eq!(envelope["error"]["code"], "prompt.timeout");
    assert_eq!(envelope["error"]["remedy"], "hugo mux agent get builder");
    assert!(output.stderr.is_empty(), "{output:?}");
    let calls = fake_herdr::calls(&fake);
    let prompts: Vec<&String> = calls
        .iter()
        .filter(|call| call.starts_with("agent prompt"))
        .collect();
    assert_eq!(
        prompts.len(),
        2,
        "the budget left carries one resend, and no second: {calls:?}"
    );
    let ms = |call: &str| -> u64 {
        call.rsplit_once("--timeout ")
            .expect("the call names its timeout")
            .1
            .parse()
            .expect("milliseconds")
    };
    assert_eq!(ms(prompts[0]), 1000, "a first send takes the whole budget");
    assert!(
        ms(prompts[1]) < 1000,
        "the resend waits what is left: {calls:?}"
    );
    // The verb watched the resent prompt before the deadline answered.
    assert!(
        calls
            .iter()
            .filter(|call| call.as_str() == "agent get builder")
            .count()
            >= 3,
        "the resend was watched: {calls:?}"
    );
}

#[test]
fn mux_prompt_refuses_a_prompt_blocked_before_input() {
    // herdr rejects a prompt to an agent already blocked before it sends any
    // input: the agent never saw it, so it is not sent again.
    let (_scratch, home) = scratch("prompt-blocked");
    let (_fake, fake) = fake_herdr::folder("prompt-blocked");
    fake_herdr::refuses(&fake, "agent prompt", BLOCKED);
    fake_herdr::answers(&fake, "agent get", BLOCKED_AGENT);
    let output = run(
        &home,
        &fake,
        Some("herdr"),
        &[],
        &[
            "mux",
            "agent",
            "prompt",
            "builder",
            "run the skill",
            "--until",
            "blocked",
            "--timeout",
            "5000",
        ],
    );
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], "mux agent prompt");
    assert_eq!(envelope["error"]["code"], "agent.blocked");
    assert_eq!(envelope["error"]["remedy"], "hugo mux agent get builder");
    assert!(output.stderr.is_empty(), "{output:?}");
    let calls = fake_herdr::calls(&fake);
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.starts_with("agent prompt"))
            .count(),
        1,
        "a refused prompt is not sent again: {calls:?}"
    );
}

#[test]
fn mux_prompt_until_idle_answers_once_idle() {
    // A prompt that never makes the agent work — `/clear` — is confirmed by
    // `--until idle`: herdr submits it without its own wait, which would stall
    // on a prompt that reaches neither working nor blocked, and hugo reads the
    // agent itself; rex types the text, presses enter and reads the block
    // again. Either way idle counts once the prompt went in, the verb answers
    // idle, and the prompt is sent once.
    let (_scratch, home) = scratch("prompt-idle");
    let (_fake, fake) = fake_herdr::folder("prompt-idle");
    fake_herdr::answers(&fake, "agent prompt", "");
    fake_herdr::answers(&fake, "agent get", IDLE);
    let output = run(
        &home,
        &fake,
        Some("herdr"),
        &[],
        &[
            "mux",
            "agent",
            "prompt",
            "builder",
            "/clear",
            "--until",
            "idle",
            "--timeout",
            "5000",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let answer = envelope(&output);
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["command"], "mux agent prompt");
    assert_eq!(answer["data"]["name"], "builder");
    assert_eq!(answer["data"]["state"], "idle");
    assert!(output.stderr.is_empty(), "{output:?}");
    let calls = fake_herdr::calls(&fake);
    assert_eq!(
        calls.first().map(String::as_str),
        Some("agent prompt builder /clear"),
        "herdr is not asked to wait: {calls:?}"
    );
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.starts_with("agent prompt"))
            .count(),
        1,
        "the prompt is sent once: {calls:?}"
    );

    let (_rex_scratch, rex_home) = scratch("rex-prompt-idle");
    let (_rex_fake, rex) = fake_rex::folder("rex-prompt-idle");
    fake_rex::answers(&rex, "api call target.resolve", PINNED);
    fake_rex::answers(&rex, "block call process", r#"{"last_exit":null}"#);
    fake_rex::answers(&rex, "block call program_resume_records", CLAUDE_RESUMED);
    fake_rex::answers(&rex, "block call program_status", REPORTED_IDLE);
    fake_rex::answers(&rex, "send", "");
    fake_rex::answers(&rex, "send-key", "");
    let rex_output = run_rex(
        &rex_home,
        &rex,
        Some("rex"),
        &[("REX_BLOCK", "block:1")],
        &[
            "mux",
            "agent",
            "prompt",
            "builder",
            "/clear",
            "--until",
            "idle",
            "--timeout",
            "5000",
        ],
    );
    assert_eq!(rex_output.status.code(), Some(0), "{rex_output:?}");
    let rex_answer = envelope(&rex_output);
    assert_eq!(rex_answer["ok"], true, "{rex_answer}");
    assert_eq!(rex_answer["command"], "mux agent prompt");
    assert_eq!(rex_answer["data"]["name"], "builder");
    assert_eq!(rex_answer["data"]["state"], "idle");
    assert!(rex_output.stderr.is_empty(), "{rex_output:?}");
    let rex_calls = fake_rex::calls(&rex);
    assert_eq!(
        rex_calls
            .iter()
            .filter(|call| call.starts_with("send -b") || call.starts_with("send-key"))
            .count(),
        2,
        "the prompt is typed and entered once: {rex_calls:?}"
    );
    assert!(
        rex_calls
            .iter()
            .filter(|call| call.as_str() == "block call -b block:9 program_status")
            .count()
            >= 2,
        "the agent is read before the typing and again after it: {rex_calls:?}"
    );
}

#[test]
fn rex_check_answers_rex_under_rex_block() {
    // `REX_BLOCK` names the caller's block, and the session that holds it:
    // hosted, with no HUGO_MUX, the verbs talk to rex, and the check answers
    // the block as the caller's pane — the Preflight tells itself apart by
    // pane on rex too (TSK101 FIND-02) — and its window as the caller's tab.
    // Named, outside rex, it answers hosted false, no pane and no tab, and
    // runs no rex command.
    let (_scratch, home) = scratch("rex-check");
    let (_fake, fake) = fake_rex::folder("rex-check");
    fake_rex::answers(
        &fake,
        "block ls",
        r#"{"blocks":[{"block_id":"block:1","label":"shell","window_id":"window:1"}]}"#,
    );
    let hosted = run_rex(
        &home,
        &fake,
        None,
        &[("REX_BLOCK", "block:1")],
        &["mux", "check"],
    );
    assert_eq!(hosted.status.code(), Some(0), "{hosted:?}");
    let hosted_envelope = envelope(&hosted);
    assert_eq!(hosted_envelope["ok"], true, "{hosted_envelope}");
    assert_eq!(hosted_envelope["command"], "mux check");
    assert_eq!(hosted_envelope["data"]["mux"], "rex");
    assert_eq!(hosted_envelope["data"]["hosted"], true);
    assert_eq!(hosted_envelope["data"]["pane"], "block:1");
    assert_eq!(
        hosted_envelope["data"]["tab"], "window:1",
        "{hosted_envelope}"
    );
    assert!(hosted.stderr.is_empty(), "{hosted:?}");
    // Named, with rex hosting nothing: the same mux, honestly unhosted, and
    // no pane or tab.
    let named = run_rex(&home, &fake, Some("rex"), &[], &["mux", "check"]);
    assert_eq!(named.status.code(), Some(0), "{named:?}");
    let named_envelope = envelope(&named);
    assert_eq!(named_envelope["data"]["mux"], "rex");
    assert_eq!(named_envelope["data"]["hosted"], false, "{named_envelope}");
    assert_eq!(
        named_envelope["data"]["pane"],
        Value::Null,
        "{named_envelope}"
    );
    assert_eq!(
        named_envelope["data"]["tab"],
        Value::Null,
        "{named_envelope}"
    );
    assert!(named.stderr.is_empty(), "{named:?}");
    assert_eq!(fake_rex::calls(&fake), vec!["block ls --json"]);
}

#[test]
fn rex_agent_start_labels_the_block_and_refuses_a_taken_label() {
    // The tab opens as a rex window in the caller's session, unlabelled past
    // its own name; the agent start looks the name up first, labels the tab's
    // block with it, marks the window it stands in with it, types the
    // harness's own line into that block and runs it; the tab close closes the
    // window. A name the session already holds is refused before any of that.
    let (_scratch, home) = scratch("rex-start");
    let (_fake, fake) = fake_rex::folder("rex-start");
    fake_rex::answers(
        &fake,
        "window new",
        r#"{"window_id":"window:3","block_ids":["block:9"]}"#,
    );
    // The name is free: rex's look-up matches no block.
    fake_rex::answers(
        &fake,
        "api call target.resolve",
        r#"{"results":[{"query":"builder","status":"not_found","reason":"no block"}]}"#,
    );
    // The tab's block stands in the tab's window.
    fake_rex::answers(
        &fake,
        "block ls",
        r#"{"blocks":[{"block_id":"block:9","label":"shell","window_id":"window:3"}]}"#,
    );
    fake_rex::answers(
        &fake,
        "api call session.set_block_label",
        r#"{"revision":7}"#,
    );
    fake_rex::answers(
        &fake,
        "api call session.set_window_label",
        r#"{"revision":8}"#,
    );
    fake_rex::answers(&fake, "send", "");
    fake_rex::answers(&fake, "send-key", "");
    let cwd = home.display().to_string();
    let rex = &[("REX_BLOCK", "block:1")];
    let opened = run_rex(
        &home,
        &fake,
        Some("rex"),
        rex,
        &[
            "mux",
            "tab",
            "open",
            "--label",
            "builder",
            "--cwd",
            &cwd,
            "--env",
            "TALITA_ACTOR=builder",
        ],
    );
    assert_eq!(opened.status.code(), Some(0), "{opened:?}");
    let opened_envelope = envelope(&opened);
    assert_eq!(opened_envelope["ok"], true, "{opened_envelope}");
    assert_eq!(opened_envelope["command"], "mux tab open");
    assert_eq!(opened_envelope["data"]["tab"], "window:3");
    assert_eq!(opened_envelope["data"]["pane"], "block:9");
    assert!(opened.stderr.is_empty(), "{opened:?}");
    let started = run_rex(
        &home,
        &fake,
        Some("rex"),
        rex,
        &[
            "mux",
            "agent",
            "start",
            "builder",
            "--harness",
            "claude",
            "--pane",
            "block:9",
            "--",
            "--standalone",
            "--auto",
        ],
    );
    assert_eq!(started.status.code(), Some(0), "{started:?}");
    let started_envelope = envelope(&started);
    assert_eq!(started_envelope["ok"], true, "{started_envelope}");
    assert_eq!(started_envelope["command"], "mux agent start");
    assert_eq!(started_envelope["data"]["name"], "builder");
    assert_eq!(started_envelope["data"]["pane"], "block:9");
    assert_eq!(started_envelope["data"]["harness"], "claude");
    assert!(started.stderr.is_empty(), "{started:?}");
    let closed = run_rex(
        &home,
        &fake,
        Some("rex"),
        rex,
        &["mux", "tab", "close", "window:3"],
    );
    assert_eq!(closed.status.code(), Some(0), "{closed:?}");
    let closed_envelope = envelope(&closed);
    assert_eq!(closed_envelope["ok"], true, "{closed_envelope}");
    assert_eq!(closed_envelope["command"], "mux tab close");
    assert_eq!(closed_envelope["data"]["tab"], "window:3");
    assert_eq!(closed_envelope["data"]["closed"], true);
    assert!(closed.stderr.is_empty(), "{closed:?}");
    assert_eq!(
        fake_rex::calls(&fake),
        vec![
            format!("window new builder -c {cwd} --env TALITA_ACTOR=builder --focus=false --json"),
            "api call -s block:1 target.resolve {\"kinds\":[\"block\"],\"queries\":[\"builder\"],\"scope\":{\"session\":\"block:1\"}}"
                .to_string(),
            "block ls --json".to_string(),
            "api call -s block:1 session.set_block_label {\"block_id\":\"block:9\",\"label\":\"builder\"}"
                .to_string(),
            "api call -s block:1 session.set_window_label {\"label\":\"hugo:builder\",\"window_id\":\"window:3\"}"
                .to_string(),
            "send -b block:9 claude --standalone --auto".to_string(),
            "send-key -b block:9 enter".to_string(),
            "window close window:3".to_string(),
        ]
    );
    // A label the session already holds: the start is refused with
    // agent.name_taken, and rex is asked for nothing past the look-up.
    let (_taken_scratch, taken_home) = scratch("rex-name-taken");
    let (_taken_fake, taken) = fake_rex::folder("rex-name-taken");
    fake_rex::answers(
        &taken,
        "api call target.resolve",
        r#"{"results":[{"query":"builder","status":"resolved","target":{"kind":"block","session_id":"session:1","window_id":"window:3","block_id":"block:9","label":"builder","where":"window 1"}}]}"#,
    );
    let refused = run_rex(
        &taken_home,
        &taken,
        Some("rex"),
        &[("REX_BLOCK", "block:1")],
        &[
            "mux",
            "agent",
            "start",
            "builder",
            "--harness",
            "opencode",
            "--pane",
            "block:9",
            "--",
            "--standalone",
            "--auto",
        ],
    );
    assert_eq!(refused.status.code(), Some(4), "{refused:?}");
    let refused_envelope = envelope(&refused);
    assert_eq!(refused_envelope["ok"], false, "{refused_envelope}");
    assert_eq!(refused_envelope["command"], "mux agent start");
    assert_eq!(refused_envelope["error"]["code"], "agent.name_taken");
    assert!(
        refused_envelope["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("builder")),
        "{refused_envelope}"
    );
    assert_eq!(
        refused_envelope["error"]["remedy"],
        "hugo mux agent get builder"
    );
    assert!(refused.stderr.is_empty(), "{refused:?}");
    assert_eq!(
        fake_rex::calls(&taken),
        vec!["api call -s block:1 target.resolve {\"kinds\":[\"block\"],\"queries\":[\"builder\"],\"scope\":{\"session\":\"block:1\"}}".to_string()]
    );
}

#[test]
fn rex_agent_get_reads_status_and_resume_record() {
    // Under rex the agent get reads the block the label pins: its process,
    // its resume record — the native id, the id after `--resume` — and the
    // status its program reports, the state.
    let (_scratch, home) = scratch("rex-agent-get");
    let (_fake, fake) = fake_rex::folder("rex-agent-get");
    fake_rex::answers(&fake, "api call target.resolve", PINNED);
    fake_rex::answers(&fake, "block call process", r#"{"last_exit":null}"#);
    fake_rex::answers(&fake, "block call program_resume_records", CLAUDE_RESUMED);
    fake_rex::answers(&fake, "block call program_status", REPORTED_WORKING);
    let output = run_rex(
        &home,
        &fake,
        Some("rex"),
        &[("REX_BLOCK", "block:1")],
        &["mux", "agent", "get", "builder"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["command"], "mux agent get");
    let agent = &envelope["data"]["agent"];
    assert_eq!(agent["name"], "builder");
    assert_eq!(agent["pane"], "block:9");
    assert_eq!(agent["state"], "working");
    assert_eq!(agent["native"], "575a886c-72d5-4f52-9a29-393f3089886e");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        fake_rex::calls(&fake),
        vec![
            "api call -s block:1 target.resolve {\"kinds\":[\"block\"],\"queries\":[\"builder\"],\"scope\":{\"session\":\"block:1\"}}"
                .to_string(),
            "block call -b block:9 process".to_string(),
            "block call -b block:9 program_resume_records".to_string(),
            "block call -b block:9 program_status".to_string(),
        ]
    );
}

#[test]
fn agent_with_a_lingering_shell_reads_idle() {
    // TSK132: opencode finished its turn, but a background shell of its own
    // still runs, and its status stays `working`. Its pane is at the prompt,
    // with no `esc interrupt` under the box: the agent reads idle.
    let (_scratch, home) = scratch("rex-lingering-shell");
    let (_fake, fake) = fake_rex::folder("rex-lingering-shell");
    fake_rex::answers(&fake, "api call target.resolve", PINNED);
    fake_rex::answers(&fake, "block call process", r#"{"last_exit":null}"#);
    fake_rex::answers(&fake, "block call program_resume_records", OPENCODE_RECORDS);
    fake_rex::answers(&fake, "block call program_status", REPORTED_WORKING);
    fake_rex::answers(&fake, "capture", OPENCODE_AT_PROMPT);
    let get = |fake: &Path| {
        let output = run_rex(
            &home,
            fake,
            Some("rex"),
            &[("REX_BLOCK", "block:1")],
            &["mux", "agent", "get", "builder"],
        );
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        envelope(&output)["data"]["agent"]["state"].clone()
    };
    assert_eq!(get(&fake), "idle");
    // The same pane mid-turn shows the hint: the status stands.
    fake_rex::answers(&fake, "capture", OPENCODE_WORKING);
    assert_eq!(get(&fake), "working");
}

#[test]
fn working_claude_showing_an_opencode_footer_stays_working() {
    // A claude agent mid-turn whose screen holds a captured opencode footer
    // is not opencode: its pane is not weighed, and it stays working.
    let (_scratch, home) = scratch("rex-claude-footer");
    let (_fake, fake) = fake_rex::folder("rex-claude-footer");
    fake_rex::answers(&fake, "api call target.resolve", PINNED);
    fake_rex::answers(&fake, "block call process", r#"{"last_exit":null}"#);
    fake_rex::answers(&fake, "block call program_resume_records", CLAUDE_RESUMED);
    fake_rex::answers(&fake, "block call program_status", REPORTED_WORKING);
    fake_rex::answers(&fake, "capture", OPENCODE_AT_PROMPT);
    let output = run_rex(
        &home,
        &fake,
        Some("rex"),
        &[("REX_BLOCK", "block:1")],
        &["mux", "agent", "get", "builder"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(envelope(&output)["data"]["agent"]["state"], "working");
    assert!(
        !fake_rex::calls(&fake)
            .iter()
            .any(|call| call.starts_with("capture"))
    );
}

#[test]
fn rex_agent_whose_process_exited_is_gone() {
    // The pane's program has exited: the agent is gone, and its status needs
    // no reading — but the resume record outlives the program it resumes, so
    // the native id is still the agent's.
    let (_scratch, home) = scratch("rex-agent-exited");
    let (_fake, fake) = fake_rex::folder("rex-agent-exited");
    fake_rex::answers(&fake, "api call target.resolve", PINNED);
    fake_rex::answers(
        &fake,
        "block call process",
        r#"{"last_exit":{"exit_code":0}}"#,
    );
    fake_rex::answers(&fake, "block call program_resume_records", CLAUDE_RESUMED);
    let output = run_rex(
        &home,
        &fake,
        Some("rex"),
        &[("REX_BLOCK", "block:1")],
        &["mux", "agent", "get", "builder"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["command"], "mux agent get");
    let agent = &envelope["data"]["agent"];
    assert_eq!(agent["name"], "builder");
    assert_eq!(agent["pane"], "block:9");
    assert_eq!(agent["state"], "gone");
    assert_eq!(agent["native"], "575a886c-72d5-4f52-9a29-393f3089886e");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        fake_rex::calls(&fake),
        vec![
            "api call -s block:1 target.resolve {\"kinds\":[\"block\"],\"queries\":[\"builder\"],\"scope\":{\"session\":\"block:1\"}}"
                .to_string(),
            "block call -b block:9 process".to_string(),
            "block call -b block:9 program_resume_records".to_string(),
        ]
    );
}

#[test]
fn rex_agent_list_leaves_out_plain_shell_blocks() {
    // rex labels every block it opens `shell`, and the caller's own pane
    // stands among them: the list reads only the blocks hugo marked as agents,
    // so a plain block, a block hugo cannot name and a block whose window
    // carries no mark are left out, and no call asks for them.
    let (_scratch, home) = scratch("rex-agent-list");
    let (_fake, fake) = fake_rex::folder("rex-agent-list");
    fake_rex::answers(
        &fake,
        "block ls",
        r#"{"blocks":[{"block_id":"block:9","label":"builder","window_id":"window:3"},{"block_id":"block:4","label":"shell","window_id":"window:2"},{"block_id":"block:1","label":"shell","window_id":"window:1"},{"block_id":"block:2"}]}"#,
    );
    fake_rex::answers(
        &fake,
        "window ls",
        r#"{"windows":[{"window_id":"window:3","label":"hugo:builder"},{"window_id":"window:2","label":"Window 2"},{"window_id":"window:1","label":"Window 1"}]}"#,
    );
    fake_rex::answers(&fake, "block call process", r#"{"last_exit":null}"#);
    fake_rex::answers(&fake, "block call program_resume_records", CLAUDE_RESUMED);
    fake_rex::answers(&fake, "block call program_status", REPORTED_WORKING);
    let output = run_rex(
        &home,
        &fake,
        Some("rex"),
        &[("REX_BLOCK", "block:1")],
        &["mux", "agent", "list"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["command"], "mux agent list");
    let agents = &envelope["data"]["agents"];
    assert_eq!(agents.as_array().map(Vec::len), Some(1), "{envelope}");
    assert_eq!(agents[0]["name"], "builder");
    assert_eq!(agents[0]["pane"], "block:9");
    assert_eq!(agents[0]["state"], "working");
    assert_eq!(agents[0]["native"], "575a886c-72d5-4f52-9a29-393f3089886e");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        fake_rex::calls(&fake),
        vec![
            "block ls --json".to_string(),
            "window ls --json".to_string(),
            "block call -b block:9 process".to_string(),
            "block call -b block:9 program_resume_records".to_string(),
            "block call -b block:9 program_status".to_string(),
        ]
    );
}

#[test]
fn rex_prompt_waits_until_working() {
    // rex has no atomic prompt: the verb reads the agent, types the text whole
    // into the block the label pins, presses enter, and reads the agent again
    // until it is seen in a state `--until` names. The 4 KB prompt is one
    // argument, as the probe on TSK92 found arrives whole through `rex send`.
    let (_scratch, home) = scratch("rex-prompt-working");
    let (_fake, fake) = fake_rex::folder("rex-prompt-working");
    fake_rex::answers(&fake, "api call target.resolve", PINNED);
    fake_rex::answers(&fake, "block call process", r#"{"last_exit":null}"#);
    fake_rex::answers(&fake, "block call program_resume_records", CLAUDE_RESUMED);
    // The agent is idle when it is read, and stays idle for one look before it
    // works; every read past those answers working.
    fake_rex::answers_in_turn(
        &fake,
        "block call program_status",
        &[REPORTED_IDLE, REPORTED_IDLE],
    );
    fake_rex::answers(&fake, "block call program_status", REPORTED_WORKING);
    let text = "run the skill ".repeat(4096 / 14);
    let output = run_rex(
        &home,
        &fake,
        Some("rex"),
        &[("REX_BLOCK", "block:1")],
        &[
            "mux",
            "agent",
            "prompt",
            "builder",
            &text,
            "--until",
            "working",
            "--timeout",
            "5000",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["command"], "mux agent prompt");
    assert_eq!(envelope["data"]["name"], "builder");
    assert_eq!(envelope["data"]["state"], "working");
    assert!(output.stderr.is_empty(), "{output:?}");
    let calls = fake_rex::calls(&fake);
    // The agent was read before anything was typed, the text went in as one
    // argument, enter ran it, and the agent was read again until it worked.
    assert_eq!(
        calls[..4],
        [
            "api call -s block:1 target.resolve {\"kinds\":[\"block\"],\"queries\":[\"builder\"],\"scope\":{\"session\":\"block:1\"}}",
            "block call -b block:9 process",
            "block call -b block:9 program_resume_records",
            "block call -b block:9 program_status",
        ],
        "{calls:?}"
    );
    assert_eq!(calls[4], format!("send -b block:9 -- {text}"), "{calls:?}");
    assert_eq!(calls[5], "send-key -b block:9 enter", "{calls:?}");
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.starts_with("send -b") || call.starts_with("send-key"))
            .count(),
        2,
        "the prompt is typed and entered once: {calls:?}"
    );
    let reads = calls
        .iter()
        .filter(|call| call.as_str() == "block call -b block:9 program_status")
        .count();
    assert!(reads >= 4, "the agent was read until it worked: {calls:?}");
}

#[test]
fn rex_prompt_whose_enter_never_went_is_not_sent_again() {
    // The text stands in the block and rex would not send enter, however many
    // times hugo tries: the verb refuses with the mux's own words — which name
    // the text typed — and the prompt is not sent again, which would leave it
    // in the pane twice.
    let (_scratch, home) = scratch("rex-prompt-typed");
    let (_fake, fake) = fake_rex::folder("rex-prompt-typed");
    fake_rex::answers(&fake, "api call target.resolve", PINNED);
    fake_rex::answers(&fake, "block call process", r#"{"last_exit":null}"#);
    fake_rex::answers(&fake, "block call program_resume_records", CLAUDE_RESUMED);
    fake_rex::answers(&fake, "block call program_status", REPORTED_IDLE);
    fake_rex::answers(&fake, "send", "");
    fake_rex::refuses(&fake, "send-key", "Error: no server");
    let output = run_rex(
        &home,
        &fake,
        Some("rex"),
        &[("REX_BLOCK", "block:1")],
        &[
            "mux",
            "agent",
            "prompt",
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "5000",
        ],
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], "mux agent prompt");
    assert_eq!(envelope["error"]["code"], "internal", "{envelope}");
    assert!(
        envelope["error"]["message"]
            .as_str()
            .is_some_and(|message| {
                message.contains("run the skill") && message.contains("must not be sent again")
            }),
        "{envelope}"
    );
    assert!(output.stderr.is_empty(), "{output:?}");
    let calls = fake_rex::calls(&fake);
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.starts_with("send -b"))
            .count(),
        1,
        "the text is typed once: {calls:?}"
    );
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.as_str() == "send-key -b block:9 enter")
            .count(),
        3,
        "enter is tried a bounded number of times: {calls:?}"
    );
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.as_str() == "block call -b block:9 program_status")
            .count(),
        1,
        "the agent is read before the typing, and not waited for after it: {calls:?}"
    );
}

#[test]
fn rex_prompt_whose_read_fails_once_after_enter_is_not_sent_again() {
    // The text is typed and enter went, and rex then fails one read of the
    // agent. A read that failed says nothing about the agent, so hugo reads it
    // again until the deadline rather than answer at once that the prompt was
    // not taken — an answer the verb would act on by typing the prompt a
    // second time. The verb answers the timeout, with nothing typed again.
    let (_scratch, home) = scratch("rex-prompt-read-failed");
    let (_fake, fake) = fake_rex::folder("rex-prompt-read-failed");
    fake_rex::answers(&fake, "api call target.resolve", PINNED);
    fake_rex::answers(&fake, "block call process", r#"{"last_exit":null}"#);
    fake_rex::answers(&fake, "block call program_resume_records", CLAUDE_RESUMED);
    fake_rex::answers(&fake, "block call program_status", REPORTED_IDLE);
    // The second read of the agent — the first one after the typing — fails.
    fake_rex::refuses_at(&fake, "block call program_status", 2, "Error: no server");
    let output = run_rex(
        &home,
        &fake,
        Some("rex"),
        &[("REX_BLOCK", "block:1")],
        &[
            "mux",
            "agent",
            "prompt",
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "1000",
        ],
    );
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], "mux agent prompt");
    assert_eq!(envelope["error"]["code"], "prompt.timeout", "{envelope}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let calls = fake_rex::calls(&fake);
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.starts_with("send -b"))
            .count(),
        1,
        "the text is typed once: {calls:?}"
    );
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.as_str() == "send-key -b block:9 enter")
            .count(),
        1,
        "enter went once: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .filter(|call| call.as_str() == "block call -b block:9 program_status")
            .count()
            >= 3,
        "the agent is read again after the read that failed: {calls:?}"
    );
}

#[test]
fn rex_prompt_refuses_a_busy_agent() {
    // The agent is already working, and rex cannot queue a prompt behind the
    // one it runs: the verb refuses with agent.busy, and nothing is typed.
    let (_scratch, home) = scratch("rex-prompt-busy");
    let (_fake, fake) = fake_rex::folder("rex-prompt-busy");
    fake_rex::answers(&fake, "api call target.resolve", PINNED);
    fake_rex::answers(&fake, "block call process", r#"{"last_exit":null}"#);
    fake_rex::answers(&fake, "block call program_resume_records", CLAUDE_RESUMED);
    fake_rex::answers(&fake, "block call program_status", REPORTED_WORKING);
    let output = run_rex(
        &home,
        &fake,
        Some("rex"),
        &[("REX_BLOCK", "block:1")],
        &[
            "mux",
            "agent",
            "prompt",
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "5000",
        ],
    );
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let envelope = envelope(&output);
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(envelope["command"], "mux agent prompt");
    assert_eq!(envelope["error"]["code"], "agent.busy");
    assert!(
        envelope["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("builder")),
        "{envelope}"
    );
    assert_eq!(envelope["error"]["remedy"], "hugo mux agent get builder");
    assert!(output.stderr.is_empty(), "{output:?}");
    // The agent was read, and nothing was typed into it.
    assert_eq!(
        fake_rex::calls(&fake),
        vec![
            "api call -s block:1 target.resolve {\"kinds\":[\"block\"],\"queries\":[\"builder\"],\"scope\":{\"session\":\"block:1\"}}"
                .to_string(),
            "block call -b block:9 process".to_string(),
            "block call -b block:9 program_resume_records".to_string(),
            "block call -b block:9 program_status".to_string(),
        ]
    );
}
