//! Starting the orchestrator: hugo opens a tab in the multiplexer it runs in,
//! starts the agent the configuration names, and prompts it to run
//! `talita --skill orchestrator` over the queue. The loop is the orchestrator's;
//! hugo only starts it.
//!
//! The mux is a trait, so the start names no mux's commands: it asks for a
//! tab, an agent and a prompt, and reads what the mux answers. The launch is
//! run from a thread the window does not wait on, and the tests stand a fake
//! mux in for herdr — one set of tests runs the real start against a scripted
//! herdr.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;

use coding_crew_core::actor::{Role, mint_session};
use coding_crew_core::catalog::bounded_reason;
use coding_crew_core::config::MuxKind;

use crate::mux::{AgentState, ENV_MUX, Herdr, Mux, PromptAnswer, Rex, Unchosen, configured};

/// The label of the orchestrator's tab, and the name of its agent in the mux.
pub const ORCHESTRATOR: &str = "orchestrator";

/// How long the launch's prompt call may take to show the orchestrator
/// working. herdr waits five seconds of a prompt sent from idle for that
/// activity; the rest is the submission.
const PROMPT_TIMEOUT: Duration = Duration::from_millis(15_000);

/// The environment talita reads the orchestrator's identity from (ADR 0015).
const ENV_ACTOR: &str = "TALITA_ACTOR";
const ENV_ROLE: &str = "TALITA_ROLE";
const ENV_SESSION: &str = "TALITA_SESSION";
/// The harness's own session id, minted here so the orchestrator's first write
/// records it (ADR 0021).
const ENV_NATIVE: &str = "TALITA_NATIVE_SESSION";
/// The variable a tab's commands look their tools up in: the tab is opened
/// with hugo's own PATH, the one `s` checked `hugo` and `talita` on.
pub const ENV_PATH: &str = "PATH";

/// What a start needs: the agent kind, the invocation that starts the agent
/// in its harness, the project's root, and the queue's task ids in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRequest {
    /// The agent kind the mux starts the harness as.
    pub kind: String,
    /// The arguments that start the agent in its harness, as the mux takes
    /// them after `--`.
    pub args: Vec<String>,
    /// The environment the agent's tab is opened with: a harness that reads
    /// its model from it needs it set before the agent starts.
    pub env: Vec<(String, String)>,
    /// The project's root: the folder the tab opens in.
    pub project: PathBuf,
    /// The queue's task ids, in the order the record holds them.
    pub tasks: Vec<String>,
}

/// A started orchestrator: the tab it runs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launched {
    pub tab: String,
}

/// What a resume opens: a tab labelled `label`, the harness kind started in
/// its pane, and the command that opens the saved session. The human takes the
/// tab from there; hugo prompts nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeRequest {
    pub label: String,
    pub kind: String,
    pub args: Vec<String>,
    pub project: PathBuf,
}

/// Whether a prompt reached the orchestrator, given what the mux answered to
/// it and the orchestrator's state after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prompted {
    /// The orchestrator took it: it is working on it, or blocked on a dialog
    /// it raised after taking it.
    Taken,
    /// It is still idle, so the prompt did not reach it: it goes once more.
    Again,
    /// Neither: the orchestrator's state is not known.
    Refused,
}

/// The step after a prompt the mux did not take. A prompt the mux rejected
/// before it sent anything was not delivered, so it is refused. Any other
/// failed prompt is taken when the agent is working, blocked or gone (a
/// timed-out prompt may have reached a harness that then raised a dialog);
/// left idle, it is sent once more; in any other state, or idle after the
/// resend, it is not taken and the error stands.
fn prompted(rejected: bool, state: Option<AgentState>, resent: bool) -> Prompted {
    match (rejected, state) {
        (true, _) => Prompted::Refused,
        (false, Some(AgentState::Working | AgentState::Blocked | AgentState::Gone)) => {
            Prompted::Taken
        }
        (false, Some(AgentState::Idle)) if !resent => Prompted::Again,
        _ => Prompted::Refused,
    }
}

/// What a start found: an orchestrator started, or one already named in the
/// mux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    Started(Launched),
    AlreadyRunning,
}

/// The orchestrator's talita identity, for its tab's environment. hugo mints
/// the session at `s` (Q7), so the agent never handles it: the actor is the
/// agent's name in the mux, and the role is the orchestrator's. Each call mints
/// a fresh session. `native` is the harness's own session id, when its harness
/// takes one: a closed tab then loses no transcript (ADR 0021).
pub fn orchestrator_identity(native: Option<&str>) -> Vec<(String, String)> {
    let mut env = vec![
        (ENV_ACTOR.to_string(), ORCHESTRATOR.to_string()),
        (
            ENV_ROLE.to_string(),
            Role::Orchestrator.as_str().to_string(),
        ),
        (
            ENV_SESSION.to_string(),
            mint_session(Role::Orchestrator.as_str(), ORCHESTRATOR),
        ),
    ];
    if let Some(native) = native {
        env.push((ENV_NATIVE.to_string(), native.to_string()));
    }
    env
}

/// The rule that resolves a kind to the backend it chooses against what hosts
/// hugo.
type Choose = Box<dyn Fn(MuxKind, bool, bool) -> Result<Arc<dyn Mux>, Unchosen> + Send + Sync>;

