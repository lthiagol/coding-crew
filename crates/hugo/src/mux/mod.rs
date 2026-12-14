//! The multiplexer hugo starts the orchestrator through (ADR 0027).
//!
//! A mux is herdr or rex. hugo talks to one trait and names no mux's commands:
//! a backend runs its own, and answers in the trait's words.

mod herdr;
mod rex;

pub use herdr::Herdr;
#[cfg(test)]
pub(crate) use herdr::{
    BLOCKED, NAMED_BLOCKED, NAMED_IDLE, NOT_FOUND, STALLED, Scripted, TAB, TAB_WITHOUT_PANE,
    answered, refusing,
};
use rex::REX_BLOCK;
pub use rex::Rex;
/// rex's scripted stand-in, under its own name: herdr's is [`Scripted`].
#[cfg(test)]
pub(crate) use rex::Scripted as RexScripted;

use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use coding_crew_core::config::MuxKind;

/// The environment variable that names the mux hugo's verbs talk to: the kind
/// hugo put in the orchestrator's tab, so a setting changed mid-run does not
/// move the run (ADR 0027 decision 3).
pub const ENV_MUX: &str = "HUGO_MUX";

#[cfg(test)]
use std::collections::VecDeque;
#[cfg(test)]
use std::path::PathBuf;
#[cfg(test)]
use std::sync::Mutex;

/// What a mux says an agent is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    /// The agent is working on what it was given.
    Working,
    /// The agent raised a dialog and waits on it.
    Blocked,
    /// The agent is idle: it took no prompt.
    Idle,
    /// The agent is gone: it finished, and runs no more.
    Gone,
}

impl AgentState {
    /// The state as the mux verbs name it (ADR 0027 decision 2).
    pub fn as_str(&self) -> &'static str {
        match self {
            AgentState::Working => "working",
            AgentState::Blocked => "blocked",
            AgentState::Idle => "idle",
            AgentState::Gone => "gone",
        }
    }
}

/// An agent a mux knows: the name it answers to, the pane it runs in, what it
/// is doing when the mux says, and the harness's own session id when the mux
/// reports one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// The name the mux knows the agent by.
    pub name: String,
    /// The pane the agent runs in. An agent the mux does not know has none.
    pub pane: String,
    /// What the agent is doing, when the mux says. A status hugo does not know
    /// is no state at all.
    pub state: Option<AgentState>,
    /// The harness's own session id, when the mux reports one.
    pub native: Option<String>,
}

impl Agent {
    /// Whether the mux knows this agent. The trait's answer for an agent it
    /// does not know keeps the name asked for, with no pane and no native id,
    /// and reads gone; an agent the mux knows runs in a pane it names.
    pub fn known(&self) -> bool {
        !(self.pane.is_empty() && self.state == Some(AgentState::Gone))
    }
}

/// A tab a mux opened: its id, and the pane an agent starts in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    /// The tab's id, as the mux names it.
    pub tab: String,
    /// The tab's root pane.
    pub pane: String,
}

/// Why a tab did not open as asked. A mux that opened the tab and then failed
/// leaves it open: `tab` names it, so the caller can say what was left behind.
#[derive(Debug)]
pub struct TabOpenError {
    /// The tab the mux left open, when it opened one before failing.
    pub tab: Option<String>,
    /// What went wrong.
    pub error: anyhow::Error,
}

impl TabOpenError {
    /// A failure with no tab left open.
    pub fn refused(error: impl Into<anyhow::Error>) -> Self {
        Self {
            tab: None,
            error: error.into(),
        }
    }

    /// A failure with `tab` left open.
    pub fn left_open(tab: impl Into<String>, error: impl Into<anyhow::Error>) -> Self {
        Self {
            tab: Some(tab.into()),
            error: error.into(),
        }
    }
}

/// What a mux answered to a prompt.
#[derive(Debug)]
pub enum PromptAnswer {
    /// The mux took the prompt: it was sent, and the agent was seen in a
    /// state the call asked to wait for.
    Taken,
    /// The mux would not prompt an agent that is already working, and sent
    /// nothing: a mux without an atomic prompt cannot put a prompt behind the
    /// one the agent runs. `error` is what stands.
    Busy { error: anyhow::Error },
    /// The mux typed the prompt into the agent's pane and could not submit it:
    /// the text stands there, so sending the prompt again would leave it in
    /// the pane twice. `error` is what stands, and names the text typed.
    Typed { error: anyhow::Error },
    /// The mux did not take the prompt. `rejected` is true when the mux
    /// refused it before it sent anything, so the agent never saw it;
    /// otherwise the prompt may have reached the agent, and the agent's state
    /// says whether it took it. `error` is what stands when it is not taken.
    Refused {
        rejected: bool,
        error: anyhow::Error,
    },
}

