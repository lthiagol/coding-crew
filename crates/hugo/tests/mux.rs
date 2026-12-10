//! `hugo mux check`, `hugo mux tab open`, `hugo mux agent start`,
//! `hugo mux agent list`, `hugo mux agent get <name>` and
//! `hugo mux tab close <tab>` through the real binary, against a fake herdr
//! on PATH.
//!
//! The verbs read no configuration and no runtime record: they answer in
//! talita's envelope and exit, so nothing of the machine's is touched.

#[path = "support/fake_herdr.rs"]
mod fake_herdr;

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
/// herdr's refusal of `agent get builder`: no agent has that name.
const NOT_FOUND: &str = r#"{"error":{"code":"agent_not_found","message":"agent target builder not found"},"id":"cli:agent:get"}"#;
/// The workspace herdr opens a tab in: `tab create` is refused without it.
const WORKSPACE: &[(&str, &str)] = &[("HERDR_WORKSPACE_ID", "w1")];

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

/// `hugo <args>` with the fake herdr first on PATH and no mux in the
/// environment, unless `mux` names one through HUGO_MUX; `env` is set beside
/// it.
fn run(home: &Path, fake: &Path, mux: Option<&str>, env: &[(&str, &str)], args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hugo"));
    command
        .current_dir(home)
        .args(args)
        .env("HOME", home)
        .env("PATH", fake_herdr::path(fake));
    for name in ["HUGO_MUX", "HERDR_ENV", "HERDR_WORKSPACE_ID", "REX_BLOCK"] {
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
