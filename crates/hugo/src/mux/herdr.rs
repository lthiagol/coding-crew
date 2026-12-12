//! herdr, the multiplexer hugo runs in today.
//!
//! Every herdr command hugo runs is here, behind [`Mux`]: the verbs are
//! herdr's own, and their answers are read as herdr writes them. herdr is a
//! command, so each call is bounded, and a call that runs past its bound is
//! an error that names the command.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use serde_json::Value;

use coding_crew_core::bounded::{self, Answer};
use coding_crew_core::crew::shell_word;

use super::{Agent, AgentState, Mux, PromptAnswer, Tab, TabOpenError};

/// The code herdr answers with when no agent has the name asked for.
const AGENT_NOT_FOUND: &str = "agent_not_found";

/// The code herdr answers with when a prompt is sent to an agent already
/// blocked: the prompt is rejected before any input is sent.
const AGENT_BLOCKED: &str = "agent_blocked";

/// How long a herdr call may take before hugo gives up on it. herdr answers
/// from its own socket, so a call that runs past this is stuck, not slow. The
/// one call that waits on its agent has its own bound.
const HERDR_BOUND: Duration = Duration::from_secs(10);

/// How long herdr waits for a started agent to be ready for input.
const AGENT_START_TIMEOUT_MS: u64 = 30_000;

/// How long `herdr agent start` may take: its readiness wait, plus room to
/// report it.
const AGENT_START_BOUND: Duration = Duration::from_secs(35);

/// The room a prompt call is given beyond the timeout it waits with, to send
/// the prompt and report what was seen.
const PROMPT_ROOM: Duration = Duration::from_secs(5);

/// How often a prompt hugo watches itself looks at the agent, while it waits
/// for a state the caller named.
const PROMPT_POLL: Duration = Duration::from_millis(100);

/// herdr, the session hugo runs in.
pub struct Herdr {
    /// The workspace the tab opens in: `HERDR_WORKSPACE_ID`.
    workspace: String,
    /// The command herdr is run as: `herdr`, found on PATH. A test stands a
    /// scripted tool in for it.
    program: String,
}

impl Herdr {
    /// herdr as hugo finds it: the workspace it runs in, and `herdr` on PATH.
    /// [`Mux::hosted`] says whether hugo runs in a pane herdr manages.
    pub fn from_env() -> Self {
        Self {
            workspace: std::env::var("HERDR_WORKSPACE_ID").unwrap_or_default(),
            program: "herdr".to_string(),
        }
    }

    /// herdr as a test stands it in: the workspace, and the program to run.
    #[cfg(test)]
    pub(crate) fn scripted(workspace: &str, program: &str) -> Self {
        Self {
            workspace: workspace.to_string(),
            program: program.to_string(),
        }
    }

    /// Submit a prompt that names idle, and watch the agent for the states the
    /// caller named. herdr's own `--wait` answers only once it has seen the
    /// agent working or blocked, so it cannot answer a prompt that never makes
    /// the agent work — `/clear` stalls there though it ran. Such a prompt is
    /// submitted without herdr's wait, and hugo reads the agent itself: idle
    /// counts once the prompt went in, which is what the caller asked to see.
    fn prompt_and_watch(
        &self,
        name: &str,
        text: &str,
        until: &[AgentState],
        timeout: Duration,
    ) -> PromptAnswer {
        let args = agent_submit_args(name, text);
        // The caller's timeout is the deadline for the whole call, taken
        // before the prompt is submitted: what the watch waits afterwards is
        // what is left of it.
        let deadline = Instant::now() + timeout;
        match herdr_answer_within(&self.program, &args, HERDR_BOUND) {
            Ok(answer) if answer.status.success() => {}
            Ok(answer) => {
                return PromptAnswer::Refused {
                    // herdr rejects a prompt to an agent already blocked before
                    // it sends any input: the agent never saw it.
                    rejected: error_code(&answer.stdout, &answer.stderr)
                        .is_some_and(|code| code == AGENT_BLOCKED),
                    error: refused(&args, &answer),
                };
            }
            Err(error) => {
                return PromptAnswer::Refused {
                    rejected: false,
                    error,
                };
            }
        }
        // The prompt went in: the agent is read until a state the caller named
        // is seen. A read that fails says nothing about the agent — herdr
        // failing to say for a moment — so it is read again until the deadline,
        // and `unread` holds the last read's failure, when a failed read is the
        // last thing known about it. An agent that is gone reaches no named
        // state: it is not waited for.
        let mut unread: Option<anyhow::Error>;
        loop {
            match self.agent_get(name) {
                Ok(agent) => {
                    unread = None;
                    match agent.state {
                        Some(state) if until.contains(&state) => return PromptAnswer::Taken,
                        Some(AgentState::Gone) => break,
                        _ => {}
                    }
                }
                Err(error) => unread = Some(error),
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(PROMPT_POLL.min(left));
        }
        let named: Vec<&str> = until.iter().map(|state| state.as_str()).collect();
        let error = anyhow!(
            "{name} reached none of {} within {} ms",
            named.join(", "),
            timeout.as_millis()
        );
        PromptAnswer::Refused {
            rejected: false,
            // The last read of the agent failed: the words say so, so the
            // answer is not read as an agent seen idle.
            error: match unread {
                Some(why) => error.context(format!("the last read of {name} failed: {why:#}")),
                None => error,
            },
        }
    }
}

impl Mux for Herdr {
    fn name(&self) -> &'static str {
        "herdr"
    }