/// How `s` finds the mux it starts the orchestrator through: which muxes host
/// hugo, and the backend the session's `[mux] kind` chooses against them
/// (ADR 0027 decision 1). The environment's own by default; a test stands its
/// own in, so a start can be watched without a multiplexer.
pub struct Muxes {
    /// Which muxes host hugo: rex, then herdr.
    hosts: fn() -> (bool, bool),
    /// The backend a kind resolves to against what hosts hugo.
    choose: Choose,
}

impl Muxes {
    /// A test's stand-in: what hosts hugo, and the backend a kind resolves to
    /// against it.
    #[cfg(test)]
    pub(crate) fn standing_in(
        hosts: fn() -> (bool, bool),
        choose: impl Fn(MuxKind, bool, bool) -> Result<Arc<dyn Mux>, Unchosen> + Send + Sync + 'static,
    ) -> Self {
        Self {
            hosts,
            choose: Box::new(choose),
        }
    }

    /// Which muxes host hugo: rex, then herdr.
    pub fn hosts(&self) -> (bool, bool) {
        (self.hosts)()
    }

    /// The mux `kind` chooses, or why it leaves hugo none to start through.
    pub fn chosen(&self, kind: MuxKind) -> Result<Arc<dyn Mux>, Unchosen> {
        let (rex, herdr) = self.hosts();
        (self.choose)(kind, rex, herdr)
    }
}

/// The muxes hugo finds in its own environment: rex hosts hugo when
/// `REX_BLOCK` is set, herdr when herdr says so, and the backend is the one
/// the mux module's rule chooses.
pub fn from_env() -> Muxes {
    Muxes {
        hosts: || (Rex::from_env().hosted(), Herdr::from_env().hosted()),
        choose: Box::new(choose),
    }
}

/// No mux at all: a window that is not in one. `s` says why and starts
/// nothing, and a plain render draws the same screen in every pane.
pub fn none() -> Muxes {
    Muxes {
        hosts: || (false, false),
        choose: Box::new(choose),
    }
}

/// The backend the mux module's rule chooses for a kind, against what hosts
/// hugo.
fn choose(kind: MuxKind, rex: bool, herdr: bool) -> Result<Arc<dyn Mux>, Unchosen> {
    configured(kind, rex, herdr).map(Arc::from)
}

/// Start the orchestrator unless the mux already names one. This is what the
/// window's thread runs: the check and the start are both the mux's, so both
/// run off the window's thread.
pub fn start(mux: &dyn Mux, req: &LaunchRequest) -> Result<Start> {
    if mux.agent_named(ORCHESTRATOR).map_err(bounded)? {
        return Ok(Start::AlreadyRunning);
    }
    start_orchestrator(mux, req).map(Start::Started)
}

/// The mux's own words for a failure, held to the size a window can draw: a
/// JSON error's code and message when the text is one, otherwise its first
/// line, cut to [`coding_crew_core::catalog::REASON_LIMIT`] characters with an
/// ellipsis, as a failed catalogue read's reason is. A mux that fails with a
/// command's whole stderr or stdout is the same kind of text from the same kind
/// of source, and the note wraps it on every frame.
fn bounded(error: anyhow::Error) -> anyhow::Error {
    anyhow::anyhow!("{}", bounded_reason(&format!("{error:#}")))
}

/// Open a tab for a saved session and start the harness on its resume command.
/// The tab is the audit's: the human takes it, and hugo prompts nothing.
///
/// A mux that opened the tab and then failed leaves it open: the error names
/// the tab it left behind, as a failed start's does.
pub fn resume(mux: &dyn Mux, req: &ResumeRequest) -> Result<Launched> {
    let tab = mux
        .tab_open(&req.label, &req.project, &[])
        .map_err(|failure| match failure.tab {
            Some(tab) => after_resume(&tab, failure.error),
            None => bounded(failure.error),
        })?;
    mux.agent_start(&req.label, &req.kind, &tab.pane, &req.args)
        .map_err(|error| after_resume(&tab.tab, error))?;
    Ok(Launched { tab: tab.tab })
}

/// The error for a resume that failed once its tab was open: the reason leads,
/// bounded as a failed start's is, then the tab it left open.
fn after_resume(tab: &str, error: anyhow::Error) -> anyhow::Error {
    anyhow::anyhow!(
        "{}; tab {tab} is open",
        bounded_reason(&format!("{error:#}"))
    )
}

/// Open the orchestrator's tab, start its agent in it, and prompt it.
fn start_orchestrator(mux: &dyn Mux, req: &LaunchRequest) -> Result<Launched> {
    let text = prompt(req);
    // The tab names the mux hugo chose: the orchestrator's verbs answer from
    // it for the whole run, so a setting changed mid-run does not move the run
    // (ADR 0027 decision 3).
    let mut env = req.env.clone();
    env.push((ENV_MUX.to_string(), mux.name().to_string()));
    // The tab is open from here on: a failure after it names the tab, so the
    // human can see what was left behind. An agent that started but was not
    // prompted is named in the mux, so `s` will not prompt it: the error
    // carries the prompt to send by hand.
    let after = |tab: &str, error: anyhow::Error| {
        after_tab(
            mux,
            tab,
            mux.agent_named(ORCHESTRATOR).unwrap_or(true),
            &text,
            error,
        )
    };
    // A mux that opened the tab and then failed leaves it open: that failure
    // is one after the tab, like a start or a prompt that fails.
    let tab = mux
        .tab_open(ORCHESTRATOR, &req.project, &env)
        .map_err(|failure| match failure.tab {
            Some(tab) => after(&tab, failure.error),
            None => bounded(failure.error),
        })?;
    mux.agent_start(ORCHESTRATOR, &req.kind, &tab.pane, &req.args)
        .map_err(|error| after(&tab.tab, error))?;
    match prompt_orchestrator(mux, &text) {
        Ok(()) => Ok(Launched { tab: tab.tab }),
        Err(PromptFailure::ByHand(error)) => Err(after(&tab.tab, error)),
        Err(PromptFailure::Typed(error)) => Err(typed_after_tab(&tab.tab, error)),
    }
}

