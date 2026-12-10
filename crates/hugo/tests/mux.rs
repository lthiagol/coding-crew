//! `hugo mux check`, `hugo mux agent list` and `hugo mux agent get <name>`
//! through the real binary, against a fake herdr on PATH.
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
/// environment, unless `mux` names one through HUGO_MUX.
fn run(home: &Path, fake: &Path, mux: Option<&str>, args: &[&str]) -> Output {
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
    command.output().expect("running hugo")
}

/// The envelope hugo printed: one JSON object on stdout.
fn envelope(output: &Output) -> Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(stdout.trim()).unwrap_or_else(|error| panic!("{error}: {stdout}"))
}

#[test]
fn mux_refuses_outside_a_mux() {
    // Outside a mux, with HUGO_MUX naming none, the three verbs refuse with
    // mux.absent — and no mux is run.
    let (_scratch, home) = scratch("absent");
    let (_fake, fake) = fake_herdr::folder("absent");
    for args in [
        &["mux", "check"][..],
        &["mux", "agent", "list"][..],
        &["mux", "agent", "get", "builder"][..],
    ] {
        let output = run(&home, &fake, None, args);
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
