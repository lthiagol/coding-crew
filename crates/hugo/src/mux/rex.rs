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
//! that writes one — claude's names the id after `--resume`, and opencode
//! writes none. An agent is a block hugo marked and labelled with its name,
//! read by those: gone when its pane's process has exited (`process`) or the
//! block has gone missing.
//!
//! rex has no atomic prompt (ADR 0027, Negative): a prompt is the text typed
//! whole into the pane, enter, and the state that says it was taken. An agent
//! that is not free to take one is refused before anything is typed. Enter is
//! tried a bounded number of times, and text left standing in the pane
//! unsubmitted is answered as typed, so it is never sent twice. Once the text
//! is entered, a read of the agent that fails is read again until the
//! deadline: the prompt is in the agent's hands, and rex failing to say for a
//! moment is not an answer that it was not taken.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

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

/// The mark hugo puts on the window of a block it started an agent in: the
/// agent's name, after `hugo:`. rex labels every block it opens with a name of
/// its own — `shell` — and the caller's own pane stands among them, so a label
/// alone says nothing about who named a block; the mark says hugo started an
/// agent there, and which.
const AGENT_MARK: &str = "hugo:";

/// How long a rex call may take before hugo gives up on it. rex answers from
/// its own server within its ten-second timeout, so a call that runs past
/// this is stuck, not slow.
const REX_BOUND: Duration = Duration::from_secs(10);

/// How often a prompt looks at the agent it sent to, while it waits for a
/// state the caller named.
const PROMPT_POLL: Duration = Duration::from_millis(100);

/// How many times a prompt tries to send enter after the text is typed. A rex
/// call can fail for a moment — its server answering late — and a failed enter
/// leaves the text standing in the pane, so enter is tried again rather than
/// given up on at once.
const ENTER_TRIES: usize = 3;

/// How long an opencode start waits for the agent its configuration names to
/// show in the pane. opencode draws its prompt with its built-in `build` agent
/// and loads `OPENCODE_CONFIG_CONTENT` a few seconds later; a prompt sent in
/// between runs on `build` (TSK131), so the start returns only once the
/// configured agent is in effect.
const AGENT_READY: Duration = Duration::from_secs(30);

/// How often an opencode start reads the pane while it waits for the agent.
const READY_POLL: Duration = Duration::from_millis(250);

/// The variable that carries opencode's configuration, the agent among it.
const OPENCODE_CONFIG: &str = "OPENCODE_CONFIG_CONTENT";

/// rex, the session hugo runs in.
pub struct Rex {
    /// The caller's block: `REX_BLOCK`, which names the session the verbs
    /// act in. A test stands a block in for it.
    block: String,
    /// The command rex is run as: `rex`, found on PATH. A test stands a
    /// scripted tool in for it.
    program: String,
    /// How long an opencode start waits for its configured agent.
    ready: Duration,
}

impl Rex {
    /// rex as hugo finds it: the caller's block, and `rex` on PATH.
    /// [`Mux::hosted`] says whether hugo runs in a block rex manages.
    pub fn from_env() -> Self {
        Self {
            block: std::env::var(REX_BLOCK).unwrap_or_default(),
            program: "rex".to_string(),
            ready: AGENT_READY,
        }
    }

    /// rex as a test stands it in: the caller's block, and the program to
    /// run.
    #[cfg(test)]
    pub(crate) fn scripted(block: &str, program: &str) -> Self {
        Self {
            block: block.to_string(),
            program: program.to_string(),
            ready: AGENT_READY,
        }
    }