/// The error for a prompt that stands typed in the orchestrator's pane,
/// unsubmitted. The prompt by hand would type it a second time, so the error
/// names the tab and says what is left to do: send enter. The reason leads,
/// bounded as a failed catalogue read's is.
fn typed_after_tab(tab: &str, error: anyhow::Error) -> anyhow::Error {
    anyhow::anyhow!(
        "{}; tab {tab} is open; the prompt is typed in {ORCHESTRATOR}'s pane, so send it only enter: typing it again would leave it there twice",
        bounded_reason(&format!("{error:#}"))
    )
}

/// Prompt the orchestrator to run the skill, and confirm it took the prompt.
/// The mux answers from a TUI that may not be ready yet: the call waits for
/// the orchestrator to be seen working or blocked within the launch's own
/// budget, and a prompt it did not take leaves the agent idle, and is sent
/// once more. The error of a prompt still not taken stands, and `after_tab`
/// names the prompt to send by hand.
fn prompt_orchestrator(mux: &dyn Mux, text: &str) -> Result<(), PromptFailure> {
    let mut resent = false;
    loop {
        let answer = mux.agent_prompt(
            ORCHESTRATOR,
            text,
            &[AgentState::Working, AgentState::Blocked],
            PROMPT_TIMEOUT,
        );
        // An agent the mux would not prompt because it is already working was
        // sent nothing: the error stands, as a rejected prompt's does.
        let (rejected, error) = match answer {
            PromptAnswer::Taken => return Ok(()),
            PromptAnswer::Busy { error } => (true, error),
            // The text stands in the orchestrator's pane, unsubmitted: sending
            // it again would leave it there twice, so nothing goes again.
            PromptAnswer::Typed { error } => return Err(PromptFailure::Typed(error)),
            PromptAnswer::Refused { rejected, error } => (rejected, error),
        };
        let state = mux.agent_state(ORCHESTRATOR);
        match prompted(rejected, state, resent) {
            Prompted::Taken => return Ok(()),
            Prompted::Again => resent = true,
            Prompted::Refused => return Err(PromptFailure::ByHand(error)),
        }
    }
}

/// Why the orchestrator was not prompted as asked.
#[derive(Debug)]
enum PromptFailure {
    /// No text stands in the pane: the error carries the prompt to send by
    /// hand, as a failed start's does.
    ByHand(anyhow::Error),
    /// The text stands in the pane, unsubmitted: it must not be typed again,
    /// so the error says to send enter instead.
    Typed(anyhow::Error),
}

/// The error for a start that failed once its tab was open. The reason leads,
/// so the mux's own words are read first — its first line, cut to
/// [`coding_crew_core::catalog::REASON_LIMIT`] characters, as a failed catalogue
/// read's reason is; then the tab is named, and, when the mux may name the
/// orchestrator, the prompt to send by hand — `s` will refuse to start a second
/// one. `named` is true when
/// the check failed too: it is not known that nothing is named.
fn after_tab(
    mux: &dyn Mux,
    tab: &str,
    named: bool,
    text: &str,
    error: anyhow::Error,
) -> anyhow::Error {
    let reason = bounded_reason(&format!("{error:#}"));
    if named {
        anyhow::anyhow!(
            "{reason}; tab {tab} is open; if the orchestrator is named in {}, send it the prompt by hand: {}",
            mux.name(),
            mux.prompt_by_hand(ORCHESTRATOR, text)
        )
    } else {
        anyhow::anyhow!("{reason}; tab {tab} is open")
    }
}

