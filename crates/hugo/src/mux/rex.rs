//! rex, the second multiplexer (ADR 0027).
//!
//! Every rex command hugo runs is here, behind [`Mux`]: the verbs are rex's
//! own, and their answers are read as rex writes them. In rex a tab is a
//! *window* and a pane a *block*; `REX_BLOCK` names the caller's block, and
//! its session is the one a new window opens in. rex is a command, so each
//! call is bounded, and a call that runs past its bound is an error that
//! names the command.
//!
//! The probe on TSK92 settled what rex reports: `working`, `blocked` and
//! `idle` through `program_status`, and a resume record only for a harness
//! that writes one. Reading an agent from that is the backend's later task;
//! this one hosts the caller, opens tabs, starts named agents and closes
//! tabs.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use serde_json::Value;

use coding_crew_core::bounded::{self, Answer};
use coding_crew_core::crew::shell_word;
use coding_crew_core::harness;

use super::{Agent, AgentState, Mux, PromptAnswer, Tab, TabOpenError};

/// The environment variable rex sets in a block it hosts (ADR 0027 decision
/// 1). Its value is the caller's block, and the session that holds it is the
/// one the verbs act in.
pub(crate) const REX_BLOCK: &str = "REX_BLOCK";

/// How long a rex call may take before hugo gives up on it. rex answers from
/// its own server within its ten-second timeout, so a call that runs past
/// this is stuck, not slow.
const REX_BOUND: Duration = Duration::from_secs(10);

/// rex, the session hugo runs in.
pub struct Rex {
    /// The caller's block: `REX_BLOCK`, which names the session the verbs
    /// act in. A test stands a block in for it.
    block: String,
    /// The command rex is run as: `rex`, found on PATH. A test stands a
    /// scripted tool in for it.
    program: String,
}

impl Rex {
    /// rex as hugo finds it: the caller's block, and `rex` on PATH.
    /// [`Mux::hosted`] says whether hugo runs in a block rex manages.
    pub fn from_env() -> Self {
        Self {
            block: std::env::var(REX_BLOCK).unwrap_or_default(),
            program: "rex".to_string(),
        }
    }

    /// rex as a test stands it in: the caller's block, and the program to
    /// run.
    #[cfg(test)]
    pub(crate) fn scripted(block: &str, program: &str) -> Self {
        Self {
            block: block.to_string(),
            program: program.to_string(),
        }
    }
}

