//! The skills `talita --skill` prints: the text an agent reads to take one role
//! of the flow. Plain text, not an envelope: an agent reads it as instructions.
//!
//! The texts are markdown embedded in the binary. Each opens with the crew the
//! configuration in force names, because the texts refer to "the reviewer
//! model above"; the planner starts no agent, so its text stands alone.

use std::ffi::OsString;
use std::io::Write;

use coding_crew_core::Role;
use coding_crew_core::config::user_home;
use coding_crew_core::crew;

/// The roles a skill is printed for, in the order the list prints them.
const ROLES: [Role; 4] = [
    Role::Orchestrator,
    Role::Builder,
    Role::Reviewer,
    Role::Planner,
];

/// The role in one line, for the list.
fn describe(role: Role) -> &'static str {
    match role {
        Role::Orchestrator => "runs the build, review and fix loop",
        Role::Builder => "builds one job, and fixes what a review found",
        Role::Reviewer => "reviews the change and reports its actionable defects",
        Role::Planner => "plans the work with the human, before it starts",
    }
}

/// The skill's text, as the file holds it.
fn text(role: Role) -> &'static str {
    match role {
        Role::Orchestrator => include_str!("../skills/orchestrator.md"),
        Role::Builder => include_str!("../skills/builder.md"),
        Role::Reviewer => include_str!("../skills/reviewer.md"),
        Role::Planner => include_str!("../skills/planner.md"),
    }
}

/// The role a name on the command line stands for.
fn role_of(name: &str) -> Result<Role, String> {
    ROLES
        .into_iter()
        .find(|role| role.as_str() == name)
        .ok_or_else(|| {
            let names: Vec<&str> = ROLES.iter().map(|role| role.as_str()).collect();
            format!(
                "unknown skill role {name}: the roles are {}",
                names.join(", ")
            )
        })
}

/// The roles and what each one does, one line each.
fn list() -> String {
    let mut out = String::new();
    for role in ROLES {
        out.push_str(&format!("{:<13}{}\n", role.as_str(), describe(role)));
    }
    out.push_str("\ntalita --skill <role> prints that role's skill.\n");
    out
}

/// One role's skill, opened by the crew in force and the note on why it is
/// the defaults, when it is.
fn for_role(role: Role, config: &coding_crew_core::Config, note: Option<&str>) -> String {
    if role == Role::Planner {
        return text(role).to_string();
    }
    format!("{}{}", crew::header(config, note), text(role))
}

/// Whether the command line asks for a skill: `--skill` or `--skill=<role>`
/// first.
pub fn asked(args: &[OsString]) -> bool {
    args.get(1)
        .and_then(|arg| arg.to_str())
        .is_some_and(|arg| arg == "--skill" || arg.starts_with("--skill="))
}

/// Print the list of roles, or one role's skill; returns the exit code. A
/// refusal is a usage error on stderr.
pub fn run(args: &[OsString]) -> i32 {
    let words: Vec<String> = args
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let name = match words.as_slice() {
        [flag] if flag == "--skill" => None,
        [flag, role] if flag == "--skill" => Some(role.as_str()),
        [joined] => joined.strip_prefix("--skill="),
        _ => {
            eprintln!(
                "--skill takes one role: talita --skill [orchestrator|builder|reviewer|planner]"
            );
            return 2;
        }
    };
    let text = match name.map(role_of) {
        None => list(),
        Some(Ok(role)) => {
            let (config, note) = crew::in_force(user_home().as_deref());
            for_role(role, &config, note.as_deref())
        }
        Some(Err(error)) => {
            eprintln!("{error}");
            return 2;
        }
    };
    let mut stdout = std::io::stdout();
    if stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
        .is_err()
    {
        return 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use coding_crew_core::Config;

    #[test]
    fn the_list_names_the_four_roles_with_a_line_each() {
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
        for role in ROLES {
            assert_eq!(role_of(role.as_str()).expect("a role"), role);
        }
        let error = role_of("runner").expect_err("runner is an old word, not a skill");
        for role in ["orchestrator", "builder", "reviewer", "planner"] {
            assert!(error.contains(role), "{error}");
        }
    }

    #[test]
    fn the_planner_is_its_text_alone_with_no_crew() {
        let text = for_role(Role::Planner, &Config::default(), None);
        assert_eq!(text, super::text(Role::Planner));
        assert!(!text.contains("# Crew"), "{text}");
    }

    #[test]
    fn the_crew_printed_is_the_session_crew_and_names_the_roles_it_leaves_out() {
        let mut crew = Config::default();
        crew.agents.truncate(1);
        let text = for_role(Role::Orchestrator, &crew, None);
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
        let pick = super::text(Role::Orchestrator);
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
        let text = super::text(Role::Orchestrator);
        let stop = &text[text.find("\n## Stop\n").expect("a Stop")..];
        assert!(
            stop.contains("No claimable task left and nothing in flight (a task still waiting"),
            "{stop}"
        );
    }

    #[test]
    fn each_role_opens_with_the_crew_and_then_its_own_text() {
        for role in ROLES.into_iter().filter(|role| *role != Role::Planner) {
            let text = for_role(role, &Config::default(), None);
            assert!(text.starts_with("# Crew\n"), "{text}");
            assert!(text.ends_with(super::text(role)), "{}", role.as_str());
            assert!(text.contains("Review-round limit: 5."), "{text}");
        }
    }

    #[test]
    fn an_unreadable_configuration_is_the_defaults_and_one_line_says_why() {
        let note = crew::unreadable_note("syntax error");
        let text = for_role(Role::Builder, &Config::default(), Some(&note));
        assert!(
            text.contains("config.toml is unreadable: syntax error. The defaults are in force"),
            "{text}"
        );
        assert!(text.contains("- builder: "), "{text}");
    }
}