/// The multiplexer hugo runs in. A backend owns its commands and the reading
/// of their answers; what hugo asks of a mux is what the verbs of ADR 0027
/// ask of it.
pub trait Mux: Send + Sync {
    /// The mux's name, as hugo names it to the human.
    fn name(&self) -> &'static str;

    /// Whether the mux hosts hugo: hugo runs in a pane it manages.
    fn hosted(&self) -> bool;

    /// The pane the caller runs in, when the mux names one: herdr's
    /// `HERDR_PANE_ID`, rex's `REX_BLOCK`. An empty value is none.
    fn pane(&self) -> Option<String>;

    /// The tab the caller's pane holds, when the mux names one, in the form
    /// [`Mux::tab_close`] takes. A mux with no pane to ask about names no tab,
    /// and so does a mux that cannot say which tab holds it: a pane id is not
    /// a tab id, so the tab is never derived from the pane.
    fn tab(&self) -> Option<String>;

    /// Whether the mux already names an agent. An error is the mux failing to
    /// say, not an answer: it is not read as "not named".
    fn agent_named(&self, name: &str) -> Result<bool>;

    /// Open a tab labelled `label` in `cwd`, with `env` set in it. A mux that
    /// opens the tab and then fails names the tab it left open.
    fn tab_open(
        &self,
        label: &str,
        cwd: &Path,
        env: &[(String, String)],
    ) -> Result<Tab, TabOpenError>;

    /// Start the agent `name` in `pane`, as the harness kind `kind`, with the
    /// `args` that start the agent in its harness.
    fn agent_start(&self, name: &str, kind: &str, pane: &str, args: &[String]) -> Result<()>;

    /// Start the agent as [`Mux::agent_start`] does, with `agent` the
    /// harness's own agent the start is to land on (opencode's
    /// `default_agent`). A mux that has no way to check it ignores it.
    fn agent_start_as(
        &self,
        name: &str,
        kind: &str,
        pane: &str,
        args: &[String],
        agent: Option<&str>,
    ) -> Result<()> {
        let _ = agent;
        self.agent_start(name, kind, pane, args)
    }

    /// The agent's state, when the mux says it.
    fn agent_state(&self, name: &str) -> Option<AgentState>;

    /// The named agents the mux lists, in its own order. An agent the mux
    /// cannot name is not listed: hugo addresses agents by name.
    fn agent_list(&self) -> Result<Vec<Agent>>;

    /// The agent `name`, as the mux knows it. An agent the mux does not know
    /// reads gone: it keeps the name asked for, has no pane and no native id,
    /// and its state is `Gone`. An error is the mux failing to say, not an
    /// agent gone.
    fn agent_get(&self, name: &str) -> Result<Agent>;

    /// Close the tab `tab`.
    #[allow(dead_code)] // The mux verbs' first caller is not in the binary yet.
    fn tab_close(&self, tab: &str) -> Result<()>;

    /// Prompt the agent, and wait until it is seen in a state `until` names,
    /// or `timeout` runs out. `timeout` is the deadline for the whole call,
    /// taken before the agent is read and the prompt typed: what the call
    /// waits for a named state is what is left of it, and at least one look at
    /// the agent. A mux with no atomic prompt will not prompt an agent that is
    /// already working ([`PromptAnswer::Busy`]), and answers
    /// [`PromptAnswer::Typed`] when the text stands in the pane unsubmitted.
    fn agent_prompt(
        &self,
        name: &str,
        text: &str,
        until: &[AgentState],
        timeout: Duration,
    ) -> PromptAnswer;

    /// The words that prompt `name` with `text` by hand, for an error to carry
    /// when a start failed with its tab left open.
    fn prompt_by_hand(&self, name: &str, text: &str) -> String;
}