impl Mux for Rex {
    fn name(&self) -> &'static str {
        "rex"
    }

    fn hosted(&self) -> bool {
        // An empty value still says rex hosts the caller, as the choice of
        // mux reads it (`super::selected`), so the two never disagree.
        std::env::var_os(REX_BLOCK).is_some()
    }

    fn pane(&self) -> Option<String> {
        std::env::var(REX_BLOCK)
            .ok()
            .filter(|block| !block.is_empty())
    }

    fn agent_named(&self, name: &str) -> Result<bool> {
        if self.block.is_empty() {
            return Err(anyhow!(
                "REX_BLOCK is not set: hugo cannot say which rex session holds {name}"
            ));
        }
        // A name that resolves to one block, or matches several, is held:
        // hugo addresses agents by name, so a name rex cannot pin to one
        // thing is not free to start an agent under.
        let answer = rex_json(
            &self.program,
            &resolve_args(&self.block, name),
            "api call target.resolve",
        )?;
        named_of(&answer, name)
    }

    fn tab_open(
        &self,
        label: &str,
        cwd: &Path,
        env: &[(String, String)],
    ) -> Result<Tab, TabOpenError> {
        if self.block.is_empty() {
            return Err(TabOpenError::refused(anyhow!(
                "REX_BLOCK is not set: hugo cannot say which rex session the tab opens in"
            )));
        }
        let window = rex_json(
            &self.program,
            &window_new_args(label, cwd, env),
            "window new",
        )
        .map_err(TabOpenError::refused)?;
        let window_id = text_at(&window, &["window_id"]).map_err(TabOpenError::refused)?;
        // The window is open from here on: an answer without its block leaves
        // it open, and the failure names the window that was left.
        let block =
            block_of(&window).map_err(|error| TabOpenError::left_open(window_id.clone(), error))?;
        Ok(Tab {
            tab: window_id,
            pane: block,
        })
    }

    fn agent_start(&self, name: &str, kind: &str, pane: &str, args: &[String]) -> Result<()> {
        if self.block.is_empty() {
            return Err(anyhow!(
                "REX_BLOCK is not set: hugo cannot say which rex session holds block {pane}"
            ));
        }
        // The kind names the harness the verb resolved; rex starts the
        // harness's own program, so the kind is looked up for the binary it
        // runs. A kind that names no harness runs nothing.
        let binary = harness::find(kind)
            .map(|found| found.binary)
            .with_context(|| format!("the kind {kind} names no harness hugo knows"))?;
        // The label goes on before the harness's line: a failure then leaves
        // an empty pane, not a running agent hugo cannot address.
        rex(
            &self.program,
            &set_label_args(&self.block, pane, name),
            "api call session.set_block_label",
        )
        .with_context(|| format!("block {pane} carries no label {name}: nothing started"))?;
        // The pane's shell reads the line, and the verb's args are argv: each
        // one is typed as a word the shell reads back as itself, or the shell
        // would split, expand or end one early.
        let line = std::iter::once(binary.to_string())
            .chain(args.iter().map(|arg| shell_word(arg)))
            .collect::<Vec<_>>()
            .join(" ");
        rex(
            &self.program,
            &send_args(pane, &line),
            &format!("send -b {pane}"),
        )
        .with_context(|| {
            format!("block {pane} is labelled {name}, but the harness was not started")
        })?;
        rex(
            &self.program,
            &enter_args(pane),
            &format!("send-key -b {pane} enter"),
        )
        .with_context(|| {
            format!(
                "block {pane} is labelled {name}, and the harness's line is typed but enter was not sent"
            )
        })?;
        Ok(())
    }

    fn agent_state(&self, _name: &str) -> Option<AgentState> {
        // rex says the state through the block's `program_status`; hugo's
        // reading of it is the backend's later task.
        None
    }

    fn agent_list(&self) -> Result<Vec<Agent>> {
        // The blocks of the session, read as agents by their labels, follow.
        Err(anyhow!("hugo lists no agents from rex yet"))
    }

    fn agent_get(&self, name: &str) -> Result<Agent> {
        // Reading a block's state and native id follows.
        Err(anyhow!("hugo reads no agent {name} from rex yet"))
    }

    fn tab_close(&self, tab: &str) -> Result<()> {
        rex(
            &self.program,
            &words(&["window", "close", tab]),
            "window close",
        )?;
        Ok(())
    }

    fn agent_prompt(
        &self,
        name: &str,
        _text: &str,
        _until: &[AgentState],
        _timeout: Duration,
    ) -> PromptAnswer {
        // Sending and confirming by state follow.
        PromptAnswer::Refused {
            rejected: false,
            error: anyhow!("hugo prompts no agent {name} through rex yet"),
        }
    }

    fn prompt_by_hand(&self, name: &str, text: &str) -> String {
        format!(
            "rex send -b <block> {} && rex send-key -b <block> enter, with <block> the block labelled {name}",
            shell_word(text)
        )
    }
}

/// Whether a `target.resolve` answer says the session holds a block by that
/// name. One match, or several, is held; nothing matched is free; a status
/// rex has not taught hugo reads as nothing matched, as rex's own contract
/// says to read it. An answer without a result for the query is rex failing
/// to say.
fn named_of(answer: &Value, name: &str) -> Result<bool> {
    let status = answer
        .get("results")
        .and_then(Value::as_array)
        .and_then(|results| results.first())
        .and_then(|result| result.get("status"))
        .and_then(Value::as_str)
        .with_context(|| format!("rex answered without a result for {name}"))?;
    match status {
        "resolved" | "ambiguous" => Ok(true),
        _ => Ok(false),
    }
}

