//! hugo — the TUI for the flow.
//!
//! hugo reads the runtime and shows it. It starts the orchestrator, which runs
//! the loop; it does not run the loop itself. It writes nothing but its own
//! configuration home.

mod app;
mod audit;
mod catalog;
mod config;
mod launch;
mod mux;
mod on_path;
mod pick;
mod sidebar;
mod tasks;

/// The scripted talita the tests stand in for the one on PATH: the window's
/// own tests and the audit's.
#[cfg(test)]
#[path = "../tests/support/fake_talita.rs"]
mod fake_talita;

use std::collections::HashMap;
use std::io::{Stdout, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use crossterm::event::{self, Event, KeyEventKind};
use ratatui::Terminal;
use ratatui::backend::{CrosstermBackend, TestBackend};
use serde_json::Value;

use app::{Action, App, RENDER_NOW, ReadError, RuntimeRead};
use coding_crew_core::catalog::bounded_reason;
use coding_crew_core::harness;
use coding_crew_core::runtime::{Runtime, RuntimeError};
use coding_crew_core::screen::{plain_text, restore, setup};
use coding_crew_core::store::RUNTIME_FILE;
use coding_crew_core::{Store, StoreError};
use coding_crew_theme::{IconSet, Preset, Theme, theme_of};
use mux::{Agent, Mux, PromptAnswer, Unselected};

/// The commit this build came from, as the build script stamped it: the short
/// sha, `+dirty` for a changed tree, `unknown` where git cannot say.
/// `--version` prints it whole; the header draws its seven characters.
const BUILD_COMMIT: &str = env!("BUILD_COMMIT");

const USAGE: &str = "usage: hugo [--version] [--theme NAME] [--icons nerd|unicode] [--audit] [--render --plain [--width N] [--height N]] [--native-id --harness claude|opencode|pi] | hugo mux check | hugo mux tab open --label <l> --cwd <dir> [--env K=V]... | hugo mux agent start <name> --harness <h> --pane <p> [--agent <a>] -- <args> | hugo mux agent list | hugo mux agent get <name> | hugo mux agent prompt <name> <text> --until working|blocked|idle --timeout <ms> | hugo mux tab close <tab>";
/// The usage of the mux verbs, as the orchestrator's skill calls them.
const MUX_USAGE: &str = "usage: hugo mux check | hugo mux tab open --label <l> --cwd <dir> [--env K=V]... | hugo mux agent start <name> --harness <h> --pane <p> [--agent <a>] -- <args> | hugo mux agent list | hugo mux agent get <name> | hugo mux agent prompt <name> <text> --until working|blocked|idle --timeout <ms> | hugo mux tab close <tab>";
/// The usage of the verbs that take flags, for a call that names the verb and
/// not its arguments.
const TAB_OPEN_USAGE: &str = "usage: hugo mux tab open --label <l> --cwd <dir> [--env K=V]...";
const TAB_CLOSE_USAGE: &str = "usage: hugo mux tab close <tab>";
const AGENT_START_USAGE: &str =
    "usage: hugo mux agent start <name> --harness <h> --pane <p> [--agent <a>] -- <args>";
const AGENT_PROMPT_USAGE: &str = "usage: hugo mux agent prompt <name> <text> --until working|blocked|idle [--until working|blocked|idle]... --timeout <ms>";
/// The columns of a plain render when --width is not given.
const DEFAULT_WIDTH: u16 = 100;
/// The rows of a plain render when --height is not given.
const DEFAULT_HEIGHT: u16 = 40;
/// The largest width or height a plain render accepts, as in raul: the
/// buffer is `width × height` cells, and an unbounded pair can ask for more
/// memory than the machine has.
const MAX_DIMENSION: u16 = 1000;

/// How often the loop looks for a catalogue while one is being read: the
/// window draws and takes keys between looks, so a slow tool costs the screen
/// a few frames, not its keys.
const CATALOG_POLL: Duration = Duration::from_millis(50);

/// How long the loop waits for a key when nothing is being read. The runtime
/// record and the hold lengths change without a key, so the window redraws at
/// this tick rather than only when a key or a resize arrives.
const TICK: Duration = Duration::from_secs(1);

/// The spinner's pace while an agent works: a frame every 120 milliseconds.
const WORKING_TICK: Duration = Duration::from_millis(120);

/// How long talita's last answer stands before the window asks again: the
/// spinner's pace would otherwise run talita several times a second.
const TALITA_EVERY: Duration = Duration::from_secs(2);

/// How often the prompt verb looks at the agent while it waits for a state
/// `--until` names.
const PROMPT_POLL: Duration = Duration::from_millis(100);

/// How long the loop waits for an event before it redraws: a short look while
/// a catalogue is being read, the spinner's pace while an agent works, and
/// otherwise the tick.
fn next_wait(catalog_pending: bool, working: bool) -> Duration {
    if catalog_pending {
        CATALOG_POLL
    } else if working {
        WORKING_TICK
    } else {
        TICK
    }
}

/// Whether an agent of the crew is executing or reviewing, so the spinner turns.
fn someone_works(runtime: &RuntimeRead) -> bool {
    matches!(runtime, RuntimeRead::Record(record) if record.crew.iter().any(|member| member.state.is_working()))
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The mux verbs answer an agent, not the human: they print the envelope
    // and exit, before a configuration is read or a terminal is set up.
    if args.first().map(String::as_str) == Some("mux") {
        mux_command(&args[1..]);
    }
    let options = parse_args(args.into_iter())?;
    let home = config::user_home();
    if let Some(harness) = options.native_id {
        return print_native_id(&harness);
    }
    // The configuration is the tool's, so it is read — and its defaults
    // written when it is absent — before the window is drawn, in render mode
    // too. A configuration that cannot be read is a state of the screen, not
    // a reason to fail. The home is kept: a pick is saved under it.
    let config = config::load(home.as_deref());
    // The theme is a preset's name, or the name of a theme file under the
    // tool's configuration home. A theme that cannot be used is refused, and
    // the file and the error are named.
    let theme = match options.theme.as_deref() {
        Some(name) => {
            theme_of(home.as_deref(), name).map_err(|error| anyhow!("{error}\n{USAGE}"))?
        }
        None => Theme::preset(Preset::Dark),
    };
    let mut app = App::new(theme, options.icons, config, home);
    if options.audit {
        app.open_audit();
    }

    if options.render {
        return render_plain(options, app);
    }
    // The window starts the orchestrator through herdr when it runs inside
    // herdr. A render never does: a pinned screen is the same in every pane.
    let app = app.with_mux(launch::from_env());

    let mut terminal = setup()?;
    let result = run(&mut terminal, app);
    restore(&mut terminal)?;
    result
}

/// What the command line asks for.
#[derive(Debug)]
struct Options {
    /// The name of the theme, when the flag names one: a preset's, or a
    /// theme file's own.
    theme: Option<String>,
    /// The icon set the window draws with.
    icons: IconSet,
    /// Print the screen as text and exit.
    render: bool,
    /// The columns of a plain render.
    width: u16,
    /// The rows of a plain render.
    height: u16,
    /// Print a harness's own session id and exit: the harness whose id it is.
    native_id: Option<String>,
    /// Open the window in the audit mode, on the runs the journal names.
    audit: bool,
}

/// Print the harness's own session id and exit: the id the orchestrator hands
/// an agent it starts in that harness, and puts in its tab. hugo mints it, so
/// the skill needs no uuid tool on the machine.
fn print_native_id(name: &str) -> Result<()> {
    let harness = harness::find(name).ok_or_else(|| {
        anyhow!(
            "unknown harness {name}: the harnesses are {}",
            harness::names().join(", ")
        )
    })?;
    let native = harness.mint_native()?.ok_or_else(|| {
        anyhow!(
            "{name} takes no session flag: read its id with `hugo mux agent get <agent>` after the start"
        )
    })?;
    println!("{native}");
    Ok(())
}

/// Answer a mux verb in talita's envelope, and exit with its code (ADR 0014,
/// ADR 0027 decision 2). The verbs are an agent's: one JSON object on stdout,
/// for an answer and for a refusal alike.
fn mux_command(args: &[String]) -> ! {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (command, answer) = mux_answer(&words);
    let (envelope, code) = envelope(command, answer);
    println!("{envelope}");
    std::process::exit(code);
}

/// The verb the words name, and what it answers. The words of a verb that
/// takes flags are read before a mux is chosen: a call that names no call is
/// refused as one, wherever it runs.
fn mux_answer(words: &[&str]) -> (&'static str, Result<Value, Refusal>) {
    match words {
        ["check"] => (
            "mux check",
            mux_of().and_then(|mux| mux_check(mux.as_ref())),
        ),
        ["tab", "open", rest @ ..] => (
            "mux tab open",
            TabOpen::read(rest)
                .and_then(|request| mux_of().and_then(|mux| mux_tab_open(mux.as_ref(), &request))),
        ),
        ["agent", "start", rest @ ..] => (
            "mux agent start",
            AgentStart::read(rest).and_then(|request| {
                mux_of().and_then(|mux| mux_agent_start(mux.as_ref(), &request))
            }),
        ),
        ["agent", "list"] => (
            "mux agent list",
            mux_of().and_then(|mux| mux_agent_list(mux.as_ref())),
        ),
        ["agent", "get", name] => (
            "mux agent get",
            mux_of().and_then(|mux| mux_agent_get(mux.as_ref(), name)),
        ),
        ["agent", "prompt", rest @ ..] => (
            "mux agent prompt",
            AgentPrompt::read(rest).and_then(|request| {
                mux_of().and_then(|mux| mux_agent_prompt(mux.as_ref(), &request))
            }),
        ),
        ["tab", "close", tab] => (
            "mux tab close",
            tab_id(tab).and_then(|tab| mux_of().and_then(|mux| mux_tab_close(mux.as_ref(), &tab))),
        ),
        _ => ("mux", Err(usage_refusal(words))),
    }
}

/// A refusal of a mux verb: its code, what went wrong, and the call that
/// unblocks it (ADR 0014).
#[derive(Debug)]
struct Refusal {
    code: &'static str,
    message: String,
    remedy: String,
}

/// The refusal for words that name no verb.
fn usage_refusal(words: &[&str]) -> Refusal {
    Refusal {
        code: "usage.invalid",
        message: format!(
            "hugo mux takes check, tab open, agent start, agent list, agent get <name>, agent prompt <name> <text> or tab close <tab>, not {words:?}\n{MUX_USAGE}"
        ),
        remedy: "hugo mux check, hugo mux tab open, hugo mux agent start, hugo mux agent list, hugo mux agent get <name>, hugo mux agent prompt <name> <text> or hugo mux tab close <tab>".to_string(),
    }
}

/// The refusal for words that name a verb and not its arguments: the verb's
/// own usage line says what it takes, and the help names every verb.
fn verb_usage(usage: &str, words: &[&str]) -> Refusal {
    Refusal {
        code: "usage.invalid",
        message: format!("{usage}, not {words:?}"),
        remedy: "hugo --help".to_string(),
    }
}

/// The refusal for a value the verb does not take.
fn invalid(message: String) -> Refusal {
    Refusal {
        code: "input.invalid",
        message,
        remedy: "hugo --help".to_string(),
    }
}

/// The text a flag or a name takes: a word that is not empty. An empty label,
/// folder, name or pane is not what the verb takes.
fn text(what: &str, value: &str) -> Result<String, Refusal> {
    if value.is_empty() {
        return Err(invalid(format!("{what} takes a value, not an empty one")));
    }
    Ok(value.to_string())
}

/// The `K=V` pair `--env` takes: the key is what stands before the first `=`,
/// and it is not empty. The value may be.
fn pair(value: &str) -> Result<(String, String), Refusal> {
    match value.split_once('=') {
        Some((key, rest)) if !key.is_empty() => Ok((key.to_string(), rest.to_string())),
        _ => Err(invalid(format!("--env takes K=V, not {value:?}"))),
    }
}

/// What `hugo mux tab open` was asked for: the tab's label, the folder it
/// opens in, and the environment its agent starts with.
#[derive(Debug)]
struct TabOpen {
    label: String,
    cwd: String,
    env: Vec<(String, String)>,
}

impl TabOpen {
    /// The tab the words after the verb ask for: `--label <l>` and `--cwd
    /// <dir>`, which it must have, and `--env K=V` for each pair. A flag given
    /// twice takes its last value.
    fn read(words: &[&str]) -> Result<Self, Refusal> {
        let mut label = None;
        let mut cwd = None;
        let mut env = Vec::new();
        let mut at = 0;
        while let Some(word) = words.get(at).copied() {
            let flag = match word {
                "--label" | "--cwd" | "--env" => word,
                _ => return Err(verb_usage(TAB_OPEN_USAGE, words)),
            };
            let Some(value) = words.get(at + 1).copied() else {
                return Err(verb_usage(TAB_OPEN_USAGE, words));
            };
            at += 2;
            match flag {
                "--label" => label = Some(text(flag, value)?),
                "--cwd" => cwd = Some(text(flag, value)?),
                _ => env.push(pair(value)?),
            }
        }
        Ok(Self {
            label: label.ok_or_else(|| verb_usage(TAB_OPEN_USAGE, words))?,
            cwd: cwd.ok_or_else(|| verb_usage(TAB_OPEN_USAGE, words))?,
            env,
        })
    }
}

/// What `hugo mux agent start` was asked for: the name the mux starts the
/// agent under, the harness it runs in, the pane it starts in, and the
/// arguments that start it in that harness.
#[derive(Debug)]
struct AgentStart {
    name: String,
    /// The harness as the caller named it.
    harness: &'static str,
    /// The agent kind the mux starts the harness as: herdr's own kind for it.
    kind: &'static str,
    pane: String,
    /// The harness's own agent the start is to land on (`--agent`), if given.
    agent: Option<String>,
    args: Vec<String>,
}

impl AgentStart {
    /// The agent the words after the verb ask for: the name, then `--harness
    /// <h> --pane <p>` and an optional `--agent <a>`, then `--` and the harness's own arguments, which are
    /// the mux's to pass on as they stand. Without `--` there are none.
    fn read(words: &[&str]) -> Result<Self, Refusal> {
        let Some((name, rest)) = words.split_first() else {
            return Err(verb_usage(AGENT_START_USAGE, words));
        };
        // The name is the first word: a flag there is a name that was not given.
        if name.starts_with('-') {
            return Err(verb_usage(AGENT_START_USAGE, words));
        }
        let mut harness = None;
        let mut pane = None;
        let mut agent = None;
        let mut args = Vec::new();
        let mut at = 0;
        while let Some(word) = rest.get(at).copied() {
            if word == "--" {
                args = rest[at + 1..].iter().map(|arg| arg.to_string()).collect();
                break;
            }
            let flag = match word {
                "--harness" | "--pane" | "--agent" => word,
                _ => return Err(verb_usage(AGENT_START_USAGE, words)),
            };
            let Some(value) = rest.get(at + 1).copied() else {
                return Err(verb_usage(AGENT_START_USAGE, words));
            };
            at += 2;
            match flag {
                "--harness" => harness = Some(text(flag, value)?),
                "--agent" => agent = Some(text(flag, value)?),
                _ => pane = Some(text(flag, value)?),
            }
        }
        let harness = harness.ok_or_else(|| verb_usage(AGENT_START_USAGE, words))?;
        let found = harness::find(&harness).ok_or_else(|| {
            invalid(format!(
                "unknown harness {harness}: the harnesses are {}",
                harness::names().join(", ")
            ))
        })?;
        Ok(Self {
            name: text("<name>", name)?,
            harness: found.name,
            kind: found.herdr_kind,
            pane: pane.ok_or_else(|| verb_usage(AGENT_START_USAGE, words))?,
            agent,
            args,
        })
    }
}

/// What `hugo mux agent prompt` was asked for: the agent to prompt, the text
/// to send it, the states that answer the call, and how long the verb waits
/// for one of them.
#[derive(Debug)]
struct AgentPrompt {
    name: String,
    text: String,
    /// The states `--until` names, in the order they were given.
    until: Vec<mux::AgentState>,
    /// How long the verb waits for a state `--until` names.
    timeout: Duration,
}

impl AgentPrompt {
    /// The prompt the words after the verb ask for: the name, then the text,
    /// then `--until working|blocked|idle` for each state that answers and
    /// `--timeout <ms>`, which it must have. A flag given twice takes its last
    /// value, except `--until`, which names a state each time.
    fn read(words: &[&str]) -> Result<Self, Refusal> {
        let Some((name, rest)) = words.split_first() else {
            return Err(verb_usage(AGENT_PROMPT_USAGE, words));
        };
        // The name is the first word: a flag there is a name that was not given.
        if name.starts_with('-') {
            return Err(verb_usage(AGENT_PROMPT_USAGE, words));
        }
        let Some((body, rest)) = rest.split_first() else {
            return Err(verb_usage(AGENT_PROMPT_USAGE, words));
        };
        // So is the text: a flag there is a text that was not given.
        if body.starts_with('-') {
            return Err(verb_usage(AGENT_PROMPT_USAGE, words));
        }
        let mut until = Vec::new();
        let mut timeout = None;
        let mut at = 0;
        while let Some(word) = rest.get(at).copied() {
            let flag = match word {
                "--until" | "--timeout" => word,
                _ => return Err(verb_usage(AGENT_PROMPT_USAGE, words)),
            };
            let Some(value) = rest.get(at + 1).copied() else {
                return Err(verb_usage(AGENT_PROMPT_USAGE, words));
            };
            at += 2;
            match flag {
                "--until" => until.push(until_state(value)?),
                _ => timeout = Some(milliseconds(value)?),
            }
        }
        if until.is_empty() {
            return Err(verb_usage(AGENT_PROMPT_USAGE, words));
        }
        Ok(Self {
            name: text("<name>", name)?,
            text: text("<text>", body)?,
            until,
            timeout: timeout.ok_or_else(|| verb_usage(AGENT_PROMPT_USAGE, words))?,
        })
    }
}

/// The state `--until` names: one the mux verbs name (ADR 0027 decision 2).
/// `idle` answers once the agent is seen idle after the send, so a prompt that
/// never makes the agent work — `/clear` — is confirmed rather than timed out.
/// `gone` is not a state to wait for: an agent that is gone reaches none.
fn until_state(value: &str) -> Result<mux::AgentState, Refusal> {
    match value {
        "working" => Ok(mux::AgentState::Working),
        "blocked" => Ok(mux::AgentState::Blocked),
        "idle" => Ok(mux::AgentState::Idle),
        _ => Err(invalid(format!(
            "--until takes working, blocked or idle, not {value:?}"
        ))),
    }
}

/// The milliseconds `--timeout` takes: a whole number, zero or more. Zero is
/// one look at the agent: the verb reads its state once and answers.
fn milliseconds(value: &str) -> Result<Duration, Refusal> {
    match value.parse::<u64>() {
        Ok(milliseconds) => Ok(Duration::from_millis(milliseconds)),
        Err(_) => Err(invalid(format!(
            "--timeout takes milliseconds, not {value:?}"
        ))),
    }
}

/// The envelope of an answer, and the exit code it stands for.
fn envelope(command: &str, answer: Result<Value, Refusal>) -> (Value, i32) {
    match answer {
        Ok(data) => (
            serde_json::json!({
                "ok": true,
                "command": command,
                "data": data,
                // A mux verb reads: it writes nothing under `coding-crew/`.
                "wrote": [],
                "journal": [],
            }),
            0,
        ),
        Err(refusal) => (
            serde_json::json!({
                "ok": false,
                "command": command,
                "error": {
                    "code": refusal.code,
                    "message": refusal.message,
                    "remedy": refusal.remedy,
                },
            }),
            exit_code(refusal.code),
        ),
    }
}

/// The exit code a refusal's class stands for (ADR 0014). A mux that does not
/// host the caller is not there to be found; a mux hugo has no backend for,
/// a name the mux already holds, a prompt the mux would not send and a prompt
/// no named state answered are refused by a rule; a mux that failed to answer
/// is internal.
fn exit_code(code: &str) -> i32 {
    match code {
        "usage.invalid" | "input.invalid" => 2,
        "agent.not_found" | "mux.absent" => 3,
        "mux.unsupported" | "agent.name_taken" | "agent.blocked" | "agent.busy"
        | "prompt.timeout" => 4,
        _ => 1,
    }
}

/// The mux the verbs talk to: the one `HUGO_MUX` names, or the one hosting
/// the caller — or why there is none.
fn mux_of() -> Result<Box<dyn Mux>, Refusal> {
    mux::selected().map_err(|unselected| match unselected {
        Unselected::Absent => Refusal {
            code: "mux.absent",
            message: "no mux hosts the caller, and HUGO_MUX names none".to_string(),
            remedy: "run the verbs from a tab hugo opened, or set HUGO_MUX=herdr".to_string(),
        },
        Unselected::Unsupported(kind) => Refusal {
            code: "mux.unsupported",
            message: format!("hugo has no {kind} backend yet"),
            remedy: "run the orchestrator from a herdr tab, so HUGO_MUX=herdr".to_string(),
        },
        Unselected::Unknown(kind) => Refusal {
            code: "input.invalid",
            message: format!(
                "HUGO_MUX names {kind}, which is not a mux: the muxes are herdr and rex"
            ),
            remedy: "set HUGO_MUX=herdr".to_string(),
        },
        Unselected::Ambiguous => Refusal {
            code: "input.invalid",
            message: "herdr and rex both host the caller, and HUGO_MUX names neither".to_string(),
            remedy: "set HUGO_MUX to the mux the run uses".to_string(),
        },
    })
}

/// `hugo mux check`: the mux, whether it hosts the caller, and the pane and
/// tab it runs in. The tab is the one `tab close` takes, and null when the
/// mux cannot say which tab holds the caller's pane.
fn mux_check(mux: &dyn Mux) -> Result<Value, Refusal> {
    Ok(serde_json::json!({
        "mux": mux.name(),
        "hosted": mux.hosted(),
        "pane": mux.pane(),
        "tab": mux.tab(),
    }))
}

/// `hugo mux tab open --label <l> --cwd <dir> [--env K=V]…`: the tab and its
/// pane. A mux that opened the tab and then failed leaves it open: the refusal
/// names the tab, and the call that closes it.
fn mux_tab_open(mux: &dyn Mux, request: &TabOpen) -> Result<Value, Refusal> {
    let tab = mux
        .tab_open(&request.label, Path::new(&request.cwd), &request.env)
        .map_err(|failure| match failure.tab {
            Some(tab) => Refusal {
                code: "internal",
                message: format!("tab {tab} is open: {:#}", failure.error),
                remedy: format!("hugo mux tab close {tab}"),
            },
            None => mux_failed(failure.error),
        })?;
    Ok(serde_json::json!({"tab": tab.tab, "pane": tab.pane}))
}

/// `hugo mux agent start <name> --harness <h> --pane <p> [--agent <a>] -- <args>`: the agent
/// started in its pane, under a name the mux does not hold. A mux that cannot
/// say whether the name is taken is not asked to start a second agent by it.
fn mux_agent_start(mux: &dyn Mux, request: &AgentStart) -> Result<Value, Refusal> {
    if mux.agent_named(&request.name).map_err(mux_failed)? {
        return Err(Refusal {
            code: "agent.name_taken",
            message: format!("{} already names an agent {}", mux.name(), request.name),
            remedy: format!("hugo mux agent get {}", request.name),
        });
    }
    mux.agent_start_as(
        &request.name,
        request.kind,
        &request.pane,
        &request.args,
        request.agent.as_deref(),
    )
    .map_err(mux_failed)?;
    Ok(serde_json::json!({
        "name": request.name,
        "pane": request.pane,
        "harness": request.harness,
    }))
}

/// `hugo mux agent list`: every agent the mux names, in its own order.
fn mux_agent_list(mux: &dyn Mux) -> Result<Value, Refusal> {
    let agents = mux.agent_list().map_err(mux_failed)?;
    Ok(serde_json::json!({"agents": agents.iter().map(agent_json).collect::<Vec<Value>>()}))
}

/// `hugo mux agent get <name>`: the agent the mux names, or `agent.not_found`
/// when it knows no such agent.
fn mux_agent_get(mux: &dyn Mux, name: &str) -> Result<Value, Refusal> {
    let agent = mux.agent_get(name).map_err(mux_failed)?;
    if !agent.known() {
        return Err(Refusal {
            code: "agent.not_found",
            message: format!("{} names no agent {name}", mux.name()),
            remedy: "hugo mux agent list".to_string(),
        });
    }
    Ok(serde_json::json!({"agent": agent_json(&agent)}))
}

/// `hugo mux agent prompt <name> <text> --until working|blocked|idle --timeout
/// <ms>`: the prompt sent, and the state the agent reached.
///
/// The rules are the ones hugo's own orchestrator prompt follows
/// (`launch.rs`): a prompt the mux rejected before it sent input never reached
/// the agent, and is not sent again (`agent.blocked`); a prompt the mux would
/// not send because the agent is already working is `agent.busy`, and nothing
/// is sent either; a prompt the mux typed into the pane and could not submit
/// stands there, so it is not sent again either (`internal`, the mux's own
/// words naming the text typed); a prompt the mux did not take leaves the
/// agent idle, and goes once more while the verb's budget lasts — a first wait
/// that spent all of it leaves no time to watch a resend in, so the answer is
/// `prompt.timeout`, not a second submission; and the verb answers once the
/// agent is seen in a state `--until` names. A call that names `idle` answers
/// once the agent is seen idle after the send — a prompt that never makes the
/// agent work, `/clear`, is confirmed instead of timing out — so such a prompt
/// is never sent again, and an agent left idle by a prompt the mux did not take
/// is not an answer. The mux's own call waits with those states and no longer
/// than the verb's budget, so `--timeout` bounds the whole call, not only the
/// reading after it. A prompt the mux took was seen in a named state while the
/// mux watched: it answers even when the agent has left the state since, and is
/// never `prompt.timeout` — the caller would only send the work twice. No named
/// state within the timeout is `prompt.timeout`; an agent the mux does not know
/// is `agent.not_found`, as it is for `agent get`.
fn mux_agent_prompt(mux: &dyn Mux, request: &AgentPrompt) -> Result<Value, Refusal> {
    let deadline = Instant::now() + request.timeout;
    // A call that names idle is waiting for the agent to be seen idle once the
    // prompt went in: a prompt that never makes the agent work is confirmed,
    // and sending it again would run it twice.
    let waits_idle = request.until.contains(&mux::AgentState::Idle);
    let mut resent = false;
    loop {
        // The mux's call waits with the verb's own budget: a first send takes
        // all of it, a resend what is left.
        let wait = if resent {
            deadline.saturating_duration_since(Instant::now())
        } else {
            request.timeout
        };
        let answer = mux.agent_prompt(&request.name, &request.text, &request.until, wait);
        if let PromptAnswer::Busy { error } = answer {
            return Err(Refusal {
                code: "agent.busy",
                message: format!(
                    "{} refused the prompt to {}: {error:#}",
                    mux.name(),
                    request.name
                ),
                remedy: format!("hugo mux agent get {}", request.name),
            });
        }
        if let PromptAnswer::Refused {
            rejected: true,
            error,
        } = answer
        {
            return Err(Refusal {
                code: "agent.blocked",
                message: format!(
                    "{} rejected the prompt to {} before it sent input: {error:#}",
                    mux.name(),
                    request.name
                ),
                remedy: format!("hugo mux agent get {}", request.name),
            });
        }
        // The mux typed the text into the pane and could not submit it: it
        // stands there, so the prompt is not sent again — that would leave it
        // in the pane twice — and the verb does not wait for a state the pane
        // will not reach. The mux's own words name the text typed.
        if let PromptAnswer::Typed { error } = answer {
            return Err(mux_failed(error));
        }
        let refused = matches!(answer, PromptAnswer::Refused { .. });
        loop {
            let agent = mux.agent_get(&request.name).map_err(mux_failed)?;
            if !agent.known() {
                return Err(Refusal {
                    code: "agent.not_found",
                    message: format!("{} names no agent {}", mux.name(), request.name),
                    remedy: "hugo mux agent list".to_string(),
                });
            }
            if let Some(state) = agent.state
                && request.until.contains(&state)
                // Idle answers only for a prompt the mux took: the mux counts
                // idle once the text and enter went in, and an agent left idle
                // by a prompt the mux did not take says nothing about it.
                && (state != mux::AgentState::Idle || !refused)
            {
                return Ok(serde_json::json!({
                    "name": agent.name,
                    "state": state.as_str(),
                }));
            }
            // The mux saw the agent in a state `--until` names while it
            // watched: the prompt was delivered and ran. The agent may have
            // left the state already, and the read says nothing the mux did
            // not see — answering `prompt.timeout` would send the work twice.
            // The mux says it saw one of the named states, not which: of
            // them, the first stands for the one it saw.
            if !refused {
                return Ok(serde_json::json!({
                    "name": agent.name,
                    "state": request.until[0].as_str(),
                }));
            }
            // An agent that is gone reaches no named state: it is not waited
            // for. Neither is a resend past the deadline: a prompt submitted
            // again with no time left to see it taken would go twice and
            // never be watched.
            if agent.state == Some(mux::AgentState::Gone) || Instant::now() >= deadline {
                return Err(prompt_timeout(request, &agent));
            }
            // A prompt the mux did not take left the agent idle, and the
            // deadline leaves time to watch another: it goes once more.
            // Sending again while the agent is not idle would queue the
            // prompt twice, and a call that names idle is waiting for exactly
            // that idle: it is never sent again.
            if refused && !resent && !waits_idle && agent.state == Some(mux::AgentState::Idle) {
                resent = true;
                break;
            }
            std::thread::sleep(PROMPT_POLL);
        }
    }
}

/// The refusal for a prompt no state `--until` names answered: what the verb
/// waited for, how long, and the state the agent was last seen in.
fn prompt_timeout(request: &AgentPrompt, agent: &Agent) -> Refusal {
    let named: Vec<&str> = request.until.iter().map(|state| state.as_str()).collect();
    let seen = agent
        .state
        .map_or("in no state hugo knows", |state| state.as_str());
    Refusal {
        code: "prompt.timeout",
        message: format!(
            "{} reached none of {} within {} ms: it is {seen}",
            request.name,
            named.join(", "),
            request.timeout.as_millis()
        ),
        remedy: format!("hugo mux agent get {}", request.name),
    }
}

/// `hugo mux tab close <tab>`: the tab, closed. A tab id that reads as a flag
/// is refused before the mux is called: the mux takes the id as its own
/// argument, so it would read the flag instead of closing a tab.
fn mux_tab_close(mux: &dyn Mux, tab: &str) -> Result<Value, Refusal> {
    let tab = tab_id(tab)?;
    mux.tab_close(&tab).map_err(mux_failed)?;
    Ok(serde_json::json!({"tab": tab, "closed": true}))
}

/// The tab id `tab close` takes: a word that is not empty and does not read as
/// a flag.
fn tab_id(value: &str) -> Result<String, Refusal> {
    if value.starts_with('-') {
        return Err(verb_usage(TAB_CLOSE_USAGE, &["tab", "close", value]));
    }
    text("<tab>", value)
}

/// The refusal for a mux call that failed: the mux's own words stand, and the
/// check says whether it hosts the caller.
fn mux_failed(error: anyhow::Error) -> Refusal {
    Refusal {
        code: "internal",
        message: format!("{error:#}"),
        remedy: "hugo mux check".to_string(),
    }
}

/// An agent as the envelope names it: the state and the native id are the
/// mux's, and null when it says nothing of them.
fn agent_json(agent: &Agent) -> Value {
    serde_json::json!({
        "name": agent.name.clone(),
        "pane": agent.pane.clone(),
        "state": agent.state.map(|state| state.as_str()),
        "native": agent.native.clone(),
    })
}

/// The flags of the command line.
fn parse_args(args: impl Iterator<Item = String>) -> Result<Options> {
    let mut args = args.peekable();
    let mut theme: Option<String> = None;
    let mut icons: Option<String> = None;
    let mut render = false;
    let mut plain = false;
    let mut width = DEFAULT_WIDTH;
    let mut height = DEFAULT_HEIGHT;
    let mut native_id = false;
    let mut native_harness: Option<String> = None;
    let mut audit = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("hugo {} ({BUILD_COMMIT})", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--theme" => {
                let Some(name) = args.next() else {
                    bail!("--theme needs a name\n{USAGE}");
                };
                theme = Some(name);
            }
            other if other.starts_with("--theme=") => {
                theme = Some(other["--theme=".len()..].to_string());
            }
            "--icons" => {
                let Some(name) = args.next() else {
                    bail!("--icons needs a name\n{USAGE}");
                };
                icons = Some(name);
            }
            other if other.starts_with("--icons=") => {
                icons = Some(other["--icons=".len()..].to_string());
            }
            "--render" => render = true,
            "--plain" => plain = true,
            "--audit" => audit = true,
            "--width" => {
                let Some(value) = args.next() else {
                    bail!("--width needs a number\n{USAGE}");
                };
                width = dimension("--width", &value)?;
            }
            other if other.starts_with("--width=") => {
                width = dimension("--width", &other["--width=".len()..])?;
            }
            "--height" => {
                let Some(value) = args.next() else {
                    bail!("--height needs a number\n{USAGE}");
                };
                height = dimension("--height", &value)?;
            }
            other if other.starts_with("--height=") => {
                height = dimension("--height", &other["--height=".len()..])?;
            }
            // The harness's own session id: minted, printed, and exited.
            "--native-id" => native_id = true,
            "--harness" => {
                let Some(name) = args.next() else {
                    bail!("--harness needs a name\n{USAGE}");
                };
                native_harness = Some(name);
            }
            other if other.starts_with("--harness=") => {
                native_harness = Some(other["--harness=".len()..].to_string());
            }
            other if other.starts_with('-') => bail!("unknown option {other}\n{USAGE}"),
            other => {
                bail!("hugo takes no folder: it reads the runtime, not the work\n{other}\n{USAGE}")
            }
        }
    }
    // The two flags are one mode: one without the other would ask for a
    // render that is not plain, or a plain text that is not a render.
    if render != plain {
        bail!("--render and --plain go together\n{USAGE}");
    }
    let native_id = match (native_id, native_harness) {
        (true, Some(harness)) => Some(harness),
        (true, None) => bail!("--native-id needs --harness\n{USAGE}"),
        (false, Some(_)) => bail!("--harness is for --native-id\n{USAGE}"),
        (false, None) => None,
    };
    // An id is text for an agent: it is not a render.
    if native_id.is_some() && render {
        bail!("--native-id prints an id and does not render\n{USAGE}");
    }
    let icons = IconSet::resolve(icons.as_deref(), None)
        .map_err(|error| anyhow::anyhow!("{error}\n{USAGE}"))?;
    Ok(Options {
        theme,
        icons,
        render,
        width,
        height,
        native_id,
        audit,
    })
}

