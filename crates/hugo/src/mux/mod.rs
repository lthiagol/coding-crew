//! The multiplexer hugo starts the orchestrator through (ADR 0027).
//!
//! A mux is herdr or rex. hugo talks to one trait and names no mux's commands:
//! a backend runs its own, and answers in the trait's words. herdr is the one
//! backend today.

mod herdr;

pub use herdr::Herdr;
#[cfg(test)]
pub(crate) use herdr::{
    BLOCKED, NAMED_BLOCKED, NAMED_IDLE, NOT_FOUND, STALLED, Scripted, TAB, TAB_WITHOUT_PANE,
    answered, refusing,
};

use std::path::Path;

use anyhow::Result;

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

/// An agent a mux knows: the name it answers to, the pane it runs in, what it
/// is doing when the mux says, and the harness's own session id when the mux
/// reports one.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)] // The mux verbs' first caller is not in the binary yet.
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
    /// The mux took the prompt: it was sent, and the agent was seen working
    /// or blocked.
    Taken,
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

    /// The agent's state, when the mux says it.
    fn agent_state(&self, name: &str) -> Option<AgentState>;

    /// The named agents the mux lists, in its own order. An agent the mux
    /// cannot name is not listed: hugo addresses agents by name.
    #[allow(dead_code)] // The mux verbs' first caller is not in the binary yet.
    fn agent_list(&self) -> Result<Vec<Agent>>;

    /// The agent `name`, as the mux knows it. An agent the mux does not know
    /// reads gone: it keeps the name asked for, has no pane and no native id,
    /// and its state is `Gone`. An error is the mux failing to say, not an
    /// agent gone.
    #[allow(dead_code)] // The mux verbs' first caller is not in the binary yet.
    fn agent_get(&self, name: &str) -> Result<Agent>;

    /// Close the tab `tab`.
    #[allow(dead_code)] // The mux verbs' first caller is not in the binary yet.
    fn tab_close(&self, tab: &str) -> Result<()>;

    /// Prompt the agent, and wait until it is seen working or blocked.
    fn agent_prompt(&self, name: &str, text: &str) -> PromptAnswer;

    /// The words that prompt `name` with `text` by hand, for an error to carry
    /// when a start failed with its tab left open.
    fn prompt_by_hand(&self, name: &str, text: &str) -> String;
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
}

/// A prompt a fake mux was asked to send.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PromptRequest {
    pub(crate) name: String,
    pub(crate) text: String,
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
    /// The tabs the mux was asked to open, in order.
    pub(crate) tabs: Mutex<Vec<TabRequest>>,
    /// The agents the mux was asked to start, in order.
    pub(crate) starts: Mutex<Vec<AgentRequest>>,
    /// The prompts the mux was asked to send, in order.
    pub(crate) prompts: Mutex<Vec<PromptRequest>>,
    /// The tabs the mux was asked to close, in order.
    pub(crate) closed: Mutex<Vec<String>>,
    /// The agents the mux lists, in order.
    pub(crate) agents: Vec<Agent>,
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

    fn agent_named(&self, _name: &str) -> Result<bool> {
        match &self.check_error {
            Some(error) => Err(anyhow::anyhow!("{error}")),
            None => Ok(self.named),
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
        self.starts.lock().expect("the starts").push(AgentRequest {
            name: name.to_string(),
            kind: kind.to_string(),
            pane: pane.to_string(),
            args: args.to_vec(),
        });
        match &self.error {
            Some(error) => Err(anyhow::anyhow!("{error}")),
            None => Ok(()),
        }
    }

    fn agent_state(&self, _name: &str) -> Option<AgentState> {
        None
    }

    fn agent_list(&self) -> Result<Vec<Agent>> {
        Ok(self.agents.clone())
    }

    fn agent_get(&self, name: &str) -> Result<Agent> {
        Ok(self
            .agents
            .iter()
            .find(|agent| agent.name == name)
            .cloned()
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

    fn agent_prompt(&self, name: &str, text: &str) -> PromptAnswer {
        self.prompts
            .lock()
            .expect("the prompts")
            .push(PromptRequest {
                name: name.to_string(),
                text: text.to_string(),
            });
        PromptAnswer::Taken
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
}