/// The command that opens the window in the caller's session: the label names
/// the tab, `-c` the folder its pane starts in, each `--env` a pair that pane
/// starts with, and `--focus=false` leaves the caller's pane focused.
fn window_new_args(label: &str, cwd: &Path, env: &[(String, String)]) -> Vec<String> {
    let mut args = words(&["window", "new", label, "-c"]);
    args.push(cwd.display().to_string());
    for (key, value) in env {
        args.extend(words(&["--env"]));
        args.push(format!("{key}={value}"));
    }
    args.extend(words(&["--focus=false", "--json"]));
    args
}

/// The command that asks whether the session holds a block by that name. The
/// caller's block names the session, both to attach to and to scope the
/// search to: a label another session holds is not this one's.
fn resolve_args(block: &str, name: &str) -> Vec<String> {
    let mut args = words(&["api", "call", "-s", block, "target.resolve"]);
    args.push(
        serde_json::json!({
            "kinds": ["block"],
            "queries": [name],
            "scope": {"session": block},
        })
        .to_string(),
    );
    args
}

/// The command that labels a block, so hugo can address the agent by name:
/// `target.resolve` finds a block by its label.
fn set_label_args(block: &str, pane: &str, name: &str) -> Vec<String> {
    let mut args = words(&["api", "call", "-s", block, "session.set_block_label"]);
    args.push(
        serde_json::json!({
            "block_id": pane,
            "label": name,
        })
        .to_string(),
    );
    args
}

/// The command that types the harness's line into the pane's shell.
fn send_args(pane: &str, line: &str) -> Vec<String> {
    words(&["send", "-b", pane, line])
}

/// The command that runs the typed line.
fn enter_args(pane: &str) -> Vec<String> {
    words(&["send-key", "-b", pane, "enter"])
}

fn words(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| part.to_string()).collect()
}

/// Run rex with `args`, bounded, and return what it answered. A call that
/// cannot run, or runs past the bound, is an error that names the command.
fn rex_answer(program: &str, args: &[String]) -> Result<Answer> {
    bounded::run(program, args, REX_BOUND).with_context(|| format!("rex {}", command(args)))
}

/// Run rex with `args`, and check it answered well: its own words for a
/// refusal stand in the error.
fn rex(program: &str, args: &[String], command: &str) -> Result<()> {
    let answer = rex_answer(program, args)?;
    if answer.status.success() {
        return Ok(());
    }
    Err(refused(command, &answer))
}

/// Run rex with `args`, and return its stdout as JSON.
fn rex_json(program: &str, args: &[String], command: &str) -> Result<Value> {
    let answer = rex_answer(program, args)?;
    if !answer.status.success() {
        return Err(refused(command, &answer));
    }
    serde_json::from_slice(&answer.stdout)
        .with_context(|| format!("rex {command}: the answer is not JSON"))
}

/// The error for a rex call that ran and failed: its command, and rex's own
/// words for why.
fn refused(command: &str, answer: &Answer) -> anyhow::Error {
    let stderr = String::from_utf8_lossy(&answer.stderr);
    let stdout = String::from_utf8_lossy(&answer.stdout);
    let why = [stderr.trim(), stdout.trim()]
        .into_iter()
        .find(|why| !why.is_empty())
        .unwrap_or("failed");
    anyhow!("rex {command}: {why}")
}

/// The words that name a rex call, for an error to name.
fn command(args: &[String]) -> String {
    args.iter().take(2).cloned().collect::<Vec<_>>().join(" ")
}

/// The text at a path in rex's answer. An answer without it names the path.
fn text_at(value: &Value, path: &[&str]) -> Result<String> {
    path.iter()
        .try_fold(value, |node, key| node.get(key))
        .and_then(Value::as_str)
        .map(str::to_string)
        .with_context(|| format!("rex answered without {}", path.join(".")))
}