/// A positive dimension of a plain render, up to `MAX_DIMENSION`.
fn dimension(flag: &str, value: &str) -> Result<u16> {
    match value.parse::<u16>() {
        Ok(number) if number > 0 && number <= MAX_DIMENSION => Ok(number),
        _ => bail!("{flag} needs a positive number up to {MAX_DIMENSION}, not {value}\n{USAGE}"),
    }
}

/// The window loop. The runtime is read again on every redraw, and every
/// redraw happens at least once a tick, so the screen keeps up without a key.
fn run(terminal: &mut Terminal<CrosstermBackend<Stdout>>, mut app: App) -> Result<()> {
    let mut located = locate_runtime();
    app.project = located.label(std::env::current_dir().ok().as_deref());
    app.root = located.root();
    // The crew's command harnesses' catalogues are read beside the window at
    // launch: a model that takes no level is no false effort gap (C-F8).
    app.read_levels();
    // The frame counter drives the spinner: every redraw is the next frame.
    let mut tick: usize = 0;
    let mut talita = Talita::new(tasks::TALITA);
    loop {
        // A project created after hugo opened is found while hugo has none:
        // the tick and every key give the search another look.
        if look_again(&mut located) {
            app.project = located.label(std::env::current_dir().ok().as_deref());
            app.root = located.root();
        }
        // One clock read per frame, as in raul: the crews' holds and every
        // key that answers the draw see the instant the screen was measured
        // at. No other module under `src/` reads a clock.
        let now = coding_crew_core::now_rfc3339();
        let runtime = read_flow(&located, &mut talita, &now);
        app.offer = talita.offer();
        app.titles = located
            .root()
            .map(|root| talita.titles(&root))
            .unwrap_or_default();
        app.waits = located
            .root()
            .map(|root| talita.waits(&root))
            .unwrap_or_default();
        (app.batches, app.batch_error) = batches_of(&located, &mut talita);
        if app.audit_open() {
            let runs = located.root().map_or_else(
                || Err("no project is found".to_string()),
                |root| talita.runs(&root),
            );
            app.set_audit_runs(runs);
        }
        terminal.draw(|frame| app.draw(frame, &runtime, &now, tick))?;
        tick = tick.wrapping_add(1);
        // The catalogue is a harness's, so it is read beside the window: while
        // a read is in flight the loop polls for the answer as well as for a
        // key, so a slow tool never leaves raw mode without a reader. The
        // orchestrator's start is herdr's, and it is polled the same way.
        if app.catalog_pending() && app.poll_choice() {
            continue;
        }
        // The crew's catalogues are read beside the window too.
        if app.levels_pending() && app.poll_levels() {
            continue;
        }
        if app.start_pending() && app.poll_start() {
            // A quit asked for during the start waits for it: the start has
            // answered, so nothing is left named and unprompted.
            if app.quit_due() {
                return Ok(());
            }
            continue;
        }
        // A session opened from the audit is the mux's, and it is polled the
        // same way.
        if app.resume_pending() && app.poll_resume() {
            continue;
        }
        // The runs the audit draws are read beside the window, and polled the
        // same way.
        if talita.poll_runs() {
            continue;
        }
        // A wait that ends with no event redraws: the record is read again.
        let busy = app.catalog_pending()
            || app.levels_pending()
            || app.start_pending()
            || app.resume_pending()
            || talita.runs_pending();
        let deadline = Instant::now() + next_wait(busy, someone_works(&runtime));
        // The wait ends at the tick or at an event that changes the screen. An
        // event that changes nothing, as a pointer moving over the window does,
        // is read and the wait goes on to the same tick.
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || !event::poll(left)? {
                break;
            }
            // The event that woke the loop and every event queued behind it are
            // answered before the next draw: a burst of wheel notches costs one
            // redraw, not one per notch.
            let mut events = vec![event::read()?];
            while event::poll(Duration::ZERO)? {
                events.push(event::read()?);
            }
            let mut changed = false;
            for event in events {
                match event {
                    Event::Key(key) if key.kind == KeyEventKind::Press => {
                        if app.on_key(key) == Action::Quit {
                            return Ok(());
                        }
                        changed = true;
                    }
                    Event::Mouse(mouse) => {
                        changed |= app.on_mouse(mouse) != Action::Idle;
                    }
                    Event::Key(_) => {}
                    // A resize, focus change or paste: the screen is drawn again.
                    _ => changed = true,
                }
            }
            if changed {
                break;
            }
        }
    }
}