/// Why hugo's mux verbs have no mux to talk to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unselected {
    /// No mux hosts the caller, and `HUGO_MUX` names none.
    Absent,
    /// The mux named is one hugo has no backend for yet. No kind is in that
    /// state today — herdr and rex both answer — so nothing constructs it; a
    /// third mux starts here, and the verbs' refusal for it is written.
    #[allow(dead_code)]
    Unsupported(String),
    /// `HUGO_MUX` names something that is not a mux.
    Unknown(String),
    /// Both muxes host the caller, and `HUGO_MUX` names neither.
    Ambiguous,
}

/// The mux hugo's verbs talk to: the kind `HUGO_MUX` names, or, when it names
/// none, the one hosting the caller, as `auto` picks it (ADR 0027 decision 1).
pub fn selected() -> Result<Box<dyn Mux>, Unselected> {
    let named = std::env::var(ENV_MUX).ok().filter(|kind| !kind.is_empty());
    let rex = std::env::var_os(REX_BLOCK).is_some();
    let herdr = Herdr::from_env().hosted();
    chosen(named.as_deref(), rex, herdr)
}

/// The mux the verbs talk to, from what the environment says: the kind
/// `named` is, or, when it names none, the one hosting the caller. herdr
/// and rex are the two backends.
fn chosen(
    named: Option<&str>,
    rex_hosts: bool,
    herdr_hosts: bool,
) -> Result<Box<dyn Mux>, Unselected> {
    let herdr = || Box::new(Herdr::from_env()) as Box<dyn Mux>;
    let rex = || Box::new(Rex::from_env()) as Box<dyn Mux>;
    match named {
        Some("herdr") => Ok(herdr()),
        Some("rex") => Ok(rex()),
        Some(other) => Err(Unselected::Unknown(other.to_string())),
        None => match (rex_hosts, herdr_hosts) {
            (false, true) => Ok(herdr()),
            (true, false) => Ok(rex()),
            // Both, or neither: `auto` cannot pick, and says so.
            (true, true) => Err(Unselected::Ambiguous),
            (false, false) => Err(Unselected::Absent),
        },
    }
}

/// Why the configured `[mux] kind` leaves hugo no mux to start the
/// orchestrator through (ADR 0027 decision 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unchosen {
    /// `auto`, and both muxes host hugo: it cannot pick.
    Both,
    /// `auto`, and no mux hosts hugo.
    Neither,
    /// The kind the setting names does not host hugo.
    NotHosting(MuxKind),
}

impl Unchosen {
    /// The refusal in words, naming the setting it is about.
    pub fn says(&self) -> String {
        match self {
            Unchosen::Both => {
                "herdr and rex both host hugo, and [mux] kind is auto: set [mux] kind to herdr or rex"
                    .to_string()
            }
            Unchosen::Neither => {
                "no mux hosts hugo, and [mux] kind is auto: start hugo in herdr or rex".to_string()
            }
            Unchosen::NotHosting(kind) => format!(
                "[mux] kind is {}, and {} does not host hugo",
                kind.as_str(),
                kind.as_str()
            ),
        }
    }
}

/// The mux the configuration's `[mux] kind` chooses for the orchestrator's
/// start (ADR 0027 decision 1): `auto` takes the one hosting hugo, and a kind
/// that does not host hugo is refused. The choice is the verbs' own rule — the
/// kind `HUGO_MUX` names, or the hosting one when none is named — with the
/// setting's own check that the mux it names hosts hugo.
pub fn configured(
    kind: MuxKind,
    rex_hosts: bool,
    herdr_hosts: bool,
) -> Result<Box<dyn Mux>, Unchosen> {
    let hosts = match kind {
        MuxKind::Auto => true,
        MuxKind::Herdr => herdr_hosts,
        MuxKind::Rex => rex_hosts,
    };
    if !hosts {
        return Err(Unchosen::NotHosting(kind));
    }
    let named = match kind {
        MuxKind::Auto => None,
        named => Some(named.as_str()),
    };
    chosen(named, rex_hosts, herdr_hosts).map_err(|unselected| match unselected {
        Unselected::Absent => Unchosen::Neither,
        Unselected::Ambiguous => Unchosen::Both,
        // The setting holds auto, herdr or rex, so the choice never answers
        // this: a kind hugo cannot start through is one that does not host it.
        Unselected::Unknown(_) | Unselected::Unsupported(_) => Unchosen::NotHosting(kind),
    })
}