/// The pane of the window rex answered: its first block.
fn block_of(window: &Value) -> Result<String> {
    window
        .get("block_ids")
        .and_then(Value::as_array)
        .and_then(|blocks| blocks.first())
        .and_then(Value::as_str)
        .map(str::to_string)
        .with_context(|| "rex answered without block_ids[0]")
}

/// A rex stand-in's answer to one call: its exit code, stdout and stderr.
#[cfg(test)]
#[derive(Clone, Copy)]
pub(crate) struct Reply {
    code: i32,
    stdout: &'static str,
    stderr: &'static str,
}

/// A stand-in's answer that succeeded.
#[cfg(test)]
pub(crate) fn answered(stdout: &'static str) -> Reply {
    Reply {
        code: 0,
        stdout,
        stderr: "",
    }
}

/// A stand-in's answer that failed.
#[cfg(test)]
pub(crate) fn refusing(stdout: &'static str, stderr: &'static str) -> Reply {
    Reply {
        code: 1,
        stdout,
        stderr,
    }
}

/// The script a scripted rex runs: each call takes the next reply in its
/// folder and logs its arguments there.
#[cfg(test)]
const SCRIPT: &str = r#"#!/bin/sh
dir=$(dirname "$0")
n=$(cat "$dir/count" 2>/dev/null || echo 0)
n=$((n + 1))
echo "$n" > "$dir/count"
echo "$*" >> "$dir/calls"
cat "$dir/reply-$n.out"
cat "$dir/reply-$n.err" >&2
exit "$(cat "$dir/reply-$n.code")"
"#;

/// A rex stand-in that answers the calls in order with `replies`. The mux
/// runs it as rex, so the real sequence, bounds and reading of the answers
/// are what the tests drive.
#[cfg(test)]
pub(crate) struct Scripted {
    /// The folder holding the stand-in and its replies, removed when the
    /// guard drops.
    _scratch: tempfile::TempDir,
    dir: std::path::PathBuf,
    program: String,
}

#[cfg(test)]
impl Scripted {
    pub(crate) fn new(name: &str, replies: &[Reply]) -> Self {
        let (scratch, tool) = crate::catalog::scratch_tool(&format!("rex-{name}"), SCRIPT);
        let dir = tool.parent().expect("the tool's folder").to_path_buf();
        for (index, reply) in replies.iter().enumerate() {
            let n = index + 1;
            let write = |ext: &str, text: &str| {
                std::fs::write(dir.join(format!("reply-{n}.{ext}")), text).expect("a reply")
            };
            write("out", reply.stdout);
            write("err", reply.stderr);
            write("code", &reply.code.to_string());
        }
        Self {
            _scratch: scratch,
            dir,
            program: tool.to_string_lossy().into_owned(),
        }
    }

    /// The mux that runs the stand-in, in the caller's block `block:1`.
    pub(crate) fn rex(&self) -> Rex {
        Rex::scripted("block:1", &self.program)
    }

    /// The calls made, each as its arguments.
    pub(crate) fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

/// rex's answer to `window new`: the window, and its first block.
#[cfg(test)]
const WINDOW: &str = r#"{"window_id":"window:3","block_ids":["block:9"]}"#;
/// A window answer that names no block.
#[cfg(test)]
const WINDOW_WITHOUT_BLOCK: &str = r#"{"window_id":"window:3"}"#;
/// A `target.resolve` answer that matches nothing.
#[cfg(test)]
const LABEL_FREE: &str =
    r#"{"results":[{"query":"builder","status":"not_found","reason":"no block"}]}"#;
/// A `target.resolve` answer that matches one block.
#[cfg(test)]
const LABEL_TAKEN: &str = r#"{"results":[{"query":"builder","status":"resolved","target":{"kind":"block","session_id":"session:1","window_id":"window:3","block_id":"block:9","label":"builder","where":"window 1"}}]}"#;
/// A `target.resolve` answer that matches several.
#[cfg(test)]
const LABEL_AMBIGUOUS: &str = r#"{"results":[{"query":"builder","status":"ambiguous","candidates":[{"kind":"block","label":"builder"},{"kind":"block","label":"builder"}]}]}"#;
/// A `target.resolve` answer with no result for the query.
#[cfg(test)]
const ANSWER_WITHOUT_RESULT: &str = r#"{"results":[]}"#;
/// `session.set_block_label`'s answer: the session's revision.
#[cfg(test)]
const LABELLED: &str = r#"{"revision":7}"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// The harness's line as rex is to type it.
    fn started_args() -> Vec<String> {
        vec![
            "--standalone".to_string(),
            "--auto".to_string(),
            "--session".to_string(),
            "ses_1".to_string(),
        ]
    }

