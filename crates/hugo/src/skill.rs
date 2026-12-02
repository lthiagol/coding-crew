//! The skills `hugo --skill` prints: the text an agent reads to take one role
//! of the flow.
//!
//! The texts are markdown embedded in the binary. Each opens with the crew the
//! configuration in force names — each agent's harness, model and effort, the
//! arguments and environment that start it, and the review-round limit —
//! because the texts refer to "the reviewer model above".
//! The configuration is read the way the window reads it, so the crew printed
//! is the crew hugo shows.

use anyhow::Result;

use coding_crew_core::harness;
use coding_crew_core::{Config, FlowRole};

use crate::config::{ConfigRead, ConfigState};
use crate::pick::effort_word;

/// The roles a skill is printed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillName {
    Orchestrator,
    Builder,
    Reviewer,
    Planner,
}

impl SkillName {
    /// Every role, in the order the list prints them.
    pub const ALL: [SkillName; 4] = [
        SkillName::Orchestrator,
        SkillName::Builder,
        SkillName::Reviewer,
        SkillName::Planner,
    ];

    /// The role's name on the command line.
    pub fn name(self) -> &'static str {
        match self {
            SkillName::Orchestrator => "orchestrator",
            SkillName::Builder => "builder",
            SkillName::Reviewer => "reviewer",
            SkillName::Planner => "planner",
        }
    }

    /// The role in one line, for the list.
    fn describe(self) -> &'static str {
        match self {
            SkillName::Orchestrator => "runs the build, review and fix loop",
            SkillName::Builder => "builds one job, and fixes what a review found",
            SkillName::Reviewer => "reviews the change and reports its actionable defects",
            SkillName::Planner => "plans the work with the human, before it starts",
        }
    }

    /// The skill's text, as the file holds it.
    fn text(self) -> &'static str {
        match self {
            SkillName::Orchestrator => include_str!("../skills/orchestrator.md"),
            SkillName::Builder => include_str!("../skills/builder.md"),
            SkillName::Reviewer => include_str!("../skills/reviewer.md"),
            SkillName::Planner => include_str!("../skills/planner.md"),
        }
    }
}

/// What the command line asks a skill for: the list of roles, or one role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillRequest {
    List,
    Role(SkillName),
}

/// The role a name on the command line stands for.
pub fn role_of(name: &str) -> Result<SkillName> {
    SkillName::ALL
        .into_iter()
        .find(|role| role.name() == name)
        .ok_or_else(|| {
            let names: Vec<&str> = SkillName::ALL.iter().map(|role| role.name()).collect();
            anyhow::anyhow!(
                "unknown skill role {name}: the roles are {}",
                names.join(", ")
            )
        })
}

/// The roles and what each one does, one line each.
pub fn list() -> String {
    let mut out = String::new();
    for role in SkillName::ALL {
        out.push_str(&format!("{:<13}{}\n", role.name(), role.describe()));
    }
    out.push_str("\nhugo --skill <role> prints that role's skill.\n");
    out
}

/// One role's skill, opened by the crew the configuration in force names.
/// The planner starts no agent and runs no round: its skill is its text alone.
///
/// A configuration that cannot be read, or a machine with no home, is not a
/// reason to fail: the defaults are in force, and one line says so.
pub fn for_role(role: SkillName, read: ConfigRead) -> String {
    if role == SkillName::Planner {
        return role.text().to_string();
    }
    let (config, note) = match read.state {
        ConfigState::Config(config) => (config, None),
        ConfigState::Absent => (
            Config::default(),
            Some("no configuration yet: the defaults are in force.".to_string()),
        ),
        ConfigState::Unreadable(error) => (
            Config::default(),
            Some(format!(
                "{} is unreadable: the defaults are in force.",
                error.file
            )),
        ),
    };
    format!("{}{}", crew(&config, note.as_deref()), role.text())
}