/// The prompt the orchestrator is started with: its role, the skill that holds
/// it, the project it runs in, and the work in order.
pub fn prompt(req: &LaunchRequest) -> String {
    format!(
        "You are the orchestrator for this session. Run `talita --skill orchestrator`: it prints your crew and the orchestrator's skill. That skill is your role and your instructions until the run ends. Project: {}. Work, in order: {}.",
        req.project.display(),
        req.tasks.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mux::{
        BLOCKED, FakeMux, NAMED_BLOCKED, NAMED_IDLE, NOT_FOUND, STALLED, Scripted, TAB,
        TAB_WITHOUT_PANE, answered, refusing,
    };
    use coding_crew_core::actor::{
        AGENT_NAME_MAX, builder_name, is_agent_name, reviewer_name, run_tag,
    };
    use coding_crew_core::crew::shell_word;

    fn request() -> LaunchRequest {
        LaunchRequest {
            kind: "claude".to_string(),
            args: vec![
                "--model".to_string(),
                "claude-opus-5-5".to_string(),
                "--effort".to_string(),
                "medium".to_string(),
            ],
            env: Vec::new(),
            project: PathBuf::from("/work/project"),
            tasks: vec!["TSK10".to_string(), "TSK29".to_string()],
        }
    }

    #[test]
    fn a_mux_that_fails_with_a_log_is_named_by_its_first_line() {
        // The mux fails with a command's whole stderr: the start's error names
        // its first line, cut short as a failed read's reason is, so the note
        // that wraps it does not carry the log — and the tab and prompt by hand
        // still follow it.
        let log = "x".repeat(200_000);
        let fake = FakeMux {
            error: Some(format!("the agent is gone\n{log}")),
            named_after_start: true,
            ..Default::default()
        };
        let error = start(&fake, &request()).expect_err("the start fails");
        let message = format!("{error:#}");
        assert!(message.contains("the agent is gone"), "{message}");
        assert!(!message.contains("xxxx"), "the error carried the log");
        assert!(
            message.chars().count() < 800,
            "the error took {} characters",
            message.chars().count()
        );
        assert!(message.contains("tab w1:t3 is open"), "{message}");
        assert!(message.contains("send it the prompt by hand"), "{message}");
    }

    #[test]
    fn a_check_that_fails_with_a_log_is_named_by_its_first_line() {
        let log = "x".repeat(200_000);
        let fake = FakeMux {
            check_error: Some(format!("the mux cannot say\n{log}")),
            ..Default::default()
        };
        let error = start(&fake, &request()).expect_err("the check fails");
        assert_eq!(format!("{error}"), "the mux cannot say");
    }

    #[test]
    fn every_minted_session_yields_a_letter_led_run_tag() {
        // The run tag is the last six characters of the session, and it opens
        // every agent's name; the mux refuses a name that starts with a digit.
        for _ in 0..500 {
            let session = mint_session(Role::Orchestrator.as_str(), ORCHESTRATOR);
            let tag = run_tag(&session);
            assert_eq!(tag.len(), 6, "{session}");
            assert!(is_agent_name(&tag), "{session}: {tag}");
        }
        // A session minted before that rule may start its last six with a
        // digit: the digit becomes the letter it stands for.
        assert_eq!(run_tag("ses-runner-k3f9ds-b-tsk04-0-2abcde"), "aabcde");
        assert_eq!(run_tag("ses-runner-x-7abcde"), "fabcde");
    }

    #[test]
    fn every_agent_name_the_flows_rules_form_is_one_the_mux_takes() {
        // Every shape the rule can form: tags from minted and older sessions,
        // plain, child and long task ids, each job number, each attempt.
        let tags = [
            "k3f9ds".to_string(),
            run_tag("ses-runner-x-2abcde"),
            run_tag("ses-orchestrator-orchestrator-zzzzz7"),
        ];
        let long = format!("TSK{}", "9".repeat(40));
        let tasks = [
            "TSK01",
            "TSK03.1",
            "TSK100",
            "TSK9999.99",
            "TSK03.1.2",
            long.as_str(),
        ];
        for tag in &tags {
            for task in tasks {
                for k in [0, 1, 12] {
                    for attempt in [1, 2, 10] {
                        let name = builder_name(tag, task, k, attempt);
                        assert!(is_agent_name(&name), "{name}");
                    }
                }
            }
            for attempt in [1, 2, 10] {
                let name = reviewer_name(tag, attempt);
                assert!(is_agent_name(&name), "{name}");
            }
        }
        // The shapes the examples use: the child's `.` becomes `-`, and a
        // taken name takes the next suffix.
        assert_eq!(builder_name("k3f9ds", "TSK04", 0, 1), "k3f9ds-b-tsk04-0");
        assert_eq!(
            builder_name("k3f9ds", "TSK03.1", 1, 2),
            "k3f9ds-b-tsk03-1-1-2"
        );
        assert_eq!(reviewer_name("k3f9ds", 1), "k3f9ds-r");
        assert_eq!(reviewer_name("k3f9ds", 2), "k3f9ds-r-2");
        // The check is the name rule's, not a tautology.
        for refused in ["2abcde", "k3f9ds-b-tsk03.1-0", "K3f9ds", ""] {
            assert!(!is_agent_name(refused), "{refused}");
        }
        assert!(!is_agent_name(&"a".repeat(AGENT_NAME_MAX + 1)));
    }

    #[test]
    fn the_orchestrator_is_minted_a_session_and_named_in_its_tab() {
        // The env hugo builds: the actor and role talita reads, and a session
        // minted as `talita session new` mints it.
        let env = orchestrator_identity(None);
        let value = |key: &str| {
            env.iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
                .unwrap_or_else(|| panic!("{key} is not in {env:?}"))
        };
        assert_eq!(value("TALITA_ACTOR"), "orchestrator");
        assert_eq!(value("TALITA_ROLE"), "orchestrator");
        let session = value("TALITA_SESSION");
        let suffix = session
            .strip_prefix("ses-orchestrator-orchestrator-")
            .unwrap_or_else(|| panic!("{session}"));
        assert_eq!(suffix.len(), 12, "{session}");
        assert!(
            suffix.chars().all(|c| matches!(c, 'a'..='z' | '2'..='7')),
            "{session}"
        );
        assert_eq!(env.len(), 3, "{env:?}");
    }

    #[test]
    fn the_orchestrators_native_id_is_in_its_tabs_environment() {
        // The id the harness starts under, minted before the tab opens: the
        // orchestrator's first write records it (ADR 0021).
        let env = orchestrator_identity(Some("ses_0b6f2a3c-1d4e-4f50-8a9b-0c1d2e3f4a5b"));
        let native = env
            .iter()
            .find(|(key, _)| key == "TALITA_NATIVE_SESSION")
            .map(|(_, value)| value.clone());
        assert_eq!(
            native.as_deref(),
            Some("ses_0b6f2a3c-1d4e-4f50-8a9b-0c1d2e3f4a5b")
        );
        assert_eq!(env.len(), 4, "{env:?}");
        // A harness with no session flag names none: its id is read after the
        // start, not invented here.
        assert!(
            orchestrator_identity(None)
                .iter()
                .all(|(key, _)| key != "TALITA_NATIVE_SESSION")
        );
    }

    #[test]
    fn each_start_mints_a_fresh_orchestrator_session() {
        let session = |env: Vec<(String, String)>| {
            env.into_iter()
                .find(|(key, _)| key == "TALITA_SESSION")
                .map(|(_, value)| value)
        };
        assert_ne!(
            session(orchestrator_identity(None)),
            session(orchestrator_identity(None))
        );
    }

    #[test]
    fn a_prompt_the_mux_took_is_taken_without_asking_the_state() {
        // The mux returns once the agent is working: nothing is read after it.
        let fake = FakeMux::default();
        assert!(prompt_orchestrator(&fake, "run the skill").is_ok());
        assert_eq!(fake.prompts().len(), 1);
    }

    #[test]
    fn a_prompt_the_mux_would_not_send_to_a_working_orchestrator_is_refused_and_not_sent_again() {
        // The mux would not prompt an orchestrator that is already working, and
        // sent nothing: the start is refused, the prompt does not go again —
        // the orchestrator reads idle, which a prompt the mux did not take
        // would send once more — and the error carries the prompt to send by
        // hand.
        let fake = FakeMux {
            prompt_error: Some(
                "orchestrator is working, and rex cannot queue a prompt behind the one it runs"
                    .to_string(),
            ),
            busy: true,
            state: Some(AgentState::Idle),
            named_after_start: true,
            ..Default::default()
        };
        let req = request();
        let error = start(&fake, &req).expect_err("the prompt is refused");
        let text = format!("{error:#}");
        assert!(
            text.starts_with("orchestrator is working, and rex cannot queue a prompt behind the one it runs; tab w1:t3 is open; "),
            "{text}"
        );
        assert!(text.contains(&shell_word(&prompt(&req))), "{text}");
        let prompts = fake.prompts();
        assert_eq!(prompts.len(), 1, "{prompts:?}");
    }

    #[test]
    fn a_prompt_that_stands_typed_in_the_pane_is_not_sent_again_and_says_to_send_enter() {
        // The text stands in the orchestrator's pane, unsubmitted: the prompt
        // does not go again, and the error says what is left to do — send
        // enter — rather than naming a prompt that would type it twice.
        let fake = FakeMux {
            prompt_error: Some(
                "the prompt to orchestrator is typed in its pane, but enter was not sent after 3 tries"
                    .to_string(),
            ),
            typed: true,
            state: Some(AgentState::Idle),
            named_after_start: true,
            ..Default::default()
        };
        let req = request();
        let error = start(&fake, &req).expect_err("the prompt is not submitted");
        let text = format!("{error:#}");
        assert!(text.contains("send it only enter"), "{text}");
        assert!(
            !text.contains(&shell_word(&prompt(&req))),
            "the prompt by hand would type it twice: {text}"
        );
        let prompts = fake.prompts();
        assert_eq!(prompts.len(), 1, "{prompts:?}");
    }

    #[test]
    fn a_prompt_left_idle_is_sent_once_more_and_then_it_is_refused() {
        assert_eq!(
            prompted(false, Some(AgentState::Idle), false),
            Prompted::Again
        );
        assert_eq!(
            prompted(false, Some(AgentState::Idle), true),
            Prompted::Refused
        );
    }

    #[test]
    fn a_prompt_that_failed_is_taken_when_the_orchestrator_is_working_blocked_or_gone() {
        assert_eq!(
            prompted(false, Some(AgentState::Working), false),
            Prompted::Taken
        );
        assert_eq!(
            prompted(false, Some(AgentState::Gone), true),
            Prompted::Taken
        );
        // A prompt taken into a permission dialog: the orchestrator is running,
        // so a resend would queue the prompt twice.
        assert_eq!(
            prompted(false, Some(AgentState::Blocked), false),
            Prompted::Taken
        );
        assert_eq!(
            prompted(false, Some(AgentState::Blocked), true),
            Prompted::Taken
        );
    }

    #[test]
    fn a_prompt_the_mux_rejected_before_input_is_refused_even_when_blocked() {
        // The mux rejects a prompt to an agent already blocked before any input
        // is sent: the prompt never reached the orchestrator, so it is not taken.
        assert_eq!(
            prompted(true, Some(AgentState::Blocked), false),
            Prompted::Refused
        );
        assert_eq!(
            prompted(true, Some(AgentState::Blocked), true),
            Prompted::Refused
        );
    }

    #[test]
    fn a_timed_out_prompt_is_taken_when_the_orchestrator_is_blocked() {
        // A timeout does not say the prompt was rejected: it may have been
        // taken before the dialog came up.
        assert_eq!(
            prompted(false, Some(AgentState::Blocked), false),
            Prompted::Taken
        );
    }

    #[test]
    fn a_prompt_is_refused_when_the_orchestrator_state_is_unknown() {
        // The error carries the prompt for the human.
        assert_eq!(prompted(false, None, false), Prompted::Refused);
    }

    #[test]
    fn the_prompt_names_the_role_the_skill_the_project_and_the_work_in_order() {
        let text = prompt(&request());
        assert!(
            text.contains("You are the orchestrator for this session."),
            "{text}"
        );
        assert!(text.contains("`talita --skill orchestrator`"), "{text}");
        assert!(text.contains("Project: /work/project."), "{text}");
        assert!(text.contains("Work, in order: TSK10, TSK29."), "{text}");
    }

    #[test]
    fn the_prompt_hands_a_batch_by_its_id_in_its_place_among_the_work() {
        let mut req = request();
        req.tasks = vec![
            "TSK10".to_string(),
            "BAT01".to_string(),
            "TSK29".to_string(),
        ];
        let text = prompt(&req);
        assert!(
            text.contains("Work, in order: TSK10, BAT01, TSK29."),
            "{text}"
        );
    }

    #[test]
    fn a_start_hands_the_request_to_the_mux() {
        let fake = FakeMux::default();
        let req = request();
        let started = start(&fake, &req).expect("the start");
        assert_eq!(
            started,
            Start::Started(Launched {
                tab: "w1:t3".to_string()
            })
        );
        let tabs = fake.tabs();
        assert_eq!(tabs.len(), 1, "{tabs:?}");
        assert_eq!(tabs[0].label, ORCHESTRATOR);
        assert_eq!(tabs[0].cwd, req.project);
        // The tab carries the environment the request asked for; what hugo
        // adds to it is the mux's own name.
        assert_eq!(&tabs[0].env[..req.env.len()], req.env.as_slice());
        let starts = fake.starts();
        assert_eq!(starts.len(), 1, "{starts:?}");
        assert_eq!(starts[0].name, ORCHESTRATOR);
        assert_eq!(starts[0].kind, req.kind);
        assert_eq!(starts[0].pane, "w1:p9");
        assert_eq!(starts[0].args, req.args);
        let prompts = fake.prompts();
        assert_eq!(prompts.len(), 1, "{prompts:?}");
        assert_eq!(prompts[0].name, ORCHESTRATOR);
        assert_eq!(prompts[0].text, prompt(&req));
    }

    #[test]
    fn the_tab_names_its_mux() {
        // HUGO_MUX names the mux hugo chose, so the orchestrator's verbs answer
        // from it for the whole run (ADR 0027 decision 3). The environment the
        // caller asked for is still the tab's.
        let fake = FakeMux::default();
        let mut req = request();
        req.env = vec![("TALITA_MODEL".to_string(), "m".to_string())];
        start(&fake, &req).expect("the start");
        let tabs = fake.tabs();
        assert_eq!(tabs.len(), 1, "{tabs:?}");
        assert_eq!(
            tabs[0].env,
            vec![
                ("TALITA_MODEL".to_string(), "m".to_string()),
                ("HUGO_MUX".to_string(), "fake".to_string()),
            ]
        );

        // herdr's own command carries it: `--env HUGO_MUX=herdr`.
        let herdr = Scripted::new(
            "tab-mux",
            &[
                refusing("", NOT_FOUND),
                answered(TAB),
                answered(""),
                answered(""),
            ],
        );
        start(&herdr.herdr(), &req).expect("the start");
        let calls = herdr.calls();
        assert!(calls[1].contains("--env HUGO_MUX=herdr"), "{calls:?}");
    }

    #[test]
    fn an_orchestrator_the_mux_already_names_is_not_started_again() {
        let fake = FakeMux {
            named: true,
            ..Default::default()
        };
        assert_eq!(
            start(&fake, &request()).expect("the check"),
            Start::AlreadyRunning
        );
        assert!(fake.tabs().is_empty());
        assert!(fake.starts().is_empty());
        assert!(fake.prompts().is_empty());
    }

    #[test]
    fn a_start_that_fails_is_returned_with_its_error() {
        let fake = FakeMux {
            error: Some("no pane".to_string()),
            ..Default::default()
        };
        let error = start(&fake, &request()).expect_err("the start fails");
        let text = format!("{error:#}");
        assert_eq!(text, "no pane; tab w1:t3 is open");
    }

    /// A resume of a saved session: its own label, the harness kind, and the
    /// command the table builds.
    fn resume_request() -> ResumeRequest {
        ResumeRequest {
            label: "resume-k3f9ds-b-tsk04-0".to_string(),
            kind: "claude".to_string(),
            args: vec![
                "--resume".to_string(),
                "0b6f2a3c-1d4e-4f50-8a9b-0c1d2e3f4a5b".to_string(),
            ],
            project: PathBuf::from("/work/project"),
        }
    }

    #[test]
    fn a_resume_opens_its_own_tab_and_starts_the_harness_on_the_saved_session() {
        // The tab is the audit's: the harness starts with the resume command
        // and hugo prompts nothing, so the human takes the tab as it is.
        let fake = FakeMux::default();
        let req = resume_request();
        assert_eq!(
            resume(&fake, &req).expect("the resume"),
            Launched {
                tab: "w1:t3".to_string()
            }
        );
        let tabs = fake.tabs();
        assert_eq!(tabs.len(), 1, "{tabs:?}");
        assert_eq!(tabs[0].label, req.label);
        assert_eq!(tabs[0].cwd, req.project);
        assert!(tabs[0].env.is_empty(), "{tabs:?}");
        let starts = fake.starts();
        assert_eq!(starts.len(), 1, "{starts:?}");
        assert_eq!(starts[0].name, req.label);
        assert_eq!(starts[0].kind, req.kind);
        assert_eq!(starts[0].args, req.args);
        assert!(fake.prompts().is_empty());
    }

    #[test]
    fn a_resume_that_fails_after_the_tab_names_the_tab_it_left_open() {
        let fake = FakeMux {
            error: Some("no pane".to_string()),
            ..Default::default()
        };
        let error = resume(&fake, &resume_request()).expect_err("the resume fails");
        assert_eq!(format!("{error:#}"), "no pane; tab w1:t3 is open");
    }

    #[test]
    fn a_check_the_mux_cannot_answer_starts_nothing() {
        // An error from the check is not "not named": a tab opened on a
        // failed check could be a second orchestrator.
        let fake = FakeMux {
            check_error: Some("the name check timed out after 10s".to_string()),
            ..Default::default()
        };
        let error = start(&fake, &request()).expect_err("the check fails");
        assert!(error.to_string().contains("timed out"), "{error}");
        assert!(fake.tabs().is_empty());
    }

    #[test]
    fn a_failed_start_names_the_prompt_when_the_mux_may_name_the_orchestrator() {
        // An agent that started but was not prompted is named, and `s` will
        // refuse: the error must carry the prompt to send it by hand.
        let error = after_tab(
            &FakeMux::default(),
            "w1:t3",
            true,
            &prompt(&request()),
            anyhow::anyhow!("the agent start timed out"),
        );
        let text = format!("{error:#}");
        assert!(
            text.starts_with("the agent start timed out; tab w1:t3 is open; "),
            "{text}"
        );
        assert!(text.contains("named in fake"), "{text}");
        assert!(text.contains(&shell_word(&prompt(&request()))), "{text}");
    }

    #[test]
    fn a_failed_start_says_only_that_the_tab_is_open_when_nothing_is_named() {
        let error = after_tab(
            &FakeMux::default(),
            "w1:t3",
            false,
            &prompt(&request()),
            anyhow::anyhow!("no pane"),
        );
        let text = format!("{error:#}");
        assert_eq!(text, "no pane; tab w1:t3 is open");
        assert!(!text.contains("prompt"), "{text}");
    }

    #[test]
    fn a_start_opens_the_tab_starts_the_agent_and_prompts_it_once() {
        let herdr = Scripted::new(
            "accepted",
            &[
                refusing("", NOT_FOUND),
                answered(TAB),
                answered(""),
                answered(""),
            ],
        );
        let started = start(&herdr.herdr(), &request()).expect("the start");
        assert_eq!(
            started,
            Start::Started(Launched {
                tab: "w1:t3".to_string()
            })
        );
        let calls = herdr.calls();
        assert_eq!(calls.len(), 4, "{calls:?}");
        assert_eq!(calls[0], "agent get orchestrator");
        assert!(
            calls[1].starts_with("tab create --workspace w1"),
            "{calls:?}"
        );
        assert!(
            calls[2].starts_with("agent start orchestrator"),
            "{calls:?}"
        );
        assert!(
            calls[3].starts_with("agent prompt orchestrator"),
            "{calls:?}"
        );
    }

    #[test]
    fn agent_not_found_on_stdout_is_not_named_either() {
        // herdr's version that writes the error on stdout, not stderr.
        let herdr = Scripted::new(
            "not-found-stdout",
            &[
                refusing(NOT_FOUND, ""),
                answered(TAB),
                answered(""),
                answered(""),
            ],
        );
        assert!(start(&herdr.herdr(), &request()).is_ok());
        assert_eq!(herdr.calls().len(), 4, "{:?}", herdr.calls());
    }

    #[test]
    fn a_prompt_left_idle_is_sent_once_more() {
        let herdr = Scripted::new(
            "resend",
            &[
                refusing("", NOT_FOUND),
                answered(TAB),
                answered(""),
                refusing("", STALLED),
                answered(NAMED_IDLE),
                answered(""),
            ],
        );
        assert!(start(&herdr.herdr(), &request()).is_ok());
        let calls = herdr.calls();
        assert_eq!(calls.len(), 6, "{calls:?}");
        assert_eq!(
            calls
                .iter()
                .filter(|c| c.starts_with("agent prompt"))
                .count(),
            2,
            "{calls:?}"
        );
    }

    #[test]
    fn a_prompt_still_idle_after_the_resend_is_refused_and_names_the_tab() {
        let herdr = Scripted::new(
            "refused",
            &[
                refusing("", NOT_FOUND),
                answered(TAB),
                answered(""),
                refusing("", STALLED),
                answered(NAMED_IDLE),
                refusing("", STALLED),
                answered(NAMED_IDLE),
                // The failure's own check: the orchestrator is named now.
                answered(NAMED_IDLE),
            ],
        );
        let error = start(&herdr.herdr(), &request()).expect_err("the prompt is refused");
        let text = format!("{error:#}");
        let (reason, rest) = text
            .split_once("; tab w1:t3 is open; ")
            .unwrap_or_else(|| panic!("{text}"));
        assert!(reason.contains("agent_prompt_stalled"), "{text}");
        assert!(rest.contains("herdr agent prompt orchestrator"), "{text}");
        assert_eq!(herdr.calls().len(), 8, "{:?}", herdr.calls());
    }

    #[test]
    fn a_prompt_refused_as_blocked_before_input_is_not_taken() {
        let herdr = Scripted::new(
            "blocked-before-input",
            &[
                refusing("", NOT_FOUND),
                answered(TAB),
                answered(""),
                refusing("", BLOCKED),
                answered(NAMED_BLOCKED),
                answered(NAMED_BLOCKED),
            ],
        );
        let error = start(&herdr.herdr(), &request()).expect_err("the prompt is refused");
        assert!(format!("{error:#}").contains("agent_blocked"), "{error:#}");
        let calls = herdr.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|c| c.starts_with("agent prompt"))
                .count(),
            1,
            "a refused prompt is not sent again: {calls:?}"
        );
    }

    #[test]
    fn a_prompt_that_timed_out_is_taken_when_the_orchestrator_is_blocked() {
        let herdr = Scripted::new(
            "blocked-after-prompt",
            &[
                refusing("", NOT_FOUND),
                answered(TAB),
                answered(""),
                refusing("", STALLED),
                answered(NAMED_BLOCKED),
            ],
        );
        assert!(start(&herdr.herdr(), &request()).is_ok());
        assert_eq!(herdr.calls().len(), 5, "{:?}", herdr.calls());
    }

    #[test]
    fn a_failed_agent_start_names_the_open_tab_and_no_prompt() {
        let herdr = Scripted::new(
            "start-failed",
            &[
                refusing("", NOT_FOUND),
                answered(TAB),
                refusing("", r#"{"error":{"code":"no_pane","message":"no pane"}}"#),
                refusing("", NOT_FOUND),
            ],
        );
        let error = start(&herdr.herdr(), &request()).expect_err("the start fails");
        let text = format!("{error:#}");
        let (reason, rest) = text
            .split_once("; tab w1:t3 is open")
            .unwrap_or_else(|| panic!("{text}"));
        assert!(reason.starts_with("herdr agent start"), "{text}");
        assert!(reason.contains("no_pane"), "{text}");
        assert!(rest.is_empty(), "{text}");
        assert!(
            herdr.calls().iter().all(|c| !c.starts_with("agent prompt")),
            "{:?}",
            herdr.calls()
        );
    }

    #[test]
    fn a_tab_without_a_pane_names_the_tab_left_open() {
        let herdr = Scripted::new(
            "no-pane",
            &[
                refusing("", NOT_FOUND),
                answered(TAB_WITHOUT_PANE),
                // The failure's own check: nothing is named.
                refusing("", NOT_FOUND),
            ],
        );
        let error = start(&herdr.herdr(), &request()).expect_err("no pane");
        assert_eq!(
            format!("{error:#}"),
            "herdr answered without result.root_pane.pane_id; tab w1:t3 is open"
        );
        let calls = herdr.calls();
        assert_eq!(calls.len(), 3, "{calls:?}");
        assert!(
            calls.iter().all(|c| !c.starts_with("agent start")),
            "{calls:?}"
        );
    }

    #[test]
    fn a_tab_without_a_pane_names_the_prompt_when_the_mux_names_the_orchestrator() {
        // The tab is open and herdr names the orchestrator: `s` will refuse to
        // start a second one, so the error carries the prompt to send by hand.
        let herdr = Scripted::new(
            "no-pane-named",
            &[
                refusing("", NOT_FOUND),
                answered(TAB_WITHOUT_PANE),
                // The failure's own check: the orchestrator is named.
                answered(NAMED_IDLE),
            ],
        );
        let error = start(&herdr.herdr(), &request()).expect_err("no pane");
        let text = format!("{error:#}");
        let (reason, rest) = text
            .split_once("; tab w1:t3 is open; ")
            .unwrap_or_else(|| panic!("{text}"));
        assert!(reason.contains("result.root_pane.pane_id"), "{text}");
        assert!(rest.contains("named in herdr"), "{text}");
        assert!(rest.contains("herdr agent prompt orchestrator"), "{text}");
        assert!(rest.contains(&shell_word(&prompt(&request()))), "{text}");
    }

    #[test]
    fn a_tab_without_a_pane_names_the_prompt_when_the_check_fails() {
        // A check that cannot say is not "not named": it is not known that
        // nothing is named, so the error carries the prompt by hand.
        let herdr = Scripted::new(
            "no-pane-unsaid",
            &[
                refusing("", NOT_FOUND),
                answered(TAB_WITHOUT_PANE),
                refusing(
                    "",
                    r#"{"error":{"code":"socket_refused","message":"refused"}}"#,
                ),
            ],
        );
        let error = start(&herdr.herdr(), &request()).expect_err("no pane");
        let text = format!("{error:#}");
        let (reason, rest) = text
            .split_once("; tab w1:t3 is open; ")
            .unwrap_or_else(|| panic!("{text}"));
        assert!(reason.contains("result.root_pane.pane_id"), "{text}");
        assert!(rest.contains("herdr agent prompt orchestrator"), "{text}");
        assert_eq!(herdr.calls().len(), 3, "{:?}", herdr.calls());
    }
}