/// Print the screen as text and exit.
///
/// No terminal is set up: the screen is drawn into a `TestBackend` buffer,
/// which is converted to plain UTF-8 instead of being painted on a terminal.
/// The contract is raul's, so hugo's screens can be pinned the same way.
///
/// A render draws at a fixed instant, not the wall clock: a pinned screen
/// must be the same bytes on every run.
fn render_plain(options: Options, mut app: App) -> Result<()> {
    let located = locate_runtime();
    app.project = located.label(std::env::current_dir().ok().as_deref());
    let mut talita = Talita::new(tasks::TALITA);
    let runtime = read_flow(&located, &mut talita, RENDER_NOW);
    app.titles = located
        .root()
        .map(|root| talita.titles(&root))
        .unwrap_or_default();
    app.waits = located
        .root()
        .map(|root| talita.waits(&root))
        .unwrap_or_default();
    (app.batches, app.batch_error) = batches_of(&located, &mut talita);
    if app.audit_open() {
        let runs = located.root().map_or_else(
            || Err("no project is found".to_string()),
            |root| talita.runs_now(&root),
        );
        app.set_audit_runs(runs);
    }
    let mut terminal = Terminal::new(TestBackend::new(options.width, options.height))?;
    // A render is the first frame of the spinner, so a pinned screen is the
    // same bytes on every run.
    terminal.draw(|frame| app.draw(frame, &runtime, RENDER_NOW, 0))?;
    let text = plain_text(terminal.backend().buffer());
    let mut stdout = std::io::stdout();
    stdout.write_all(text.as_bytes())?;
    stdout.flush()?;
    Ok(())
}

/// Where the runtime record was looked for.
enum Located {
    /// The record's path, in the nearest project.
    Found(PathBuf),
    /// There is no project: no record to read, not a broken one.
    Absent,
    /// The project could not be determined: that is not the empty state.
    Unreadable(ReadError),
}

impl Located {
    /// The project's root: the folder that holds the record's `coding-crew/`
    /// folder, when a record is found.
    fn root(&self) -> Option<PathBuf> {
        let Located::Found(runtime) = self else {
            return None;
        };
        Some(runtime.parent()?.parent()?.to_path_buf())
    }

    /// The project's folder as the title line names it, when one is found.
    ///
    /// The folder is named as raul names its folder: relative to the working
    /// directory, so a screen does not carry the machine's own paths. The
    /// working directory itself is named by its folder's name, a folder
    /// below it as `./folder`, and anything else by its whole path.
    fn label(&self, cwd: Option<&Path>) -> Option<String> {
        let project = self.root()?;
        let relative = cwd.and_then(|cwd| project.strip_prefix(cwd).ok());
        Some(match relative {
            Some(rest) if rest.as_os_str().is_empty() => {
                project.file_name()?.to_string_lossy().into_owned()
            }
            Some(rest) => format!("./{}", rest.display()),
            None => project.display().to_string(),
        })
    }
}