/// A word a POSIX shell reads back as the text given. Text with nothing a
/// shell would split, expand or quote stands bare; anything else is in single
/// quotes, with each quote closed, escaped and reopened.
pub fn shell_word(text: &str) -> String {
    let bare = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=,@%+".contains(c));
    if bare {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// The crew section: each agent's role, its harness, model and effort, the
/// arguments and environment that start it, and the review-round limit. A role
/// the crew leaves out is named `none`, and who does its work: the orchestrator
/// builds or reviews in its own context, so the skill never starts it.
///
/// The environment is part of the start: a harness that reads its model from
/// it is started with the variable set, so it is named beside the arguments.
/// It also names the agent's model and harness, `TALITA_MODEL` and
/// `TALITA_HARNESS`, so the events its talita calls write carry them, and its
/// native session id, `TALITA_NATIVE_SESSION`, as the token the orchestrator
/// substitutes the id it minted for (ADR 0021).
fn crew(config: &Config, note: Option<&str>) -> String {
    let mut out = String::from("# Crew\n\n");
    if let Some(note) = note {
        out.push_str(note);
        out.push_str("\n\n");
    }
    out.push_str(&format!("Review-round limit: {}.\n\n", config.round_limit));
    for agent in &config.agents {
        let effort = agent.effort.as_deref().map_or("unset", effort_word);
        out.push_str(&format!(
            "- {}: harness {}, model {}, effort {effort}\n",
            agent.role.as_str(),
            agent.harness,
            agent.model
        ));
        match harness::find(&agent.harness) {
            Some(known) => {
                let native = known.native.map(|_| coding_crew_core::native::PLACEHOLDER);
                let start = known.invocation(
                    agent.role.as_str(),
                    &agent.model,
                    agent.effort.as_deref(),
                    native,
                );
                out.push_str(&format!("  start kind: {}\n", known.kind));
                let args: Vec<String> = start.args.iter().map(|arg| shell_word(arg)).collect();
                out.push_str(&format!("  start args: {}\n", args.join(" ")));
                let mut identity = vec![
                    ("TALITA_MODEL".to_string(), agent.model.clone()),
                    ("TALITA_HARNESS".to_string(), agent.harness.clone()),
                ];
                // The native id is the agent's own, minted by the orchestrator
                // before the tab opens: the args and the env carry the same
                // token, so one substitution fills both.
                if let Some(native) = native {
                    identity.push(("TALITA_NATIVE_SESSION".to_string(), native.to_string()));
                }
                let env = start.env.iter().cloned().chain(identity);
                for (key, value) in env {
                    out.push_str(&format!(
                        "  start env: {}\n",
                        shell_word(&format!("{key}={value}"))
                    ));
                }
                // A harness with no session flag names no id here: it is read
                // from herdr after the start.
                if known.native.is_none() {
                    out.push_str(
                        "  native: no session flag; read it with `herdr agent get` after the start\n",
                    );
                }
            }
            None => out.push_str("  start: the harness is not in the table\n"),
        }
    }
    for (role, work) in [
        (FlowRole::Builder, "builds"),
        (FlowRole::Reviewer, "reviews"),
    ] {
        if !config.agents.iter().any(|agent| agent.role == role) {
            out.push_str(&format!(
                "- {}: none; the orchestrator {work} it\n",
                role.as_str()
            ));
        }
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ReadError;

    #[test]
    fn the_list_names_the_three_roles_with_a_line_each() {
        let text = list();
        for role in ["orchestrator", "builder", "reviewer", "planner"] {
            let line = text
                .lines()
                .find(|line| line.starts_with(role))
                .unwrap_or_else(|| panic!("{role} is not listed:\n{text}"));
            assert!(line.len() > role.len() + 1, "{role} has no description");
        }
    }

    #[test]
    fn a_role_is_named_by_its_name_and_no_other() {
        for role in SkillName::ALL {
            assert_eq!(role_of(role.name()).expect("a role"), role);
        }
        let error = role_of("runner").expect_err("runner is the task model's word, not a skill");
        for role in ["orchestrator", "builder", "reviewer"] {
            assert!(error.to_string().contains(role), "{error}");
        }
    }

    #[test]
    fn the_planner_is_its_text_alone_with_no_crew() {
        let text = for_role(
            SkillName::Planner,
            ConfigRead::of(ConfigState::Config(Config::default())),
        );
        assert_eq!(text, SkillName::Planner.text());
        assert!(!text.contains("# Crew"), "{text}");
    }

    #[test]
    fn the_crew_printed_is_the_session_crew_and_names_the_roles_it_leaves_out() {
        // A session of one agent prints the orchestrator alone, and names the
        // builder and the reviewer as the orchestrator's to do.
        let mut crew = Config::default();
        crew.agents.truncate(1);
        let text = for_role(
            SkillName::Orchestrator,
            ConfigRead::of(ConfigState::Config(crew)),
        );
        assert!(text.contains("- orchestrator: harness claude"), "{text}");
        assert!(!text.contains("- builder: harness"), "{text}");
        assert!(
            text.contains("- builder: none; the orchestrator builds it"),
            "{text}"
        );
        assert!(
            text.contains("- reviewer: none; the orchestrator reviews it"),
            "{text}"
        );
    }

    #[test]
    fn skill_pick_takes_a_waiting_task_once_its_dependency_is_done_and_skips_it_if_stuck() {
        let pick = SkillName::Orchestrator.text();
        let pick = &pick[pick.find("### Pick").expect("a Pick")..];
        let pick = &pick[..pick.find("### Resume").expect("Pick ends")];
        assert!(
            pick.contains("waits on them: take it, in queue order, once each of them is `done`"),
            "{pick}"
        );
        assert!(
            pick.contains("skip it, named in the report, when one of them is stuck"),
            "{pick}"
        );
        assert!(pick.contains("or was itself skipped this run"), "{pick}");
        assert!(
            pick.contains(
                "- Nothing claimable and nothing in flight: § Stop. Name each task still waiting"
            ),
            "{pick}"
        );
        assert!(!pick.contains("nothing waiting"), "{pick}");
        let text = SkillName::Orchestrator.text();
        let stop = &text[text.find("\n## Stop\n").expect("a Stop")..];
        assert!(
            stop.contains("No claimable task left and nothing in flight (a task still waiting"),
            "{stop}"
        );
    }

    #[test]
    fn each_role_opens_with_the_crew_and_then_its_own_text() {
        for role in SkillName::ALL
            .into_iter()
            .filter(|role| *role != SkillName::Planner)
        {
            let text = for_role(role, ConfigRead::of(ConfigState::Config(Config::default())));
            assert!(text.starts_with("# Crew\n"), "{text}");
            assert!(text.ends_with(role.text()), "{}", role.name());
            assert!(text.contains("Review-round limit: 5."), "{text}");
        }
    }

    #[test]
    fn the_crew_names_each_agent_with_its_harness_model_effort_and_start_args() {
        let text = crew(&Config::default(), None);
        assert!(
            text.contains("- builder: harness claude, model claude-haiku-5-5, effort high\n"),
            "{text}"
        );
        assert!(
            text.contains("- reviewer: harness claude, model claude-opus-5-5, effort medium\n"),
            "{text}"
        );
        assert!(
            text.contains(
                "  start args: --model claude-haiku-5-5 --effort high --permission-mode auto --session-id @native-id@\n"
            ),
            "{text}"
        );
        assert!(!text.contains("Harness:"), "{text}");
    }

    /// One agent's lines in the crew: from its own line to the next agent's.
    fn agent_block<'a>(text: &'a str, role: &str) -> &'a str {
        let marker = format!("- {role}: harness");
        let rest = text
            .split(&marker)
            .nth(1)
            .unwrap_or_else(|| panic!("no {role} in:\n{text}"));
        rest.split("\n- ").next().unwrap_or(rest)
    }

    #[test]
    fn every_agent_that_takes_a_session_flag_prints_the_id_placeholder_in_both_places() {
        // The args and the env carry one token, so the orchestrator's one
        // substitution fills both (ADR 0021).
        let mut config = Config::default();
        config.agents[1].harness = "opencode".to_string();
        config.agents[1].model = "opencode-go/deepseek-v4.1-flash".to_string();
        let text = crew(&config, None);
        for (role, flag) in [
            ("orchestrator", "--session-id"),
            ("builder", "--session"),
            ("reviewer", "--session-id"),
        ] {
            let block = agent_block(&text, role);
            assert!(
                block.contains(&format!(" {flag} @native-id@")),
                "{role}'s start args carry no {flag} placeholder:\n{block}"
            );
            assert!(
                block.contains("  start env: TALITA_NATIVE_SESSION=@native-id@"),
                "{role}'s start env carries no placeholder:\n{block}"
            );
        }
    }

    #[test]
    fn a_harness_that_reads_its_model_names_the_environment_it_starts_with() {
        let mut config = Config::default();
        config.agents[2].harness = "opencode".to_string();
        config.agents[2].model = "opencode-go/glm-5.3".to_string();
        config.agents[2].effort = Some("high".to_string());
        let text = crew(&config, None);
        assert!(
            text.contains("  start args: --standalone --auto --session @native-id@\n"),
            "{text}"
        );
        assert!(
            text.contains(
                "  start env: 'OPENCODE_CONFIG_CONTENT={\"agent\":{\"reviewer\":{\"mode\":\"primary\",\"model\":\"opencode-go/glm-5.3#high\"}},\"default_agent\":\"reviewer\"}'\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn the_environment_and_arguments_a_shell_reads_back_are_the_ones_started_with() {
        // The orchestrator pastes these values into a shell line: the words a
        // shell reads must be the values the harness is started with.
        let mut config = Config::default();
        config.agents[2].harness = "opencode".to_string();
        config.agents[2].model = "opencode-go/glm-5.3".to_string();
        config.agents[2].effort = Some("high".to_string());
        let start = harness::find("opencode").expect("opencode").invocation(
            "reviewer",
            "opencode-go/glm-5.3",
            Some("high"),
            Some(coding_crew_core::native::PLACEHOLDER),
        );
        let text = crew(&config, None);
        // The reviewer is the last agent the crew lists: its lines come last.
        let line = |prefix: &str| -> String {
            text.lines()
                .filter_map(|line| line.strip_prefix(prefix))
                .next_back()
                .unwrap_or_else(|| panic!("no {prefix:?} line:\n{text}"))
                .to_string()
        };
        let read_back = |words: &str| -> Vec<String> {
            let output = std::process::Command::new("sh")
                .arg("-c")
                .arg(format!("printf '%s\\n' {words}"))
                .output()
                .expect("sh");
            String::from_utf8(output.stdout)
                .expect("utf-8")
                .lines()
                .map(str::to_string)
                .collect()
        };
        let env: Vec<String> = text
            .split("- reviewer: harness")
            .nth(1)
            .expect("the reviewer's lines")
            .lines()
            .filter_map(|line| line.strip_prefix("  start env: "))
            .flat_map(read_back)
            .collect();
        assert_eq!(
            env,
            [
                format!("OPENCODE_CONFIG_CONTENT={}", start.env[0].1),
                "TALITA_MODEL=opencode-go/glm-5.3".to_string(),
                "TALITA_HARNESS=opencode".to_string(),
                "TALITA_NATIVE_SESSION=@native-id@".to_string(),
            ]
        );
        assert_eq!(read_back(&line("  start args: ")), start.args);
    }

    #[test]
    fn each_started_agent_names_its_model_harness_and_native_id_in_its_start_env() {
        // Builder and reviewer events carry the model and harness the agent
        // runs, and the native id its transcript is under: the start env gives
        // them, so no agent composes them by hand.
        let text = crew(&Config::default(), None);
        for (role, model, harness) in [
            ("builder", "claude-haiku-5-5", "claude"),
            ("reviewer", "claude-opus-5-5", "claude"),
        ] {
            let lines: Vec<&str> = text
                .split(&format!("- {role}: harness"))
                .nth(1)
                .unwrap_or_else(|| panic!("no {role} line:\n{text}"))
                .lines()
                .skip(1)
                .take_while(|line| line.starts_with("  "))
                .filter(|line| line.starts_with("  start env: "))
                .collect();
            assert_eq!(
                lines,
                [
                    format!("  start env: TALITA_MODEL={model}"),
                    format!("  start env: TALITA_HARNESS={harness}"),
                    "  start env: TALITA_NATIVE_SESSION=@native-id@".to_string(),
                ],
                "{role}: {text}"
            );
        }
    }

    #[test]
    fn a_shell_word_is_bare_when_nothing_is_special_and_quoted_otherwise() {
        assert_eq!(shell_word("--model"), "--model");
        assert_eq!(shell_word("claude-opus-5-5"), "claude-opus-5-5");
        assert_eq!(shell_word(""), "''");
        assert_eq!(shell_word("a b"), "'a b'");
        assert_eq!(shell_word("it's"), "'it'\\''s'");
        assert_eq!(shell_word("{\"a\":1}"), "'{\"a\":1}'");
    }

    #[test]
    fn an_agent_with_no_effort_says_it_is_unset() {
        let mut config = Config::default();
        config.agents[1].effort = None;
        let text = crew(&config, None);
        assert!(text.contains("effort unset\n"), "{text}");
        assert!(!text.contains("effort default"), "{text}");
        assert!(
            text.contains(
                "  start args: --model claude-haiku-5-5 --permission-mode auto --session-id @native-id@\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn an_unreadable_configuration_is_the_defaults_and_one_line_says_so() {
        let read = ConfigRead::of(ConfigState::Unreadable(ReadError {
            file: "config.toml".to_string(),
            error: "syntax error".to_string(),
        }));
        let text = for_role(SkillName::Builder, read);
        assert!(
            text.contains("config.toml is unreadable: the defaults are in force.\n"),
            "{text}"
        );
        assert!(text.contains("- builder: "), "{text}");
    }

    #[test]
    fn a_crew_with_no_agents_still_prints_the_header() {
        let mut config = Config::default();
        config.agents.clear();
        config.round_limit = 1;
        let text = crew(&config, None);
        assert!(!text.contains("harness"), "{text}");
        assert!(text.contains("Review-round limit: 1."), "{text}");
    }

    #[test]
    fn a_crew_without_a_reviewer_starts_no_reviewer() {
        let mut config = Config::default();
        config
            .agents
            .retain(|agent| agent.role != FlowRole::Reviewer);
        let text = for_role(
            SkillName::Orchestrator,
            ConfigRead::of(ConfigState::Config(config)),
        );
        assert!(
            text.contains("- reviewer: none; the orchestrator reviews it\n"),
            "{text}"
        );
        assert!(!text.contains("- reviewer: harness"), "{text}");
        // The orchestrator and the builder are started; nothing else is.
        assert_eq!(text.matches("  start args: ").count(), 2, "{text}");
    }

    #[test]
    fn a_crew_of_one_starts_no_agent_but_the_orchestrator() {
        let mut config = Config::default();
        config
            .agents
            .retain(|agent| agent.role == FlowRole::Orchestrator);
        let text = for_role(
            SkillName::Orchestrator,
            ConfigRead::of(ConfigState::Config(config)),
        );
        assert!(
            text.contains("- builder: none; the orchestrator builds it\n"),
            "{text}"
        );
        assert!(
            text.contains("- reviewer: none; the orchestrator reviews it\n"),
            "{text}"
        );
        assert!(!text.contains("- builder: harness"), "{text}");
        assert!(!text.contains("- reviewer: harness"), "{text}");
        assert_eq!(text.matches("  start args: ").count(), 1, "{text}");
    }
}