/// A tab a fake mux was asked to open.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TabRequest {
    pub(crate) label: String,
    pub(crate) cwd: PathBuf,
    pub(crate) env: Vec<(String, String)>,
}

/// An agent a fake mux was asked to start.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentRequest {
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) pane: String,
    pub(crate) args: Vec<String>,
    /// The harness's agent the start was to land on, when one was given.
    pub(crate) agent: Option<String>,
}

/// A prompt a fake mux was asked to send.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PromptRequest {
    pub(crate) name: String,
    pub(crate) text: String,
    /// The states the caller asked the mux to wait for.
    pub(crate) until: Vec<AgentState>,
    /// How long the caller asked the mux to wait.
    pub(crate) timeout: Duration,
}

/// A mux that records what it was asked and answers as told: the tests' stand
/// in for herdr.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct FakeMux {
    /// Whether the mux names an agent already.
    pub(crate) named: bool,
    /// The error the name check answers with, when the mux cannot say.
    pub(crate) check_error: Option<String>,
    /// The error starting an agent answers with, when it fails.
    pub(crate) error: Option<String>,
    /// The error a prompt answers with, when the mux does not take it.
    pub(crate) prompt_error: Option<String>,
    /// Whether a prompt the mux did not take was rejected before it sent any
    /// input, so the agent never saw it.
    pub(crate) rejected: bool,
    /// Whether a prompt the mux did not take is answered as an agent already
    /// working: nothing was sent.
    pub(crate) busy: bool,
    /// Whether a prompt the mux did not take stands typed in the pane,
    /// unsubmitted.
    pub(crate) typed: bool,
    /// Whether the mux names an agent once it has started one: what the check
    /// a failure after the start asks.
    pub(crate) named_after_start: bool,
    /// The state `agent_state` answers, when the mux says one.
    pub(crate) state: Option<AgentState>,
    /// The tabs the mux was asked to open, in order.
    pub(crate) tabs: Mutex<Vec<TabRequest>>,
    /// The agents the mux was asked to start, in order.
    pub(crate) starts: Mutex<Vec<AgentRequest>>,
    /// The prompts the mux was asked to send, in order.
    pub(crate) prompts: Mutex<Vec<PromptRequest>>,
    /// The tabs the mux was asked to close, in order.
    pub(crate) closed: Mutex<Vec<String>>,
    /// The pane the caller runs in, when the mux names one.
    pub(crate) pane: Option<String>,
    /// The tab the caller's pane holds, when the mux names one.
    pub(crate) tab: Option<String>,
    /// The agents the mux lists, in order.
    pub(crate) agents: Vec<Agent>,
    /// The states `agent get` answers in turn, before the agents' own; empty
    /// is the agents' own states.
    pub(crate) states: Mutex<VecDeque<AgentState>>,
}

#[cfg(test)]
impl FakeMux {
    /// The tabs the mux was asked to open, in order.
    pub(crate) fn tabs(&self) -> Vec<TabRequest> {
        self.tabs.lock().expect("the tabs").clone()
    }

    /// The agents the mux was asked to start, in order.
    pub(crate) fn starts(&self) -> Vec<AgentRequest> {
        self.starts.lock().expect("the starts").clone()
    }

    /// The prompts the mux was asked to send, in order.
    pub(crate) fn prompts(&self) -> Vec<PromptRequest> {
        self.prompts.lock().expect("the prompts").clone()
    }

    /// The tabs the mux was asked to close, in order.
    pub(crate) fn closed(&self) -> Vec<String> {
        self.closed.lock().expect("the closed tabs").clone()
    }
}