    fn hosted(&self) -> bool {
        std::env::var("HERDR_ENV").is_ok_and(|value| value == "1")
    }

    fn pane(&self) -> Option<String> {
        std::env::var("HERDR_PANE_ID")
            .ok()
            .filter(|pane| !pane.is_empty())
    }

    fn tab(&self) -> Option<String> {
        tab_of(&self.program, &self.pane()?)
    }

    fn agent_named(&self, name: &str) -> Result<bool> {
        let args = words(&["agent", "get", name]);
        let answer = herdr_answer(&self.program, &args)?;
        if answer.status.success() {
            return Ok(true);
        }
        if not_found(&answer.stdout, &answer.stderr) {
            return Ok(false);
        }
        Err(refused(&args, &answer))
    }

    fn tab_open(
        &self,
        label: &str,
        cwd: &Path,
        env: &[(String, String)],
    ) -> Result<Tab, TabOpenError> {
        if self.workspace.is_empty() {
            return Err(TabOpenError::refused(anyhow!(
                "HERDR_WORKSPACE_ID is not set"
            )));
        }
        let tab = herdr_json(
            &self.program,
            &tab_create_args(&self.workspace, label, cwd, env),
        )
        .map_err(TabOpenError::refused)?;
        let tab_id = text_at(&tab, &["result", "tab", "tab_id"]).map_err(TabOpenError::refused)?;
        // The tab is open from here on: an answer without a pane leaves it
        // open, and the failure names the tab that was left.
        let pane = text_at(&tab, &["result", "root_pane", "pane_id"])
            .map_err(|error| TabOpenError::left_open(tab_id.clone(), error))?;
        Ok(Tab { tab: tab_id, pane })
    }

    fn agent_start(&self, name: &str, kind: &str, pane: &str, args: &[String]) -> Result<()> {
        herdr_within(
            &self.program,
            &agent_start_args(name, kind, pane, args),
            AGENT_START_BOUND,
        )?;
        Ok(())
    }

    fn agent_state(&self, name: &str) -> Option<AgentState> {
        let answer = herdr_json(&self.program, &words(&["agent", "get", name])).ok()?;
        state_of(&answer)
    }

    fn agent_list(&self) -> Result<Vec<Agent>> {
        let answer = herdr_json(&self.program, &words(&["agent", "list"]))?;
        let rows = answer
            .get("result")
            .and_then(|result| result.get("agents"))
            .and_then(Value::as_array)
            .with_context(|| "herdr answered without result.agents")?;
        rows.iter()
            // A row without a name is an agent launched by hand, which hugo
            // cannot address: it is not listed.
            .filter(|row| row.get("name").and_then(Value::as_str).is_some())
            .map(agent_of)
            .collect()
    }

    fn agent_get(&self, name: &str) -> Result<Agent> {
        let args = words(&["agent", "get", name]);
        let answer = herdr_answer(&self.program, &args)?;
        if !answer.status.success() {
            // Only herdr's own "no such agent" reads gone: any other failure
            // is herdr failing to say, not an agent that finished.
            if not_found(&answer.stdout, &answer.stderr) {
                return Ok(Agent {
                    name: name.to_string(),
                    pane: String::new(),
                    state: Some(AgentState::Gone),
                    native: None,
                });
            }
            return Err(refused(&args, &answer));
        }
        let answer: Value = serde_json::from_slice(&answer.stdout)
            .with_context(|| format!("herdr {}: the answer is not JSON", command(&args)))?;
        answer
            .get("result")
            .and_then(|result| result.get("agent"))
            .with_context(|| "herdr answered without result.agent")
            .and_then(agent_of)
    }

    fn tab_close(&self, tab: &str) -> Result<()> {
        herdr(&self.program, &words(&["tab", "close", tab]))?;
        Ok(())
    }

    fn agent_prompt(
        &self,
        name: &str,
        text: &str,
        until: &[AgentState],
        timeout: Duration,
    ) -> PromptAnswer {
        // A prompt that names idle is not given herdr's wait: herdr's own wait
        // answers only once it has seen the agent working or blocked, so a
        // prompt that never makes the agent work would stall there. hugo
        // submits it and watches the agent itself.
        if until.contains(&AgentState::Idle) {
            return self.prompt_and_watch(name, text, until, timeout);
        }
        let args = agent_prompt_args(name, text, until, timeout);
        match herdr_answer_within(&self.program, &args, prompt_bound(timeout)) {
            Ok(answer) if answer.status.success() => PromptAnswer::Taken,
            Ok(answer) => PromptAnswer::Refused {
                // herdr rejects a prompt to an agent already blocked before it
                // sends any input: the agent never saw it.
                rejected: error_code(&answer.stdout, &answer.stderr)
                    .is_some_and(|code| code == AGENT_BLOCKED),
                error: refused(&args, &answer),
            },
            Err(error) => PromptAnswer::Refused {
                rejected: false,
                error,
            },
        }
    }