/// The nearest project's runtime record, discovered from the current
/// directory.
///
/// The project boundary is the store's: the nearest `coding-crew/` folder is
/// the project, and the record sits in it beside the journal. The work folder
/// may be absent; the record is still the project's. `Absent` when there is
/// no project. A discovery failure is not the empty state: it names the
/// record and the error. The record itself may not exist yet: [`read_runtime`]
/// says so, and the loop reads it again on every redraw.
fn locate_runtime() -> Located {
    let current = match std::env::current_dir() {
        Ok(current) => current,
        Err(error) => {
            return Located::Unreadable(ReadError {
                file: RUNTIME_FILE.to_string(),
                error: error.to_string(),
            });
        }
    };
    locate_runtime_at(&current)
}

/// The nearest project's runtime record, discovered from `current`. The
/// loop looks again here while no project is found, so a project created
/// after hugo opened is found later.
fn locate_runtime_at(current: &Path) -> Located {
    match Store::discover(current) {
        Ok(store) => Located::Found(store.runtime_path()),
        Err(StoreError::NoDataFolder | StoreError::NoWorkFolder(_)) => Located::Absent,
        Err(error) => Located::Unreadable(ReadError {
            file: RUNTIME_FILE.to_string(),
            error: error.to_string(),
        }),
    }
}

/// Look for the project again while it is absent: one created after hugo
/// opened is found on the tick, or on `r`. Returns whether it looked: a
/// project already found is not looked for twice.
fn look_again(located: &mut Located) -> bool {
    look_again_with(located, locate_runtime)
}

fn look_again_with(located: &mut Located, look: impl FnOnce() -> Located) -> bool {
    if !matches!(located, Located::Absent) {
        return false;
    }
    *located = look();
    true
}

/// Read the record, when there is one.
///
/// An absent record is the empty state. A record that cannot be read — a
/// file that does not parse, a role the model does not know, a stamp that is
/// missing — is not absent: it names the file and the error, as raul names a
/// file it cannot read. The flow's writer owns the file's shape.
fn read_runtime(located: &Located) -> RuntimeRead {
    let path = match located {
        Located::Found(path) => path,
        Located::Absent => return RuntimeRead::Absent,
        Located::Unreadable(error) => return RuntimeRead::Unreadable(error.clone()),
    };
    let file = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(RUNTIME_FILE)
        .to_string();
    match Runtime::read(path) {
        Ok(runtime) => RuntimeRead::Record(runtime),
        Err(RuntimeError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            RuntimeRead::Absent
        }
        Err(error) => RuntimeRead::Unreadable(ReadError {
            file,
            error: error.to_string(),
        }),
    }
}

/// talita, as the window asks it, with its last answers and when they came.
struct Talita {
    program: String,
    /// talita's last `task list`: the queue and the titles are read from it.
    list: Option<(Instant, Result<Value, String>)>,
    /// The ids of talita's last queue, in its order; none when it has not
    /// answered one.
    offer: Vec<String>,
    /// talita's last `batch list`, asked beside the task list.
    batches: Option<(Instant, Result<Value, String>)>,
    /// The runs talita's last `journal show` named, asked while the audit is
    /// open.
    journal: Option<(Instant, Result<Vec<audit::Run>, String>)>,
    /// The read of the runs in flight: it runs beside the window, so no key
    /// waits on talita.
    reading: Option<std::thread::JoinHandle<audit::Answer>>,
    /// The task records the runs were placed by, kept once they are read.
    records: audit::Records,
    /// The folder the records were read for: a record read for another
    /// project is no record here.
    read_root: Option<PathBuf>,
    stale: Option<(Instant, Option<bool>)>,
}

impl Talita {
    fn new(program: &str) -> Self {
        Self {
            program: program.to_string(),
            list: None,
            offer: Vec::new(),
            batches: None,
            journal: None,
            reading: None,
            records: audit::Records::default(),
            read_root: None,
            stale: None,
        }
    }

    /// talita's batch list, asked again once the last answer is old. A
    /// refusal is talita's words, for the note row.
    fn batch_list(&mut self, root: &Path) -> Result<Value, String> {
        match &self.batches {
            Some((at, answer)) if at.elapsed() < TALITA_EVERY => answer.clone(),
            _ => {
                let answer = tasks::batch_list(&self.program, root);
                self.batches = Some((Instant::now(), answer.clone()));
                answer
            }
        }
    }

    /// talita's open batches, the queue's.
    fn batches(&mut self, root: &Path) -> Result<Vec<tasks::BatchRow>, String> {
        self.batch_list(root).map(|data| tasks::open_batches(&data))
    }

    /// talita's task list, asked again once the last answer is old.
    fn list(&mut self, root: &Path) -> Result<Value, String> {
        match &self.list {
            Some((at, answer)) if at.elapsed() < TALITA_EVERY => answer.clone(),
            _ => {
                let answer = tasks::list(&self.program, root);
                self.list = Some((Instant::now(), answer.clone()));
                answer
            }
        }
    }

    /// The runs talita's journal names, asked again once the last answer is
    /// old. The read runs beside the window, so no key waits on talita: the
    /// last answer stands until the new one arrives.
    ///
    /// A refusal is talita's words, for the audit's pane.
    fn runs(&mut self, root: &Path) -> Result<Vec<audit::Run>, String> {
        self.ask_runs(root);
        self.answered_runs()
    }

    /// The runs talita's journal names, waited for: a render draws one frame,
    /// so it waits for the read.
    fn runs_now(&mut self, root: &Path) -> Result<Vec<audit::Run>, String> {
        self.ask_runs(root);
        if let Some(reading) = self.reading.take() {
            self.take_runs(reading);
        }
        self.answered_runs()
    }

    /// The runs the window draws: the last answer, or the refusal that names
    /// the read still in flight.
    fn answered_runs(&self) -> Result<Vec<audit::Run>, String> {
        match &self.journal {
            Some((_, answer)) => answer.clone(),
            None => Err(format!("{}: the read is in flight", audit::JOURNAL_CALL)),
        }
    }

    /// Ask talita for the runs, beside the window, when the last answer is
    /// old and no read is in flight.
    fn ask_runs(&mut self, root: &Path) {
        if self.reading.is_some() {
            return;
        }
        if self
            .journal
            .as_ref()
            .is_some_and(|(at, _)| at.elapsed() < TALITA_EVERY)
        {
            return;
        }
        if self.read_root.as_deref() != Some(root) {
            // A record read for another project is no record here.
            self.records = audit::Records::default();
            self.read_root = Some(root.to_path_buf());
        }
        let program = self.program.clone();
        let root = root.to_path_buf();
        // The records travel with the read and come back with it: they are
        // kept once read, so a refresh asks talita for the journal alone.
        let mut records = std::mem::take(&mut self.records);
        self.reading = Some(std::thread::spawn(move || {
            let runs = audit::read(&program, &root, &mut records);
            audit::Answer { runs, records }
        }));
    }

    /// Whether the runs are being read.
    fn runs_pending(&self) -> bool {
        self.reading.is_some()
    }

    /// Take the runs when the read has finished, without waiting on it.
    /// Returns whether the read finished, so the caller can draw at once.
    fn poll_runs(&mut self) -> bool {
        let Some(reading) = self.reading.as_ref() else {
            return false;
        };
        if !reading.is_finished() {
            return false;
        }
        let reading = self.reading.take().expect("the read in flight");
        self.take_runs(reading);
        true
    }

    /// Keep the answer of a read that is done: the runs it named, and the
    /// task records it read to place them.
    fn take_runs(&mut self, reading: std::thread::JoinHandle<audit::Answer>) {
        let answer = reading.join().unwrap_or_else(|_| audit::Answer::stopped());
        self.records = answer.records;
        self.journal = Some((Instant::now(), answer.runs));
    }

    /// talita's queue, from the list: the resumable in-flight tasks first,
    /// then the approved, claimable ones, and the state of every task the
    /// same list names.
    fn queue(
        &mut self,
        root: &Path,
        now: &str,
    ) -> Result<
        (
            Vec<coding_crew_core::QueueItem>,
            HashMap<String, tasks::TaskState>,
        ),
        String,
    > {
        let data = self.list(root)?;
        // A batch list talita refuses leaves the batches out; the tasks are
        // still queued.
        let batches = self.batches(root).unwrap_or_default();
        let queue = tasks::queue(&data, &batches, now);
        self.offer = match &queue {
            Ok(queue) => queue.iter().map(|item| item.id.clone()).collect(),
            Err(_) => Vec::new(),
        };
        queue.map(|queue| (queue, tasks::states(&data)))
    }

    /// The titles talita's list names, by task id: the queue's labels. None
    /// when talita cannot list the tasks.
    fn titles(&mut self, root: &Path) -> HashMap<String, String> {
        self.list(root)
            .map(|data| tasks::titles(&data))
            .unwrap_or_default()
    }

    /// Each task's unmet dependencies talita's list names, by task id. None
    /// when talita cannot list the tasks.
    fn waits(&mut self, root: &Path) -> HashMap<String, Vec<String>> {
        self.list(root)
            .map(|data| tasks::waits_on(&data))
            .unwrap_or_default()
    }

    /// Whether talita calls the record stale, asked again once the last
    /// answer is old.
    fn stale(&mut self, root: &Path) -> bool {
        if self
            .stale
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= TALITA_EVERY)
        {
            self.stale = Some((Instant::now(), tasks::stale(&self.program, root)));
        }
        self.stale.and_then(|(_, stale)| stale).unwrap_or(false)
    }

    /// The ids of talita's last offer, in its order.
    fn offer(&self) -> Vec<String> {
        self.offer.clone()
    }
}

/// What the main pane draws. A live run is its record: the stamp runs and
/// talita does not call the record stale. With no live run and no record the
/// queue is talita's: the resumable in-flight tasks first, then the approved,
/// claimable ones. A stopped or stale record keeps its stack, crew and stamp,
/// with talita's offer after it; no record and no task to queue is the empty
/// state. A talita that cannot answer is named, and nothing is queued.
fn read_flow(located: &Located, talita: &mut Talita, now: &str) -> RuntimeRead {
    let read = read_runtime(located);
    let Some(root) = located.root() else {
        return read;
    };
    let failed = |error| {
        RuntimeRead::Talita(ReadError {
            file: tasks::LIST_CALL.to_string(),
            error,
        })
    };
    match read {
        RuntimeRead::Record(record) if record.stamp.runs && !talita.stale(&root) => {
            RuntimeRead::Record(record)
        }
        RuntimeRead::Record(record) => match talita.queue(&root, now) {
            Ok((offer, states)) => RuntimeRead::Record(with_talitas_offer(record, offer, &states)),
            Err(error) => failed(error),
        },
        RuntimeRead::Absent => match talita.queue(&root, now) {
            Ok((queue, _)) if queue.is_empty() => RuntimeRead::Absent,
            Ok((queue, _)) => RuntimeRead::Record(tasks::queue_record(queue)),
            Err(error) => failed(error),
        },
        unreadable => unreadable,
    }
}

/// The batches talita lists, done ones too, by id, and its refusal when it
/// gives none, in the note row's words.
fn batches_of(
    located: &Located,
    talita: &mut Talita,
) -> (HashMap<String, tasks::BatchRow>, Option<String>) {
    let Some(root) = located.root() else {
        return (HashMap::new(), None);
    };
    match talita.batch_list(&root) {
        Ok(data) => (tasks::batches_by_id(&data), None),
        Err(error) => (
            HashMap::new(),
            Some(format!("{}: {}", tasks::BATCH_CALL, bounded_reason(&error))),
        ),
    }
}

/// A record that does not run, with talita's offer for the next run after its
/// stack.
///
/// The run's tasks stay in their order until a new run starts. Each of them
/// takes its status and its overlays from talita's list: a task finished or
/// blocked since the run stopped reads its own state, and a task talita no
/// longer lists keeps the status the record saved. A task talita offers takes
/// its row's place with talita's item; a row talita does not offer is not
/// claimable, so a run that is over picks exactly talita's offer. The offer's
/// other tasks follow the stack. The crew stays, and its stamp; the holds do
/// not. A run that is over holds nothing, and a dead run's hold must not hide
/// a task talita offers the next run.
fn with_talitas_offer(
    mut record: Runtime,
    offer: Vec<coding_crew_core::QueueItem>,
    states: &HashMap<String, tasks::TaskState>,
) -> Runtime {
    for member in &mut record.crew {
        member.holds = None;
    }
    for row in &mut record.queue {
        row.claimable = false;
    }
    // The stack's rows take their state from the same list the offer came
    // from: a row talita lists is refreshed from it, and a row it does not
    // list keeps what the record saved.
    for row in &mut record.queue {
        if let Some(state) = states.get(&row.id) {
            row.status = state.status;
            row.overlays = state.overlays.clone();
        }
    }
    for item in offer {
        // A batch talita offers takes the place of its first row in the
        // stack, and its other rows go: the batch is one row.
        if let Some(first) = record
            .queue
            .iter()
            .position(|known| known.batch() == Some(item.id.as_str()))
        {
            record.queue[first] = item.clone();
            let mut at = 0;
            record.queue.retain(|known| {
                at += 1;
                at - 1 == first || known.batch() != Some(item.id.as_str())
            });
            continue;
        }
        match record.queue.iter_mut().find(|known| known.id == item.id) {
            Some(row) => *row = item,
            None => record.queue.push(item),
        }
    }
    if record.stamp.runs {
        record.stamp = coding_crew_core::Stamp {
            runs: false,
            why: Some(tasks::STALE.to_string()),
        };
    }
    record
}

/// The configuration home's path, for the tests that hand hugo a home.
#[cfg(test)]
fn config_home() -> Option<std::path::PathBuf> {
    config::user_home().map(|home| config::home_at(&home))
}

#[cfg(test)]
mod tests {
    use super::*;
    use coding_crew_core::Role;
    use coding_crew_core::runtime::{AgentState, CrewMember};
    use std::collections::VecDeque;
    use std::sync::Mutex;