#[cfg(test)]
impl Mux for FakeMux {
    fn name(&self) -> &'static str {
        "fake"
    }

    fn hosted(&self) -> bool {
        true
    }

    fn pane(&self) -> Option<String> {
        self.pane.clone()
    }

    fn tab(&self) -> Option<String> {
        self.tab.clone()
    }

    fn agent_named(&self, _name: &str) -> Result<bool> {
        match &self.check_error {
            Some(error) => Err(anyhow::anyhow!("{error}")),
            None => Ok(self.named
                || (self.named_after_start && !self.starts.lock().expect("the starts").is_empty())),
        }
    }

    fn tab_open(
        &self,
        label: &str,
        cwd: &Path,
        env: &[(String, String)],
    ) -> Result<Tab, TabOpenError> {
        self.tabs.lock().expect("the tabs").push(TabRequest {
            label: label.to_string(),
            cwd: cwd.to_path_buf(),
            env: env.to_vec(),
        });
        Ok(Tab {
            tab: "w1:t3".to_string(),
            pane: "w1:p9".to_string(),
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
        self.starts.lock().expect("the starts").push(AgentRequest {
            name: name.to_string(),
            kind: kind.to_string(),
            pane: pane.to_string(),
            args: args.to_vec(),
            agent: agent.map(str::to_string),
        });
        match &self.error {
            Some(error) => Err(anyhow::anyhow!("{error}")),
            None => Ok(()),
        }
    }

    fn agent_state(&self, _name: &str) -> Option<AgentState> {
        self.state
    }

    fn agent_list(&self) -> Result<Vec<Agent>> {
        Ok(self.agents.clone())
    }

    fn agent_get(&self, name: &str) -> Result<Agent> {
        let scripted = self.states.lock().expect("the scripted states").pop_front();
        Ok(self
            .agents
            .iter()
            .find(|agent| agent.name == name)
            .cloned()
            .map(|mut agent| {
                agent.state = scripted.or(agent.state);
                agent
            })
            .unwrap_or_else(|| Agent {
                name: name.to_string(),
                pane: String::new(),
                state: Some(AgentState::Gone),
                native: None,
            }))
    }

    fn tab_close(&self, tab: &str) -> Result<()> {
        self.closed
            .lock()
            .expect("the closed tabs")
            .push(tab.to_string());
        Ok(())
    }

    fn agent_prompt(
        &self,
        name: &str,
        text: &str,
        until: &[AgentState],
        timeout: Duration,
    ) -> PromptAnswer {
        self.prompts
            .lock()
            .expect("the prompts")
            .push(PromptRequest {
                name: name.to_string(),
                text: text.to_string(),
                until: until.to_vec(),
                timeout,
            });
        match &self.prompt_error {
            Some(error) if self.busy => PromptAnswer::Busy {
                error: anyhow::anyhow!("{error}"),
            },
            Some(error) if self.typed => PromptAnswer::Typed {
                error: anyhow::anyhow!("{error}"),
            },
            Some(error) => PromptAnswer::Refused {
                rejected: self.rejected,
                error: anyhow::anyhow!("{error}"),
            },
            None => PromptAnswer::Taken,
        }
    }

    fn prompt_by_hand(&self, name: &str, text: &str) -> String {
        format!(
            "fake agent prompt {name} {}",
            coding_crew_core::crew::shell_word(text)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fake_mux_answers_the_agent_verbs_and_records_the_tab_closed() {
        let builder = Agent {
            name: "builder".to_string(),
            pane: "w1:p9".to_string(),
            state: Some(AgentState::Idle),
            native: Some("ses_1".to_string()),
        };
        let fake = FakeMux {
            agents: vec![builder.clone()],
            ..Default::default()
        };
        assert_eq!(
            fake.agent_list().expect("the agents"),
            vec![builder.clone()]
        );
        assert_eq!(fake.agent_get("builder").expect("the agent"), builder);
        // An agent the mux was not told about reads gone.
        assert_eq!(
            fake.agent_get("reviewer").expect("the agent").state,
            Some(AgentState::Gone)
        );
        fake.tab_close("w1:t3").expect("the tab closes");
        assert_eq!(fake.closed(), vec!["w1:t3".to_string()]);
    }

    #[test]
    fn the_named_mux_answers_and_the_hosting_one_answers_when_none_is_named() {
        // HUGO_MUX names the mux, whatever hosts the caller: a setting changed
        // mid-run does not move the run (ADR 0027 decision 3).
        assert_eq!(
            chosen(Some("herdr"), false, false).expect("herdr").name(),
            "herdr"
        );
        assert_eq!(
            chosen(Some("herdr"), true, false).expect("herdr").name(),
            "herdr"
        );
        assert_eq!(chosen(Some("rex"), false, true).expect("rex").name(), "rex");
        // With none named, the mux hosting the caller answers.
        assert_eq!(
            chosen(None, false, true).expect("the hosting mux").name(),
            "herdr"
        );
        assert_eq!(
            chosen(None, true, false).expect("the hosting mux").name(),
            "rex"
        );
    }

    #[test]
    fn no_mux_hosts_the_caller_and_none_is_named() {
        assert!(matches!(
            chosen(None, false, false),
            Err(Unselected::Absent)
        ));
        // Both muxes host the caller and none is named: `auto` cannot pick.
        assert!(matches!(
            chosen(None, true, true),
            Err(Unselected::Ambiguous)
        ));
    }

    #[test]
    fn a_name_that_is_no_mux_is_refused() {
        // A kind the verbs do not know is not a mux, wherever the caller runs.
        assert!(matches!(
            chosen(Some("tmux"), false, true),
            Err(Unselected::Unknown(kind)) if kind == "tmux"
        ));
        assert!(matches!(
            chosen(Some("tmux"), true, false),
            Err(Unselected::Unknown(kind)) if kind == "tmux"
        ));
    }

    #[test]
    fn the_mux_is_chosen_as_adr_0027_says() {
        // `auto` takes the one hosting hugo.
        assert_eq!(
            configured(MuxKind::Auto, false, true)
                .expect("herdr hosts hugo")
                .name(),
            "herdr"
        );
        assert_eq!(
            configured(MuxKind::Auto, true, false)
                .expect("rex hosts hugo")
                .name(),
            "rex"
        );
        // A kind that hosts hugo is that mux, whatever else hosts it.
        assert_eq!(
            configured(MuxKind::Herdr, false, true)
                .expect("herdr hosts hugo")
                .name(),
            "herdr"
        );
        assert_eq!(
            configured(MuxKind::Herdr, true, true)
                .expect("herdr hosts hugo")
                .name(),
            "herdr"
        );
        assert_eq!(
            configured(MuxKind::Rex, true, false)
                .expect("rex hosts hugo")
                .name(),
            "rex"
        );
        // Both, or neither, under `auto`: refused, and the refusal names the
        // setting.
        let both = configured(MuxKind::Auto, true, true)
            .err()
            .expect("both muxes host hugo");
        assert_eq!(both, Unchosen::Both);
        assert!(both.says().contains("[mux] kind"), "{}", both.says());
        let neither = configured(MuxKind::Auto, false, false)
            .err()
            .expect("no mux hosts hugo");
        assert_eq!(neither, Unchosen::Neither);
        assert!(neither.says().contains("[mux] kind"), "{}", neither.says());
        // A kind that does not host hugo is refused, and says so.
        let unhosted = configured(MuxKind::Rex, false, true)
            .err()
            .expect("rex does not host hugo");
        assert_eq!(unhosted, Unchosen::NotHosting(MuxKind::Rex));
        assert!(
            unhosted.says().contains("rex does not host hugo"),
            "{}",
            unhosted.says()
        );
        let unhosted = configured(MuxKind::Herdr, true, false)
            .err()
            .expect("herdr does not host hugo");
        assert_eq!(unhosted, Unchosen::NotHosting(MuxKind::Herdr));
        assert!(
            unhosted.says().contains("herdr does not host hugo"),
            "{}",
            unhosted.says()
        );
        // Nothing hosts hugo and the setting names a mux: still refused.
        assert_eq!(
            configured(MuxKind::Herdr, false, false)
                .err()
                .expect("herdr does not host hugo"),
            Unchosen::NotHosting(MuxKind::Herdr)
        );
    }

    #[test]
    fn an_agent_the_mux_does_not_know_is_not_known_and_a_state_is_named_as_the_verbs_name_it() {
        let gone = Agent {
            name: "builder".to_string(),
            pane: String::new(),
            state: Some(AgentState::Gone),
            native: None,
        };
        assert!(!gone.known(), "{gone:?}");
        // An agent the mux knows and that finished keeps the pane it ran in.
        let finished = Agent {
            pane: "w1:p4".to_string(),
            ..gone.clone()
        };
        assert!(finished.known(), "{finished:?}");
        // A state the mux does not say is not an agent it does not know.
        let unsaid = Agent {
            state: None,
            ..gone.clone()
        };
        assert!(unsaid.known(), "{unsaid:?}");
        for (state, name) in [
            (AgentState::Working, "working"),
            (AgentState::Blocked, "blocked"),
            (AgentState::Idle, "idle"),
            (AgentState::Gone, "gone"),
        ] {
            assert_eq!(state.as_str(), name);
        }
    }
}