    fn prompt_by_hand(&self, name: &str, text: &str) -> String {
        format!("herdr agent prompt {name} {}", shell_word(text))
    }
}

/// The state herdr's answer to `agent get` gives the agent. herdr's `done` is
/// the agent's turn ended, waiting for input; a status hugo does not know is no
/// state at all.
fn state_of(answer: &Value) -> Option<AgentState> {
    status_of(answer.get("result")?.get("agent")?)
}

/// The state herdr's own row for an agent gives, read as herdr writes it.
fn status_of(agent: &Value) -> Option<AgentState> {
    match agent.get("agent_status")?.as_str()? {
        "working" => Some(AgentState::Working),
        "blocked" => Some(AgentState::Blocked),
        // `done` is the agent's turn ended: it waits for input, as idle does.
        // Gone is herdr naming no agent at all, not a turn that finished.
        "idle" | "done" => Some(AgentState::Idle),
        _ => None,
    }
}

/// The agent herdr's own row gives: its name, pane, state and native id.
#[allow(dead_code)] // The mux verbs' first caller is not in the binary yet.
fn agent_of(agent: &Value) -> Result<Agent> {
    Ok(Agent {
        name: text_at(agent, &["name"])?,
        pane: text_at(agent, &["pane_id"])?,
        state: status_of(agent),
        native: native_of(agent),
    })
}