    #[test]
    fn talita_names_each_task_title_from_its_list() {
        let reply = r#"{"ok":true,"data":{"tasks":[
            {"id":"TSK01","title":"first","status":"approved","claimable":true}]}}"#;
        let (dir, program) = tasks::tests::fake("titles-talita", reply, 0);
        let mut talita = Talita::new(&program);
        let titles = talita.titles(dir.path());
        assert_eq!(titles.get("TSK01").map(String::as_str), Some("first"));
    }

    #[test]
    fn the_audit_runs_are_read_beside_the_window() {
        // A talita whose task record is slow: the window asks for the runs
        // and answers at once, and the runs arrive when the read is done.
        let (_scratch, dir) = scratch("audit-read");
        let script = dir.join("talita");
        tasks::tests::write_script(
            &script,
            "#!/bin/sh\n\
             here=$(dirname \"$0\")\n\
             if [ \"$3 $4\" = \"journal show\" ]; then cat \"$here/journal-show.json\"; exit 0; fi\n\
             if [ \"$3 $4\" = \"task show\" ]; then sleep 1; cat \"$here/task-show-TSK04.json\"; exit 0; fi\n\
             echo '{\"ok\":false,\"error\":{\"message\":\"the fake has no\"}}'\n\
             exit 3\n",
        );
        std::fs::write(dir.join("journal-show.json"), fake_talita::ACTING_JOURNAL)
            .expect("the journal");
        std::fs::write(dir.join("task-show-TSK04.json"), fake_talita::ACTING_TASK)
            .expect("the task");
        let mut talita = Talita::new(&script.display().to_string());
        // The window asks and answers at once: no key waits on talita.
        let started = Instant::now();
        let runs = talita.runs(&dir);
        let waited = started.elapsed();
        assert!(
            waited < Duration::from_millis(500),
            "the window waited for talita: {waited:?}"
        );
        assert!(runs.is_err(), "the runs are not read yet: {runs:?}");
        // The read is polled, never waited on: the runs arrive when it is
        // done.
        let deadline = Instant::now() + Duration::from_secs(20);
        while talita.runs_pending() {
            assert!(Instant::now() < deadline, "the read never answered");
            std::thread::sleep(Duration::from_millis(5));
            talita.poll_runs();
        }
        let runs = talita.runs(&dir).expect("the runs");
        let tags: Vec<&str> = runs.iter().map(|run| run.tag.as_str()).collect();
        assert_eq!(tags, ["k3f9ds", "m92c1e"], "the act makes no second run");
    }

    #[test]
    fn the_theme_is_not_named_without_a_flag() {
        let options = parse_args(std::iter::empty()).expect("the options");
        assert_eq!(options.theme, None);
    }

    #[test]
    fn the_theme_is_chosen_with_a_flag() {
        // The name is a preset's, or a theme file's own: the file that holds
        // it is read when the theme is resolved.
        for name in [
            "dark",
            "nord",
            "catppuccin",
            "dracula",
            "light",
            "latte",
            "alucard",
            "terminal",
            "mine",
        ] {
            for args in [
                vec!["--theme".to_string(), name.to_string()],
                vec![format!("--theme={name}")],
            ] {
                let options = parse_args(args.into_iter()).expect("the options");
                assert_eq!(options.theme.as_deref(), Some(name), "{name}");
            }
        }
    }

    #[test]
    fn a_theme_needs_a_name() {
        let error =
            parse_args(["--theme".to_string()].into_iter()).expect_err("a theme needs a name");
        assert!(error.to_string().contains("--theme"), "{error}");
    }

    #[test]
    fn a_theme_file_is_used_by_its_name() {
        // The file under the home is the theme the flag names.
        let scratch = tempfile::Builder::new()
            .prefix("hugo-theme-")
            .tempdir()
            .expect("a scratch home");
        let home = scratch.path().to_path_buf();
        let dir = coding_crew_theme::themes_dir(&home);
        std::fs::create_dir_all(&dir).expect("the themes folder");
        let mut text = String::from("[colors]\n");
        for (index, slot) in coding_crew_theme::Slot::ALL.iter().enumerate() {
            let value = (index * 10) as u8;
            text.push_str(&format!(
                "{} = \"#{value:02x}{value:02x}{value:02x}\"\n",
                slot.name()
            ));
        }
        std::fs::write(dir.join("mine.toml"), text).expect("the theme file");
        let theme = theme_of(Some(&home), "mine").expect("the theme file");
        assert_eq!(theme.preset, None, "a theme file is none of the presets");
        // A name that is no theme names the themes on offer.
        let error = theme_of(Some(&home), "mocha").expect_err("there is no mocha");
        assert!(error.to_string().contains("unknown theme mocha"), "{error}");
        assert!(error.to_string().contains("mine"), "{error}");
    }

    #[test]
    fn the_icon_set_is_chosen_with_a_flag() {
        for (name, set) in [("nerd", IconSet::Nerd), ("unicode", IconSet::Unicode)] {
            for args in [
                vec!["--icons".to_string(), name.to_string()],
                vec![format!("--icons={name}")],
            ] {
                let options = parse_args(args.into_iter()).expect("the options");
                assert_eq!(options.icons, set, "{name}");
            }
        }
    }

    #[test]
    fn an_unknown_icon_set_is_refused() {
        let error = parse_args(["--icons".to_string(), "emoji".to_string()].into_iter())
            .expect_err("emoji is not an icon set");
        assert!(error.to_string().contains("emoji"), "{error}");
        assert!(error.to_string().contains("--icons"), "{error}");
        let error =
            parse_args(["--icons".to_string()].into_iter()).expect_err("an icon set needs a name");
        assert!(error.to_string().contains("--icons"), "{error}");
    }

    #[test]
    fn the_render_mode_is_two_flags_in_either_order() {
        for args in [["--render", "--plain"], ["--plain", "--render"]] {
            let options = parse_args(args.map(String::from).into_iter())
                .unwrap_or_else(|error| panic!("{args:?}: {error}"));
            assert!(options.render, "{args:?}");
        }
    }

    #[test]
    fn the_audit_flag_opens_the_mode_with_or_without_a_render() {
        for args in [vec!["--audit"], vec!["--audit", "--render", "--plain"]] {
            let options = parse_args(args.iter().map(ToString::to_string))
                .unwrap_or_else(|error| panic!("{args:?}: {error}"));
            assert!(options.audit, "{args:?}");
        }
        let plain = parse_args(std::iter::empty()).expect("the default options");
        assert!(!plain.audit, "the window opens on the flow, not the audit");
    }

    #[test]
    fn either_render_flag_alone_is_refused() {
        for flag in ["--render", "--plain"] {
            let error = parse_args([flag.to_string()].into_iter())
                .expect_err("a render flag alone is not a mode");
            assert!(error.to_string().contains("go together"), "{error}");
        }
    }

    #[test]
    fn the_plain_render_is_100_by_40_by_default() {
        let options =
            parse_args(["--render", "--plain"].map(String::from).into_iter()).expect("the options");
        assert_eq!((options.width, options.height), (100, 40));
    }

    #[test]
    fn the_plain_render_takes_a_width_and_a_height() {
        for args in [
            vec!["--render", "--plain", "--width", "60", "--height", "20"],
            vec!["--plain", "--width=60", "--render", "--height=20"],
        ] {
            let options = parse_args(args.into_iter().map(String::from)).expect("the options");
            assert_eq!((options.width, options.height), (60, 20));
        }
    }

    #[test]
    fn a_dimension_is_capped_at_1000() {
        let width = parse_args(
            ["--render", "--plain", "--width", "1000"]
                .map(String::from)
                .into_iter(),
        )
        .expect("1000 columns");
        assert_eq!((width.width, width.height), (1000, DEFAULT_HEIGHT));
        for flag in ["--width", "--height"] {
            for value in ["1001", "65535"] {
                let error = parse_args(
                    ["--render", "--plain", flag, value]
                        .map(String::from)
                        .into_iter(),
                )
                .expect_err("a dimension over the cap is refused");
                assert!(error.to_string().contains(flag), "{error}");
                assert!(error.to_string().contains("1000"), "{error}");
            }
        }
    }

    #[test]
    fn a_dimension_must_be_a_positive_number() {
        for (flag, value) in [("--width", "0"), ("--height", "0"), ("--width", "wide")] {
            let error = parse_args(
                ["--render", "--plain", flag, value]
                    .map(String::from)
                    .into_iter(),
            )
            .expect_err("a dimension must be positive");
            assert!(error.to_string().contains(flag), "{error}");
            assert!(error.to_string().contains("positive"), "{error}");
        }
        let error = parse_args(
            ["--render", "--plain", "--width"]
                .map(String::from)
                .into_iter(),
        )
        .expect_err("a dimension needs a value");
        assert!(error.to_string().contains("--width"), "{error}");
    }

    #[test]
    fn the_native_id_flags_name_one_harness_and_go_together() {
        for args in [
            vec!["--native-id", "--harness", "opencode"],
            vec!["--harness=opencode", "--native-id"],
        ] {
            let options = parse_args(args.into_iter().map(String::from)).expect("the options");
            assert_eq!(options.native_id.as_deref(), Some("opencode"));
        }
        for (args, why) in [
            (vec!["--native-id"], "--native-id"),
            (vec!["--harness", "opencode"], "--native-id"),
            (vec!["--harness"], "--harness"),
            (
                vec!["--native-id", "--harness", "opencode", "--skill", "builder"],
                "unknown option --skill",
            ),
            (
                vec![
                    "--native-id",
                    "--harness",
                    "opencode",
                    "--render",
                    "--plain",
                ],
                "does not render",
            ),
        ] {
            let error = parse_args(args.iter().map(|arg| arg.to_string())).expect_err("refused");
            assert!(error.to_string().contains(why), "{args:?}: {error}");
        }
    }

    #[test]
    fn hugo_takes_no_folder() {
        // The seam: hugo reads the runtime, not the project's work folder.
        let error = parse_args(["mock-data/coding-crew/work"].map(String::from).into_iter())
            .expect_err("hugo has no folder argument");
        assert!(error.to_string().contains("runtime"), "{error}");
    }

    #[test]
    fn the_config_home_is_the_users_own() {
        // A machine without a home has no configuration home to name, which
        // `ensure_home` already allows.
        let Some(home) = config::user_home() else {
            return;
        };
        assert_eq!(
            config_home(),
            Some(home.join(".config").join("coding-crew"))
        );
    }

    #[test]
    fn the_mux_check_answers_the_mux_the_callers_pane_and_tab_and_whether_it_hosts_the_caller() {
        let fake = mux::FakeMux {
            pane: Some("w1:p2".to_string()),
            tab: Some("w1:t1".to_string()),
            ..Default::default()
        };
        let (check, code) = envelope("mux check", mux_check(&fake));
        assert_eq!(code, 0);
        assert_eq!(check["ok"], true);
        assert_eq!(check["command"], "mux check");
        assert_eq!(check["data"]["mux"], "fake");
        assert_eq!(check["data"]["hosted"], true);
        // The caller's own pane, the one the orchestrator's Preflight tells
        // itself apart by (TSK101 FIND-02), and the tab that holds it — the id
        // `mux tab close` takes.
        assert_eq!(check["data"]["pane"], "w1:p2");
        assert_eq!(check["data"]["tab"], "w1:t1");
        // A mux verb reads: it writes nothing.
        assert_eq!(check["wrote"], serde_json::json!([]));
        assert_eq!(check["journal"], serde_json::json!([]));
        // A mux that names no pane, or no tab, answers null, not an empty
        // string.
        let (bare, _) = envelope("mux check", mux_check(&mux::FakeMux::default()));
        assert_eq!(bare["data"]["pane"], Value::Null);
        assert_eq!(bare["data"]["tab"], Value::Null);
    }

    #[test]
    fn the_mux_agent_list_answers_every_agent_the_mux_names() {
        let builder = mux::Agent {
            name: "builder".to_string(),
            pane: "w1:p9".to_string(),
            state: Some(mux::AgentState::Working),
            native: Some("ses_1".to_string()),
        };
        let reviewer = mux::Agent {
            name: "reviewer".to_string(),
            pane: "w1:p4".to_string(),
            state: Some(mux::AgentState::Gone),
            native: None,
        };
        let fake = mux::FakeMux {
            agents: vec![builder, reviewer],
            ..Default::default()
        };
        let (envelope, code) = envelope("mux agent list", mux_agent_list(&fake));
        assert_eq!(code, 0);
        let agents = &envelope["data"]["agents"];
        assert_eq!(agents[0]["name"], "builder");
        assert_eq!(agents[0]["pane"], "w1:p9");
        assert_eq!(agents[0]["state"], "working");
        assert_eq!(agents[0]["native"], "ses_1");
        assert_eq!(agents[1]["name"], "reviewer");
        assert_eq!(agents[1]["state"], "gone");
        // No native id is null, not an empty string.
        assert_eq!(agents[1]["native"], Value::Null);
    }

    #[test]
    fn the_mux_agent_get_refuses_an_agent_the_mux_does_not_know() {
        let fake = mux::FakeMux::default();
        let (envelope, code) = envelope("mux agent get", mux_agent_get(&fake, "builder"));
        assert_eq!(code, 3);
        assert_eq!(envelope["ok"], false);
        assert_eq!(envelope["command"], "mux agent get");
        assert_eq!(envelope["error"]["code"], "agent.not_found");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("builder")),
            "{envelope}"
        );
        assert_eq!(envelope["error"]["remedy"], "hugo mux agent list");
    }

    #[test]
    fn a_mux_call_that_fails_is_internal_and_each_code_carries_its_class() {
        let (envelope, code) = envelope(
            "mux agent list",
            Err(mux_failed(anyhow::anyhow!(
                "herdr agent list: socket refused"
            ))),
        );
        assert_eq!(code, 1);
        assert_eq!(envelope["error"]["code"], "internal");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("socket refused")),
            "{envelope}"
        );
        for (code, exit) in [
            ("usage.invalid", 2),
            ("input.invalid", 2),
            ("agent.not_found", 3),
            ("mux.absent", 3),
            ("mux.unsupported", 4),
            ("agent.name_taken", 4),
            ("agent.blocked", 4),
            ("agent.busy", 4),
            ("prompt.timeout", 4),
        ] {
            assert_eq!(exit_code(code), exit, "{code}");
        }
    }

    #[test]
    fn words_that_name_no_mux_verb_are_a_usage_refusal() {
        for words in [
            &[][..],
            &["agent"][..],
            &["agent", "get"][..],
            &["check", "now"][..],
            &["tab"][..],
            &["tab", "close"][..],
            &["tab", "close", "w1:t3", "w1:t4"][..],
        ] {
            let (command, answer) = mux_answer(words);
            assert_eq!(command, "mux", "{words:?}");
            let refusal = answer.expect_err("no verb is named");
            assert_eq!(refusal.code, "usage.invalid", "{words:?}");
            assert!(refusal.message.contains("hugo mux check"), "{refusal:?}");
            assert_eq!(exit_code(refusal.code), 2);
        }
    }

    #[test]
    fn a_verbs_words_that_are_not_its_arguments_are_a_usage_refusal() {
        // The verb is named, so the command is its own, and its usage line
        // says what it takes. No mux is chosen: a call that names no call is
        // refused as one, wherever it runs.
        for (command, words, usage) in [
            (
                "mux tab open",
                &["tab", "open", "--label", "builder"][..],
                TAB_OPEN_USAGE,
            ),
            (
                "mux tab open",
                &["tab", "open", "--cwd", "/work/project", "--label"][..],
                TAB_OPEN_USAGE,
            ),
            (
                "mux tab open",
                &[
                    "tab",
                    "open",
                    "--label",
                    "builder",
                    "--cwd",
                    "/work/project",
                    "--focus",
                ][..],
                TAB_OPEN_USAGE,
            ),
            (
                "mux agent start",
                &["agent", "start"][..],
                AGENT_START_USAGE,
            ),
            (
                "mux agent start",
                &["agent", "start", "builder", "--pane", "w1:p9"][..],
                AGENT_START_USAGE,
            ),
            (
                "mux agent start",
                &["agent", "start", "--harness", "claude", "--pane", "w1:p9"][..],
                AGENT_START_USAGE,
            ),
            (
                "mux agent start",
                &["agent", "start", "builder", "--harness", "claude", "--pane"][..],
                AGENT_START_USAGE,
            ),
            (
                "mux agent start",
                &[
                    "agent",
                    "start",
                    "builder",
                    "--harness",
                    "claude",
                    "--pane",
                    "w1:p9",
                    "opus",
                ][..],
                AGENT_START_USAGE,
            ),
            (
                "mux agent prompt",
                &["agent", "prompt"][..],
                AGENT_PROMPT_USAGE,
            ),
            (
                "mux agent prompt",
                &["agent", "prompt", "builder"][..],
                AGENT_PROMPT_USAGE,
            ),
            (
                "mux agent prompt",
                &["agent", "prompt", "--until", "working", "--timeout", "1000"][..],
                AGENT_PROMPT_USAGE,
            ),
            (
                "mux agent prompt",
                &[
                    "agent",
                    "prompt",
                    "builder",
                    "run the skill",
                    "--timeout",
                    "1000",
                ][..],
                AGENT_PROMPT_USAGE,
            ),
            (
                "mux agent prompt",
                &["agent", "prompt", "builder", "run the skill", "--until"][..],
                AGENT_PROMPT_USAGE,
            ),
            (
                "mux agent prompt",
                &[
                    "agent",
                    "prompt",
                    "builder",
                    "run the skill",
                    "--until",
                    "working",
                    "--wait",
                ][..],
                AGENT_PROMPT_USAGE,
            ),
        ] {
            let (named, answer) = mux_answer(words);
            assert_eq!(named, command, "{words:?}");
            let refusal = answer.expect_err("the words are not a call");
            assert_eq!(refusal.code, "usage.invalid", "{words:?}");
            assert!(refusal.message.contains(usage), "{refusal:?}");
            assert_eq!(refusal.remedy, "hugo --help", "{refusal:?}");
            assert_eq!(exit_code(refusal.code), 2);
        }
    }

    #[test]
    fn a_value_the_verb_does_not_take_is_input_and_not_a_mux_call() {
        for (words, why) in [
            (&["--label", "", "--cwd", "/work/project"][..], "--label"),
            (&["--label", "builder", "--cwd", ""][..], "--cwd"),
            (
                &["--label", "builder", "--cwd", "/work/project", "--env", "K"][..],
                "--env",
            ),
            (
                &[
                    "--label",
                    "builder",
                    "--cwd",
                    "/work/project",
                    "--env",
                    "=V",
                ][..],
                "--env",
            ),
        ] {
            let refusal = TabOpen::read(words).expect_err("not a tab to open");
            assert_eq!(refusal.code, "input.invalid", "{words:?}");
            assert!(refusal.message.contains(why), "{refusal:?}");
            assert_eq!(exit_code(refusal.code), 2);
        }
        for (words, why) in [
            (
                &["", "--harness", "claude", "--pane", "w1:p9"][..],
                "<name>",
            ),
            (
                &["builder", "--harness", "grok", "--pane", "w1:p9"][..],
                "grok",
            ),
            (
                &["builder", "--harness", "claude", "--pane", ""][..],
                "--pane",
            ),
        ] {
            let refusal = AgentStart::read(words).expect_err("not an agent to start");
            assert_eq!(refusal.code, "input.invalid", "{words:?}");
            assert!(refusal.message.contains(why), "{refusal:?}");
        }
        for (words, why) in [
            (
                &[
                    "",
                    "run the skill",
                    "--until",
                    "working",
                    "--timeout",
                    "1000",
                ][..],
                "<name>",
            ),
            (
                &["builder", "", "--until", "working", "--timeout", "1000"][..],
                "<text>",
            ),
            (
                &[
                    "builder",
                    "run the skill",
                    "--until",
                    "done",
                    "--timeout",
                    "1000",
                ][..],
                "--until",
            ),
            (
                &[
                    "builder",
                    "run the skill",
                    "--until",
                    "working",
                    "--timeout",
                    "soon",
                ][..],
                "--timeout",
            ),
        ] {
            let refusal = AgentPrompt::read(words).expect_err("not a prompt to send");
            assert_eq!(refusal.code, "input.invalid", "{words:?}");
            assert!(refusal.message.contains(why), "{refusal:?}");
        }
        assert_eq!(exit_code("input.invalid"), 2);
        // A value may be empty: `K=` sets the variable to nothing.
        assert_eq!(
            pair("K=").expect("a pair"),
            ("K".to_string(), String::new())
        );
        assert_eq!(
            pair("K=V=W").expect("a pair"),
            ("K".to_string(), "V=W".to_string())
        );
    }

    #[test]
    fn the_mux_tab_open_answers_the_tab_and_its_pane() {
        let fake = mux::FakeMux::default();
        let request = TabOpen::read(&[
            "--env",
            "TALITA_ACTOR=builder",
            "--label",
            "builder",
            "--cwd",
            "/work/project",
            "--env",
            "K=",
        ])
        .expect("the request");
        let (envelope, code) = envelope("mux tab open", mux_tab_open(&fake, &request));
        assert_eq!(code, 0);
        assert_eq!(envelope["ok"], true);
        assert_eq!(envelope["command"], "mux tab open");
        assert_eq!(envelope["data"]["tab"], "w1:t3");
        assert_eq!(envelope["data"]["pane"], "w1:p9");
        let tabs = fake.tabs();
        assert_eq!(tabs.len(), 1, "{tabs:?}");
        assert_eq!(tabs[0].label, "builder");
        assert_eq!(tabs[0].cwd, PathBuf::from("/work/project"));
        // Every `--env` is a pair of the tab's environment, in the order given.
        assert_eq!(
            tabs[0].env,
            [
                ("TALITA_ACTOR".to_string(), "builder".to_string()),
                ("K".to_string(), String::new()),
            ]
        );
    }

    #[test]
    fn the_mux_agent_start_starts_the_harness_kind_in_the_pane() {
        let fake = mux::FakeMux::default();
        let request = AgentStart::read(&[
            "builder",
            "--pane",
            "w1:p9",
            "--harness",
            "opencode",
            "--",
            "--standalone",
            "--auto",
        ])
        .expect("the request");
        let (envelope, code) = envelope("mux agent start", mux_agent_start(&fake, &request));
        assert_eq!(code, 0);
        assert_eq!(envelope["ok"], true);
        assert_eq!(envelope["command"], "mux agent start");
        assert_eq!(envelope["data"]["name"], "builder");
        assert_eq!(envelope["data"]["pane"], "w1:p9");
        assert_eq!(envelope["data"]["harness"], "opencode");
        let starts = fake.starts();
        assert_eq!(starts.len(), 1, "{starts:?}");
        assert_eq!(starts[0].name, "builder");
        // The kind is the harness's own in the mux: herdr's kind for it.
        assert_eq!(
            starts[0].kind,
            harness::find("opencode").expect("opencode").herdr_kind
        );
        assert_eq!(starts[0].pane, "w1:p9");
        // What follows `--` is the harness's own, flags or not.
        assert_eq!(
            starts[0].args,
            ["--standalone".to_string(), "--auto".to_string()]
        );
        // Without `--agent` the mux is named no agent to wait for.
        assert_eq!(starts[0].agent, None);
        // With it, the mux is asked to land on that agent.
        let named = AgentStart::read(&[
            "builder",
            "--harness",
            "opencode",
            "--pane",
            "w1:p9",
            "--agent",
            "builder",
        ])
        .expect("the request");
        mux_agent_start(&fake, &named).expect("started");
        assert_eq!(fake.starts()[1].agent.as_deref(), Some("builder"));
        // Without `--` there are no arguments to pass on.
        let bare = AgentStart::read(&["builder", "--harness", "claude", "--pane", "w1:p9"])
            .expect("the request");
        assert!(bare.args.is_empty(), "{bare:?}");
        // The first `--` ends the flags: a second one is the harness's own.
        let own = AgentStart::read(&[
            "builder",
            "--harness",
            "claude",
            "--pane",
            "w1:p9",
            "--",
            "--model",
            "opus",
            "--",
            "x",
        ])
        .expect("the request");
        assert_eq!(
            own.args,
            [
                "--model".to_string(),
                "opus".to_string(),
                "--".to_string(),
                "x".to_string()
            ]
        );
    }

    #[test]
    fn the_mux_agent_start_refuses_a_name_the_mux_holds() {
        let fake = mux::FakeMux {
            named: true,
            ..Default::default()
        };
        let request = AgentStart::read(&["builder", "--harness", "claude", "--pane", "w1:p9"])
            .expect("the request");
        let (envelope, code) = envelope("mux agent start", mux_agent_start(&fake, &request));
        assert_eq!(code, 4);
        assert_eq!(envelope["ok"], false);
        assert_eq!(envelope["command"], "mux agent start");
        assert_eq!(envelope["error"]["code"], "agent.name_taken");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("builder")),
            "{envelope}"
        );
        assert_eq!(envelope["error"]["remedy"], "hugo mux agent get builder");
        // Nothing was started under a name the mux already holds.
        assert!(fake.starts().is_empty(), "{:?}", fake.starts());
    }

    #[test]
    fn a_name_check_the_mux_cannot_answer_starts_nothing() {
        // An error from the check is not "not named": a start on it could be a
        // second agent under the same name.
        let fake = mux::FakeMux {
            check_error: Some("the name check timed out after 10s".to_string()),
            ..Default::default()
        };
        let request = AgentStart::read(&["builder", "--harness", "claude", "--pane", "w1:p9"])
            .expect("the request");
        let (envelope, code) = envelope("mux agent start", mux_agent_start(&fake, &request));
        assert_eq!(code, 1);
        assert_eq!(envelope["error"]["code"], "internal");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("timed out")),
            "{envelope}"
        );
        assert!(fake.starts().is_empty(), "{:?}", fake.starts());
    }

    #[test]
    fn the_mux_tab_close_closes_the_tab_it_names() {
        let fake = mux::FakeMux::default();
        let (envelope, code) = envelope("mux tab close", mux_tab_close(&fake, "w1:t3"));
        assert_eq!(code, 0);
        assert_eq!(envelope["ok"], true);
        assert_eq!(envelope["command"], "mux tab close");
        assert_eq!(envelope["data"]["tab"], "w1:t3");
        assert_eq!(envelope["data"]["closed"], true);
        assert_eq!(fake.closed(), vec!["w1:t3".to_string()]);
    }

    #[test]
    fn tab_close_refuses_a_flag_shaped_id_under_herdr() {
        // herdr takes the id as its own argument: `herdr tab close --help`
        // would read the flag and answer nothing closed. hugo refuses it
        // before the herdr backend runs, so nothing reaches it.
        let scripted = mux::Scripted::new("tab-close-flag-herdr", &[]);
        let herdr = scripted.herdr();
        let (envelope, code) = envelope("mux tab close", mux_tab_close(&herdr, "--help"));
        assert_eq!(code, 2);
        assert_eq!(envelope["ok"], false);
        assert_eq!(envelope["command"], "mux tab close");
        assert_eq!(envelope["error"]["code"], "usage.invalid");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("--help")),
            "{envelope}"
        );
        // herdr saw no call: no tab is reported closed that was never asked.
        assert!(scripted.calls().is_empty(), "{:?}", scripted.calls());
    }

    #[test]
    fn tab_close_refuses_a_flag_shaped_id_under_rex() {
        // rex takes the id the same way: `rex window close --help` prints its
        // help and exits 0, so the flag never reaches rex either.
        let scripted = mux::RexScripted::new("tab-close-flag-rex", &[]);
        let rex = scripted.rex();
        let (envelope, code) = envelope("mux tab close", mux_tab_close(&rex, "--help"));
        assert_eq!(code, 2);
        assert_eq!(envelope["ok"], false);
        assert_eq!(envelope["command"], "mux tab close");
        assert_eq!(envelope["error"]["code"], "usage.invalid");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("--help")),
            "{envelope}"
        );
        // rex closed no window for a flag.
        assert!(scripted.calls().is_empty(), "{:?}", scripted.calls());
    }

    #[test]
    fn the_mux_agent_prompt_reads_the_name_the_text_the_states_and_the_timeout() {
        let request = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "5000",
            "--until",
            "blocked",
        ])
        .expect("the request");
        assert_eq!(request.name, "builder");
        assert_eq!(request.text, "run the skill");
        // Every `--until` names a state, in the order given.
        assert_eq!(
            request.until,
            vec![mux::AgentState::Working, mux::AgentState::Blocked]
        );
        assert_eq!(request.timeout, Duration::from_millis(5000));
        // Zero is one look at the agent, and the last `--timeout` stands.
        let once = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--timeout",
            "5000",
            "--until",
            "blocked",
            "--timeout",
            "0",
        ])
        .expect("the request");
        assert_eq!(once.until, vec![mux::AgentState::Blocked]);
        assert_eq!(once.timeout, Duration::ZERO);
        // Idle is a state the verb takes: a prompt that never makes the agent
        // work is confirmed by it.
        let idle =
            AgentPrompt::read(&["builder", "/clear", "--until", "idle", "--timeout", "5000"])
                .expect("the request");
        assert_eq!(idle.until, vec![mux::AgentState::Idle]);
    }

    #[test]
    fn the_mux_agent_prompt_answers_the_state_the_agent_reached() {
        let fake = mux::FakeMux {
            agents: vec![mux::Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(mux::AgentState::Working),
                native: None,
            }],
            ..Default::default()
        };
        let request = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "0",
        ])
        .expect("the request");
        let (envelope, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 0);
        assert_eq!(envelope["ok"], true);
        assert_eq!(envelope["command"], "mux agent prompt");
        assert_eq!(envelope["data"]["name"], "builder");
        assert_eq!(envelope["data"]["state"], "working");
        let prompts = fake.prompts();
        assert_eq!(prompts.len(), 1, "{prompts:?}");
        assert_eq!(prompts[0].name, "builder");
        assert_eq!(prompts[0].text, "run the skill");
    }

    #[test]
    fn a_prompt_the_mux_rejected_before_input_is_agent_blocked_and_is_not_sent_again() {
        // The mux rejects a prompt to an agent already blocked before it sends
        // any input: the prompt never reached the agent, so it is not sent
        // again, whatever state the agent is in.
        let fake = mux::FakeMux {
            agents: vec![mux::Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(mux::AgentState::Blocked),
                native: None,
            }],
            prompt_error: Some("herdr agent prompt: agent_blocked".to_string()),
            rejected: true,
            ..Default::default()
        };
        let request = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--until",
            "blocked",
            "--timeout",
            "0",
        ])
        .expect("the request");
        let (envelope, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 4);
        assert_eq!(envelope["ok"], false);
        assert_eq!(envelope["error"]["code"], "agent.blocked");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("agent_blocked")),
            "{envelope}"
        );
        assert_eq!(envelope["error"]["remedy"], "hugo mux agent get builder");
        assert_eq!(fake.prompts().len(), 1, "{:?}", fake.prompts());
    }

    #[test]
    fn a_prompt_the_mux_typed_and_could_not_submit_is_not_sent_again() {
        // The text stands in the pane, unsubmitted: sending the prompt again
        // would leave it there twice, so the verb refuses with the mux's own
        // words — which name the text typed — and reads nothing more, however
        // idle the agent is and however much of the budget is left.
        let fake = mux::FakeMux {
            agents: vec![mux::Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(mux::AgentState::Idle),
                native: None,
            }],
            prompt_error: Some(
                "the prompt to builder is typed in its pane, but enter was not sent after 3 tries: run the skill stands there, so it must not be sent again"
                    .to_string(),
            ),
            typed: true,
            ..Default::default()
        };
        let request = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "60000",
        ])
        .expect("the request");
        let (envelope, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 1);
        assert_eq!(envelope["ok"], false);
        assert_eq!(envelope["error"]["code"], "internal");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .is_some_and(|message| {
                    message.contains("run the skill") && message.contains("must not be sent again")
                }),
            "{envelope}"
        );
        assert_eq!(fake.prompts().len(), 1, "{:?}", fake.prompts());
    }

    #[test]
    fn a_prompt_left_idle_is_sent_once_more_and_then_it_is_prompt_timeout() {
        // The first send left the agent idle, and the budget still had time
        // in it: the prompt goes once more. The agent reads gone after the
        // resend, so the verb answers the timeout without a third send.
        let fake = mux::FakeMux {
            agents: vec![mux::Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(mux::AgentState::Idle),
                native: None,
            }],
            prompt_error: Some("herdr agent prompt: agent_prompt_stalled".to_string()),
            states: Mutex::new(VecDeque::from(vec![
                mux::AgentState::Idle,
                mux::AgentState::Gone,
            ])),
            ..Default::default()
        };
        let request = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "60000",
        ])
        .expect("the request");
        let (envelope, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 4);
        assert_eq!(envelope["error"]["code"], "prompt.timeout");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("working") && message.contains("gone")),
            "{envelope}"
        );
        assert_eq!(envelope["error"]["remedy"], "hugo mux agent get builder");
        // The prompt went once more, and no third time.
        assert_eq!(fake.prompts().len(), 2, "{:?}", fake.prompts());
    }

    #[test]
    fn a_prompt_the_mux_took_answers_even_when_the_agent_is_idle_again() {
        // herdr saw the agent working within its wait, and the turn was short:
        // the agent is idle again by the read. The prompt was delivered and
        // ran, so the verb answers the named state it was taken for —
        // `prompt.timeout` would make the caller send the work twice.
        let fake = mux::FakeMux {
            agents: vec![mux::Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(mux::AgentState::Idle),
                native: None,
            }],
            ..Default::default()
        };
        let request = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "5000",
        ])
        .expect("the request");
        let (envelope, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 0);
        assert_eq!(envelope["ok"], true);
        assert_eq!(envelope["data"]["name"], "builder");
        assert_eq!(envelope["data"]["state"], "working");
        // The prompt was taken: it is not sent again.
        assert_eq!(fake.prompts().len(), 1, "{:?}", fake.prompts());
    }

    #[test]
    fn a_prompt_the_mux_took_answers_when_the_agent_has_finished() {
        // The mux saw a named state and the agent finished its turn before
        // the read: the prompt ran, and the verb does not wait for an agent
        // that is gone to reach another one.
        let fake = mux::FakeMux {
            agents: vec![mux::Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(mux::AgentState::Gone),
                native: None,
            }],
            ..Default::default()
        };
        let request = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "60000",
        ])
        .expect("the request");
        let (envelope, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 0);
        assert_eq!(envelope["ok"], true);
        assert_eq!(envelope["data"]["state"], "working");
    }

    #[test]
    fn a_prompt_that_names_idle_answers_once_the_mux_saw_the_agent_idle() {
        // The mux took a prompt that never makes the agent work — `/clear` —
        // and the agent is idle: the verb answers idle, and sends nothing
        // again.
        let fake = mux::FakeMux {
            agents: vec![mux::Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(mux::AgentState::Idle),
                native: None,
            }],
            ..Default::default()
        };
        let request =
            AgentPrompt::read(&["builder", "/clear", "--until", "idle", "--timeout", "5000"])
                .expect("the request");
        let (envelope, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 0);
        assert_eq!(envelope["ok"], true);
        assert_eq!(envelope["data"]["name"], "builder");
        assert_eq!(envelope["data"]["state"], "idle");
        assert_eq!(fake.prompts().len(), 1, "{:?}", fake.prompts());
    }

    #[test]
    fn a_prompt_that_names_idle_is_not_confirmed_or_sent_again_when_the_mux_did_not_take_it() {
        // The mux did not take the prompt and the agent is idle: an idle agent
        // says nothing about a prompt that may never have been sent, so it is
        // neither an answer nor a reason to send the prompt again — while the
        // budget lasts, the verb watches and answers the timeout.
        let fake = mux::FakeMux {
            agents: vec![mux::Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(mux::AgentState::Idle),
                native: None,
            }],
            prompt_error: Some("herdr agent prompt: agent_prompt_stalled".to_string()),
            ..Default::default()
        };
        let request =
            AgentPrompt::read(&["builder", "/clear", "--until", "idle", "--timeout", "300"])
                .expect("the request");
        let (envelope, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 4);
        assert_eq!(envelope["error"]["code"], "prompt.timeout");
        assert_eq!(fake.prompts().len(), 1, "{:?}", fake.prompts());
    }

    #[test]
    fn a_prompt_the_mux_did_not_take_is_not_waited_for_when_the_agent_is_gone() {
        // The mux did not take the prompt, and the agent is gone: it reaches
        // no state `--until` names, so the verb does not wait for it.
        let fake = mux::FakeMux {
            agents: vec![mux::Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(mux::AgentState::Gone),
                native: None,
            }],
            prompt_error: Some("herdr agent prompt: agent_prompt_stalled".to_string()),
            ..Default::default()
        };
        let request = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "60000",
        ])
        .expect("the request");
        let (envelope, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 4);
        assert_eq!(envelope["error"]["code"], "prompt.timeout");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("gone")),
            "{envelope}"
        );
    }

    #[test]
    fn the_prompt_waits_with_the_verbs_own_states_and_timeout() {
        // The mux's call carries the verb's words: the states `--until` names
        // and the verb's whole budget, not a wait and bound of the mux's own.
        let fake = mux::FakeMux {
            agents: vec![mux::Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(mux::AgentState::Gone),
                native: None,
            }],
            prompt_error: Some("herdr agent prompt: agent_prompt_stalled".to_string()),
            ..Default::default()
        };
        let request = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "1000",
        ])
        .expect("the request");
        let (_, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 4);
        let prompts = fake.prompts();
        assert_eq!(prompts.len(), 1, "{prompts:?}");
        assert_eq!(prompts[0].until, vec![mux::AgentState::Working]);
        assert_eq!(prompts[0].timeout, Duration::from_millis(1000));
    }

    #[test]
    fn the_prompt_reads_the_agent_until_a_named_state_answers() {
        // The mux did not take the prompt and the agent stays idle a while:
        // the verb reads it again and again until a state `--until` names
        // answers, and the resend takes the budget that is left.
        let fake = mux::FakeMux {
            agents: vec![mux::Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(mux::AgentState::Idle),
                native: None,
            }],
            prompt_error: Some("herdr agent prompt: agent_prompt_stalled".to_string()),
            states: Mutex::new(VecDeque::from(vec![
                mux::AgentState::Idle,
                mux::AgentState::Idle,
                mux::AgentState::Working,
            ])),
            ..Default::default()
        };
        let request = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "60000",
        ])
        .expect("the request");
        let (envelope, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 0);
        assert_eq!(envelope["ok"], true);
        assert_eq!(envelope["data"]["state"], "working");
        // The prompt went once more, and no third time.
        let prompts = fake.prompts();
        assert_eq!(prompts.len(), 2, "{prompts:?}");
        assert_eq!(prompts[0].timeout, Duration::from_secs(60));
        assert!(
            prompts[1].timeout < Duration::from_secs(60),
            "the resend waits no longer than what is left: {prompts:?}"
        );
        // Every scripted look was read: the answer came from the third one.
        assert!(
            fake.states.lock().expect("the scripted states").is_empty(),
            "the agent was read exactly as scripted"
        );
    }

    #[test]
    fn a_prompt_is_not_resent_once_the_budget_is_spent() {
        // The first send took the whole budget and the agent is still idle: a
        // resend would be submitted with no time left to see it taken, so the
        // verb answers the timeout without sending again.
        let fake = mux::FakeMux {
            agents: vec![mux::Agent {
                name: "builder".to_string(),
                pane: "w1:p9".to_string(),
                state: Some(mux::AgentState::Idle),
                native: None,
            }],
            prompt_error: Some("herdr agent prompt: agent_prompt_stalled".to_string()),
            ..Default::default()
        };
        let request = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "0",
        ])
        .expect("the request");
        let (envelope, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 4);
        assert_eq!(envelope["error"]["code"], "prompt.timeout");
        // The prompt was submitted once: no budget was left to watch a
        // resend in.
        assert_eq!(fake.prompts().len(), 1, "{:?}", fake.prompts());
    }

    #[test]
    fn a_prompt_to_an_agent_the_mux_does_not_know_is_not_found() {
        let fake = mux::FakeMux::default();
        let request = AgentPrompt::read(&[
            "builder",
            "run the skill",
            "--until",
            "working",
            "--timeout",
            "0",
        ])
        .expect("the request");
        let (envelope, code) = envelope("mux agent prompt", mux_agent_prompt(&fake, &request));
        assert_eq!(code, 3);
        assert_eq!(envelope["error"]["code"], "agent.not_found");
        assert_eq!(envelope["error"]["remedy"], "hugo mux agent list");
    }

    /// A scratch folder for the reader's tests, removed when the guard drops.
    fn scratch(name: &str) -> (tempfile::TempDir, PathBuf) {
        let scratch = tempfile::Builder::new()
            .prefix(&format!("hugo-{name}-"))
            .tempdir()
            .expect("a scratch folder");
        let dir = scratch.path().to_path_buf();
        (scratch, dir)
    }

    #[test]
    fn an_absent_record_is_not_an_unreadable_one() {
        let (_scratch, dir) = scratch("runtime-absent");
        let path = dir.join("runtime.json");
        // No file: the empty state.
        assert_eq!(
            read_runtime(&Located::Found(path.clone())),
            RuntimeRead::Absent
        );
        // A file that does not parse: reported, with its name and error.
        std::fs::write(&path, "{ not json").expect("a broken record");
        match read_runtime(&Located::Found(path)) {
            RuntimeRead::Unreadable(error) => {
                assert_eq!(error.file, "runtime.json");
                assert!(error.error.contains("parse"), "{}", error.error);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_missing_stamp_is_unreadable_not_no_run() {
        // The stamp is required: a record without one is not a run that is
        // silent, it is a record that cannot be read.
        let (_scratch, dir) = scratch("runtime-no-stamp");
        let path = dir.join("runtime.json");
        std::fs::write(&path, r#"{"started_at": "2026-11-19T09:00:00Z"}"#)
            .expect("a record without its stamp");
        match read_runtime(&Located::Found(path)) {
            RuntimeRead::Unreadable(error) => {
                assert_eq!(error.file, "runtime.json");
                assert!(error.error.contains("parse"), "{}", error.error);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_project_created_after_hugo_opened_is_found_on_the_next_look() {
        // The location is not resolved once before the loop: while it is
        // absent, the tick and every key look again.
        let (_scratch, dir) = scratch("runtime-later");
        assert!(matches!(locate_runtime_at(&dir), Located::Absent));
        std::fs::create_dir_all(dir.join("coding-crew")).expect("a project");
        let found = locate_runtime_at(&dir);
        assert!(
            matches!(&found, Located::Found(path) if path.ends_with("coding-crew/runtime.json")),
            "the project is not found after it was created"
        );
    }

    #[test]
    fn it_looks_again_only_while_no_project_is_found() {
        let path = PathBuf::from("/work/project/coding-crew/runtime.json");
        let found = || Located::Found(path.clone());
        let mut located = Located::Absent;
        assert!(look_again_with(&mut located, found));
        assert!(matches!(located, Located::Found(_)));
        // A project already found is not looked for twice.
        assert!(!look_again_with(&mut located, || panic!("looked again")));
    }

    #[test]
    fn a_stopped_records_holds_do_not_hide_talitas_queue() {
        let record = Runtime {
            extra: Default::default(),
            schema_version: None,
            started_at: "2026-11-09T08:30Z".to_string(),
            updated_at: None,
            crew: vec![CrewMember {
                extra: Default::default(),
                role: Role::Builder,
                model: "m".to_string(),
                actor: None,
                holds: Some("TSK29".to_string()),
                since: None,
                state: AgentState::Idle,
            }],
            queue: Vec::new(),
            round: None,
            budget: Default::default(),
            findings: 0,
            severities: None,
            stamp: Default::default(),
        };
        let queue = vec![coding_crew_core::QueueItem {
            extra: Default::default(),
            id: "TSK29".to_string(),
            status: coding_crew_core::Status::Approved,
            claimable: true,
            overlays: Default::default(),
        }];
        let record = with_talitas_offer(record, queue, &HashMap::new());
        assert_eq!(record.crew.len(), 1, "the crew stays");
        let offered: Vec<&str> = record.claimable().map(|item| item.id.as_str()).collect();
        assert_eq!(offered, ["TSK29"]);
    }

    #[test]
    fn a_stopped_record_does_not_hold_a_task_talita_offers_the_next_run() {
        // The record's crew still holds TSK29 from the run that stopped; the
        // queue under it is talita's, and its approved task is offered.
        let (_scratch, dir) = scratch("stopped-holds");
        let project = dir.join("coding-crew");
        std::fs::create_dir_all(&project).expect("a project");
        std::fs::write(
            project.join("runtime.json"),
            r#"{"started_at":"2026-11-09T08:30Z","crew":[
                {"role":"builder","model":"m","holds":"TSK29","state":"idle"}],
                "queue":[],"stamp":{"runs":false,"why":"stopped"}}"#,
        )
        .expect("a stopped record");
        let script = dir.join("talita");
        tasks::tests::write_script(
            &script,
            "#!/bin/sh\n\
             cat <<'EOF'\n{\"ok\":true,\"data\":{\"tasks\":[{\"id\":\"TSK29\",\"status\":\"approved\",\"claimable\":true,\"priority\":\"normal\",\"depends_on\":[]}]}}\nEOF\n",
        );
        let read = read_flow(
            &Located::Found(project.join("runtime.json")),
            &mut Talita::new(&script.display().to_string()),
            "2026-12-01T15:00:00Z",
        );
        let RuntimeRead::Record(record) = read else {
            panic!("the stopped record is not drawn");
        };
        let offered: Vec<&str> = record.claimable().map(|item| item.id.as_str()).collect();
        assert_eq!(offered, ["TSK29"]);
    }

    #[test]
    fn a_stopped_queue_keeps_the_stack_and_talitas_offer_follows_it() {
        // After the stop the run's tasks keep their order and statuses, and
        // the crew keeps its rows without holds. A task talita offers that
        // the stack already lists is not listed twice; a new approved task
        // follows the stack.
        let item = |id: &str, status| coding_crew_core::QueueItem {
            extra: Default::default(),
            id: id.to_string(),
            status,
            claimable: true,
            overlays: Default::default(),
        };
        let record = Runtime {
            extra: Default::default(),
            schema_version: None,
            started_at: "2026-11-09T08:30Z".to_string(),
            updated_at: None,
            crew: vec![CrewMember {
                extra: Default::default(),
                role: Role::Builder,
                model: "m".to_string(),
                actor: None,
                holds: Some("TSK14".to_string()),
                since: None,
                state: AgentState::Idle,
            }],
            queue: vec![
                item("TSK22", coding_crew_core::Status::Done),
                item("TSK14", coding_crew_core::Status::Executing),
            ],
            round: None,
            budget: Default::default(),
            findings: 0,
            severities: None,
            stamp: coding_crew_core::Stamp {
                runs: false,
                why: Some("stopped".to_string()),
            },
        };
        let offer = vec![
            item("TSK14", coding_crew_core::Status::Executing),
            item("TSK29", coding_crew_core::Status::Approved),
        ];
        let record = with_talitas_offer(record, offer, &HashMap::new());
        let ids: Vec<&str> = record.queue.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["TSK22", "TSK14", "TSK29"]);
        assert_eq!(record.queue[1].status, coding_crew_core::Status::Executing);
        assert_eq!(record.crew[0].holds, None);
        assert_eq!(record.stamp.why.as_deref(), Some("stopped"));
    }

    #[test]
    fn a_running_batch_talita_offers_takes_its_rows_place_in_a_stopped_stack() {
        let item = |id: &str, batch: Option<&str>| {
            let mut item = coding_crew_core::QueueItem {
                extra: Default::default(),
                id: id.to_string(),
                status: coding_crew_core::Status::Approved,
                claimable: true,
                overlays: Default::default(),
            };
            item.set_batch(batch);
            item
        };
        let record = Runtime {
            extra: Default::default(),
            schema_version: None,
            started_at: "2026-11-09T08:30Z".to_string(),
            updated_at: None,
            crew: Vec::new(),
            queue: vec![
                item("TSK22", None),
                item("TSK41", Some("BAT01")),
                item("TSK42", Some("BAT01")),
            ],
            round: None,
            budget: Default::default(),
            findings: 0,
            severities: None,
            stamp: coding_crew_core::Stamp {
                runs: false,
                why: Some("stopped".to_string()),
            },
        };
        let record = with_talitas_offer(
            record,
            vec![item("BAT01", None), item("TSK29", None)],
            &HashMap::new(),
        );
        let ids: Vec<&str> = record.queue.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["TSK22", "BAT01", "TSK29"]);
        assert!(record.queue[1].claimable);
    }

    #[test]
    fn a_stopped_stack_picks_exactly_talitas_offer() {
        // (a) A row recorded in flight and not claimable that talita offers
        // as resumable takes talita's item. (b) A row recorded approved and
        // claimable that talita no longer offers is not claimable.
        let item = |id: &str, status, claimable| coding_crew_core::QueueItem {
            extra: Default::default(),
            id: id.to_string(),
            status,
            claimable,
            overlays: Default::default(),
        };
        let record = Runtime {
            extra: Default::default(),
            schema_version: None,
            started_at: "2026-11-09T08:30Z".to_string(),
            updated_at: None,
            crew: Vec::new(),
            queue: vec![
                item("TSK99", coding_crew_core::Status::Approved, true),
                item("TSK14", coding_crew_core::Status::Executing, false),
            ],
            round: None,
            budget: Default::default(),
            findings: 0,
            severities: None,
            stamp: coding_crew_core::Stamp {
                runs: false,
                why: Some("stopped".to_string()),
            },
        };
        let offer = vec![item("TSK14", coding_crew_core::Status::Executing, true)];
        let record = with_talitas_offer(record, offer, &HashMap::new());
        let ids: Vec<&str> = record.queue.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["TSK99", "TSK14"]);
        assert!(!record.queue[0].claimable, "TSK99 is not offered");
        assert!(record.queue[1].claimable, "TSK14 is resumable");
    }

    #[test]
    fn stack_refresh_takes_task_list_status() {
        // A stopped run's stack keeps its rows and their order, and each row
        // takes its state from talita's list: TSK22 is done now and reads
        // `done`, TSK14 is blocked now and reads `stuck`, and TSK07, which
        // talita no longer lists, keeps the status the record saved.
        let (_scratch, dir) = scratch("stack-refresh");
        let project = dir.join("coding-crew");
        std::fs::create_dir_all(&project).expect("a project");
        std::fs::write(
            project.join("runtime.json"),
            r#"{"started_at":"2026-11-09T08:30Z","crew":[],"queue":[
                {"id":"TSK22","status":"executing","claimable":false},
                {"id":"TSK14","status":"executing","claimable":false},
                {"id":"TSK07","status":"approved","claimable":false}],
                "stamp":{"runs":false,"why":"stopped"}}"#,
        )
        .expect("a stopped record");
        let script = dir.join("talita");
        tasks::tests::write_script(
            &script,
            "#!/bin/sh\n\
             cat <<'EOF'\n{\"ok\":true,\"data\":{\"tasks\":[{\"id\":\"TSK22\",\"status\":\"done\",\"claimable\":false,\"overlays\":{}},{\"id\":\"TSK14\",\"status\":\"approved\",\"claimable\":false,\"overlays\":{\"blocked\":{\"reason\":\"a dialog\"}}}]}}\nEOF\n",
        );
        let read = read_flow(
            &Located::Found(project.join("runtime.json")),
            &mut Talita::new(&script.display().to_string()),
            "2026-12-01T15:00:00Z",
        );
        let RuntimeRead::Record(record) = &read else {
            panic!("the stopped record is not drawn");
        };
        let row = |id: &str| {
            record
                .queue
                .iter()
                .find(|item| item.id == id)
                .unwrap_or_else(|| panic!("no row for {id}"))
        };
        assert_eq!(
            row("TSK22").status,
            coding_crew_core::Status::Done,
            "TSK22 is done in the list"
        );
        assert!(row("TSK14").overlays.blocked.is_some(), "TSK14 is blocked");
        assert_eq!(
            row("TSK07").status,
            coding_crew_core::Status::Approved,
            "TSK07 is not listed, so it keeps its saved status"
        );
        // The rows read what their state says: `done`, and `stuck`.
        let mut app = App::new(
            Theme::preset(Preset::Dark),
            IconSet::Nerd,
            config::ConfigRead::of(config::ConfigState::Config(
                coding_crew_core::Config::default(),
            )),
            None,
        );
        let mut terminal = Terminal::new(TestBackend::new(100, 40)).expect("a test terminal");
        terminal
            .draw(|frame| app.draw(frame, &read, "2026-12-01T15:00:00Z", 0))
            .expect("the window is drawn");
        let text = plain_text(terminal.backend().buffer());
        let row = |id: &str| {
            text.lines()
                .find(|line| line.contains(id))
                .unwrap_or_else(|| panic!("no row for {id}: {text}"))
                .to_string()
        };
        assert!(row("TSK22").contains("TSK22  done"), "{}", row("TSK22"));
        assert!(
            row("TSK14").contains("TSK14  stuck · blocked"),
            "{}",
            row("TSK14")
        );
    }

    #[test]
    fn the_loop_redraws_on_a_tick_when_no_catalogue_is_read() {
        // Without a tick the window waits on a key, and the record and the
        // holds it shows go stale. A catalogue read is polled faster.
        assert_eq!(next_wait(false, false), TICK);
        assert!(next_wait(true, false) < next_wait(false, false));
    }

    #[test]
    fn the_spinner_turns_faster_while_an_agent_works() {
        // An agent that works turns the spinner at its own pace; an idle crew
        // keeps the slow tick, so the loop costs little CPU when nothing runs.
        assert_eq!(next_wait(false, true), WORKING_TICK);
        assert!(next_wait(false, true) < next_wait(false, false));
        assert_eq!(next_wait(true, true), CATALOG_POLL);
    }

    #[test]
    fn only_a_working_agent_turns_the_spinner() {
        let member = |state| CrewMember {
            extra: Default::default(),
            role: Role::Builder,
            model: "m".to_string(),
            actor: None,
            holds: None,
            since: None,
            state,
        };
        let record = |crew: Vec<CrewMember>| {
            RuntimeRead::Record(Runtime {
                extra: Default::default(),
                schema_version: None,
                started_at: "2026-11-09T08:30Z".to_string(),
                updated_at: None,
                crew,
                queue: Vec::new(),
                round: None,
                budget: Default::default(),
                findings: 0,
                severities: None,
                stamp: Default::default(),
            })
        };
        assert!(!someone_works(&record(vec![member(AgentState::Idle)])));
        assert!(someone_works(&record(vec![
            member(AgentState::Idle),
            member(AgentState::Reviewing),
        ])));
        assert!(!someone_works(&RuntimeRead::Absent));
    }

    #[test]
    fn a_discovery_failure_is_not_the_empty_state() {
        let read = read_runtime(&Located::Unreadable(ReadError {
            file: "runtime.json".to_string(),
            error: "the project could not be found".to_string(),
        }));
        assert!(matches!(&read, RuntimeRead::Unreadable(_)), "{read:?}");
    }

    #[test]
    fn only_the_frame_reads_the_clock_and_a_render_is_fixed() {
        // One instant per frame, and no other clock read under `src/`: a
        // module that reads its own clock can disagree with the frame it is
        // drawn in. The render mode draws at the fixed instant the doc names.
        let clock = ["now", "_rfc3339"].concat();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut readers: Vec<String> = Vec::new();
        for entry in std::fs::read_dir(&dir).expect("the source folder") {
            let path = entry.expect("a source entry").path();
            if path.extension().and_then(|value| value.to_str()) != Some("rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("a source file");
            if source.contains(&clock) {
                readers.push(
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .expect("a file name")
                        .to_string(),
                );
            }
        }
        readers.sort();
        assert_eq!(
            readers,
            vec!["main.rs".to_string()],
            "a module outside the frame reads the clock: {readers:?}"
        );
        let main = std::fs::read_to_string(dir.join("main.rs")).expect("main.rs");
        assert_eq!(
            main.matches(&clock).count(),
            1,
            "the loop is the one clock read; a render is fixed"
        );
        let doc = include_str!("../../../docs/hugo/screens.md");
        assert!(
            doc.contains(RENDER_NOW),
            "the doc does not name the instant"
        );
    }
}