    #[test]
    fn the_window_opens_in_the_callers_session_at_the_cwd_and_is_labelled() {
        assert_eq!(
            window_new_args("builder", Path::new("/work/project"), &[]),
            [
                "window",
                "new",
                "builder",
                "-c",
                "/work/project",
                "--focus=false",
                "--json"
            ]
        );
    }

    #[test]
    fn the_window_carries_the_environment_its_agent_starts_with() {
        let env = [("TALITA_SESSION".to_string(), "ses_1".to_string())];
        assert_eq!(
            window_new_args("builder", Path::new("/work/project"), &env),
            [
                "window",
                "new",
                "builder",
                "-c",
                "/work/project",
                "--env",
                "TALITA_SESSION=ses_1",
                "--focus=false",
                "--json"
            ]
        );
    }

    #[test]
    fn the_name_check_scopes_the_callers_session_and_the_label_goes_on_the_pane() {
        // The block names the session both to attach to and to search in, and
        // the arguments are one JSON object, so a name that would break it is
        // only ever a string inside.
        assert_eq!(
            resolve_args("block:1", "builder"),
            [
                "api",
                "call",
                "-s",
                "block:1",
                "target.resolve",
                r#"{"kinds":["block"],"queries":["builder"],"scope":{"session":"block:1"}}"#
            ]
        );
        assert_eq!(
            set_label_args("block:1", "block:9", "builder"),
            [
                "api",
                "call",
                "-s",
                "block:1",
                "session.set_block_label",
                r#"{"block_id":"block:9","label":"builder"}"#
            ]
        );
    }

    #[test]
    fn the_harness_is_typed_as_one_line_and_run_by_one_enter() {
        assert_eq!(
            send_args("block:9", "opencode --standalone --auto"),
            ["send", "-b", "block:9", "opencode --standalone --auto"]
        );
        assert_eq!(
            enter_args("block:9"),
            ["send-key", "-b", "block:9", "enter"]
        );
    }