/// The harness's own session id, when herdr reports one. herdr leaves
/// `agent_session` out when no integration reported an id, and an empty value
/// is no id either: `jq -er` exits 0 on an empty string (TSK64's FIND-05).
#[allow(dead_code)] // The mux verbs' first caller is not in the binary yet.
fn native_of(agent: &Value) -> Option<String> {
    agent
        .get("agent_session")?
        .get("value")?
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// The command that opens the tab in the workspace, with the environment the
/// agent starts in.
fn tab_create_args(
    workspace: &str,
    label: &str,
    cwd: &Path,
    env: &[(String, String)],
) -> Vec<String> {
    let mut args = words(&["tab", "create", "--workspace", workspace, "--cwd"]);
    args.push(cwd.display().to_string());
    args.extend(words(&["--label", label]));
    for (key, value) in env {
        args.extend(words(&["--env"]));
        args.push(format!("{key}={value}"));
    }
    args
}

/// The command that starts the agent in the tab's pane. It names herdr's
/// readiness timeout, so the call's bound is known to exceed it.
fn agent_start_args(name: &str, kind: &str, pane: &str, args: &[String]) -> Vec<String> {
    let mut command_args = words(&[
        "agent",
        "start",
        name,
        "--kind",
        kind,
        "--pane",
        pane,
        "--timeout",
        &AGENT_START_TIMEOUT_MS.to_string(),
        "--",
    ]);
    command_args.extend(args.iter().cloned());
    command_args
}

/// The command that prompts the agent. `--wait` with an `--until` for each
/// state the caller names returns once the agent is seen in one of them (left
/// idle, it took no prompt), and fails with `agent_prompt_stalled` when
/// herdr's own activity window sees neither working nor blocked. `--timeout`
/// is the caller's: the call fails once it runs out. The default wait would
/// hold the call for the whole run.
fn agent_prompt_args(
    name: &str,
    text: &str,
    until: &[AgentState],
    timeout: Duration,
) -> Vec<String> {
    let mut args = words(&["agent", "prompt", name]);
    args.push(text.to_string());
    args.push("--wait".to_string());
    for state in until {
        args.extend(words(&["--until", state.as_str()]));
    }
    args.extend(words(&["--timeout", &timeout.as_millis().to_string()]));
    args
}

/// The command that submits the prompt and asks for no wait: herdr sends the
/// text and enter, and answers once it has. It carries no `--until` and no
/// `--timeout`, because nothing is waited for here — hugo reads the agent
/// itself when the caller names idle.
fn agent_submit_args(name: &str, text: &str) -> Vec<String> {
    let mut args = words(&["agent", "prompt", name]);
    args.push(text.to_string());
    args
}

/// How long a prompt call may take: the timeout it waits with, plus room to
/// report. The bound grows with the caller's timeout, so a wait longer than
/// herdr's own is not killed before it can answer.
fn prompt_bound(timeout: Duration) -> Duration {
    timeout + PROMPT_ROOM
}

/// Run herdr with `args`, bounded, and return what it answered. A call that
/// cannot run, or runs past the bound, is an error that names the command.
fn herdr_answer(program: &str, args: &[String]) -> Result<Answer> {
    herdr_answer_within(program, args, HERDR_BOUND)
}

/// Run herdr with `args`, held to `bound`, and return what it answered.
fn herdr_answer_within(program: &str, args: &[String], bound: Duration) -> Result<Answer> {
    bounded::run(program, args, bound).with_context(|| format!("herdr {}", command(args)))
}

/// Run herdr with `args`, and return its stdout. A refusal names the command
/// and herdr's own words for why.
fn herdr(program: &str, args: &[String]) -> Result<Vec<u8>> {
    herdr_within(program, args, HERDR_BOUND)
}

/// Run herdr with `args`, held to `bound`, and return its stdout.
fn herdr_within(program: &str, args: &[String], bound: Duration) -> Result<Vec<u8>> {
    let answer = herdr_answer_within(program, args, bound)?;
    if answer.status.success() {
        return Ok(answer.stdout);
    }
    Err(refused(args, &answer))
}

/// Run herdr and read its answer as JSON.
fn herdr_json(program: &str, args: &[String]) -> Result<Value> {
    let stdout = herdr(program, args)?;
    serde_json::from_slice(&stdout)
        .with_context(|| format!("herdr {}: the answer is not JSON", command(args)))
}

/// The error for a herdr call that ran and failed: its command, and herdr's
/// own words for why.
fn refused(args: &[String], answer: &Answer) -> anyhow::Error {
    let stderr = String::from_utf8_lossy(&answer.stderr);
    let stdout = String::from_utf8_lossy(&answer.stdout);
    let why = [stderr.trim(), stdout.trim()]
        .into_iter()
        .find(|why| !why.is_empty())
        .unwrap_or("failed");
    anyhow!("herdr {}: {why}", command(args))
}

/// Whether a failed herdr answer is its "no such agent" error. herdr writes
/// its errors as JSON with a code, on stdout or on stderr by version: both
/// are read.
fn not_found(stdout: &[u8], stderr: &[u8]) -> bool {
    error_code(stdout, stderr).is_some_and(|code| code == AGENT_NOT_FOUND)
}

/// The code of herdr's JSON error in a failed answer, read from stderr or
/// stdout by version, whichever holds it.
fn error_code(stdout: &[u8], stderr: &[u8]) -> Option<String> {
    [stderr, stdout].into_iter().find_map(|stream| {
        serde_json::from_slice::<Value>(stream)
            .ok()?
            .get("error")?
            .get("code")?
            .as_str()
            .map(str::to_string)
    })
}

/// The first two words of a herdr command, for an error to name.
fn command(args: &[String]) -> String {
    args.iter().take(2).cloned().collect::<Vec<_>>().join(" ")
}

/// The text at a path in herdr's answer. An answer without it names the path.
fn text_at(value: &Value, path: &[&str]) -> Result<String> {
    path.iter()
        .try_fold(value, |node, key| node.get(key))
        .and_then(Value::as_str)
        .map(str::to_string)
        .with_context(|| format!("herdr answered without {}", path.join(".")))
}

/// The tab `pane` holds, from herdr's own answer to `pane get`: the pane's
/// `tab_id`. A pane herdr does not know, and a call that fails, is no tab:
/// the pane id is not the tab id, so nothing is derived from it.
fn tab_of(program: &str, pane: &str) -> Option<String> {
    let answer = herdr_json(program, &words(&["pane", "get", pane])).ok()?;
    text_at(&answer, &["result", "pane", "tab_id"]).ok()
}

fn words(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| part.to_string()).collect()
}

/// A herdr stand-in's answer to one call: its exit code, stdout and stderr.
#[cfg(test)]
pub(crate) struct Reply {
    code: i32,
    stdout: &'static str,
    stderr: &'static str,
}

#[cfg(test)]
pub(crate) fn answered(stdout: &'static str) -> Reply {
    Reply {
        code: 0,
        stdout,
        stderr: "",
    }
}

#[cfg(test)]
pub(crate) fn refusing(stdout: &'static str, stderr: &'static str) -> Reply {
    Reply {
        code: 1,
        stdout,
        stderr,
    }
}

/// The script a scripted herdr runs: each call takes the next reply in its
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

