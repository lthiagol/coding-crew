//! The crew a skill opens with: each agent's harness, model and effort, the
//! arguments and environment that start it, and the review-round limit.
//!
//! talita prints it above a role's skill; hugo sets the session's crew on the
//! orchestrator's tab, in [`CREW_ENV`], so that tab's skills print the crew the
//! session runs rather than the file's.

use std::path::Path;

use crate::catalog::effort_word;
use crate::config::{CONFIG_FILE, Config, config_path};
use crate::{Role, harness};

/// The environment variable a session's crew travels in. It holds the crew,
/// not an actor's session (ADR 0015).
pub const CREW_ENV: &str = "HUGO_CREW";

/// The crew a session runs, as the text the environment variable holds: the
/// configuration's four parts, as JSON. The file's own reader expects the
/// file's shape, so the parts are written and read one by one.
pub fn encode_crew(config: &Config) -> String {
    serde_json::json!({
        "agents": config.agents,
        "round_limit": config.round_limit,
        "order": config.order,
        "raul": config.raul,
    })
    .to_string()
}

/// The crew a session runs, read from the environment variable's text. Text
/// that is not a configuration is no crew.
pub fn decode_crew(text: &str) -> Option<Config> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let part = |key: &str| value.get(key).cloned();
    Some(Config {
        agents: serde_json::from_value(part("agents")?).ok()?,
        round_limit: serde_json::from_value(part("round_limit")?).ok()?,
        order: serde_json::from_value(part("order")?).ok()?,
        raul: serde_json::from_value(part("raul")?).ok()?,
        // The crew travels without the mux: the run's mux is named in
        // `HUGO_MUX`, so a setting changed mid-run does not move it (ADR 0027
        // decision 3).
        ..Config::default()
    })
}

/// The crew in force, and a line naming why it is the defaults when it is:
/// the session's crew when [`CREW_ENV`] holds one, else the file under `home`.
/// Nothing is written.
pub fn in_force(home: Option<&Path>) -> (Config, Option<String>) {
    if let Some(config) = std::env::var(CREW_ENV)
        .ok()
        .and_then(|text| decode_crew(&text))
    {
        return (config, None);
    }
    let absent = || {
        (
            Config::default(),
            Some("no configuration yet: the defaults are in force.".to_string()),
        )
    };
    let Some(home) = home else {
        return absent();
    };
    let path = config_path(home);
    if path.symlink_metadata().is_err() {
        return absent();
    }
    match Config::read(&path) {
        Ok(config) => (config, None),
        Err(error) => (Config::default(), Some(unreadable_note(&error.to_string()))),
    }
}

/// The line for a configuration that cannot be read: the error, which names
/// its remedy when it has one, and that the defaults run until it is fixed.
pub fn unreadable_note(error: &str) -> String {
    format!(
        "{CONFIG_FILE} is unreadable: {error}. The defaults are in force until it is fixed; tell the human."
    )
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
pub fn header(config: &Config, note: Option<&str>) -> String {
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
                let native = known.native.map(|_| crate::native::PLACEHOLDER);
                let start = known.invocation(
                    agent.role.as_str(),
                    &agent.model,
                    agent.effort.as_deref(),
                    native,
                );
                out.push_str(&format!("  start kind: {}\n", known.herdr_kind));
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
                        "  native: no session flag; read it with `hugo mux agent get` after the start\n",
                    );
                }
            }
            None => out.push_str("  start: the harness is not in the table\n"),
        }
    }
    for (role, work) in [(Role::Builder, "builds"), (Role::Reviewer, "reviews")] {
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

    #[test]
    fn the_crews_environment_variable_is_hugo_crew_and_not_a_session() {
        // The variable holds the crew, not an actor's session (ADR 0015), so
        // its name says crew.
        assert_eq!(CREW_ENV, "HUGO_CREW");
        assert_ne!(CREW_ENV, "HUGO_SESSION");
    }

    #[test]
    fn a_session_crew_travels_in_the_environment_and_reads_back_whole() {
        let mut crew = Config::default();
        crew.agents.truncate(2);
        crew.round_limit = 3;
        let text = encode_crew(&crew);
        assert!(!text.contains('\n'), "the value spans lines: {text}");
        assert_eq!(decode_crew(&text), Some(crew));
        assert_eq!(decode_crew("round_limit = 3"), None, "TOML is no crew");
    }

    #[test]
    fn the_crew_names_each_agent_with_its_harness_model_effort_and_start_args() {
        let text = header(&Config::default(), None);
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
        let text = header(&config, None);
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
        let text = header(&config, None);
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
            Some(crate::native::PLACEHOLDER),
        );
        let text = header(&config, None);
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
        let text = header(&Config::default(), None);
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
        let text = header(&config, None);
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
    fn a_crew_with_no_agents_still_prints_the_header() {
        let mut config = Config::default();
        config.agents.clear();
        config.round_limit = 1;
        let text = header(&config, None);
        assert!(!text.contains("harness"), "{text}");
        assert!(text.contains("Review-round limit: 1."), "{text}");
    }

    #[test]
    fn a_crew_without_a_reviewer_starts_no_reviewer() {
        let mut config = Config::default();
        config.agents.retain(|agent| agent.role != Role::Reviewer);
        let text = header(&config, None);
        assert!(
            text.contains("- reviewer: none; the orchestrator reviews it\n"),
            "{text}"
        );
        assert!(!text.contains("- reviewer: harness"), "{text}");
        assert_eq!(text.matches("  start args: ").count(), 2, "{text}");
    }

    #[test]
    fn a_crew_of_one_starts_no_agent_but_the_orchestrator() {
        let mut config = Config::default();
        config
            .agents
            .retain(|agent| agent.role == Role::Orchestrator);
        let text = header(&config, None);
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

    #[test]
    fn an_unreadable_configuration_names_its_error_and_remedy() {
        // D3: an agent never runs on the default crew without seeing why.
        let error = Config::from_toml(
            "round_limit = 5\n\n[[order]]\nstep = \"build\"\nrole = \"runner\"\ngates = []\n",
        )
        .unwrap_err()
        .to_string();
        let note = unreadable_note(&error);
        assert!(note.starts_with("config.toml is unreadable: "), "{note}");
        assert!(note.contains("runner"), "{note}");
        assert!(note.contains("talita project migrate"), "{note}");
        assert!(note.contains("The defaults are in force"), "{note}");
    }
}