    #[test]
    fn a_name_that_resolves_or_matches_several_is_held_and_one_that_matches_nothing_is_free() {
        let held: Vec<&str> = vec![LABEL_TAKEN, LABEL_AMBIGUOUS];
        for answer in held {
            let answer: Value = serde_json::from_str(answer).expect("an answer");
            assert!(named_of(&answer, "builder").expect("rex says"), "{answer}");
        }
        let free: Value = serde_json::from_str(LABEL_FREE).expect("an answer");
        assert!(!named_of(&free, "builder").expect("rex says"));
        // A status rex has not taught hugo reads as nothing matched.
        let unknown: Value =
            serde_json::from_str(r#"{"results":[{"query":"builder","status":"moved"}]}"#)
                .expect("an answer");
        assert!(!named_of(&unknown, "builder").expect("rex says"));
    }

    #[test]
    fn a_resolve_answer_without_a_result_is_rex_failing_to_say() {
        let answer: Value = serde_json::from_str(ANSWER_WITHOUT_RESULT).expect("an answer");
        let error = named_of(&answer, "builder").expect_err("no result");
        assert!(error.to_string().contains("builder"), "{error:#}");
    }

    #[test]
    fn the_window_and_its_block_are_read_from_rexs_answer() {
        let answer: Value = serde_json::from_str(WINDOW).expect("an answer");
        assert_eq!(
            text_at(&answer, &["window_id"]).expect("the window"),
            "window:3"
        );
        assert_eq!(block_of(&answer).expect("the block"), "block:9");
    }

    #[test]
    fn a_tab_without_rex_block_runs_nothing() {
        // The check is before any rex command: without the caller's block
        // there is no session to open in, and rex is not run.
        let rex = Rex::scripted("", "rex");
        let failure = rex
            .tab_open("builder", Path::new("/work/project"), &[])
            .expect_err("no block");
        assert_eq!(failure.tab, None, "{failure:?}");
        assert!(
            failure.error.to_string().contains("REX_BLOCK"),
            "{:#}",
            failure.error
        );
    }

    #[test]
    fn a_window_answer_without_a_block_names_the_window_left_open() {
        // The window was opened before the answer was read: the failure says
        // which one was left behind, so the caller can close it.
        let scripted = Scripted::new("no-block", &[answered(WINDOW_WITHOUT_BLOCK)]);
        let failure = scripted
            .rex()
            .tab_open("builder", Path::new("/work/project"), &[])
            .expect_err("no block");
        assert_eq!(failure.tab.as_deref(), Some("window:3"));
        assert!(
            failure.error.to_string().contains("block_ids[0]"),
            "{:#}",
            failure.error
        );
    }

    #[test]
    fn a_window_rex_refused_to_open_names_no_window() {
        // rex refused the command: nothing was opened, so nothing is left.
        let scripted = Scripted::new("window-refused", &[refusing("", "Error: no server")]);
        let failure = scripted
            .rex()
            .tab_open("builder", Path::new("/work/project"), &[])
            .expect_err("the window is refused");
        assert_eq!(failure.tab, None, "{failure:?}");
        assert!(
            failure.error.to_string().contains("no server"),
            "{:#}",
            failure.error
        );
    }

    #[test]
    fn an_agent_is_named_only_when_rex_holds_its_label() {
        let scripted = Scripted::new("named", &[answered(LABEL_TAKEN)]);
        assert!(scripted.rex().agent_named("builder").expect("rex says"));
        assert_eq!(scripted.calls(), vec![resolve_call("builder")]);
    }

    #[test]
    fn a_name_check_without_rex_block_runs_nothing() {
        // The check is before any rex command: without the caller's block
        // there is no session to search for the name, and rex is not run.
        let rex = Rex::scripted("", "rex");
        let error = rex.agent_named("builder").expect_err("no block");
        assert!(error.to_string().contains("REX_BLOCK"), "{error:#}");
    }

    #[test]
    fn a_kind_that_names_no_harness_starts_nothing() {
        // The kind is read before any rex command, so a kind hugo does not
        // know leaves the pane exactly as it was.
        let scripted = Scripted::new("no-harness", &[]);
        let error = scripted
            .rex()
            .agent_start("builder", "aider", "block:9", &started_args())
            .expect_err("no such harness");
        assert!(error.to_string().contains("aider"), "{error:#}");
        assert_eq!(scripted.calls(), Vec::<String>::new());
    }

    #[test]
    fn the_agent_start_labels_the_block_then_types_and_runs_the_harness() {
        let scripted = Scripted::new("start", &[answered(LABELLED), answered(""), answered("")]);
        scripted
            .rex()
            .agent_start("builder", "opencode", "block:9", &started_args())
            .expect("the agent starts");
        assert_eq!(
            scripted.calls(),
            vec![
                "api call -s block:1 session.set_block_label {\"block_id\":\"block:9\",\"label\":\"builder\"}"
                    .to_string(),
                "send -b block:9 opencode --standalone --auto --session ses_1".to_string(),
                "send-key -b block:9 enter".to_string(),
            ]
        );
    }

    #[test]
    fn an_arg_with_a_space_or_a_quote_is_typed_as_one_shell_word() {
        // The pane's shell re-splits the line it reads, so an arg is typed
        // as one word the shell reads back as itself; a bare arg stands as
        // it is, as the test above asserts.
        let scripted = Scripted::new("quoted", &[answered(LABELLED), answered(""), answered("")]);
        scripted
            .rex()
            .agent_start(
                "builder",
                "opencode",
                "block:9",
                &[
                    "--append-system-prompt".to_string(),
                    "it's a crew".to_string(),
                ],
            )
            .expect("the agent starts");
        assert_eq!(
            scripted.calls(),
            vec![
                "api call -s block:1 session.set_block_label {\"block_id\":\"block:9\",\"label\":\"builder\"}"
                    .to_string(),
                "send -b block:9 opencode --append-system-prompt 'it'\\''s a crew'".to_string(),
                "send-key -b block:9 enter".to_string(),
            ]
        );
    }

    #[test]
    fn a_failed_label_leaves_the_pane_empty_and_names_it() {
        let scripted = Scripted::new(
            "label-refused",
            &[refusing(
                "",
                r#"Error: block block:9 is not in session session:1"#,
            )],
        );
        let error = scripted
            .rex()
            .agent_start("builder", "opencode", "block:9", &started_args())
            .expect_err("the label failed");
        assert!(
            error
                .to_string()
                .contains("block block:9 carries no label builder"),
            "{error:#}"
        );
        // The harness's line was never typed.
        assert_eq!(scripted.calls().len(), 1, "{:?}", scripted.calls());
    }

    #[test]
    fn a_failed_send_names_the_labelled_block_and_what_stands() {
        let scripted = Scripted::new(
            "send-refused",
            &[
                answered(LABELLED),
                refusing("", "Error: block block:9 is gone"),
            ],
        );
        let error = scripted
            .rex()
            .agent_start("builder", "opencode", "block:9", &started_args())
            .expect_err("the send failed");
        assert!(
            error.to_string().contains("is labelled builder"),
            "{error:#}"
        );
        // The enter was never sent.
        assert_eq!(scripted.calls().len(), 2, "{:?}", scripted.calls());
    }

    #[test]
    fn the_tab_close_runs_rexs_own_command() {
        let scripted = Scripted::new(
            "window-close",
            &[answered(""), refusing("", "Error: no window window:3")],
        );
        let rex = scripted.rex();
        rex.tab_close("window:3").expect("the window closes");
        let error = rex.tab_close("window:3").expect_err("rex refuses");
        assert!(
            error.to_string().contains("no window window:3"),
            "{error:#}"
        );
        assert_eq!(
            scripted.calls(),
            vec!["window close window:3".to_string(); 2]
        );
    }

    #[test]
    fn the_verbs_rex_answers_nothing_for_yet_refuse_rather_than_answer() {
        let rex = Rex::scripted("block:1", "rex");
        assert!(rex.agent_list().is_err());
        assert!(rex.agent_get("builder").is_err());
        assert_eq!(rex.agent_state("builder"), None);
        assert!(matches!(
            rex.agent_prompt(
                "builder",
                "run the skill",
                &[AgentState::Working],
                Duration::from_secs(1)
            ),
            PromptAnswer::Refused { .. }
        ));
        // The by-hand words name rex's own commands and the block by its
        // label, as a prompt sent by hand is.
        assert_eq!(
            rex.prompt_by_hand("builder", "run the skill"),
            "rex send -b <block> 'run the skill' && rex send-key -b <block> enter, with <block> the block labelled builder"
        );
    }

    /// The resolve call the scripted rex logs for `name`.
    fn resolve_call(name: &str) -> String {
        format!(
            "api call -s block:1 target.resolve {{\"kinds\":[\"block\"],\"queries\":[\"{name}\"],\"scope\":{{\"session\":\"block:1\"}}}}"
        )
    }
}