    /// rex as a test stands it in, with the wait for opencode's agent bounded
    /// at `ready`.
    #[cfg(test)]
    pub(crate) fn ready_within(mut self, ready: Duration) -> Self {
        self.ready = ready;
        self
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

    fn tab(&self) -> Option<String> {
        // A tab is a window: the one `block ls --json` puts the caller's block
        // in, as a start reads the window of the block it is given. Without
        // the caller's block there is no session to read, and rex is not run.
        if self.block.is_empty() {
            return None;
        }
        window_of(&self.program, &self.block).ok()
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
        self.agent_start_as(name, kind, pane, args, None)
    }

    fn agent_start_as(
        &self,
        name: &str,
        kind: &str,
        pane: &str,
        args: &[String],
        agent: Option<&str>,
    ) -> Result<()> {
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
        // The label and the mark go on before the harness's line: a failure
        // then leaves an empty pane, not a running agent hugo cannot address.
        let window = window_of(&self.program, pane)?;
        rex(
            &self.program,
            &set_label_args(&self.block, pane, name),
            "api call session.set_block_label",
        )
        .with_context(|| format!("block {pane} carries no label {name}: nothing started"))?;
        rex(
            &self.program,
            &set_window_label_args(&self.block, &window, &mark_of(name)),
            "api call session.set_window_label",
        )
        .with_context(|| format!("block {pane} carries no mark {name}: nothing started"))?;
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
        if kind == "opencode" {
            configured_agent_shown(&self.program, pane, agent, self.ready).with_context(|| {
                format!("{name} started in block {pane}, but is not to be prompted")
            })?;
        }
        Ok(())
    }

    fn agent_state(&self, name: &str) -> Option<AgentState> {
        self.agent_get(name).ok().and_then(|agent| agent.state)
    }

    fn agent_list(&self) -> Result<Vec<Agent>> {
        if self.block.is_empty() {
            return Err(anyhow!(
                "REX_BLOCK is not set: hugo cannot say which rex session holds the agents"
            ));
        }
        let answer = rex_json(
            &self.program,
            &words(&["block", "ls", "--json"]),
            "block ls",
        )?;
        let blocks = blocks_of(&answer)?;
        let windows = window_labels(&self.program)?;
        let mut agents = Vec::new();
        for block in blocks {
            // Only a block hugo marked as an agent is one: rex labels every
            // block it opens with a name of its own — `shell` — and the
            // caller's own pane stands among them, so a label says nothing
            // about who named a block. A block hugo cannot name is not listed.
            let Some(name) = block
                .get("label")
                .and_then(Value::as_str)
                .filter(|label| !label.is_empty())
            else {
                continue;
            };
            let window = block.get("window_id").and_then(Value::as_str);
            if window.and_then(|window| windows.get(window)) != Some(&mark_of(name)) {
                continue;
            }
            let pane = text_at(block, &["block_id"])?;
            agents.push(block_agent(&self.program, name, &pane)?);
        }
        Ok(agents)
    }

    fn agent_get(&self, name: &str) -> Result<Agent> {
        if self.block.is_empty() {
            return Err(anyhow!(
                "REX_BLOCK is not set: hugo cannot say which rex session holds {name}"
            ));
        }
        // The name check's own look-up pins the block, as it pins it for a
        // start: one match is the agent, no match is no agent, and several
        // is a name hugo cannot address.
        let answer = rex_json(
            &self.program,
            &resolve_args(&self.block, name),
            "api call target.resolve",
        )?;
        match pinned(&answer, name)? {
            Some(pane) => block_agent(&self.program, name, &pane),
            None => Ok(Agent {
                name: name.to_string(),
                pane: String::new(),
                state: Some(AgentState::Gone),
                native: None,
            }),
        }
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
        text: &str,
        until: &[AgentState],
        timeout: Duration,
    ) -> PromptAnswer {
        if self.block.is_empty() {
            return PromptAnswer::Refused {
                rejected: false,
                error: anyhow!(
                    "REX_BLOCK is not set: hugo cannot say which rex session holds {name}"
                ),
            };
        }
        // The caller's timeout is the deadline for the whole call, so it is
        // taken here — before the agent is read and the text typed. What the
        // call waits for a named state afterwards is what is left of it.
        let deadline = Instant::now() + timeout;
        // rex has no atomic prompt (ADR 0027, Negative): hugo types the text,
        // presses enter and confirms by state. What would be typed into an
        // agent that is not free to take it is hugo's to refuse, so the agent
        // is read before anything is sent.
        let agent = match self.agent_get(name) {
            Ok(agent) => agent,
            Err(error) => {
                return PromptAnswer::Refused {
                    rejected: false,
                    error,
                };
            }
        };
        if !agent.known() {
            return PromptAnswer::Refused {
                rejected: false,
                error: anyhow!("rex names no agent {name}"),
            };
        }
        match agent.state {
            // A prompt typed into a working agent would queue behind the one
            // it runs, and rex cannot put it behind: nothing is sent.
            Some(AgentState::Working) => {
                return PromptAnswer::Busy {
                    error: anyhow!(
                        "{name} is working, and rex cannot queue a prompt behind the one it runs"
                    ),
                };
            }
            // A dialog raised waits on its own keys: the prompt would be typed
            // into it, as herdr refuses a prompt to an agent already blocked.
            Some(AgentState::Blocked) => {
                return PromptAnswer::Refused {
                    rejected: true,
                    error: anyhow!(
                        "{name} is blocked on a dialog: the prompt would be typed into it"
                    ),
                };
            }
            // The pane's program has exited: there is nothing to prompt.
            Some(AgentState::Gone) => {
                return PromptAnswer::Refused {
                    rejected: false,
                    error: anyhow!("{name} is gone: the pane's program has exited"),
                };
            }
            // Idle, or a status hugo does not know, is an agent hugo may
            // prompt: what it took is what the state says afterwards.
            _ => {}
        }
        let pane = agent.pane;
        // The text goes in whole, as one argument rex sends exactly as given,
        // and enter runs it. A send that failed typed nothing. A failed enter
        // leaves the text standing in the pane: enter is tried again, a
        // bounded number of times, and an enter that never went is answered as
        // text typed — the verb must not send the prompt again, which would
        // leave it in the pane twice.
        if let Err(error) = rex(
            &self.program,
            &prompt_args(&pane, text),
            &format!("send -b {pane}"),
        ) {
            return PromptAnswer::Refused {
                rejected: false,
                error: error.context(format!("the prompt to {name} was not typed")),
            };
        }
        if let Err(error) = enter(&self.program, &pane) {
            return PromptAnswer::Typed {
                error: error.context(format!(
                    "the prompt to {name} is typed in its pane, but enter was not sent after {ENTER_TRIES} tries: {text} stands there, so it must not be sent again"
                )),
            };
        }
        // Typed and entered: the prompt is in the agent's hands, and the state
        // says whether it took it. Every state the caller named counts from
        // here — idle among them, for a prompt that never makes the agent work
        // (`/clear`): the read above, before anything was typed, answers
        // nothing. The wait ends at the deadline taken when the call began;
        // each rex call is bounded on its own, as everywhere else in this
        // backend. A read that fails says nothing about the agent — rex failing
        // to say for a moment — so the agent is read again until the deadline,
        // and the timeout is answered there. Answering a failed read at once
        // would say the prompt was not taken while it may already have been
        // delivered, and the verb would send it again. `unread` holds the last
        // read's failure, when a failed read is the last thing known about the
        // agent.
        let mut unread: Option<anyhow::Error>;
        loop {
            match self.agent_get(name) {
                Ok(agent) => {
                    unread = None;
                    match agent.state {
                        Some(state) if until.contains(&state) => return PromptAnswer::Taken,
                        // An agent that is gone reaches no named state: it is
                        // not waited for.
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

    fn prompt_by_hand(&self, name: &str, text: &str) -> String {
        format!(
            "rex send -b <block> -- {} && rex send-key -b <block> enter, with <block> the block labelled {name}",
            shell_word(text)
        )
    }
}

/// The result rex's `target.resolve` answer gives the query. An answer
/// without one is rex failing to say.
fn result_of<'a>(answer: &'a Value, name: &str) -> Result<&'a Value> {
    answer
        .get("results")
        .and_then(Value::as_array)
        .and_then(|results| results.first())
        .with_context(|| format!("rex answered without a result for {name}"))
}

/// Whether a `target.resolve` answer says the session holds a block by that
/// name. One match, or several, is held; nothing matched is free; a status
/// rex has not taught hugo reads as nothing matched, as rex's own contract
/// says to read it.
fn named_of(answer: &Value, name: &str) -> Result<bool> {
    match result_of(answer, name)?
        .get("status")
        .and_then(Value::as_str)
    {
        Some("resolved") | Some("ambiguous") => Ok(true),
        _ => Ok(false),
    }
}

/// The block a `target.resolve` answer pins the name to. One match pins its
/// block, and nothing matched — or a status rex has not taught hugo, read
/// the same way — pins none. Several is a name hugo cannot address, so it is
/// an error, as a start reads the same name taken.
fn pinned(answer: &Value, name: &str) -> Result<Option<String>> {
    let result = result_of(answer, name)?;
    match result.get("status").and_then(Value::as_str) {
        Some("resolved") => text_at(result, &["target", "block_id"]).map(Some),
        Some("ambiguous") => Err(anyhow!(
            "rex matches {name} to several blocks: hugo addresses agents by name"
        )),
        _ => Ok(None),
    }
}

/// The command that asks a pane's own method. The caller's block names the
/// session, as the send and send-key commands read it.
fn block_call_args(block: &str, method: &str) -> Vec<String> {
    words(&["block", "call", "-b", block, method])
}

/// The agent a labelled block is: its state, and its native id. The pane's
/// own process is asked first — one that has exited is an agent gone, and
/// its status needs no reading — then the resume records, which outlive the
/// program they resume, and, for a pane that runs, the status its program
/// reports.
fn block_agent(program: &str, name: &str, pane: &str) -> Result<Agent> {
    let mut agent = Agent {
        name: name.to_string(),
        pane: pane.to_string(),
        state: None,
        native: None,
    };
    let process = match block_json(program, pane, "process")? {
        Some(process) => process,
        // The block has gone missing since it was named: the agent is gone.
        None => return Ok(gone(agent)),
    };
    if exited(&process) {
        agent.state = Some(AgentState::Gone);
    }
    let records = match block_json(program, pane, "program_resume_records")? {
        Some(records) => records,
        None => return Ok(gone(agent)),
    };
    agent.native = native_of(&records);
    if agent.state.is_none() {
        agent.state = match block_json(program, pane, "program_status")? {
            Some(status) => state_of(&status),
            None => Some(AgentState::Gone),
        };
    }
    // opencode's status can stay `working` after its turn ends — seen with a
    // background shell of its own left running (TSK132) — so a working
    // opencode is weighed against its pane: the prompt box shows `esc
    // interrupt` below it only while a turn runs. Another program's pane, or a
    // screen that cannot be read or is not opencode's, leaves the status as
    // it stands.
    if agent.state == Some(AgentState::Working)
        && runs_opencode(&process, &records)
        && capture(program, pane).is_ok_and(|screen| opencode_turn_done(&screen))
    {
        agent.state = Some(AgentState::Idle);
    }
    Ok(agent)
}

/// Whether the pane runs opencode: a resume record of its program, or the
/// name rex gives the pane's foreground process. Neither said reads as not.
fn runs_opencode(process: &Value, records: &Value) -> bool {
    let recorded = records
        .get("records")
        .and_then(Value::as_array)
        .is_some_and(|records| {
            records
                .iter()
                .any(|record| record.get("program").and_then(Value::as_str) == Some("opencode"))
        });
    recorded
        || ["foreground", "child"].iter().any(|key| {
            process
                .get(*key)
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                == Some("opencode")
        })
}

/// Whether the screen is opencode's at its prompt with no turn running: its
/// footer names an agent, and no line from the footer down holds `interrupt`,
/// the word of the hint opencode shows only while it works (`esc interrupt`,
/// and `esc again to interrupt` after one esc). The transcript
/// above the prompt box is not read, so a turn that quoted the words does not
/// count.
fn opencode_turn_done(screen: &str) -> bool {
    if footer_agent(screen).is_none() {
        return false;
    }
    let lines: Vec<&str> = screen.lines().collect();
    let Some(footer) = lines.iter().rposition(|line| footer_agent(line).is_some()) else {
        return false;
    };
    !lines[footer..]
        .iter()
        .any(|line| line.contains("interrupt"))
}

/// The agent gone, with nothing else of it left to read: the pane it ran in
/// stands, as `gone` keeps it.
fn gone(mut agent: Agent) -> Agent {
    agent.state = Some(AgentState::Gone);
    agent.native = None;
    agent
}

/// One call on a block, answered as JSON. A call rex answers "not found" for
/// is the block gone missing since it was named — the agent gone — not rex
/// failing to say.
fn block_json(program: &str, block: &str, method: &str) -> Result<Option<Value>> {
    let command = format!("block call {method}");
    match rex_json(program, &block_call_args(block, method), &command) {
        Ok(answer) => Ok(Some(answer)),
        Err(error) if missing(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether a failed block call is the block gone missing: rex answers a block
/// it no longer holds with its own "not found" words.
fn missing(error: &anyhow::Error) -> bool {
    error.to_string().contains("not found")
}

/// Whether the pane's program has exited: rex's `last_exit` is null while it
/// runs — and for a terminal that started no program of its own — and set
/// once it has exited.
fn exited(process: &Value) -> bool {
    process.get("last_exit").is_some_and(|exit| !exit.is_null())
}

/// The state the pane's program reported: the root record's, as the probe
/// read it. `working`, `blocked` and `idle` are the states hugo knows, and
/// `done` — claude's turn ended, waiting for input — reads as `idle`, as the
/// orchestrator's dead-agent rule treats the two alike. Any status hugo does
/// not know is no state at all, not gone: gone is the pane's process exited,
/// not a turn.
fn state_of(status: &Value) -> Option<AgentState> {
    match status
        .get("records")?
        .as_array()?
        .first()?
        .get("state")?
        .as_str()?
    {
        "working" => Some(AgentState::Working),
        "blocked" => Some(AgentState::Blocked),
        "idle" | "done" => Some(AgentState::Idle),
        _ => None,
    }
}

/// The harness's own session id, from the resume record a restart of the pane
/// would use: the id after `--resume` in its command, as claude reports it.
/// A pane with no chosen record — opencode, as the probe found — has none
/// from rex, and the id hugo minted is its native id (ADR 0027 decision 5). An empty id
/// is none, as herdr's rule reads it.
fn native_of(records: &Value) -> Option<String> {
    let chosen = records.get("records")?.as_array()?.iter().find(|record| {
        record
            .get("chosen")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    })?;
    let command = chosen.get("command")?.as_array()?;
    let id = command
        .iter()
        .position(|arg| arg.as_str() == Some("--resume"))
        .and_then(|at| command.get(at + 1))?;
    id.as_str().filter(|id| !id.is_empty()).map(str::to_string)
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

/// The command that marks the window the agent's block stands in, so `agent
/// list` can tell a block hugo started an agent in from a block rex opened by
/// itself.
fn set_window_label_args(block: &str, window: &str, mark: &str) -> Vec<String> {
    let mut args = words(&["api", "call", "-s", block, "session.set_window_label"]);
    args.push(
        serde_json::json!({
            "window_id": window,
            "label": mark,
        })
        .to_string(),
    );
    args
}

/// The mark hugo puts on the window of the agent `name`'s block.
fn mark_of(name: &str) -> String {
    format!("{AGENT_MARK}{name}")
}

/// The blocks rex's `block ls` answer gives. An answer without them is rex
/// failing to say.
fn blocks_of(answer: &Value) -> Result<&Vec<Value>> {
    answer
        .get("blocks")
        .and_then(Value::as_array)
        .with_context(|| "rex answered without blocks")
}

/// The label of every window rex lists, by its id.
fn window_labels(program: &str) -> Result<HashMap<String, String>> {
    let answer = rex_json(program, &words(&["window", "ls", "--json"]), "window ls")?;
    let windows = answer
        .get("windows")
        .and_then(Value::as_array)
        .with_context(|| "rex answered without windows")?;
    Ok(windows
        .iter()
        .filter_map(|window| {
            Some((
                window.get("window_id")?.as_str()?.to_string(),
                window.get("label")?.as_str()?.to_string(),
            ))
        })
        .collect())
}

/// The window `pane` stands in, from rex's own list of blocks. A block rex
/// does not hold in a window is a pane hugo cannot mark, and so cannot start
/// an agent in.
fn window_of(program: &str, pane: &str) -> Result<String> {
    let answer = rex_json(program, &words(&["block", "ls", "--json"]), "block ls")?;
    blocks_of(&answer)?
        .iter()
        .find(|block| block.get("block_id").and_then(Value::as_str) == Some(pane))
        .and_then(|block| block.get("window_id").and_then(Value::as_str))
        .map(str::to_string)
        .with_context(|| format!("rex holds no block {pane} in a window"))
}

/// Wait until opencode in `pane` shows the agent its configuration names, for
/// `bound` at most. The agent is `expected` when the caller names it, on any
/// platform; else it is read from `OPENCODE_CONFIG_CONTENT` in the
/// environment of the pane's process — the tab's env, which the shell and
/// opencode alike inherit. The agent in effect is read from opencode's footer.
/// An agent other than the configured one at the bound is a mismatch, and an
/// error that names both. With neither (no `/proc`, or no variable) the wait
/// covers only the first footer, which may still be opencode's `build`.
fn configured_agent_shown(
    program: &str,
    pane: &str,
    expected: Option<&str>,
    bound: Duration,
) -> Result<()> {
    let deadline = Instant::now() + bound;
    let mut configured: Option<Option<String>> = expected.map(|agent| Some(agent.to_string()));
    let mut shown: Option<String> = None;
    loop {
        if configured.is_none()
            && let Ok(Some(process)) = block_json(program, pane, "process")
        {
            configured = Some(configured_agent(&process));
        }
        if let Ok(screen) = capture(program, pane) {
            shown = footer_agent(&screen).or(shown);
        }
        match (&configured, &shown) {
            (Some(Some(agent)), Some(seen)) if seen.eq_ignore_ascii_case(agent) => return Ok(()),
            (Some(None), Some(_)) => return Ok(()),
            _ => {}
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(READY_POLL.min(left));
    }
    let within = bound.as_millis();
    Err(match (configured.flatten(), shown) {
        (Some(agent), Some(seen)) => anyhow!(
            "opencode in block {pane} runs agent {seen}, not the configured {agent}, after {within} ms"
        ),
        (_, None) => anyhow!("opencode in block {pane} showed no agent within {within} ms"),
        (None, Some(_)) => anyhow!("rex did not say block {pane}'s process within {within} ms"),
    })
}

/// The agent `OPENCODE_CONFIG_CONTENT` names as the default, read from the
/// environment of the pane's foreground process, or its shell's.
fn configured_agent(process: &Value) -> Option<String> {
    ["foreground", "child"].iter().find_map(|key| {
        let pid = process.get(*key)?.get("pid")?.as_u64()?;
        let environ = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
        let prefix = format!("{OPENCODE_CONFIG}=");
        let config = environ
            .split(|byte| *byte == 0)
            .find_map(|entry| entry.strip_prefix(prefix.as_bytes()))?;
        let config: Value = serde_json::from_slice(config).ok()?;
        config
            .get("default_agent")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

/// The agent opencode's footer names: the line in its prompt box that reads
/// `┃  Builder auto · <model>`, or without `auto`. The last such line counts.
fn footer_agent(screen: &str) -> Option<String> {
    screen
        .lines()
        .filter_map(|line| {
            let rest = line.trim_start().strip_prefix('┃')?.trim();
            let (agent, after) = rest.split_once(' ')?;
            let after = after.trim_start();
            let after = after.strip_prefix("auto").unwrap_or(after).trim_start();
            after.starts_with('·').then(|| agent.to_string())
        })
        .next_back()
}

/// The pane's screen, as text.
fn capture(program: &str, pane: &str) -> Result<String> {
    let args = words(&["capture", "-b", pane]);
    let answer = rex_answer(program, &args)?;
    if !answer.status.success() {
        return Err(refused(&format!("capture -b {pane}"), &answer));
    }
    Ok(String::from_utf8_lossy(&answer.stdout).into_owned())
}

/// The command that types the harness's line into the pane's shell.
fn send_args(pane: &str, line: &str) -> Vec<String> {
    words(&["send", "-b", pane, line])
}

/// The command that runs the typed line.
fn enter_args(pane: &str) -> Vec<String> {
    words(&["send-key", "-b", pane, "enter"])
}

/// Send enter to the pane, [`ENTER_TRIES`] times at most. The last failure
/// stands when every try failed.
fn enter(program: &str, pane: &str) -> Result<()> {
    let command = format!("send-key -b {pane} enter");
    let mut last: Option<anyhow::Error> = None;
    for _ in 0..ENTER_TRIES {
        match rex(program, &enter_args(pane), &command) {
            Ok(()) => return Ok(()),
            Err(error) => last = Some(error),
        }
    }
    Err(last.unwrap_or_else(|| anyhow!("enter was not sent")))
}

/// The command that types the prompt's text into the agent's pane. rex sends
/// the text exactly as given, and adds no newline of its own; it follows `--`,
/// so a prompt that opens with a dash is typed as text and not read as a flag.
fn prompt_args(pane: &str, text: &str) -> Vec<String> {
    words(&["send", "-b", pane, "--", text])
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
/// folder and logs its arguments there. A stand-in told to be slow at typing
/// (`pause` in its folder, in seconds) sleeps that long before it answers a
/// `send` or a `send-key`, so a test can see which deadline a call waited to.
#[cfg(test)]
const SCRIPT: &str = r#"#!/bin/sh
dir=$(dirname "$0")
n=$(cat "$dir/count" 2>/dev/null || echo 0)
n=$((n + 1))
echo "$n" > "$dir/count"
echo "$*" >> "$dir/calls"
case "$1" in
  send|send-key) if [ -f "$dir/pause" ]; then sleep "$(cat "$dir/pause")"; fi ;;
esac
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
        Self::stand_in(name, replies, None)
    }

    /// A stand-in that takes `pause` to answer each `send` and `send-key`, as
    /// a rex whose server answers late would.
    pub(crate) fn slow(name: &str, replies: &[Reply], pause: Duration) -> Self {
        Self::stand_in(name, replies, Some(pause))
    }

    fn stand_in(name: &str, replies: &[Reply], pause: Option<Duration>) -> Self {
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
        if let Some(pause) = pause {
            std::fs::write(dir.join("pause"), format!("{:.3}", pause.as_secs_f64()))
                .expect("the pause");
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
/// `session.set_window_label`'s answer: the session's revision.
#[cfg(test)]
const MARKED: &str = r#"{"revision":8}"#;
/// A `block ls` answer for a start: the tab's block, in its window.
#[cfg(test)]
const BLOCK_IN_WINDOW: &str =
    r#"{"blocks":[{"block_id":"block:9","label":"shell","window_id":"window:3"}]}"#;
/// A `block ls` answer for a start in a block rex holds in no window.
#[cfg(test)]
const BLOCK_WITHOUT_WINDOW: &str = r#"{"blocks":[{"block_id":"block:2","label":"shell"}]}"#;
/// A `process` answer: the pane's program runs.
#[cfg(test)]
const RUNNING: &str = r#"{"last_exit":null}"#;
/// A `process` answer: the pane's program has exited.
#[cfg(test)]
const EXITED: &str = r#"{"last_exit":{"exit_code":0}}"#;
/// A `program_status` answer: the pane's program reported itself working.
#[cfg(test)]
const WORKING: &str = r#"{"records":[{"state":"working","updated_at":"2026-12-10T10:00:00Z"}]}"#;
/// A `program_status` answer: the pane's program raised a dialog.
#[cfg(test)]
const BLOCKED: &str = r#"{"records":[{"state":"blocked","updated_at":"2026-12-10T10:00:00Z"}]}"#;
/// A `program_status` answer: the pane's program waits at its prompt.
#[cfg(test)]
const IDLE: &str = r#"{"records":[{"state":"idle","updated_at":"2026-12-10T10:00:00Z"}]}"#;
/// A `program_status` answer: claude's way to end a turn.
#[cfg(test)]
const DONE: &str = r#"{"records":[{"state":"done","updated_at":"2026-12-10T10:00:00Z"}]}"#;
/// A `program_resume_records` answer: claude's chosen record, its native id
/// after `--resume`.
#[cfg(test)]
const RESUMED: &str = r#"{"records":[{"owner":{"pid":9,"name":"claude"},"program":"claude","reported_at":"2026-12-10T10:00:00Z","command":["claude","--resume","575a886c-72d5-4f52-9a29-393f3089886e","--model","claude-sonnet-5-5"],"chosen":true}]}"#;
/// A `program_resume_records` answer with no record: opencode's pane, as the
/// probe found.
#[cfg(test)]
const NOT_RESUMED: &str = r#"{"records":[]}"#;
/// A `block ls` answer: the block hugo marked and labelled, a block rex
/// opened by itself and labelled `shell`, the caller's own pane, another
/// plain block in the marked window, and one hugo cannot name.
#[cfg(test)]
const BLOCKS: &str = r#"{"blocks":[{"block_id":"block:9","label":"builder","window_id":"window:3"},{"block_id":"block:4","label":"shell","window_id":"window:2"},{"block_id":"block:1","label":"shell","window_id":"window:1"},{"block_id":"block:5","label":"shell","window_id":"window:3"},{"block_id":"block:2"}]}"#;
/// A `window ls` answer: the window hugo marked for builder, and the windows
/// rex opened by itself.
#[cfg(test)]
const WINDOWS: &str = r#"{"windows":[{"window_id":"window:3","label":"hugo:builder"},{"window_id":"window:2","label":"Window 2"},{"window_id":"window:1","label":"Window 1"}]}"#;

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
        // The mark goes on the window the block stands in, and names the agent.
        assert_eq!(
            set_window_label_args("block:1", "window:3", &mark_of("builder")),
            [
                "api",
                "call",
                "-s",
                "block:1",
                "session.set_window_label",
                r#"{"label":"hugo:builder","window_id":"window:3"}"#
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
    fn the_callers_tab_is_the_window_rex_puts_its_block_in() {
        // The caller's tab is its block's window, read from rex's own
        // `block ls --json`: the same reading a start does for the tab's
        // block.
        let scripted = Scripted::new("caller-tab", &[answered(BLOCKS)]);
        assert_eq!(scripted.rex().tab(), Some("window:1".to_string()));
        assert_eq!(scripted.calls(), vec!["block ls --json"]);
        // A block rex holds in no window is no tab.
        let scripted = Scripted::new("caller-no-window", &[answered(BLOCK_WITHOUT_WINDOW)]);
        assert_eq!(scripted.rex().tab(), None);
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
    fn the_agent_get_pins_the_label_and_reads_the_blocks_process_records_and_status() {
        // The name check's own look-up pins the block, then the block is
        // read: its process, its resume record — the native id — and its
        // status, the state.
        let scripted = Scripted::new(
            "agent-read",
            &[
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(WORKING),
            ],
        );
        assert_eq!(
            scripted.rex().agent_get("builder").expect("the agent"),
            Agent {
                name: "builder".to_string(),
                pane: "block:9".to_string(),
                state: Some(AgentState::Working),
                native: Some("575a886c-72d5-4f52-9a29-393f3089886e".to_string()),
            }
        );
        assert_eq!(
            scripted.calls(),
            vec![
                resolve_call("builder"),
                block_call("block:9", "process"),
                block_call("block:9", "program_resume_records"),
                block_call("block:9", "program_status"),
            ]
        );
    }

    #[test]
    fn a_pane_whose_process_exited_is_an_agent_gone_that_keeps_its_resume_record() {
        // The pane's program has exited: the agent is gone and its status
        // needs no reading — but the resume record outlives the program it
        // resumes, so the native id is still the agent's.
        let scripted = Scripted::new(
            "agent-exited",
            &[answered(LABEL_TAKEN), answered(EXITED), answered(RESUMED)],
        );
        assert_eq!(
            scripted.rex().agent_get("builder").expect("the agent"),
            Agent {
                name: "builder".to_string(),
                pane: "block:9".to_string(),
                state: Some(AgentState::Gone),
                native: Some("575a886c-72d5-4f52-9a29-393f3089886e".to_string()),
            }
        );
        assert_eq!(
            scripted.calls(),
            vec![
                resolve_call("builder"),
                block_call("block:9", "process"),
                block_call("block:9", "program_resume_records"),
            ]
        );
    }

    #[test]
    fn a_label_that_matches_no_block_is_an_agent_gone_and_one_that_matches_several_is_an_error() {
        // No match: the mux names no agent by that name, so it reads gone,
        // as the verbs' refusal for an agent the mux does not know. Several:
        // the name pins no one agent, so rex cannot say what is asked of it.
        let scripted = Scripted::new("agent-no-match", &[answered(LABEL_FREE)]);
        assert_eq!(
            scripted.rex().agent_get("builder").expect("the agent"),
            Agent {
                name: "builder".to_string(),
                pane: String::new(),
                state: Some(AgentState::Gone),
                native: None,
            }
        );
        assert_eq!(scripted.calls(), vec![resolve_call("builder")]);
        let scripted = Scripted::new("agent-ambiguous", &[answered(LABEL_AMBIGUOUS)]);
        let error = scripted
            .rex()
            .agent_get("builder")
            .expect_err("several blocks");
        assert!(error.to_string().contains("several blocks"), "{error:#}");
    }

    #[test]
    fn a_block_that_went_missing_is_gone_and_a_failed_call_is_rex_failing_to_say() {
        // The look-up pinned the block, and rex now answers its own "not
        // found" words for it: the block has gone missing, and the agent is
        // gone. Any other failure is rex failing to say, not an agent that
        // finished.
        let scripted = Scripted::new(
            "block-missing",
            &[
                answered(LABEL_TAKEN),
                refusing("", r#"Error: block target "block:9" not found"#),
            ],
        );
        assert_eq!(
            scripted.rex().agent_get("builder").expect("the agent"),
            Agent {
                name: "builder".to_string(),
                pane: "block:9".to_string(),
                state: Some(AgentState::Gone),
                native: None,
            }
        );
        let scripted = Scripted::new(
            "block-refused",
            &[answered(LABEL_TAKEN), refusing("", "Error: no server")],
        );
        let error = scripted
            .rex()
            .agent_get("builder")
            .expect_err("rex could not say");
        assert!(error.to_string().contains("no server"), "{error:#}");
    }

    #[test]
    fn the_list_reads_each_block_hugo_marked_and_leaves_the_rest_out() {
        // Only a block hugo marked as an agent is one: rex labels every block
        // it opens `shell`, and the caller's own pane stands among them, so
        // neither a plain block nor a block hugo cannot name is listed, and no
        // call asks for them.
        let scripted = Scripted::new(
            "agent-list",
            &[
                answered(BLOCKS),
                answered(WINDOWS),
                // builder, block:9: working, with claude's resume record.
                answered(RUNNING),
                answered(RESUMED),
                answered(WORKING),
            ],
        );
        assert_eq!(
            scripted.rex().agent_list().expect("the agents"),
            vec![Agent {
                name: "builder".to_string(),
                pane: "block:9".to_string(),
                state: Some(AgentState::Working),
                native: Some("575a886c-72d5-4f52-9a29-393f3089886e".to_string()),
            }]
        );
        assert_eq!(
            scripted.calls(),
            vec![
                "block ls --json".to_string(),
                "window ls --json".to_string(),
                block_call("block:9", "process"),
                block_call("block:9", "program_resume_records"),
                block_call("block:9", "program_status"),
            ]
        );
    }

    #[test]
    fn a_block_whose_window_carries_another_agents_mark_is_not_listed() {
        // The mark names the agent: a block labelled by hand in a window hugo
        // marked for someone else is not that agent, and a block whose window
        // rex lists without a label is not hugo's.
        let blocks = r#"{"blocks":[{"block_id":"block:9","label":"reviewer","window_id":"window:3"},{"block_id":"block:4","label":"builder","window_id":"window:2"}]}"#;
        let windows = r#"{"windows":[{"window_id":"window:3","label":"hugo:builder"},{"window_id":"window:2"}]}"#;
        let scripted = Scripted::new(
            "agent-list-unmarked",
            &[answered(blocks), answered(windows)],
        );
        assert_eq!(scripted.rex().agent_list().expect("the agents"), Vec::new());
        assert_eq!(
            scripted.calls(),
            vec![
                "block ls --json".to_string(),
                "window ls --json".to_string()
            ]
        );
    }

    #[test]
    fn a_done_report_is_idle_and_an_unknown_one_is_no_state() {
        // `done` is claude's turn ended, waiting for input: the agent is idle,
        // as the orchestrator's dead-agent rule treats idle and done alike —
        // not gone, which is the pane's process exited. `error` is a status
        // hugo does not know: no state, and not gone either. No record at all
        // is no state, as is an answer without the root record.
        for answer in [
            r#"{"records":[{"state":"error","updated_at":"2026-12-10T10:00:00Z"}]}"#,
            NOT_RESUMED,
        ] {
            let answer: Value = serde_json::from_str(answer).expect("an answer");
            assert_eq!(state_of(&answer), None, "{answer}");
        }
        let working: Value = serde_json::from_str(WORKING).expect("an answer");
        assert_eq!(state_of(&working), Some(AgentState::Working));
        let idle: Value = serde_json::from_str(IDLE).expect("an answer");
        assert_eq!(state_of(&idle), Some(AgentState::Idle));
        let done: Value = serde_json::from_str(DONE).expect("an answer");
        assert_eq!(state_of(&done), Some(AgentState::Idle));
    }

    #[test]
    fn a_claude_agent_that_ended_its_turn_reads_idle_not_gone() {
        // The turn ended and the agent waits for input: rex reports `done`,
        // and the agent reads idle — a finished agent the orchestrator can
        // tell from one rex failed to say about, and from a gone one.
        let scripted = Scripted::new(
            "agent-done",
            &[
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(DONE),
            ],
        );
        assert_eq!(
            scripted.rex().agent_get("builder").expect("the agent"),
            Agent {
                name: "builder".to_string(),
                pane: "block:9".to_string(),
                state: Some(AgentState::Idle),
                native: Some("575a886c-72d5-4f52-9a29-393f3089886e".to_string()),
            }
        );
    }

    #[test]
    fn the_native_id_is_the_chosen_records_id_after_resume_and_none_without_one() {
        // claude's chosen record names the id after `--resume`; a record no
        // restart would use is not chosen and names none; a command with no
        // id after `--resume` — opencode's, were one reported — names none.
        let resumed: Value = serde_json::from_str(RESUMED).expect("an answer");
        assert_eq!(
            native_of(&resumed).as_deref(),
            Some("575a886c-72d5-4f52-9a29-393f3089886e")
        );
        let unchosen: Value = serde_json::from_str(
            r#"{"records":[{"owner":{"pid":9,"name":"claude"},"program":"claude","reported_at":"2026-12-10T10:00:00Z","command":["claude","--resume","575a886c-72d5-4f52-9a29-393f3089886e"]}]}"#,
        )
        .expect("an answer");
        assert_eq!(native_of(&unchosen), None);
        let bare: Value = serde_json::from_str(
            r#"{"records":[{"owner":{"pid":9,"name":"opencode"},"program":"opencode","reported_at":"2026-12-10T10:00:00Z","command":["opencode","--standalone"],"chosen":true}]}"#,
        )
        .expect("an answer");
        assert_eq!(native_of(&bare), None);
        let none: Value = serde_json::from_str(NOT_RESUMED).expect("an answer");
        assert_eq!(native_of(&none), None);
    }

    #[test]
    fn agent_list_and_get_without_rex_block_run_nothing() {
        // The check is before any rex command: without the caller's block
        // there is no session to read an agent in, and rex is not run.
        let rex = Rex::scripted("", "rex");
        assert!(
            rex.agent_list()
                .expect_err("no block")
                .to_string()
                .contains("REX_BLOCK")
        );
        assert!(
            rex.agent_get("builder")
                .expect_err("no block")
                .to_string()
                .contains("REX_BLOCK")
        );
    }

    #[test]
    fn the_state_of_an_agent_is_its_own_read() {
        // `agent_state` is `agent get`'s state: the same reading of the same
        // block, and none when rex cannot say.
        let scripted = Scripted::new(
            "agent-state",
            &[
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(WORKING),
            ],
        );
        assert_eq!(
            scripted.rex().agent_state("builder"),
            Some(AgentState::Working)
        );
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
    fn the_agent_start_labels_the_block_marks_its_window_then_types_and_runs_the_harness() {
        // The block is labelled with the agent's name and the window it stands
        // in is marked with it, both before the harness's line is typed.
        let scripted = Scripted::new(
            "start",
            &[
                answered(BLOCK_IN_WINDOW),
                answered(LABELLED),
                answered(MARKED),
                answered(""),
                answered(""),
            ],
        );
        scripted
            .rex()
            .agent_start("builder", "claude", "block:9", &started_args())
            .expect("the agent starts");
        assert_eq!(
            scripted.calls(),
            vec![
                "block ls --json".to_string(),
                "api call -s block:1 session.set_block_label {\"block_id\":\"block:9\",\"label\":\"builder\"}"
                    .to_string(),
                "api call -s block:1 session.set_window_label {\"label\":\"hugo:builder\",\"window_id\":\"window:3\"}"
                    .to_string(),
                "send -b block:9 claude --standalone --auto --session ses_1".to_string(),
                "send-key -b block:9 enter".to_string(),
            ]
        );
    }

    /// opencode's footer, as rex captures it, showing `agent`.
    fn footer(agent: &str) -> &'static str {
        Box::leak(
            format!(
                "   ┃  Ask anything…\n   ┃\n   ┃  {agent} auto · DeepSeek V4.1 Flash OpenCode Go\n   ╹▀▀▀▀\n"
            )
            .into_boxed_str(),
        )
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn opencode_start_uses_the_configured_agent() {
        // A process standing in for the pane's opencode, its environment the
        // tab's: OPENCODE_CONFIG_CONTENT names builder.
        let mut pane = std::process::Command::new("sleep")
            .arg("30")
            .env(
                OPENCODE_CONFIG,
                r#"{"agent":{"builder":{"mode":"primary"}},"default_agent":"builder"}"#,
            )
            .spawn()
            .expect("a stand-in process");
        let process: &'static str = Box::leak(
            format!(
                r#"{{"last_exit":null,"foreground":{{"pid":{}}}}}"#,
                pane.id()
            )
            .into_boxed_str(),
        );
        let started = [
            answered(BLOCK_IN_WINDOW),
            answered(LABELLED),
            answered(MARKED),
            answered(""),
            answered(""),
            answered(process),
        ];

        // opencode draws build first and loads the configuration after: the
        // start returns only once the footer names builder, so the brief that
        // follows it runs on the configured agent.
        let mut replies = started.to_vec();
        replies.extend([answered(footer("Build")), answered(footer("Build"))]);
        replies.push(answered(footer("Builder")));
        let scripted = Scripted::new("opencode-ready", &replies);
        scripted
            .rex()
            .agent_start("builder", "opencode", "block:9", &started_args())
            .expect("builder is in effect");
        let calls = scripted.calls();
        assert_eq!(calls[5], "block call -b block:9 process", "{calls:?}");
        assert_eq!(
            calls[6..].to_vec(),
            vec!["capture -b block:9".to_string(); 3],
            "the start waited for builder: {calls:?}"
        );

        // An opencode that stays on build is a mismatch: the start fails and
        // names both agents, so nothing is prompted.
        let mut replies = started.to_vec();
        replies.extend(std::iter::repeat_n(answered(footer("Build")), 20));
        let scripted = Scripted::new("opencode-mismatch", &replies);
        let error = scripted
            .rex()
            .ready_within(Duration::from_millis(600))
            .agent_start("builder", "opencode", "block:9", &started_args())
            .expect_err("build is not builder");
        assert!(
            format!("{error:#}").contains("runs agent Build, not the configured builder"),
            "{error:#}"
        );

        pane.kill().ok();
        pane.wait().ok();
    }

    #[test]
    fn opencode_start_waits_for_the_agent_it_is_named_on_any_platform() {
        // The caller names the agent: hugo reads no process env, and the start
        // returns only once the footer shows it, past opencode's first `build`.
        let mut replies = vec![
            answered(BLOCK_IN_WINDOW),
            answered(LABELLED),
            answered(MARKED),
            answered(""),
            answered(""),
        ];
        replies.extend([answered(footer("Build")), answered(footer("Builder"))]);
        let scripted = Scripted::new("opencode-named", &replies);
        scripted
            .rex()
            .agent_start_as(
                "builder",
                "opencode",
                "block:9",
                &started_args(),
                Some("builder"),
            )
            .expect("builder is in effect");
        let calls = scripted.calls();
        assert_eq!(
            calls[5..].to_vec(),
            vec!["capture -b block:9".to_string(); 2],
            "no process read, and the start waited for builder: {calls:?}"
        );
    }

    #[test]
    fn opencodes_footer_names_the_agent_in_effect() {
        assert_eq!(footer_agent(footer("Builder")).as_deref(), Some("Builder"));
        assert_eq!(
            footer_agent("   ┃  Plan · M4 Builder MiniMax · medium\n").as_deref(),
            Some("Plan")
        );
        // A message header outside the prompt box is not the footer.
        assert_eq!(
            footer_agent("     Build · MiniMax-M3.1-Flash · 2.6s\n"),
            None
        );
        assert_eq!(footer_agent("$ opencode --standalone\n"), None);
    }

    #[test]
    fn an_arg_with_a_space_or_a_quote_is_typed_as_one_shell_word() {
        // The pane's shell re-splits the line it reads, so an arg is typed
        // as one word the shell reads back as itself; a bare arg stands as
        // it is, as the test above asserts.
        let scripted = Scripted::new(
            "quoted",
            &[
                answered(BLOCK_IN_WINDOW),
                answered(LABELLED),
                answered(MARKED),
                answered(""),
                answered(""),
            ],
        );
        scripted
            .rex()
            .agent_start(
                "builder",
                "claude",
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
                "block ls --json".to_string(),
                "api call -s block:1 session.set_block_label {\"block_id\":\"block:9\",\"label\":\"builder\"}"
                    .to_string(),
                "api call -s block:1 session.set_window_label {\"label\":\"hugo:builder\",\"window_id\":\"window:3\"}"
                    .to_string(),
                "send -b block:9 claude --append-system-prompt 'it'\\''s a crew'".to_string(),
                "send-key -b block:9 enter".to_string(),
            ]
        );
    }

    #[test]
    fn a_failed_label_leaves_the_pane_empty_and_names_it() {
        let scripted = Scripted::new(
            "label-refused",
            &[
                answered(BLOCK_IN_WINDOW),
                refusing("", r#"Error: block block:9 is not in session session:1"#),
            ],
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
        assert_eq!(scripted.calls().len(), 2, "{:?}", scripted.calls());
    }

    #[test]
    fn a_failed_mark_leaves_the_pane_empty_and_names_it() {
        // The window could not be marked: nothing is typed, so no agent runs
        // in a block `agent list` would not list.
        let scripted = Scripted::new(
            "mark-refused",
            &[
                answered(BLOCK_IN_WINDOW),
                answered(LABELLED),
                refusing("", r#"Error: window window:3 is not in session session:1"#),
            ],
        );
        let error = scripted
            .rex()
            .agent_start("builder", "opencode", "block:9", &started_args())
            .expect_err("the mark failed");
        assert!(
            error
                .to_string()
                .contains("block block:9 carries no mark builder"),
            "{error:#}"
        );
        // The harness's line was never typed.
        assert_eq!(scripted.calls().len(), 3, "{:?}", scripted.calls());
    }

    #[test]
    fn a_pane_rex_holds_in_no_window_starts_nothing() {
        // A block rex holds in no window is one hugo cannot mark, so no agent
        // is started in it: nothing past the look-up is asked of rex.
        let scripted = Scripted::new("no-window", &[answered(BLOCK_WITHOUT_WINDOW)]);
        let error = scripted
            .rex()
            .agent_start("builder", "opencode", "block:9", &started_args())
            .expect_err("no window");
        assert!(
            error
                .to_string()
                .contains("rex holds no block block:9 in a window"),
            "{error:#}"
        );
        assert_eq!(scripted.calls(), vec!["block ls --json".to_string()]);
    }

    #[test]
    fn a_failed_send_names_the_labelled_block_and_what_stands() {
        let scripted = Scripted::new(
            "send-refused",
            &[
                answered(BLOCK_IN_WINDOW),
                answered(LABELLED),
                answered(MARKED),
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
        assert_eq!(scripted.calls().len(), 4, "{:?}", scripted.calls());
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
    fn a_prompt_into_a_working_agent_is_refused_before_anything_is_typed() {
        // rex has no atomic prompt: a prompt typed into a working agent would
        // queue behind the one it runs, so hugo refuses it and sends nothing.
        let scripted = Scripted::new(
            "prompt-busy",
            &[
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(WORKING),
            ],
        );
        let answer = scripted.rex().agent_prompt(
            "builder",
            "run the skill",
            &[AgentState::Working],
            Duration::from_secs(1),
        );
        assert!(matches!(answer, PromptAnswer::Busy { .. }), "{answer:?}");
        assert_eq!(
            scripted.calls(),
            vec![
                resolve_call("builder"),
                block_call("block:9", "process"),
                block_call("block:9", "program_resume_records"),
                block_call("block:9", "program_status"),
            ]
        );
    }

    #[test]
    fn a_prompt_into_a_blocked_agent_is_rejected_before_anything_is_typed() {
        // A dialog raised waits on its own keys: the prompt would be typed
        // into it, so it is rejected — the agent never saw it — as herdr
        // rejects a prompt to an agent already blocked.
        let scripted = Scripted::new(
            "prompt-blocked",
            &[
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(BLOCKED),
            ],
        );
        let answer = scripted.rex().agent_prompt(
            "builder",
            "run the skill",
            &[AgentState::Working],
            Duration::from_secs(1),
        );
        assert!(
            matches!(answer, PromptAnswer::Refused { rejected: true, .. }),
            "{answer:?}"
        );
        assert_eq!(scripted.calls().len(), 4, "{:?}", scripted.calls());
    }

    #[test]
    fn a_prompt_to_an_agent_rex_does_not_name_or_one_that_is_gone_is_not_typed() {
        // No block carries the name, and a pane whose program has exited has
        // nothing to prompt: neither is typed into, and neither is a
        // rejection, which would read as a dialog.
        let scripted = Scripted::new("prompt-unnamed", &[answered(LABEL_FREE)]);
        let answer = scripted.rex().agent_prompt(
            "builder",
            "run the skill",
            &[AgentState::Working],
            Duration::from_secs(1),
        );
        let PromptAnswer::Refused { rejected, error } = answer else {
            panic!("no agent is named");
        };
        assert!(!rejected, "{error:#}");
        assert!(
            format!("{error:#}").contains("rex names no agent builder"),
            "{error:#}"
        );
        assert_eq!(scripted.calls(), vec![resolve_call("builder")]);

        let scripted = Scripted::new(
            "prompt-gone",
            &[answered(LABEL_TAKEN), answered(EXITED), answered(RESUMED)],
        );
        let answer = scripted.rex().agent_prompt(
            "builder",
            "run the skill",
            &[AgentState::Working],
            Duration::from_secs(1),
        );
        let PromptAnswer::Refused { rejected, error } = answer else {
            panic!("the agent is gone");
        };
        assert!(!rejected, "{error:#}");
        assert!(format!("{error:#}").contains("gone"), "{error:#}");
        assert_eq!(scripted.calls().len(), 3, "{:?}", scripted.calls());
    }

    #[test]
    fn the_prompt_is_typed_whole_and_entered_and_the_agent_is_read_until_it_works() {
        // The idle agent is read, the text is typed as one argument after the
        // flag terminator and entered, and the agent is read again until it
        // is seen in a state the caller named.
        let scripted = Scripted::new(
            "prompt-taken",
            &[
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(IDLE),
                answered(""),
                answered(""),
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(WORKING),
            ],
        );
        let answer = scripted.rex().agent_prompt(
            "builder",
            "-run the skill",
            &[AgentState::Working],
            Duration::from_secs(5),
        );
        assert!(matches!(answer, PromptAnswer::Taken), "{answer:?}");
        assert_eq!(
            scripted.calls(),
            vec![
                resolve_call("builder"),
                block_call("block:9", "process"),
                block_call("block:9", "program_resume_records"),
                block_call("block:9", "program_status"),
                "send -b block:9 -- -run the skill".to_string(),
                "send-key -b block:9 enter".to_string(),
                resolve_call("builder"),
                block_call("block:9", "process"),
                block_call("block:9", "program_resume_records"),
                block_call("block:9", "program_status"),
            ]
        );
        // A prompt that opens with a dash is text, not a flag.
        assert_eq!(
            prompt_args("block:9", "-run the skill"),
            ["send", "-b", "block:9", "--", "-run the skill"]
        );
    }

    #[test]
    fn a_prompt_that_names_idle_answers_once_the_text_and_enter_went() {
        // The agent is idle before anything is typed and idle after: the read
        // before the typing answers nothing, so idle counts only once the text
        // and enter went in — which is what confirms a prompt that never makes
        // the agent work (`/clear`).
        let scripted = Scripted::new(
            "prompt-idle",
            &[
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(IDLE),
                answered(""),
                answered(""),
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(IDLE),
            ],
        );
        let answer = scripted.rex().agent_prompt(
            "builder",
            "/clear",
            &[AgentState::Idle],
            Duration::from_secs(5),
        );
        assert!(matches!(answer, PromptAnswer::Taken), "{answer:?}");
        let calls = scripted.calls();
        assert_eq!(calls[4], "send -b block:9 -- /clear", "{calls:?}");
        assert_eq!(calls[5], "send-key -b block:9 enter", "{calls:?}");
        assert_eq!(
            calls.len(),
            10,
            "the agent was read before the typing, and once after it: {calls:?}"
        );
    }

    #[test]
    fn a_prompt_no_named_state_answers_is_not_taken_and_names_what_it_waited_for() {
        // The agent stays idle: the prompt may have reached it, so the answer
        // is not a rejection, and it says which states were waited for and
        // for how long. A zero timeout is one look at the agent.
        let scripted = Scripted::new(
            "prompt-unseen",
            &[
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(IDLE),
                answered(""),
                answered(""),
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(IDLE),
            ],
        );
        let answer = scripted.rex().agent_prompt(
            "builder",
            "run the skill",
            &[AgentState::Working, AgentState::Blocked],
            Duration::ZERO,
        );
        let PromptAnswer::Refused { rejected, error } = answer else {
            panic!("no named state answers");
        };
        assert!(!rejected, "{error:#}");
        let error = format!("{error:#}");
        assert!(
            error.contains("working, blocked") && error.contains("0 ms"),
            "{error}"
        );
    }

    #[test]
    fn a_send_that_failed_typed_nothing_and_its_error_says_so() {
        // The text was never typed: the error says so, and it is not a
        // rejection, which would read as a dialog.
        let scripted = Scripted::new(
            "prompt-send-refused",
            &[
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(IDLE),
                refusing("", "Error: block block:9 is gone"),
            ],
        );
        let answer = scripted.rex().agent_prompt(
            "builder",
            "run the skill",
            &[AgentState::Working],
            Duration::from_secs(1),
        );
        let PromptAnswer::Refused { rejected, error } = answer else {
            panic!("the send failed");
        };
        assert!(!rejected, "{error:#}");
        assert!(
            format!("{error:#}").contains("the prompt to builder was not typed"),
            "{error:#}"
        );
        assert_eq!(scripted.calls().len(), 5, "{:?}", scripted.calls());
    }

    #[test]
    fn an_enter_that_failed_is_tried_again_and_the_prompt_goes_on() {
        // The text stands in the pane and enter failed once: hugo tries enter
        // again rather than give up, and the prompt is typed once.
        let scripted = Scripted::new(
            "prompt-enter-retried",
            &[
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(IDLE),
                answered(""),
                refusing("", "Error: no server"),
                answered(""),
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(WORKING),
            ],
        );
        let answer = scripted.rex().agent_prompt(
            "builder",
            "run the skill",
            &[AgentState::Working],
            Duration::from_secs(5),
        );
        assert!(matches!(answer, PromptAnswer::Taken), "{answer:?}");
        let calls = scripted.calls();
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
            2,
            "enter is tried again: {calls:?}"
        );
    }

    #[test]
    fn an_enter_that_never_went_answers_text_typed_and_names_it() {
        // Every try at enter failed: the text stands in the pane, so the answer
        // says so — and names the text — for the verb to refuse it rather than
        // send the prompt again, which would leave it there twice.
        let scripted = Scripted::new(
            "prompt-enter-refused",
            &[
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(IDLE),
                answered(""),
                refusing("", "Error: no server"),
                refusing("", "Error: no server"),
                refusing("", "Error: no server"),
            ],
        );
        let answer = scripted.rex().agent_prompt(
            "builder",
            "run the skill",
            &[AgentState::Working],
            Duration::from_secs(1),
        );
        let PromptAnswer::Typed { error } = answer else {
            panic!("the enter never went: {answer:?}");
        };
        let error = format!("{error:#}");
        assert!(error.contains("run the skill"), "{error}");
        assert!(error.contains("must not be sent again"), "{error}");
        let calls = scripted.calls();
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
            ENTER_TRIES,
            "enter is tried a bounded number of times: {calls:?}"
        );
        // Nothing was read after the typing: the answer does not wait.
        assert_eq!(calls.len(), 4 + 1 + ENTER_TRIES, "{calls:?}");
    }

    #[test]
    fn a_read_that_fails_once_after_enter_is_tried_again_and_the_prompt_is_taken() {
        // The text is typed and enter went, and rex then fails one read of the
        // agent. A read that failed says nothing about the agent, so hugo reads
        // it again rather than answer at once that the prompt was not taken —
        // the verb would read the agent idle with budget left and type the
        // prompt a second time, or answer agent.busy for a prompt delivered.
        let scripted = Scripted::new(
            "prompt-read-retried",
            &[
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(IDLE),
                answered(""),
                answered(""),
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                refusing("", "Error: no server"),
                answered(LABEL_TAKEN),
                answered(RUNNING),
                answered(RESUMED),
                answered(WORKING),
            ],
        );
        let answer = scripted.rex().agent_prompt(
            "builder",
            "run the skill",
            &[AgentState::Working],
            Duration::from_secs(5),
        );
        assert!(matches!(answer, PromptAnswer::Taken), "{answer:?}");
        let calls = scripted.calls();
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
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.as_str() == "block call -b block:9 program_status")
                .count(),
            3,
            "the agent is read before the typing, and again after the read that failed: {calls:?}"
        );
    }

    #[test]
    fn reads_that_never_answer_after_enter_are_tried_until_the_deadline() {
        // rex fails every read of the agent once the prompt went in: hugo
        // keeps reading until the deadline taken when the call began, and
        // answers the timeout there — naming the read that failed, so the
        // answer is not read as an agent seen idle. A read costs four
        // process spawns, and a loaded runner makes each one slow, so the
        // deadline leaves room for several reads at whatever a spawn costs
        // there — the reply list below covers every read it can make.
        let mut replies = vec![
            answered(LABEL_TAKEN),
            answered(RUNNING),
            answered(RESUMED),
            answered(IDLE),
            answered(""),
            answered(""),
        ];
        for _ in 0..32 {
            replies.push(answered(LABEL_TAKEN));
            replies.push(answered(RUNNING));
            replies.push(answered(RESUMED));
            replies.push(refusing("", "Error: no server"));
        }
        let scripted = Scripted::new("prompt-read-refused", &replies);
        let answer = scripted.rex().agent_prompt(
            "builder",
            "run the skill",
            &[AgentState::Working],
            Duration::from_secs(2),
        );
        let PromptAnswer::Refused { rejected, error } = answer else {
            panic!("no named state answers: {answer:?}");
        };
        assert!(!rejected, "{error:#}");
        let error = format!("{error:#}");
        assert!(
            error.contains("reached none of working") && error.contains("2000 ms"),
            "{error}"
        );
        assert!(error.contains("no server"), "{error}");
        let calls = scripted.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.starts_with("send -b"))
                .count(),
            1,
            "the text is typed once: {calls:?}"
        );
        assert!(
            calls
                .iter()
                .filter(|call| call.as_str() == "block call -b block:9 program_status")
                .count()
                > 2,
            "the agent is read again after a read that failed: {calls:?}"
        );
    }

    #[test]
    fn the_deadline_is_taken_before_the_agent_is_read_and_the_text_typed() {
        // Typing takes longer than the caller's timeout: the wait afterwards is
        // what is left of the deadline taken when the call began — one look at
        // the agent, and no polling past it.
        let idle = [
            answered(LABEL_TAKEN),
            answered(RUNNING),
            answered(RESUMED),
            answered(IDLE),
        ];
        let mut replies = idle.to_vec();
        replies.push(answered(""));
        replies.push(answered(""));
        replies.extend(idle);
        replies.extend(idle);
        replies.extend(idle);
        let scripted = Scripted::slow("prompt-deadline", &replies, Duration::from_millis(300));
        let answer = scripted.rex().agent_prompt(
            "builder",
            "run the skill",
            &[AgentState::Working],
            Duration::from_millis(200),
        );
        let PromptAnswer::Refused { rejected, error } = answer else {
            panic!("no named state answers: {answer:?}");
        };
        assert!(!rejected, "{error:#}");
        let calls = scripted.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.as_str() == "block call -b block:9 program_status")
                .count(),
            2,
            "the agent is read before the typing, and once after it: {calls:?}"
        );
    }

    #[test]
    fn a_prompt_without_rex_block_runs_nothing() {
        // The check is before any rex command: without the caller's block
        // there is no session to prompt an agent in, and rex is not run.
        let rex = Rex::scripted("", "rex");
        let answer = rex.agent_prompt(
            "builder",
            "run the skill",
            &[AgentState::Working],
            Duration::from_secs(1),
        );
        let PromptAnswer::Refused { rejected, error } = answer else {
            panic!("no block");
        };
        assert!(!rejected, "{error:#}");
        assert!(format!("{error:#}").contains("REX_BLOCK"), "{error:#}");
        // The by-hand words name rex's own commands and the block by its
        // label, as a prompt sent by hand is.
        assert_eq!(
            rex.prompt_by_hand("builder", "run the skill"),
            "rex send -b <block> -- 'run the skill' && rex send-key -b <block> enter, with <block> the block labelled builder"
        );
    }

    /// The resolve call the scripted rex logs for `name`.
    fn resolve_call(name: &str) -> String {
        format!(
            "api call -s block:1 target.resolve {{\"kinds\":[\"block\"],\"queries\":[\"{name}\"],\"scope\":{{\"session\":\"block:1\"}}}}"
        )
    }

    #[test]
    fn an_opencode_turn_is_done_only_without_esc_interrupt_under_its_prompt_box() {
        let box_ = "   ┃  Ask anything…\n   ┃\n   ┃  Reviewer auto · M4 Builder\n   ╹▀▀▀▀\n";
        assert!(opencode_turn_done(&format!("{box_}   ↓ 1 shell\n")));
        assert!(!opencode_turn_done(&format!(
            "{box_}   ■■  esc interrupt\n"
        )));
        // The words in the transcript above the box do not count.
        assert!(opencode_turn_done(&format!(
            "press esc interrupt to stop\n{box_}"
        )));
        // A screen that is not opencode's says nothing.
        assert!(!opencode_turn_done("$ claude\n> \n"));
        // One esc press leaves the turn running, and the hint says so.
        assert!(!opencode_turn_done(&format!(
            "{box_}   ■■  esc again to interrupt\n"
        )));
    }

    #[test]
    fn only_an_opencode_pane_runs_opencode() {
        let none = serde_json::json!({"records": []});
        let idle = serde_json::json!({"last_exit": null});
        assert!(!runs_opencode(&idle, &none));
        let claude = serde_json::json!({"records": [{"program": "claude"}]});
        assert!(!runs_opencode(&idle, &claude));
        let opencode = serde_json::json!({"records": [{"program": "opencode"}]});
        assert!(runs_opencode(&idle, &opencode));
        let foreground = serde_json::json!({"foreground": {"pid": 9, "name": "opencode"}});
        assert!(runs_opencode(&foreground, &none));
    }

    /// The block call the scripted rex logs for `pane`'s `method`.
    fn block_call(pane: &str, method: &str) -> String {
        format!("block call -b {pane} {method}")
    }
}