/// A herdr stand-in that answers the calls in order with `replies`. The mux
/// runs it as herdr, so the real sequence, bounds and reading of the answers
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
        let (scratch, tool) = crate::catalog::scratch_tool(&format!("herdr-{name}"), SCRIPT);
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

    /// The mux that runs the stand-in, in the workspace `w1`.
    pub(crate) fn herdr(&self) -> Herdr {
        Herdr::scripted("w1", &self.program)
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

#[cfg(test)]
pub(crate) const NOT_FOUND: &str = r#"{"error":{"code":"agent_not_found","message":"agent target orchestrator not found"},"id":"cli:agent:get"}"#;
#[cfg(test)]
pub(crate) const TAB: &str =
    r#"{"result":{"tab":{"tab_id":"w1:t3"},"root_pane":{"pane_id":"w1:p9"}}}"#;
/// A tab answer that names no pane.
#[cfg(test)]
pub(crate) const TAB_WITHOUT_PANE: &str = r#"{"result":{"tab":{"tab_id":"w1:t3"}}}"#;
/// herdr's answer to `pane get`: the pane, and the tab that holds it.
#[cfg(test)]
const PANE: &str = r#"{"result":{"pane":{"pane_id":"w1:p9","tab_id":"w1:t3","workspace_id":"w1"}},"type":"pane_info"}"#;
#[cfg(test)]
pub(crate) const STALLED: &str =
    r#"{"error":{"code":"agent_prompt_stalled","message":"no activity"},"id":"cli:agent:prompt"}"#;
#[cfg(test)]
pub(crate) const BLOCKED: &str =
    r#"{"error":{"code":"agent_blocked","message":"busy"},"id":"cli:agent:prompt"}"#;
#[cfg(test)]
pub(crate) const NAMED_IDLE: &str =
    r#"{"result":{"agent":{"name":"orchestrator","agent_status":"idle"}}}"#;
/// An idle agent in its pane, as `agent get` answers it.
#[cfg(test)]
const NAMED_IDLE_IN_PANE: &str = r#"{"result":{"agent":{"name":"builder","agent_status":"idle","pane_id":"w1:p9"}},"type":"agent_info"}"#;
#[cfg(test)]
pub(crate) const NAMED_BLOCKED: &str =
    r#"{"result":{"agent":{"name":"orchestrator","agent_status":"blocked"}}}"#;
/// An agent whose turn ended: herdr reports `done`.
#[cfg(test)]
const NAMED_DONE: &str = r#"{"result":{"agent":{"name":"builder","agent_status":"done","pane_id":"w1:p9"}},"type":"agent_info"}"#;
/// A working agent whose harness reported its own session id.
#[cfg(test)]
const NAMED_WORKING: &str = r#"{"result":{"agent":{"name":"builder","agent_status":"working","pane_id":"w1:p9","agent_session":{"agent":"opencode","kind":"id","source":"herdr:opencode","value":"ses_1"}}},"type":"agent_info"}"#;
/// The same agent, with an empty id in `agent_session`.
#[cfg(test)]
const NAMED_EMPTY_SESSION: &str = r#"{"result":{"agent":{"name":"builder","agent_status":"working","pane_id":"w1:p9","agent_session":{"agent":"opencode","kind":"id","source":"herdr:opencode","value":""}}},"type":"agent_info"}"#;
/// The same agent, with no `agent_session` at all.
#[cfg(test)]
const NAMED_WITHOUT_SESSION: &str = r#"{"result":{"agent":{"name":"builder","agent_status":"working","pane_id":"w1:p9"}},"type":"agent_info"}"#;
/// A list of a working agent with an id, a finished one without, an agent
/// launched by hand (no name) and one whose status hugo does not know.
#[cfg(test)]
const AGENTS: &str = r#"{"result":{"agents":[{"name":"builder","agent_status":"working","pane_id":"w1:p9","agent_session":{"value":"ses_1"}},{"name":"reviewer","agent_status":"done","pane_id":"w1:p4"},{"agent":"claude","agent_status":"idle","pane_id":"w1:p1"},{"name":"orchestrator","agent_status":"unknown","pane_id":"w1:p2","agent_session":{"value":""}}],"type":"agent_list"}}"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tab_opens_in_the_workspace_at_the_cwd_and_is_labelled() {
        assert_eq!(
            tab_create_args("w1", "orchestrator", Path::new("/work/project"), &[]),
            [
                "tab",
                "create",
                "--workspace",
                "w1",
                "--cwd",
                "/work/project",
                "--label",
                "orchestrator"
            ]
        );
    }

    #[test]
    fn the_tab_carries_the_environment_its_agent_starts_with() {
        let env = [("OPENCODE_CONFIG_CONTENT".to_string(), "{}".to_string())];
        let args = tab_create_args("w1", "orchestrator", Path::new("/work/project"), &env);
        assert_eq!(
            args.last().map(String::as_str),
            Some("OPENCODE_CONFIG_CONTENT={}")
        );
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--env", "OPENCODE_CONFIG_CONTENT={}"]),
        );
    }

    #[test]
    fn the_agent_starts_on_the_harness_and_its_model_in_the_tabs_pane() {
        let args = [
            "--model".to_string(),
            "claude-opus-5-5".to_string(),
            "--effort".to_string(),
            "medium".to_string(),
        ];
        assert_eq!(
            agent_start_args("orchestrator", "claude", "w1:p9", &args),
            [
                "agent",
                "start",
                "orchestrator",
                "--kind",
                "claude",
                "--pane",
                "w1:p9",
                "--timeout",
                "30000",
                "--",
                "--model",
                "claude-opus-5-5",
                "--effort",
                "medium"
            ]
        );
    }

    #[test]
    fn the_agent_start_bound_outlasts_herdrs_readiness_timeout() {
        // herdr gives up on readiness at its timeout; hugo must not give up on
        // the call first, or a slow harness is killed before it is prompted.
        let args = agent_start_args("orchestrator", "claude", "w1:p9", &[]);
        let flag = args
            .iter()
            .position(|arg| arg == "--timeout")
            .expect("a readiness timeout");
        let timeout = Duration::from_millis(args[flag + 1].parse().expect("milliseconds"));
        assert!(AGENT_START_BOUND > timeout, "{timeout:?}");
    }

    #[test]
    fn the_prompt_waits_for_the_callers_states_within_the_callers_timeout() {
        // The launch waits for both states within its own fifteen seconds.
        let args = agent_prompt_args(
            "orchestrator",
            "run the skill",
            &[AgentState::Working, AgentState::Blocked],
            Duration::from_millis(15_000),
        );
        assert_eq!(args[..3], ["agent", "prompt", "orchestrator"]);
        assert_eq!(args[3], "run the skill");
        assert_eq!(
            args[4..],
            [
                "--wait",
                "--until",
                "working",
                "--until",
                "blocked",
                "--timeout",
                "15000"
            ]
        );
        // A verb that names one state and a shorter budget waits for exactly
        // those words: herdr's own wait and bound no longer stand in for them.
        let args = agent_prompt_args(
            "builder",
            "run the skill",
            &[AgentState::Working],
            Duration::from_millis(1000),
        );
        assert_eq!(
            args[4..],
            ["--wait", "--until", "working", "--timeout", "1000"]
        );
    }

    #[test]
    fn a_prompt_that_names_idle_is_submitted_without_herdrs_wait_and_idle_answers_after_it() {
        // herdr's own wait answers only once it has seen the agent working or
        // blocked, so a prompt that never makes the agent work — `/clear` —
        // would stall there. hugo submits it without a wait and reads the
        // agent itself: idle counts once the prompt went in.
        let scripted = Scripted::new("prompt-idle", &[answered(""), answered(NAMED_IDLE_IN_PANE)]);
        let answer = scripted.herdr().agent_prompt(
            "builder",
            "/clear",
            &[AgentState::Idle],
            Duration::from_secs(5),
        );
        assert!(matches!(answer, PromptAnswer::Taken), "{answer:?}");
        assert_eq!(
            scripted.calls(),
            vec![
                "agent prompt builder /clear".to_string(),
                "agent get builder".to_string(),
            ]
        );
    }

    #[test]
    fn a_prompt_that_names_idle_herdr_rejected_is_refused_and_the_agent_is_not_read() {
        // herdr rejects a prompt to an agent already blocked before it sends
        // any input: the agent never saw it, and nothing is watched.
        let scripted = Scripted::new("prompt-idle-blocked", &[refusing("", BLOCKED)]);
        let answer = scripted.herdr().agent_prompt(
            "builder",
            "/clear",
            &[AgentState::Idle],
            Duration::from_secs(5),
        );
        assert!(
            matches!(answer, PromptAnswer::Refused { rejected: true, .. }),
            "{answer:?}"
        );
        assert_eq!(scripted.calls(), vec!["agent prompt builder /clear"]);
    }

    #[test]
    fn a_prompt_that_names_idle_and_reaches_no_named_state_answers_the_timeout() {
        // The prompt went in and the agent was seen working, which the caller
        // did not name: the watch ends at the caller's timeout, and says what
        // it waited for.
        let scripted = Scripted::new(
            "prompt-idle-unseen",
            &[answered(""), answered(NAMED_WORKING)],
        );
        let answer =
            scripted
                .herdr()
                .agent_prompt("builder", "/clear", &[AgentState::Idle], Duration::ZERO);
        let PromptAnswer::Refused { rejected, error } = answer else {
            panic!("no named state answers: {answer:?}");
        };
        assert!(!rejected, "{error:#}");
        let error = format!("{error:#}");
        assert!(
            error.contains("reached none of idle") && error.contains("0 ms"),
            "{error}"
        );
    }

    #[test]
    fn the_prompt_calls_bound_grows_with_the_timeout_it_waits_with() {
        // The call's bound is the timeout it names, plus room to report: a
        // wait longer than the old fixed bound is not killed before it can
        // answer.
        let wait = Duration::from_secs(60);
        assert!(prompt_bound(wait) > wait, "{:?}", prompt_bound(wait));
    }

    #[test]
    fn the_prompt_by_hand_names_herdrs_own_command() {
        let herdr = Herdr::scripted("w1", "herdr");
        assert_eq!(
            herdr.prompt_by_hand("orchestrator", "run the skill"),
            "herdr agent prompt orchestrator 'run the skill'"
        );
        assert_eq!(herdr.name(), "herdr");
    }

    #[test]
    fn the_error_code_is_read_from_herdrs_json_error_on_either_stream() {
        let blocked =
            br#"{"error":{"code":"agent_blocked","message":"busy"},"id":"cli:agent:prompt"}"#;
        assert_eq!(error_code(blocked, b"").as_deref(), Some("agent_blocked"));
        assert_eq!(error_code(b"", blocked).as_deref(), Some("agent_blocked"));
        assert_eq!(error_code(b"herdr: timed out", b""), None);
        assert_eq!(error_code(br#"{"result":{}}"#, b""), None);
    }

    #[test]
    fn the_state_is_read_from_herdrs_agent_answer() {
        let answer = |status: &str| -> Value {
            serde_json::from_str(&format!(
                r#"{{"result":{{"agent":{{"name":"orchestrator","agent_status":"{status}"}}}}}}"#
            ))
            .expect("an answer")
        };
        assert_eq!(state_of(&answer("idle")), Some(AgentState::Idle));
        assert_eq!(state_of(&answer("working")), Some(AgentState::Working));
        assert_eq!(state_of(&answer("blocked")), Some(AgentState::Blocked));
        // herdr's `done` is the agent's turn ended, which reads idle.
        assert_eq!(state_of(&answer("done")), Some(AgentState::Idle));
        // A status hugo does not know, and an answer without one, are no state.
        assert_eq!(state_of(&answer("unknown")), None);
        let missing: Value = serde_json::from_str(r#"{"result":{"agent":{}}}"#).expect("an answer");
        assert_eq!(state_of(&missing), None);
    }

    #[test]
    fn the_tab_and_its_pane_are_read_from_herdrs_answer() {
        let answer: Value = serde_json::from_str(TAB).expect("an answer");
        assert_eq!(
            text_at(&answer, &["result", "tab", "tab_id"]).expect("the tab"),
            "w1:t3"
        );
        assert_eq!(
            text_at(&answer, &["result", "root_pane", "pane_id"]).expect("the pane"),
            "w1:p9"
        );
        let error = text_at(&answer, &["result", "workspace", "workspace_id"])
            .expect_err("no workspace in the answer");
        assert!(
            error.to_string().contains("result.workspace.workspace_id"),
            "{error}"
        );
    }

    #[test]
    fn the_callers_tab_is_read_from_herdrs_pane_answer() {
        // `herdr pane get <pane>` answers the tab at `result.pane.tab_id`; the
        // pane id is not the tab id, so it is read, not derived.
        let scripted = Scripted::new("pane-tab", &[answered(PANE)]);
        assert_eq!(
            tab_of(&scripted.program, "w1:p9"),
            Some("w1:t3".to_string())
        );
        assert_eq!(scripted.calls(), vec!["pane get w1:p9"]);
        // A pane herdr does not know is no tab, not a failed check.
        let scripted = Scripted::new(
            "pane-missing",
            &[refusing(
                "",
                r#"{"error":{"code":"pane_not_found","message":"pane w1:p9 not found"}}"#,
            )],
        );
        assert_eq!(tab_of(&scripted.program, "w1:p9"), None);
    }

    #[test]
    fn only_herdrs_agent_not_found_answer_means_not_named() {
        let other = br#"{"error":{"code":"agent_blocked","message":"busy"},"id":"cli:agent:get"}"#;
        assert!(not_found(NOT_FOUND.as_bytes(), b""));
        assert!(!not_found(other, b""));
        assert!(!not_found(b"herdr: socket refused", b""));
        assert!(!not_found(b"", b""));
    }

    #[test]
    fn herdrs_agent_not_found_on_stderr_means_not_named() {
        // This machine's herdr writes its errors as JSON on stderr, exit 1,
        // with stdout empty: that is "not named", not a failed check.
        assert!(not_found(b"", NOT_FOUND.as_bytes()));
    }

    #[test]
    fn a_tab_without_a_workspace_runs_nothing() {
        // The check is before any herdr command: with no workspace there is
        // no tab to open, and herdr is not run.
        let herdr = Herdr::scripted("", "herdr");
        let failure = herdr
            .tab_open("orchestrator", Path::new("/work/project"), &[])
            .expect_err("no workspace");
        assert_eq!(failure.tab, None, "{failure:?}");
        assert!(
            failure.error.to_string().contains("HERDR_WORKSPACE_ID"),
            "{:#}",
            failure.error
        );
    }

    #[test]
    fn a_tab_answer_without_a_pane_names_the_tab_left_open() {
        // The tab was opened before the answer was read: the failure says
        // which tab was left behind, so the caller can name it.
        let scripted = Scripted::new("no-pane", &[answered(TAB_WITHOUT_PANE)]);
        let failure = scripted
            .herdr()
            .tab_open("orchestrator", Path::new("/work/project"), &[])
            .expect_err("no pane");
        assert_eq!(failure.tab.as_deref(), Some("w1:t3"));
        assert!(
            failure
                .error
                .to_string()
                .contains("result.root_pane.pane_id"),
            "{:#}",
            failure.error
        );
    }

    #[test]
    fn a_tab_herdr_refused_to_open_names_no_tab() {
        // herdr refused the command: nothing was opened, so nothing is left.
        let scripted = Scripted::new(
            "tab-refused",
            &[refusing(
                "",
                r#"{"error":{"code":"no_workspace","message":"no workspace"}}"#,
            )],
        );
        let failure = scripted
            .herdr()
            .tab_open("orchestrator", Path::new("/work/project"), &[])
            .expect_err("the tab is refused");
        assert_eq!(failure.tab, None, "{failure:?}");
        assert!(
            failure.error.to_string().contains("no_workspace"),
            "{:#}",
            failure.error
        );
    }

    #[test]
    fn an_agent_is_read_with_its_native_id_and_an_empty_one_is_none() {
        let scripted = Scripted::new(
            "agent-native",
            &[
                answered(NAMED_WORKING),
                answered(NAMED_EMPTY_SESSION),
                answered(NAMED_WITHOUT_SESSION),
            ],
        );
        let herdr = scripted.herdr();
        assert_eq!(
            herdr.agent_get("builder").expect("the agent"),
            Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(AgentState::Working),
                native: Some("ses_1".to_string()),
            }
        );
        // An empty value is no id: `jq -er` reads an empty string as one.
        assert_eq!(herdr.agent_get("builder").expect("the agent").native, None);
        // herdr leaves `agent_session` out when no integration reported an id.
        assert_eq!(herdr.agent_get("builder").expect("the agent").native, None);
        assert_eq!(scripted.calls(), vec!["agent get builder".to_string(); 3]);
    }

    #[test]
    fn herdrs_done_reads_idle() {
        // herdr's `done` is the agent's turn ended, waiting for input: it reads
        // idle, as rex's own `done` does, so an agent that finished its turn is
        // not read as dead. Gone is herdr naming no agent by that name.
        let scripted = Scripted::new(
            "agent-done",
            &[answered(NAMED_DONE), refusing("", NOT_FOUND)],
        );
        let herdr = scripted.herdr();
        assert_eq!(
            herdr.agent_get("builder").expect("the agent").state,
            Some(AgentState::Idle)
        );
        assert_eq!(
            herdr.agent_get("builder").expect("the agent").state,
            Some(AgentState::Gone)
        );
    }

    #[test]
    fn an_agent_herdr_does_not_know_is_gone() {
        // This machine's herdr writes its errors as JSON on stderr, exit 1:
        // the agent is gone, and nothing of it is left to read.
        let scripted = Scripted::new("agent-gone", &[refusing("", NOT_FOUND)]);
        assert_eq!(
            scripted.herdr().agent_get("builder").expect("the agent"),
            Agent {
                name: "builder".to_string(),
                pane: String::new(),
                state: Some(AgentState::Gone),
                native: None,
            }
        );
    }

    #[test]
    fn a_herdr_failure_is_not_an_agent_gone() {
        let scripted = Scripted::new(
            "agent-refused",
            &[refusing(
                "",
                r#"{"error":{"code":"socket_refused","message":"no socket"}}"#,
            )],
        );
        let error = scripted
            .herdr()
            .agent_get("builder")
            .expect_err("herdr could not say");
        assert!(error.to_string().contains("socket_refused"), "{error:#}");
    }

    #[test]
    fn the_list_reads_every_named_agent_and_leaves_the_unnamed_out() {
        let scripted = Scripted::new("agent-list", &[answered(AGENTS)]);
        // The row herdr lists without a name is not here: hugo addresses agents
        // by name.
        assert_eq!(
            scripted.herdr().agent_list().expect("the agents"),
            vec![
                Agent {
                    name: "builder".to_string(),
                    pane: "w1:p9".to_string(),
                    state: Some(AgentState::Working),
                    native: Some("ses_1".to_string()),
                },
                // herdr's `done` is the agent's turn ended; no session is no id.
                Agent {
                    name: "reviewer".to_string(),
                    pane: "w1:p4".to_string(),
                    state: Some(AgentState::Idle),
                    native: None,
                },
                Agent {
                    name: "orchestrator".to_string(),
                    pane: "w1:p2".to_string(),
                    // A status hugo does not know is no state at all, and an
                    // empty value is no id.
                    state: None,
                    native: None,
                },
            ]
        );
        assert_eq!(scripted.calls(), vec!["agent list".to_string()]);
    }

    #[test]
    fn the_tab_close_runs_herdrs_own_command() {
        let scripted = Scripted::new(
            "tab-close",
            &[
                answered(r#"{"result":{"closed":true}}"#),
                refusing(
                    "",
                    r#"{"error":{"code":"confirmation_required","message":"confirm"}}"#,
                ),
            ],
        );
        let herdr = scripted.herdr();
        herdr.tab_close("w1:t3").expect("the tab closes");
        let error = herdr.tab_close("w1:t3").expect_err("herdr refuses");
        assert!(
            error.to_string().contains("confirmation_required"),
            "{error:#}"
        );
        assert_eq!(scripted.calls(), vec!["tab close w1:t3".to_string(); 2]);
    }
}
