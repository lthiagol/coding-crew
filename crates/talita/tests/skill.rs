//! `talita --skill` through the real binary.
//!
//! The skill is text for an agent: it prints and exits, with the crew the
//! configuration in force names above the role's own words.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use coding_crew_core::Config;

const ROLES: [&str; 3] = ["orchestrator", "builder", "reviewer"];

/// The text a role's file holds, as the binary embeds it.
fn skill_text(role: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("skills")
        .join(format!("{role}.md"));
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// A scratch home of this test's own, fresh on every call, removed when the
/// guard drops.
fn fresh_home(name: &str) -> (tempfile::TempDir, PathBuf) {
    let guard = tempfile::Builder::new()
        .prefix(&format!("talita-skill-{name}-"))
        .tempdir()
        .expect("a scratch home");
    let dir = guard.path().to_path_buf();
    (guard, dir)
}

/// The configuration file under a home, its folder made.
fn config_file(home: &Path) -> PathBuf {
    let dir = home.join(".config").join("coding-crew");
    fs::create_dir_all(&dir).expect("the configuration home");
    dir.join("config.toml")
}

fn run(home: Option<&Path>, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_talita"));
    // Run from a folder that is no project, so the runtime is never read. The
    // crew variables are cleared: the file's crew is what these tests pin.
    let cwd = tempfile::tempdir().expect("a scratch folder");
    command
        .current_dir(cwd.path())
        .env_remove("CODING_CREW_ICONS")
        .env_remove("HUGO_CREW")
        .env_remove("HUGO_SESSION")
        .args(args);
    match home {
        Some(home) => command.env("HOME", home),
        None => command.env_remove("HOME"),
    };
    command.output().expect("running talita")
}

/// Run the binary with one environment variable set, the crew variables
/// otherwise cleared, so the case is the only crew in force.
fn run_with_crew(home: &Path, name: &str, value: &str, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_talita"));
    let cwd = tempfile::tempdir().expect("a scratch folder");
    command
        .current_dir(cwd.path())
        .env_remove("CODING_CREW_ICONS")
        .env_remove("HUGO_CREW")
        .env_remove("HUGO_SESSION")
        .env("HOME", home)
        .env(name, value)
        .args(args);
    command.output().expect("running talita")
}

fn stdout_of(output: &Output) -> String {
    assert!(output.status.success(), "talita failed: {output:?}");
    String::from_utf8(output.stdout.clone()).expect("the skill is UTF-8")
}

/// The text between two headings, the second one's heading excluded.
fn section<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    text.split(from)
        .nth(1)
        .and_then(|rest| rest.split(to).next())
        .unwrap_or_else(|| panic!("no {from} section:\n{text}"))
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
fn no_role_lists_the_three_roles_and_exits_zero() {
    let (_scratch, home) = fresh_home("list");
    let output = run(Some(&home), &["--skill"]);
    let text = stdout_of(&output);
    for role in ROLES {
        assert!(
            text.lines().any(|line| line.starts_with(role)),
            "{role} is not listed:\n{text}"
        );
    }
    assert!(
        text.lines().any(|line| line.starts_with("planner")),
        "the planner is not listed:\n{text}"
    );
    assert!(!text.contains("# Crew"), "the list carries a crew:\n{text}");
}

#[test]
fn each_role_prints_the_crew_and_then_its_text() {
    let (_scratch, home) = fresh_home("roles");
    for role in ROLES {
        let joined_form = format!("--skill={role}");
        let spaced = stdout_of(&run(Some(&home), &["--skill", role]));
        let joined = stdout_of(&run(Some(&home), &[joined_form.as_str()]));
        assert_eq!(spaced, joined, "{role}: the two forms print differently");
        assert!(spaced.starts_with("# Crew\n"), "{role}:\n{spaced}");
        assert!(
            spaced.contains("Review-round limit: 5."),
            "{role}:\n{spaced}"
        );
        assert!(
            spaced.ends_with(&skill_text(role)),
            "{role}: the text is not the file's:\n{spaced}"
        );
    }
}

#[test]
fn the_crew_header_reflects_a_configuration_that_is_not_the_default() {
    let (_scratch, home) = fresh_home("configured");
    let mut config = Config {
        round_limit: 2,
        ..Config::default()
    };
    config.agents[2].harness = "opencode".to_string();
    config.agents[2].model = "opencode-go/glm-5.3".to_string();
    config.agents[2].effort = Some("low".to_string());
    config.write(&config_file(&home)).expect("a configuration");

    let text = stdout_of(&run(Some(&home), &["--skill", "reviewer"]));
    assert!(text.contains("Review-round limit: 2."), "{text}");
    assert!(
        text.contains("- reviewer: harness opencode, model opencode-go/glm-5.3, effort low\n"),
        "{text}"
    );
    assert!(
        text.contains("  start args: --standalone --auto --session @native-id@\n"),
        "{text}"
    );
    assert!(
        text.contains("  start env: 'OPENCODE_CONFIG_CONTENT={"),
        "{text}"
    );
    assert!(!text.contains("Review-round limit: 5."), "{text}");
}

#[test]
fn an_unreadable_configuration_prints_the_defaults_and_says_so_in_one_line() {
    let (_scratch, home) = fresh_home("unreadable");
    let config = config_file(&home);
    fs::write(&config, "round_limit = \n").expect("a broken configuration");

    let text = stdout_of(&run(Some(&home), &["--skill", "builder"]));
    assert!(
        text.contains("config.toml is unreadable: syntax error"),
        "{text}"
    );
    assert!(
        text.contains("The defaults are in force until it is fixed"),
        "{text}"
    );
    assert!(text.contains("Review-round limit: 5."), "{text}");
    assert_eq!(
        fs::read_to_string(&config).expect("the configuration"),
        "round_limit = \n",
        "talita overwrote a configuration it could not read"
    );
}

#[test]
fn a_machine_with_no_home_prints_the_defaults_and_says_so() {
    let text = stdout_of(&run(None, &["--skill", "orchestrator"]));
    assert!(
        text.contains("no configuration yet: the defaults are in force.\n"),
        "{text}"
    );
    assert!(text.contains("Review-round limit: 5."), "{text}");
}

#[test]
fn the_orchestrator_names_its_agents_by_a_rule_not_fixed_ids() {
    // The mux's agent names share one namespace across projects and runs: the
    // skill names each agent from the run's tag, and checks the mux for a free name.
    let (_scratch, home) = fresh_home("names");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    assert!(text.contains("TALITA_SESSION"), "{text}");
    // A name the crew holds is taken too: a replacement must not reuse a row.
    let names = text
        .split("## Names")
        .nth(1)
        .and_then(|rest| rest.split("## Open the run").next())
        .expect("a Names section");
    assert!(names.contains("talita run show"), "{names}");
    // The free-name check reads the mux, and the name must be one the mux
    // takes by construction: the tag is letter-led, a child id's `.` becomes
    // `-`, and the whole fits the mux's pattern.
    for expected in [
        "hugo mux agent list",
        "[a-z][a-z0-9_-]{0,31}",
        "at most 32 characters",
        "last 6 characters of `TALITA_SESSION`",
        "letter-led",
        "every character the mux refuses becomes `-`, its `.` too",
    ] {
        assert!(
            names.contains(expected),
            "{expected} is missing from § Names:\n{names}"
        );
    }
    for fixed in ["cc-reviewer", "cc-b-", "`b-tsk"] {
        assert!(!text.contains(fixed), "{fixed} is a fixed id:\n{text}");
    }
}

#[test]
fn the_orchestrator_prompts_with_a_wait_and_sends_a_lost_prompt_once_more() {
    // A prompt is confirmed taken: the mux verb waits for the agent to be seen
    // working or blocked, and a prompt that times out is sent once more. An
    // agent that then sits idle or gone with no REPORT is dead, not polled
    // forever.
    let (_scratch, home) = fresh_home("prompt-wait");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let build = section(&text, "### Build", "### Review");
    let prompt = build
        .lines()
        .find(|line| line.contains("hugo mux agent prompt"))
        .unwrap_or_else(|| panic!("no prompt:\n{build}"));
    for flag in ["--until working", "--until blocked", "--timeout"] {
        assert!(prompt.contains(flag), "{flag} is missing:\n{prompt}");
    }
    let flat = build.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "send the same prompt once more",
        "A `prompt.timeout` answer means the prompt did not reach it",
        "`idle` or `gone` with no REPORT",
        "after that, the agent is dead",
        "Gone from `hugo mux agent list`",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{build}");
    }
}

#[test]
fn the_orchestrator_doc_resends_once_before_it_declares_an_agent_dead() {
    // FIND-01 (TSK95): S4 read a `prompt.timeout` after the verb's own resend
    // as death, where the skill pinned above sends the same prompt once more.
    // S4 and S5's matching clause restate the skill's rule.
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs");
    let path = docs.join("hugo/orchestrator.md");
    let body =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let build = section(&body, "### S4 Build", "### S5 Review");
    let rule = build
        .lines()
        .skip_while(|line| !line.contains("hugo mux agent prompt"))
        .collect::<Vec<_>>()
        .join("\n");
    let flat = rule.split_whitespace().collect::<Vec<_>>().join(" ");
    for flag in ["--until working", "--until blocked", "--timeout"] {
        assert!(flat.contains(flag), "{flag} is missing from S4:\n{rule}");
    }
    for expected in [
        "a prompt the agent left `idle` is sent once more by the verb itself, while its budget lasts.",
        "A `prompt.timeout` answer means the prompt did not reach it: send the same prompt once more.",
        "Left `idle` again, or a refusal `agent.blocked`, means the agent never took the job and is dead",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing from S4:\n{rule}"
        );
    }
    assert!(
        !flat.contains("A `prompt.timeout` after that"),
        "S4 reads one `prompt.timeout` as death:\n{rule}"
    );

    // S5's clause sends the reviewer's prompt the same way.
    let review = section(&body, "### S5 Review", "### S6 Fix");
    let flat = review.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "sent as S4's prompt is",
        "the same prompt once more on a `prompt.timeout`",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing from S5:\n{review}"
        );
    }
}

#[test]
fn the_orchestrator_skill_waits_re_arm_while_the_agent_is_alive() {
    // TSK44: a wait with no cap re-arms on expiry while the agent is working;
    // only a dead agent escalates: a journal note and a question to the human.
    let (_scratch, home) = fresh_home("wait-re-arm");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let build = section(&text, "### Build", "### Review")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "The wait has no cap",
        "re-arms the wait",
        "Never end the turn while the agent is `working`",
        "`working`: re-arm the wait",
        "talita note add <TSK> --body \"<agent> dead, no REPORT\"",
        "put the question to the human in the report",
        // TSK132: a long wait with no change is reported as a stall.
        "A wait that sees nothing change for 30 minutes",
        "is a stall, not silence",
        "working 30 min with no change: stalled?",
    ] {
        assert!(build.contains(expected), "{expected} is missing:\n{build}");
    }
}

#[test]
fn the_orchestrator_has_one_rule_for_a_blocked_agent() {
    // Q10 A: a blocked agent is stalled and the run stopped; the prompt is
    // never answered. § Build and § When it goes wrong say the same words.
    let (_scratch, home) = fresh_home("blocked-rule");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let build = section(&text, "### Build", "### Review");
    assert!(
        !build.contains("read and decide"),
        "§ Build still decides a blocked agent:\n{build}"
    );
    let wrong = text
        .split("## When it goes wrong")
        .nth(1)
        .expect("a When it goes wrong section");
    for (name, part) in [("Build", build), ("When it goes wrong", wrong)] {
        let flat = part.split_whitespace().collect::<Vec<_>>().join(" ");
        for expected in [
            "`talita crew stall <agent>`",
            "`talita run stop --why \"<agent> blocked\"`",
            "Never answer the prompt",
        ] {
            assert!(
                flat.contains(expected),
                "§ {name} does not carry {expected}:\n{part}"
            );
        }
    }
}

#[test]
fn the_orchestrator_checks_the_mux_before_it_creates_a_session() {
    // The name is chosen and checked before `talita session new --as` runs:
    // the mux check is the first line of the Build and Review blocks.
    let (_scratch, home) = fresh_home("check-first");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    for section in ["### Build", "### Review"] {
        let block = text
            .split(section)
            .nth(1)
            .unwrap_or_else(|| panic!("no {section}:\n{text}"));
        let check = block.find("hugo mux agent list").expect("the mux check");
        let session = block.find("talita session new").expect("a session new");
        assert!(
            check < session,
            "{section}: the check follows the session:\n{block}"
        );
    }
}

#[test]
fn a_failed_agent_start_stops_the_dispatch_before_any_prompt() {
    // TSK131: every agent start names the role's own agent and is guarded, so
    // an opencode start that never lands on it sends no brief; the skill says
    // what follows (the dead path).
    let (_scratch, home) = fresh_home("start-guard");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let starts: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("hugo mux agent start k3f9ds"))
        .collect();
    assert!(
        starts.len() >= 2,
        "the builder and reviewer starts: {starts:?}"
    );
    for line in &starts {
        assert!(
            line.contains(r#"|| { echo "agent start failed"; exit 1; }"#),
            "an unguarded start: {line}"
        );
    }
    let build = section(&text, "### Build", "### Review");
    assert!(build.contains("--agent builder --"), "{build}");
    assert!(build.contains("A failed `hugo mux agent start`"), "{build}");
    assert!(build.contains("the dead path"), "{build}");
    assert!(text.contains("--agent reviewer --"), "{text}");
    assert!(text.contains("a failed start is a dead reviewer"), "{text}");
}

#[test]
fn the_orchestrator_compares_the_builders_mux_id_with_the_minted_one() {
    // TSK112, ADR 0027 decision 5 as amended: for a harness started with a
    // session flag the id hugo minted is the builder's native id. The id `hugo
    // mux agent get` answers is compared with it only when the mux reports one;
    // a mismatch is noted and told to the human, and an absent mux id — what
    // every opencode pane reports — is not a fault: it is not journalled and it
    // never stops the block.
    let (_scratch, home) = fresh_home("mux-minted");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let build = section(&text, "### Build", "### Review");
    let start = build.find("hugo mux agent start").expect("the start");
    let check = build.find(".data.agent.native").expect("the mux check");
    let record = build.find("sessions[$s].native").expect("the record");
    let prompt = build.find("hugo mux agent prompt").expect("the prompt");
    assert!(
        start < check && check < prompt && record < prompt,
        "the check is not between the start and the prompt:\n{build}"
    );
    let flat = build.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "--pane \"$PANE\"",
        "PANE=$(jq -er .data.pane <<< \"$R\") || { echo \"no builder pane\"; exit 1; }",
        "|| { MUX=\"\"; }",
        "|| { RECORD=\"\"; talita note add <TSK>",
        "`$NATIVE` is the id hugo minted for the builder before its tab opened",
        "`$MUX` is the native id `hugo mux agent get` reports for the builder's pane",
        "They are compared only when the mux reports one",
        "Write neither id: journal it",
        "talita note add <TSK> --body \"mux native id $MUX is not the minted $NATIVE for k3f9ds-b-tsk04-0\"",
        "name the mismatch to the human in the report",
        "An empty `$MUX` is not a fault: nothing is noted, and the block goes on.",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{build}");
    }
    // The captures fail closed: `jq -r` would print "null" and two nulls compare equal.
    for call in [".data.pane", ".data.agent.native", "sessions[$s].native"] {
        let line = build
            .lines()
            .find(|line| line.contains(call) && line.contains("jq"))
            .unwrap_or_else(|| panic!("no {call} capture:\n{build}"));
        assert!(line.contains("jq -er") && line.contains("|| {"), "{line}");
        // A failed mux or record capture does not end the block: the prompt still goes.
        if call != ".data.pane" {
            assert!(!line.contains("exit"), "{line}");
        }
    }
    // An absent mux id is read as none and left at that: no note, no stop.
    let mux = build
        .lines()
        .find(|line| line.contains("MUX=$(hugo mux agent get") && line.contains("| jq"))
        .unwrap_or_else(|| panic!("no mux native id capture:\n{build}"));
    assert!(mux.contains("|| { MUX=\"\"; }"), "{mux}");
    assert!(
        !mux.contains("talita note add"),
        "an absent mux id is still journalled:\n{mux}"
    );
}

#[test]
fn the_orchestrator_rereads_the_reviewers_native_id_before_each_review() {
    // TSK64: a `/clear` before a later task keeps the reviewer session while the
    // mux's id for its pane may change, so the check runs before each review and
    // the id it settles on goes on that task's calls as `--native-session`.
    // TSK112, ADR 0027 decision 5 as amended: the id hugo minted for the
    // reviewer is its native id and is authoritative — it is kept in the round
    // folder and read back — the mux's id is compared with it only when the mux
    // reports one, and a mismatch is noted and told to the human. A record that
    // already holds an id keeps it: the calls carry the record's id, which a
    // write is never refused for.
    let (_scratch, home) = fresh_home("mux-reviewer-record");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let review = section(&text, "### Review", "### Fix");
    // TSK113: the `/clear` and its wait for the new id come first, so the
    // check's own read is the one after them, and the round's prompt is the
    // reviewer prompt, not the `/clear`.
    let clear = review
        .find("hugo mux agent prompt <reviewer> /clear")
        .expect("the /clear");
    let check_at = review
        .find("**The mux check (3-agent).**")
        .expect("the mux check");
    assert!(
        clear < check_at,
        "the /clear follows the mux check:\n{review}"
    );
    let after = &review[check_at..];
    let check = check_at + after.find(".data.agent.native").expect("the mux check");
    let prompt = review
        .find("hugo mux agent prompt <reviewer> \"Run talita --skill reviewer")
        .expect("the round's prompt");
    assert!(
        check < prompt,
        "the check does not run before the round's prompt:\n{review}"
    );
    let flat = review.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "`RPANE=$(jq -er .data.pane <<< \"$R\")",
        "`printf '%s\\n' k3f9ds-r > <round>/reviewer-name`",
        "`printf '%s\\n' \"$S\" > <round>/reviewer-session`",
        "`printf '%s\\n' \"$NATIVE\" > <round>/reviewer-native`",
        "S=$(cat <round>/reviewer-session)",
        "NATIVE=$(cat <round>/reviewer-native) || { NATIVE=\"\"; }",
        "It runs before each review, not once per reviewer session",
        "A replacement reviewer (§ When it goes wrong) is a new session: its name, session and minted native id are written to `<round>/reviewer-name`, `<round>/reviewer-session` and `<round>/reviewer-native`",
        "MUX=$(hugo mux agent get \"$RNAME\" | jq -er '.data.agent.native | select(. != \"\")')",
        "jq -er --arg s \"$S\" '.data.task.sessions[$s].native' <<< \"$TASK\"",
        "A refused record read is not an absent entry: `talita task show` failing stops the check and the dispatch",
        // The minted id is the reviewer's native id, and it is kept where the
        // check reads it back.
        "`$NATIVE` is the id hugo minted for the reviewer, read back from the round folder",
        "authoritative (ADR 0027 decision 5)",
        // An absent mux id is not a fault.
        "none is not a fault: nothing is noted and nothing stops the dispatch",
        // D2: carrying nothing on a mismatch still names the tab env's id, which
        // is not the record's once the record holds another id.
        "No entry: they carry `$NATIVE`, the minted id",
        "An entry whose `native` is not empty: they carry `$RECORD`, the id the map holds",
        "A write naming it is never refused; carrying nothing would not avoid the refusal",
        "a call with no `--native-session` flag still names the tab env's `TALITA_NATIVE_SESSION`",
        "and is refused `identity.conflict`",
        "talita note add <TSK> --body \"mux native id $MUX is not the minted $NATIVE for $S\"",
        "name it to the human in the report, and go on with the review",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{review}");
    }
    // The captures of the check fail closed: a null or refused read of the
    // mux's native id leaves `$MUX` empty, and a task the reviewer session has
    // not written on yet leaves the record empty. A refused `task show` is told
    // apart from that absent entry and stops the check.
    let mux = review
        .lines()
        .find(|line| line.contains("MUX=$(hugo mux agent get") && line.contains("| jq"))
        .unwrap_or_else(|| panic!("no native id capture:\n{review}"));
    assert!(mux.contains("jq -er") && mux.contains("|| {"), "{mux}");
    assert!(mux.contains("MUX=\"\""), "{mux}");
    assert!(
        !mux.contains("talita note add"),
        "an absent mux id is journalled:\n{mux}"
    );
    assert!(!mux.contains("exit"), "{mux}");
    let record = review
        .lines()
        .find(|line| line.contains("sessions[$s].native") && line.contains("jq"))
        .unwrap_or_else(|| panic!("no record capture:\n{review}"));
    assert!(
        record.contains("jq -er") && record.contains("|| {"),
        "{record}"
    );
    assert!(record.contains("RECORD=\"\""), "{record}");
    assert!(!record.contains("exit"), "{record}");
    let task = review
        .lines()
        .find(|line| line.contains("TASK=$(talita task show <TSK>)"))
        .unwrap_or_else(|| panic!("no task read:\n{review}"));
    assert!(task.contains("|| {") && task.contains("exit 1"), "{task}");
    // The check's block stands alone: it reads $S, the name and the minted id
    // back from the round folder.
    let block = check_at + after.find("RNAME=$(cat").expect("the check block");
    let read_s = check_at
        + after
            .find("S=$(cat <round>/reviewer-session)")
            .expect("S read back");
    let read_native = check_at
        + after
            .find("NATIVE=$(cat <round>/reviewer-native)")
            .expect("the minted id read back");
    assert!(
        block < read_s && read_s < read_native && read_native < check,
        "{review}"
    );
}

#[test]
fn the_orchestrator_clears_the_reviewer_until_idle_and_waits_for_the_new_id() {
    // TSK113, ITM39: `hugo mux agent prompt` takes `--until idle`, so a
    // `/clear` — a prompt that never makes the agent work — is confirmed
    // instead of answering `prompt.timeout`, which § Build's rule would have
    // sent once more. Under rex the pane's native id moves a few seconds after
    // the `/clear`, so the block polls `hugo mux agent get` until the id differs
    // from the one read before the `/clear`, bounded at about 30 s, and the mux
    // check reads it only then. A timeout is journalled, never resent, and never
    // a stop.
    let (_scratch, home) = fresh_home("clear-until-idle");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let review = section(&text, "### Review", "### Fix");

    // The `/clear` goes out on one line, until idle, with a timeout of its own.
    let clear = review
        .lines()
        .find(|line| line.contains("hugo mux agent prompt") && line.contains("/clear"))
        .unwrap_or_else(|| panic!("no /clear prompt:\n{review}"));
    for flag in ["--until idle", "--timeout"] {
        assert!(clear.contains(flag), "{flag} is missing:\n{clear}");
    }
    // It is never sent again, whatever it answers.
    let flat = review.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "it is never sent again",
        "the verb does not resend a call that names `idle`",
        "a `/clear` that ran must not run twice",
        "A `prompt.timeout` there is journalled by the line itself and the wait goes on.",
        "nothing is stopped and nothing is resent.",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{review}");
    }

    // The id before the `/clear` is read first, the poll follows it, and the
    // mux check's own read comes after the wait.
    let before = review
        .find("BEFORE=$(hugo mux agent get")
        .expect("the id read before the /clear");
    let clear_at = review.find(clear).expect("the /clear");
    let poll = review
        .find("NOW=$(hugo mux agent get")
        .expect("the poll for the new id");
    let check = review
        .find("MUX=$(hugo mux agent get")
        .expect("the mux check");
    assert!(
        before < clear_at && clear_at < poll && poll < check,
        "the order is not read, /clear, wait, check:\n{review}"
    );
    // Both reads fail closed: an empty or null native is no id, not "null".
    for line in [
        review
            .lines()
            .find(|line| line.contains("BEFORE=$(hugo mux agent get"))
            .expect("the before read"),
        review
            .lines()
            .find(|line| line.contains("NOW=$(hugo mux agent get"))
            .expect("the poll read"),
    ] {
        assert!(
            line.contains("jq -er") && line.contains(".data.agent.native | select(. != \"\")"),
            "{line}"
        );
        assert!(line.contains("|| {"), "{line}");
    }
    // The wait is bounded, and it runs only for a pane the mux reported an id
    // for: an absent id — every opencode pane — has nothing to move.
    let wait = section(
        review,
        "BEFORE=$(hugo mux agent get",
        "**The mux check (3-agent).**",
    );
    for expected in [
        "if [ -n \"$BEFORE\" ]",
        "+ 30",
        "while",
        "sleep 1",
        "[ \"$NOW\" != \"$BEFORE\" ]",
    ] {
        assert!(wait.contains(expected), "{expected} is missing:\n{wait}");
    }
    // An unmoved id is journalled, and the check goes on.
    assert!(
        wait.contains(
            "talita note add <TSK> --body \"the native id of $RNAME did not move within 30 s of /clear\""
        ),
        "the wait's timeout is not journalled:\n{wait}"
    );
    for expected in [
        "The wait is bounded at about 30 s",
        "a pane it reports none for — every opencode pane — has nothing to move, and an absent id is not a fault.",
        "A wait that ends with the id unmoved journals that and goes on to the mux check",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{review}");
    }
    // The check reads the id only once the wait has ended.
    assert!(
        flat.contains("Read it after that `/clear` — once the wait above has ended — and before the round's `crew assign` and prompt"),
        "§ Review does not read the id after the wait:\n{review}"
    );
}

#[test]
fn the_mux_check_carries_the_id_a_clear_moved_the_pane_to() {
    // TSK113 FIND-01: the wait makes the check read the post-`/clear` id, but the
    // check still took the minted `$NATIVE` for the reviewer's id, so a moved id
    // was journalled as a mismatch on every later task and, with no entry, the
    // brief and the review calls carried the pre-`/clear` id. The wait's answer
    // goes to `<round>/reviewer-moved`; the check reads it fail-closed, carries
    // `$MUX` as `$NATIVE` and rewrites `<round>/reviewer-native` with it, and
    // compares `$MUX` with `$NATIVE` only before any `/clear` moved the id. A
    // wait that timed out with the id unmoved keeps the mismatch branch, and
    // that task's calls carry the record's id.
    let (_scratch, home) = fresh_home("moved-native-id");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let review = section(&text, "### Review", "### Fix");
    let flat = review.split_whitespace().collect::<Vec<_>>().join(" ");

    // The wait writes its answer, and only a differing id makes it true.
    let wait = section(
        review,
        "BEFORE=$(hugo mux agent get",
        "**The mux check (3-agent).**",
    );
    let guard = wait
        .find("if [ -n \"$BEFORE\" ]")
        .expect("the wait's guard");
    let note = wait
        .find("talita note add <TSK> --body \"the native id of $RNAME did not move within 30 s of /clear\"")
        .expect("the unmoved-id note");
    let flag = wait
        .find("printf '%s\\n' \"$MOVED\" > <round>/reviewer-moved")
        .expect("the wait's answer written to the round folder");
    assert!(
        guard < note && note < flag,
        "the note is not inside the wait's guard, before the answer:\n{wait}"
    );
    assert!(
        wait.contains("MOVED=false"),
        "the answer defaults to a move:\n{wait}"
    );
    let moved = wait
        .lines()
        .find(|line| line.contains("MOVED=true"))
        .unwrap_or_else(|| panic!("nothing sets the answer true:\n{wait}"));
    assert!(
        moved.contains("[ \"$NOW\" != \"$BEFORE\" ]"),
        "the answer is true without a differing id:\n{moved}"
    );

    // The check reads that answer fail-closed: no `/clear` yet is no move.
    let check_at = review
        .find("**The mux check (3-agent).**")
        .expect("the mux check");
    let after = &review[check_at..];
    let read_moved = check_at
        + after
            .find("MOVED=$(cat <round>/reviewer-moved) || { MOVED=false; }")
            .expect("the check does not read the wait's answer");
    let read_mux = check_at
        + after
            .find("MUX=$(hugo mux agent get")
            .expect("the mux read");
    // The moved id is carried, and the round folder rewritten with it.
    let carry = check_at
        + after
            .find("if [ \"$MOVED\" = true ] && [ -n \"$MUX\" ]; then NATIVE=\"$MUX\"; printf '%s\\n' \"$MUX\" > <round>/reviewer-native; fi")
            .expect("the check does not carry the id a /clear moved to");
    assert!(
        read_moved < read_mux && read_mux < carry,
        "the answer is not read before the mux id, which is not read before the carry:\n{review}"
    );
    let carried = &review[carry..];
    let carried = carried.lines().next().expect("the carry line");
    assert!(!carried.contains("talita note add"), "{carried}");
    assert!(!carried.contains("exit"), "{carried}");

    for expected in [
        // The moved id is the reviewer's current id, not a mismatch.
        "After a `/clear` whose wait saw the id move, `$MUX` is the reviewer's current native id, not a mismatch: the check carries it as `$NATIVE` and rewrites `<round>/reviewer-native` with it",
        "so a task the session has not written on carries the id the pane has now and not the pre-`/clear` one.",
        "`$MOVED` is that wait's answer, read back fail-closed from `<round>/reviewer-moved`: it is `false` before any `/clear` went out, and after one whose wait timed out with the id unmoved.",
        // The comparison stands only before a `/clear` moved the id.
        "When the mux does report one and no `/clear` has moved the id, it is compared with `$NATIVE`: a `$MUX` that differs is a mismatch.",
        "A wait that timed out with the id unmoved is such a case: its own note stands, this branch applies, and that task's calls carry the record's id.",
        // The no-entry case carries the current id, not the minted one.
        "or, once a `/clear` has moved the pane's id, the id the mux reports now, which `$NATIVE` then holds.",
        "The wait's answer is written to `<round>/reviewer-moved` for the mux check below: `true` once the wait saw the id move, `false` when it did not — or when there was no id to wait on — and absent before any `/clear` went out.",
        // A replacement reviewer starts with no move of the one that is gone.
        "A `/clear` of the reviewer that is gone is not the new one's: `rm -f <round>/reviewer-moved` with them, so the check reads no move and compares the new reviewer's id.",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{review}");
    }

    // § Native ids keeps the folder's id the reviewer's current one.
    let native = section(&text, "## Native ids", "## Open the run")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        native.contains(
            "a `/clear` that moves the pane's id replaces it there with the id the mux then reports."
        ),
        "§ Native ids does not say what replaces the minted id:\n{native}"
    );
}

#[test]
fn a_review_brief_tells_the_reviewer_to_carry_the_reread_native_id() {
    // TSK64 D1: in the 3-agent crew the reviewer makes the review calls, and its
    // skill takes `TALITA_NATIVE_SESSION` from its env, so the orchestrator's
    // review brief must name the id the mux check settled on and tell the reviewer
    // to pass it, § Brief must list that line, and the reviewer skill must pass it.
    // TSK112 FIND-01: the check reads no id from the mux for an opencode reviewer,
    // so a brief naming "the native id the mux check read" named none and left the
    // reviewer writing with its tab env's id, refused `identity.conflict` when the
    // record held another one.
    let (_scratch, home) = fresh_home("review-brief-native-id");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let review = section(&text, "### Review", "### Fix")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "The round's review brief names that id and tells the reviewer to pass it as `--native-session <id>` on every review call of that task",
        "in the 3-agent crew the reviewer makes those calls, not you",
        "Its skill takes `TALITA_NATIVE_SESSION` from its env, which the `/clear` may have left behind",
    ] {
        assert!(
            review.contains(expected),
            "{expected} is missing:\n{review}"
        );
    }
    let brief = section(&text, "### Brief", "### Build")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "In a 3-agent crew it also names the native id § Review's mux check settled on for the reviewer — the minted id, the one a `/clear` moved the pane to, or the one the task's record holds — and tells the reviewer to pass it as `--native-session <id>` on every review call of that task",
        "a brief that names no id leaves the reviewer writing with its tab env's `TALITA_NATIVE_SESSION`",
    ] {
        assert!(brief.contains(expected), "{expected} is missing:\n{brief}");
    }
    // FIND-01: the brief names the id the check settled on, never one it read
    // from the mux, which an opencode reviewer pane does not report.
    assert!(
        !brief.contains("the native id the mux check read"),
        "§ Brief still names the id the mux check read:\n{brief}"
    );

    let reviewer = stdout_of(&run(Some(&home), &["--skill", "reviewer"]));
    let reviewer = reviewer.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "When the brief names a native id for this round, pass it as `--native-session <id>` on every review call you make",
        "a flag beats your env's `TALITA_NATIVE_SESSION`",
        "each call carrying `--native-session <id>` when the brief names one",
    ] {
        assert!(
            reviewer.contains(expected),
            "{expected} is missing:\n{reviewer}"
        );
    }
}

#[test]
fn the_review_check_stops_only_when_the_record_holds_an_empty_native_id() {
    // TSK64 FIND-04: an entry that exists with an empty `native` reads as "not
    // written yet" to `jq -er` on `.native`, so an id would be sent and the
    // write refused `identity.conflict`. The check reads the entry's presence
    // apart from its native and still stops the dispatch there — the record
    // holding none is what stops it.
    // TSK112, ADR 0027 decision 5 as amended: the mux reporting no id stops
    // nothing. A reviewer whose pane the mux reports no native id for — every
    // opencode pane — is dispatched with the minted id, and no run is stopped
    // for it.
    let (_scratch, home) = fresh_home("review-no-native-id");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let review = section(&text, "### Review", "### Fix");
    let flat = review.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        // The entry's presence is read apart from its native.
        "ENTRY=$(jq -er --arg s \"$S\" '.data.task.sessions[$s] != null' <<< \"$TASK\") || { ENTRY=false; }",
        "`$ENTRY` reads that presence on its own, since `jq -er` on `.data.task.sessions[$s].native` exits 0 with an empty string for an entry whose `native` is empty and 1 only for an absent entry",
        // TSK112: a mux that reports nothing is not a fault; the minted id is carried.
        "An empty `native` counts as none — `jq -er` exits 0 on an empty string, so the read ends with `select(. != \"\")` — and none is not a fault: nothing is noted and nothing stops the dispatch.",
        "No entry: they carry `$NATIVE`, the minted id",
        "With no minted id they carry `$MUX` when the mux reports one, and nothing when it reports none: neither is a stop.",
        "A reviewer the mux knows no more, which `hugo mux agent get \"$RNAME\"` refuses `agent.not_found`, leaves `$MUX` empty like any absent id: it is § When it goes wrong's dead-reviewer row.",
        // FIND-04: an entry that exists with an empty native is still a stop.
        "An entry whose `native` is empty: stop the dispatch, and journal it",
        "talita note add <TSK> --body \"the record holds an empty native id for $S\"",
        "A write naming an id the map does not hold is refused `identity.conflict`, so neither `$NATIVE` nor `$MUX` can be carried",
        "The mux reporting no id is not what stops it: the record holding none is.",
        // The map holding an id is what goes on with the review.
        "An entry whose `native` is not empty: they carry `$RECORD`, the id the map holds",
        "Go on with the review.",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{review}");
    }
    // No stop, and no note, is left for an absent mux id anywhere in the skill.
    for gone in [
        "no native id for the reviewer pane",
        "the mux reports no native id",
    ] {
        assert!(
            !text.contains(gone),
            "the skill still carries {gone}:\n{text}"
        );
    }
    // § Native ids says the mux's id is the agent's only where none was minted,
    // and that an absent one is not a fault.
    let native = section(&text, "## Native ids", "## Open the run")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        native.contains(
            "there the mux's id is the agent's native id: § Review's mux check carries it in the round's review brief when the mux reports one, and sends the review with no id named when it reports none."
        ),
        "§ Native ids does not carry the no-session-flag case into § Review:\n{native}"
    );
    assert!(
        native.contains(
            "a mux that reports none is not a fault — it is not noted and it never stops a run."
        ),
        "§ Native ids does not make an absent mux id a fault:\n{native}"
    );
}

#[test]
fn an_empty_native_id_reads_as_none_not_as_an_id() {
    // TSK64 FIND-05: `jq -er` exits 0 on an empty string, so an agent whose
    // `native` is `""` — or `null`, the mux's word for reporting none — left
    // `$MUX` holding a value that is no id. The read ends with `select(. != "")`,
    // so both an empty and a null native leave `$MUX` empty. TSK112: that none
    // is then nothing to compare — it is not an id, and it is not a fault.
    let (_scratch, home) = fresh_home("empty-native-id");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let review = section(&text, "### Review", "### Fix");
    let mux = review
        .lines()
        .find(|line| line.contains("MUX=$(hugo mux agent get") && line.contains("| jq"))
        .unwrap_or_else(|| panic!("no native id capture:\n{review}"));
    assert!(
        mux.contains(".data.agent.native | select(. != \"\")'"),
        "the read takes an empty value as an id:\n{mux}"
    );
    assert!(
        mux.contains("|| { MUX=\"\"; }"),
        "the read does not leave `$MUX` empty when the mux reports none:\n{mux}"
    );
    let flat = review.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "An empty `native` counts as none — `jq -er` exits 0 on an empty string, so the read ends with `select(. != \"\")` — and none is not a fault: nothing is noted and nothing stops the dispatch.",
        "No entry: they carry `$NATIVE`, the minted id",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{review}");
    }
}

#[test]
fn a_refused_session_capture_stops_the_block() {
    // D1: `jq -r` prints "null" when talita refuses, and talita then takes
    // "null" as a session. Every capture of a session or a claim's session
    // uses `jq -er`, which exits non-zero on null, and stops on failure.
    let (_scratch, home) = fresh_home("capture-guard");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let captures = [
        ("talita session new --as", "| jq -er .data.session) || {"),
        ("talita claim show", "| jq -er .data.claim.session) || {"),
    ];
    for (call, guard) in captures {
        let lines = text
            .lines()
            .filter(|line| line.contains(call) && line.contains("| jq"))
            .collect::<Vec<_>>();
        assert!(!lines.is_empty(), "no {call} capture:\n{text}");
        for line in lines {
            assert!(line.contains(guard), "an unguarded {call} capture: {line}");
        }
    }
}

#[test]
fn no_skill_types_a_session_id_and_the_agents_take_theirs_from_the_env() {
    // TSK48: no skill carries a session id to copy or fill by hand. The
    // orchestrator captures the session it mints; the agents read their tab's env.
    let (_scratch, home) = fresh_home("no-typed-session");
    for role in ROLES {
        let text = skill_text(role);
        for placeholder in ["<s>", "REPLACE", "ses-"] {
            assert!(
                !text.contains(placeholder),
                "{role} carries {placeholder}:\n{text}"
            );
        }
    }
    let orchestrator = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    assert!(
        orchestrator.contains("S=$(talita session new"),
        "the session is not captured:\n{orchestrator}"
    );
    for role in ["builder", "reviewer"] {
        let flat = skill_text(role)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            flat.contains(
                "Use `TALITA_SESSION` and `TALITA_NATIVE_SESSION` from your environment: \
                 never pass `--session` by hand."
            ),
            "{role} does not take its session from the env:\n{flat}"
        );
    }
}

#[test]
fn the_orchestrator_claims_and_starts_before_the_builders_tab_opens() {
    // A builder left to claim its own task can skip it, as dogfooding showed.
    // The orchestrator claims and starts under the builder's identity, and the
    // tab opens on an `executing` task.
    let (_scratch, home) = fresh_home("claim-first");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let build = text
        .split("### Build")
        .nth(1)
        .and_then(|rest| rest.split("### Review").next())
        .expect("a Build section");
    let index = |needle: &str| {
        build
            .find(needle)
            .unwrap_or_else(|| panic!("no {needle:?} in the Build section:\n{build}"))
    };
    let session = index("talita session new");
    let join = index("talita crew join");
    let claim = index("talita claim take");
    let start = index("talita task start");
    let show = index("must read executing");
    let tab = index("hugo mux tab open");
    assert!(
        session < join && join < claim && claim < start && start < show && show < tab,
        "the claim, the start and the status check do not sit between the crew \
         join and the tab:\n{build}"
    );
    let line = |needle: &str| {
        build
            .lines()
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?} line:\n{build}"))
    };
    for flag in [
        "--as k3f9ds-b-tsk04-0",
        "--role builder",
        "--session \"$S\"",
        "--lease 2h",
    ] {
        assert!(
            line("talita claim take").contains(flag),
            "the claim does not carry {flag}:\n{build}"
        );
    }
    for flag in [
        "--as k3f9ds-b-tsk04-0",
        "--role builder",
        "--session \"$S\"",
    ] {
        assert!(
            line("talita task start").contains(flag),
            "the start does not carry {flag}:\n{build}"
        );
    }
}

#[test]
fn the_orchestrator_that_builds_itself_claims_and_starts_before_any_edit() {
    // With no builder in the crew the orchestrator builds; the builder
    // skill's first check stops a job whose claim does not name the builder.
    let (_scratch, home) = fresh_home("self-build-claim");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let path = text
        .split("With no builder in the crew")
        .nth(1)
        .and_then(|rest| rest.split("### Review").next())
        .expect("a no-builder Build path");
    let index = |needle: &str| {
        path.find(needle)
            .unwrap_or_else(|| panic!("no {needle:?} in the no-builder path:\n{path}"))
    };
    let join = index("talita crew join");
    let claim = index("talita claim take");
    let start = index("talita task start");
    let show = index("must read executing");
    assert!(
        join < claim && claim < start && start < show,
        "the no-builder path does not claim, start and check in order:\n{path}"
    );
    for needle in ["talita claim take", "talita task start"] {
        let line = path
            .lines()
            .find(|line| line.contains(needle))
            .expect("the line");
        for flag in [
            "--as k3f9ds-b-tsk04-0",
            "--role builder",
            "--session \"$S\"",
        ] {
            assert!(
                line.contains(flag),
                "{needle} does not carry {flag}:\n{path}"
            );
        }
    }
}

#[test]
fn a_fix_job_does_not_claim_and_checks_remediating_before_its_tab() {
    // The claim stays with the execution session: talita refuses a take on a
    // `remediating` task. The orchestrator checks the status instead.
    let (_scratch, home) = fresh_home("fix-check");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let fix = text
        .split("### Fix")
        .nth(1)
        .and_then(|rest| rest.split("### Pass and commit").next())
        .expect("a Fix section");
    assert!(
        !fix.lines()
            .any(|line| line.trim_start().starts_with("talita claim take")),
        "a fix job invents a claim:\n{fix}"
    );
    let check = fix
        .find("read `remediating` before the tab opens")
        .unwrap_or_else(|| panic!("no status check:\n{fix}"));
    let tab = fix
        .find("tab and prompt of Build")
        .unwrap_or_else(|| panic!("no tab:\n{fix}"));
    assert!(check < tab, "the check follows the tab:\n{fix}");
}

#[test]
fn the_crew_prints_the_native_id_placeholder_in_the_start_args_and_env() {
    // The crew is printed once for the run, so it names the id's place, not an
    // id: one token in the args and the env, so one substitution fills both.
    let (_scratch, home) = fresh_home("native-crew");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let crew = section(&text, "# Crew", "# Skill: orchestrator");
    for role in ROLES {
        let block = agent_block(crew, role);
        assert!(
            block.contains("--session-id @native-id@"),
            "{role}'s start args:\n{block}"
        );
        assert!(
            block.contains("  start env: TALITA_NATIVE_SESSION=@native-id@"),
            "{role}'s start env:\n{block}"
        );
    }
}

#[test]
fn the_orchestrator_mints_a_native_id_per_agent_and_its_calls_carry_that_agents_identity() {
    // D-F13: the first write of a session records its identity, so the claim
    // and the start must name the agent's model, harness and native id.
    let (_scratch, home) = fresh_home("native-skill");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "hugo --native-id --harness <harness>",
        "@native-id@",
        "TALITA_NATIVE_SESSION",
        "hugo mux agent get",
        "no session flag",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{text}");
    }

    let build = section(&text, "### Build", "### Review");
    for call in [
        "talita session new",
        "talita crew join",
        "talita claim take",
        "talita task start",
    ] {
        let line = build
            .lines()
            .find(|line| line.contains(call))
            .unwrap_or_else(|| panic!("no {call} in § Build:\n{build}"));
        for flag in ["--model", "--harness", "--native-session"] {
            assert!(line.contains(flag), "{call} carries no {flag}:\n{line}");
        }
    }
    // The no-builder path acts for the builder under the orchestrator's own
    // identity, since the job runs in its pane.
    let own = build
        .split("With no builder in the crew")
        .nth(1)
        .unwrap_or_else(|| panic!("no no-builder path:\n{build}"));
    for call in ["talita claim take", "talita task start"] {
        let line = own
            .lines()
            .find(|line| line.contains(call))
            .expect("the line");
        for flag in [
            "--model \"$TALITA_MODEL\"",
            "--harness \"$TALITA_HARNESS\"",
            "--native-session \"$TALITA_NATIVE_SESSION\"",
        ] {
            assert!(line.contains(flag), "{call} carries no {flag}:\n{line}");
        }
    }

    let review = section(&text, "### Review", "### Fix");
    for call in ["talita session new", "talita crew join"] {
        let line = review
            .lines()
            .find(|line| line.contains(call))
            .unwrap_or_else(|| panic!("no {call} in § Review:\n{review}"));
        for flag in ["--model", "--harness", "--native-session"] {
            assert!(line.contains(flag), "{call} carries no {flag}:\n{line}");
        }
    }
    let fix = section(&text, "### Fix", "### Pass and commit");
    let flat_fix = fix.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat_fix.contains("with its own native id minted for it"),
        "§ Fix mints no id for the fix builder:\n{fix}"
    );
}

#[test]
fn the_orchestrator_records_the_reviewer_tab_and_its_own_and_closes_them_from_the_files() {
    // TSK122, ITM46: the round folder holds the reviewer's tab from the moment
    // its tab opens, and the orchestrator's own from `hugo mux check` at
    // Preflight. The stop closes both by reading those files — the reviewer's
    // first, its own last — never from what a step remembered. A null own tab
    // is journalled and named in the report.
    let (_scratch, home) = fresh_home("tabs-recorded");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));

    let preflight = section(&text, "## Preflight", "## Names");
    let flat = preflight.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "The `data.tab` it answers is your own tab",
        "printf '%s\\n' \"$TAB\" > <round>/orchestrator-tab",
        "A null tab — a pane the mux cannot name — writes an empty line and stops nothing",
        "the stop journals it and names it in the report",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing:\n{preflight}"
        );
    }
    let read = preflight
        .find("TAB=$(jq -er .data.tab <<< \"$CHECK\")")
        .expect("the own tab's read");
    let write = preflight
        .find("> <round>/orchestrator-tab")
        .expect("the own tab's write");
    assert!(
        read < write,
        "the own tab is written before it is read:\n{preflight}"
    );

    // The reviewer's tab is written where its tab opens, from the tab open
    // answer, beside the name, the session and the minted id.
    let review = section(&text, "### Review", "### Fix");
    let flat_review = review.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "RTAB=$(jq -er .data.tab <<< \"$R\")",
        "printf '%s\\n' \"$RTAB\" > <round>/reviewer-tab",
        "its name, session and minted native id are written to `<round>/reviewer-name`, `<round>/reviewer-session` and `<round>/reviewer-native`",
    ] {
        assert!(
            flat_review.contains(expected),
            "{expected} is missing:\n{review}"
        );
    }
    let open = review
        .find("hugo mux tab open")
        .expect("the reviewer's tab");
    let tab = review
        .find("> <round>/reviewer-tab")
        .expect("the reviewer tab's write");
    assert!(
        open < tab,
        "the reviewer's tab is written before it opens:\n{review}"
    );

    // The stop reads both files, and closes the reviewer's first and its own
    // last; an empty file is no tab, and a null own tab is journalled.
    let stop = section(&text, "## Stop", "## When it goes wrong");
    for expected in [
        "for F in <round>/reviewer-tab*",
        "RTAB=$(cat \"$F\")",
        "OTAB=$(cat <round>/orchestrator-tab)",
        "reading each file, never a variable a step held earlier",
        "talita note add \"$TSK\" --body \"no own tab to close: hugo mux check answered none at Preflight\"",
        "name it in the report beside the tabs that did close",
    ] {
        assert!(stop.contains(expected), "{expected} is missing:\n{stop}");
    }
    let reviewer_close = stop
        .find("hugo mux tab close \"$RTAB\"")
        .expect("the reviewer's close");
    let own_close = stop
        .find("hugo mux tab close \"$OTAB\"")
        .expect("the own close");
    assert!(
        reviewer_close < own_close,
        "the reviewer's tab does not close first:\n{stop}"
    );
    // The ids are the files', not a placeholder a step fills in.
    for gone in [
        "<each tab the run opened that is still up>",
        "<your own tab>",
    ] {
        assert!(!stop.contains(gone), "the stop still names {gone}:\n{stop}");
    }
    // The own tab closes after the stop record's commit, not before it.
    let commit = stop
        .find("git commit -m \"chore: record the run's stop\"")
        .expect("the stop commit");
    assert!(
        commit < own_close,
        "the own tab closes before the commit:\n{stop}"
    );

    // The doc restates the closing with the same two files and the null rule.
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs");
    let path = docs.join("hugo/orchestrator.md");
    let body =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let s9 = section(&body, "### S9 Stop", "## When it goes wrong");
    let stopping = body
        .split("## Stopping")
        .nth(1)
        .expect("a Stopping section");
    for (name, part) in [("S9", s9), ("Stopping", stopping)] {
        let flat = part.split_whitespace().collect::<Vec<_>>().join(" ");
        for expected in [
            "`<round>/reviewer-tab`",
            "`<round>/orchestrator-tab`",
            "null own tab is journalled on the task in hand and named in the report",
            "a stop that picked no task has no note to write, and names the null tab in the report alone",
        ] {
            assert!(
                flat.contains(expected),
                "{name} does not carry {expected}:\n{part}"
            );
        }
    }
}

#[test]
fn the_orchestrator_records_the_builder_tabs_and_closes_what_remains_at_the_stop() {
    // TSK122 FIND-01: the stop's closing block closed only the two tabs the
    // round folder named, so a builder or fix-builder tab still up at the stop
    // could be closed only from an id held in memory. Each builder job writes
    // its tab id where its tab opens, the file names the tab while the tab is
    // up, and the stop closes what the files still name — the reviewer's first,
    // the orchestrator's own last.
    let (_scratch, home) = fresh_home("builder-tabs");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));

    // § Build writes the builder's tab id where the tab opens.
    let build = section(&text, "### Build", "### Review");
    let flat = build.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "BTAB=$(jq -er .data.tab <<< \"$R\")",
        "printf '%s\\n' \"$BTAB\" > <round>/<TSK>/builder-tab<k>",
        "The file the dispatch wrote names the tab while the tab is up, and is emptied when the tab closes",
        "Read the id from the file, never from the variable the dispatch held",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{build}");
    }
    let open = build.find("hugo mux tab open").expect("the builder's tab");
    let write = build
        .find("> <round>/<TSK>/builder-tab<k>")
        .expect("the builder tab's write");
    assert!(
        open < write,
        "the builder's tab is written before it opens:\n{build}"
    );
    // The close empties the file, so a closed tab names no tab any more.
    let read = build
        .find("BTAB=$(cat <round>/<TSK>/builder-tab<k>)")
        .expect("the file's read");
    let empty = build
        .find("printf '%s\\n' \"\" > <round>/<TSK>/builder-tab<k>")
        .expect("the file's empty write");
    assert!(
        read < empty,
        "the file is emptied before it is read:\n{build}"
    );

    // § Stop closes what the files still name, between the reviewer's and its
    // own, and never from an id a step held in memory.
    let stop = section(&text, "## Stop", "## When it goes wrong");
    let flat_stop = stop.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "for F in <round>/*/builder-tab*",
        "BTAB=$(cat \"$F\")",
        "if [ -n \"$BTAB\" ] && hugo mux tab close \"$BTAB\"; then",
    ] {
        assert!(stop.contains(expected), "{expected} is missing:\n{stop}");
    }
    for expected in [
        "a builder's from `<round>/<TSK>/builder-tab<k>`",
        "reading each file, never a variable a step held earlier",
    ] {
        assert!(
            flat_stop.contains(expected),
            "{expected} is missing:\n{stop}"
        );
    }
    let reviewer = stop
        .find("hugo mux tab close \"$RTAB\"")
        .expect("the reviewer's close");
    let builder = stop
        .find("hugo mux tab close \"$BTAB\"")
        .expect("the builder's close");
    let own = stop
        .find("hugo mux tab close \"$OTAB\"")
        .expect("the own close");
    assert!(
        reviewer < builder && builder < own,
        "the closing is not in order:\n{stop}"
    );

    // The doc says the same: where the id is written, and what the stop closes.
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs");
    let path = docs.join("hugo/orchestrator.md");
    let body =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let s4 = section(&body, "### S4 Build", "### S5 Review");
    let flat = s4.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "in `<round>/TSK04/builder-tab<k>`",
        "Close the builder's tab, read from its file `<round>/TSK04/builder-tab<k>`",
    ] {
        assert!(
            flat.contains(expected),
            "S4 does not carry {expected}:\n{s4}"
        );
    }
    let s9 = section(&body, "### S9 Stop", "## When it goes wrong");
    let stopping = body
        .split("## Stopping")
        .nth(1)
        .expect("a Stopping section");
    for (name, part) in [("S9", s9), ("Stopping", stopping)] {
        let flat = part.split_whitespace().collect::<Vec<_>>().join(" ");
        for expected in [
            "`<round>/TSK04/builder-tab<k>`",
            "each reviewer's, from `<round>/reviewer-tab`",
            "Each id is read back from its file, never a variable a step held earlier",
        ] {
            assert!(
                flat.contains(expected),
                "{name} does not carry {expected}:\n{part}"
            );
        }
    }
}

#[test]
fn a_replacement_reviewer_writes_its_tab_to_a_file_of_its_own() {
    // TSK122 FIND-02: a replacement reviewer wrote `<round>/reviewer-tab` as
    // the first one did, overwriting the dead reviewer's tab id, and no row
    // closed that tab: it was left up with no file naming it. The tab file
    // takes the reviewer's name suffix, so the first reviewer's id stays in
    // its own file, and the stop closes every reviewer tab file that still
    // names a tab — the first reviewer's and the replacement's, before the
    // builders'.
    let (_scratch, home) = fresh_home("replacement-reviewer-tab");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));

    // § Review: the replacement's tab file is its own, and the first
    // reviewer's id is not overwritten.
    let review = section(&text, "### Review", "### Fix");
    let flat_review = review.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "Its tab has a file of its own: the tab file takes the reviewer's name suffix",
        "`<tag>-r` writes `<round>/reviewer-tab` and `<tag>-r-2` writes `<round>/reviewer-tab-2`",
        "The first reviewer's tab id is not overwritten, and the stop closes both",
        "A dead reviewer's tab, when nothing closed it, stays in its own file",
    ] {
        assert!(
            flat_review.contains(expected),
            "{expected} is missing:\n{review}"
        );
    }

    // § Stop: the block reads every reviewer tab file, so each file that still
    // names a tab is closed, and the reviewer's close comes before the
    // builder's.
    let stop = section(&text, "## Stop", "## When it goes wrong");
    let flat_stop = stop.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "for F in <round>/reviewer-tab*",
        "RTAB=$(cat \"$F\") || { RTAB=\"\"; }",
        "if [ -n \"$RTAB\" ] && hugo mux tab close \"$RTAB\"; then",
        "printf '%s\\n' \"\" > \"$F\"",
    ] {
        assert!(stop.contains(expected), "{expected} is missing:\n{stop}");
    }
    assert!(
        flat_stop.contains("each reviewer's from `<round>/reviewer-tab*`"),
        "the stop does not read every reviewer tab file:\n{stop}"
    );
    let reviewer = stop
        .find("hugo mux tab close \"$RTAB\"")
        .expect("the reviewer's close");
    let builder = stop
        .find("hugo mux tab close \"$BTAB\"")
        .expect("the builder's close");
    assert!(
        reviewer < builder,
        "the reviewer's tab does not close first:\n{stop}"
    );

    // The doc says the same: the replacement's own file, and both closed.
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs");
    let path = docs.join("hugo/orchestrator.md");
    let body =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let s5 = section(&body, "### S5 Review", "### S6 Fix");
    let flat = s5.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "goes in `<round>/reviewer-tab`, written where the tab opens",
        "writes `<round>/reviewer-tab-2`, so the first reviewer's tab id is not overwritten and S9 closes both",
    ] {
        assert!(
            flat.contains(expected),
            "S5 does not carry {expected}:\n{s5}"
        );
    }
    let s9 = section(&body, "### S9 Stop", "## When it goes wrong");
    let stopping = body
        .split("## Stopping")
        .nth(1)
        .expect("a Stopping section");
    for (name, part) in [("S9", s9), ("Stopping", stopping)] {
        let flat = part.split_whitespace().collect::<Vec<_>>().join(" ");
        for expected in [
            "each reviewer's, from `<round>/reviewer-tab`",
            "`<round>/reviewer-tab-2`",
        ] {
            assert!(
                flat.contains(expected),
                "{name} does not carry {expected}:\n{part}"
            );
        }
    }
}

#[test]
fn the_stop_journals_a_null_own_tab_only_with_a_task_in_hand() {
    // TSK122 FIND-03: the block ran `talita note add <TSK>` for a null own tab
    // unconditionally, while the prose under it says that a stop with no task
    // in hand names the null tab in the report alone. A stop that never picked
    // a task — `talita project show` finds no project, or the queue is empty —
    // has no `<TSK>` to substitute, and the note is refused. The block now
    // journals the note only with a task in hand.
    let (_scratch, home) = fresh_home("null-own-tab");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));

    let stop = section(&text, "## Stop", "## When it goes wrong");
    let flat_stop = stop.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "if [ -n \"$TSK\" ]; then",
        "talita note add \"$TSK\" --body \"no own tab to close: hugo mux check answered none at Preflight\"",
    ] {
        assert!(stop.contains(expected), "{expected} is missing:\n{stop}");
    }
    assert!(
        flat_stop.contains("with no task in hand, name it in the report alone"),
        "the block and the prose disagree about a stop with no task:\n{stop}"
    );
    // The note is inside the guard, and the block no longer notes it
    // unconditionally.
    let guard = stop
        .find("if [ -n \"$TSK\" ]; then")
        .expect("the task in hand guard");
    let note = stop
        .find("talita note add \"$TSK\"")
        .expect("the null own tab's note");
    assert!(
        guard < note,
        "the note is not inside the task in hand guard:\n{stop}"
    );
    assert!(
        !stop.contains("talita note add <TSK> --body \"no own tab to close"),
        "the block still notes the null own tab without a task:\n{stop}"
    );
}

#[test]
fn the_builder_stops_when_the_claim_does_not_name_it() {
    // The orchestrator dispatches a claimed, executing task. The builder's
    // first step is the check, and a mismatch stops it before it touches
    // anything; it never claims or starts a build job itself.
    let (_scratch, home) = fresh_home("builder-check");
    let text = stdout_of(&run(Some(&home), &["--skill", "builder"]));
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let check = text.find("talita claim show").expect("the claim check");
    let steps = text.find("talita step begin").expect("the steps");
    assert!(check < steps, "the check is not the first step:\n{text}");
    for expected in [
        "names your own actor and session",
        "says `executing`",
        "says `remediating`",
        "stop, write `REPORT`",
        "touch nothing",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{text}");
    }
    for own in ["talita claim take", "talita task start"] {
        assert!(
            !flat.contains(own),
            "the builder runs {own} itself:\n{text}"
        );
    }
}

#[test]
fn the_crew_is_read_from_hugo_crew_and_hugo_session_is_ignored() {
    // The orchestrator's tab carries the session's crew in HUGO_CREW (ADR
    // 0015). The old name is not read: a tab that still sets it gets the
    // file's crew, not the stale one.
    let (_scratch, home) = fresh_home("crew-env");
    let mut crew = Config::default();
    crew.agents.truncate(1);
    crew.round_limit = 2;
    let text = serde_json::json!({
        "agents": crew.agents,
        "round_limit": crew.round_limit,
        "order": crew.order,
        "raul": crew.raul,
    })
    .to_string();

    let from_crew = stdout_of(&run_with_crew(
        &home,
        "HUGO_CREW",
        &text,
        &["--skill", "builder"],
    ));
    assert!(
        from_crew.contains("Review-round limit: 2."),
        "HUGO_CREW is not read:\n{from_crew}"
    );
    assert!(
        from_crew.contains("- builder: none; the orchestrator builds it"),
        "the crew's roles are not the tab's:\n{from_crew}"
    );

    let from_session = stdout_of(&run_with_crew(
        &home,
        "HUGO_SESSION",
        &text,
        &["--skill", "builder"],
    ));
    assert!(
        from_session.contains("Review-round limit: 5."),
        "HUGO_SESSION is still read:\n{from_session}"
    );
    assert!(
        from_session.contains("- builder: harness claude"),
        "the stale variable replaced the file's crew:\n{from_session}"
    );
}

#[test]
fn an_unknown_role_fails_and_names_the_three() {
    let (_scratch, home) = fresh_home("unknown");
    for args in [vec!["--skill", "runner"], vec!["--skill=runner"]] {
        let output = run(Some(&home), &args);
        assert!(!output.status.success(), "{args:?} succeeded");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("runner"), "{stderr}");
        for role in ROLES.into_iter().chain(["planner"]) {
            assert!(stderr.contains(role), "{stderr}");
        }
    }
}

#[test]
fn a_skill_takes_no_other_argument() {
    let (_scratch, home) = fresh_home("extra");
    let output = run(Some(&home), &["--skill", "builder", "--render", "--plain"]);
    assert!(!output.status.success(), "the skill took other arguments");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--skill takes one role"), "{stderr}");
    assert!(output.stdout.is_empty(), "the skill printed");
}

#[test]
fn an_old_role_word_in_the_configuration_names_the_error_and_the_migration() {
    // D3: the defaults never run without the agent seeing why.
    let (_scratch, home) = fresh_home("old-role");
    let mut text = Config::default().to_toml();
    text = text.replace("role = \"builder\"", "role = \"runner\"");
    assert!(text.contains("\"runner\""), "{text}");
    fs::write(config_file(&home), &text).expect("an old configuration");
    let skill = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let note = skill.lines().nth(2).expect("the note");
    assert!(note.starts_with("config.toml is unreadable: "), "{skill}");
    assert!(note.contains("runner"), "{note}");
    assert!(note.contains("talita project migrate"), "{note}");
    assert!(note.contains("The defaults are in force"), "{note}");
}

#[test]
fn the_orchestrator_leaves_a_clean_tree_at_every_exit() {
    // D-F4: a task that does not pass used to leave its code and task file in
    // the tree, for the next task's reviewer. The rule is one per exit, and the
    // orchestrator does the revert: a builder cannot `git checkout`.
    let (_scratch, home) = fresh_home("clean-tree");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));

    let pass = section(
        &text,
        "### Pass and commit",
        "### Every other exit leaves the tree clean",
    );
    let flat = pass.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "Every exit of a task leaves the tree clean",
        "Other work the baseline held is not this task's",
        "its task file",
        "coding-crew/activity.json",
        "coding-crew/runtime.json",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{pass}");
    }

    let other = section(
        &text,
        "### Every other exit leaves the tree clean",
        "### Needs a human",
    );
    let flat = other.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "`needs-human`, cancelled, blocked",
        "failed",
        "Commit the task file",
        "Revert the task's code",
        "git checkout HEAD -- <paths>",
        "rm -r -- <paths>",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{other}");
    }

    // The pass's paths are the build's baseline compared with the tree at the
    // exit: the task's baseline is taken before its tab opens.
    let build = section(&text, "### Build", "### Review");
    let flat = build.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("The task's baseline comes first"),
        "§ Build takes no baseline:\n{build}"
    );
    assert!(build.contains("git status --porcelain"), "{build}");
}

#[test]
fn the_baseline_is_persisted_beside_the_tree_and_a_takeover_reads_it() {
    // FIND-01: a baseline that lives only in the orchestrator's context is lost
    // with it, and the fresh one a takeover takes reads the in-flight task's own
    // work as other work. It is written at Build, where a takeover finds it.
    let (_scratch, home) = fresh_home("baseline");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));

    let build = section(&text, "### Build", "### Review");
    let flat = build.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "git status --porcelain > \"$(git rev-parse --git-dir)/crew-baselines/<TSK>.txt\"",
        "The round folder is scratch and a later run does not reuse it",
        "A takeover reads this file",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{build}");
    }
    // The baseline is taken before the builder's tab opens.
    let baseline = build
        .find("git status --porcelain >")
        .expect("the baseline file");
    let tab = build.find("hugo mux tab open").expect("the tab");
    assert!(baseline < tab, "the baseline follows the tab:\n{build}");

    // Resume's `executing` path reads that file; a fresh list is the defect.
    let resume = section(&text, "### Resume", "### Brief");
    let flat = resume.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "crew-baselines/<TSK>.txt",
        "not a fresh `git status --porcelain`",
        "the tree still holds the task's own work",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{resume}");
    }

    // The file is removed when the task settles, so a later build takes a
    // fresh one instead of a stale baseline of another tree.
    let pass = section(
        &text,
        "### Pass and commit",
        "### Every other exit leaves the tree clean",
    );
    let flat = pass.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains(
            "Delete the baseline file (`rm -- \"$(git rev-parse --git-dir)/crew-baselines/<TSK>.txt\"`)"
        ),
        "§ Pass keeps the baseline:\n{pass}"
    );
    let other = section(
        &text,
        "### Every other exit leaves the tree clean",
        "### Needs a human",
    );
    let flat = other.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("Delete the baseline file"),
        "the non-pass exit keeps the baseline:\n{other}"
    );
}

#[test]
fn the_revert_removes_a_created_directory_as_a_directory() {
    // FIND-02: `git status --porcelain` lists a created directory as `?? <dir>/`,
    // and `rm --` refuses a directory: the revert would error and leave the work.
    let (_scratch, home) = fresh_home("created-dir");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let other = section(
        &text,
        "### Every other exit leaves the tree clean",
        "### Needs a human",
    );
    let flat = other.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "`rm -r -- <paths>` for each directory it created",
        "marks a created directory with a trailing",
        "`rm` alone refuses one",
        "`rm -- <paths>` for each file",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{other}");
    }
}

#[test]
fn the_fix_job_takes_a_baseline_when_the_settle_removed_it() {
    // FIND-03: an escalated task's settle deletes the baseline, and the resumed
    // fix job used to write no new one, so Pass and Every other exit read a file
    // that was not there. Fix takes a fresh one before the fix builder's tab.
    let (_scratch, home) = fresh_home("fix-baseline");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));

    let fix = section(&text, "### Fix", "### Pass and commit");
    let flat = fix.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "crew-baselines/<TSK>.txt",
        "Take and write a fresh one",
        "the fix builder's tab opens",
        "the list holds other work alone",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{fix}");
    }
    // The fresh baseline comes before the fix builder's tab, not after it.
    let baseline = fix
        .find("Take and write a fresh one")
        .expect("the fresh baseline");
    let tab = fix.find("tab and prompt of Build").expect("the tab");
    assert!(baseline < tab, "the fix baseline follows the tab:\n{fix}");

    // An absent baseline at either exit is a stated defect, not a guess: the
    // exits settle the task file alone and stop, so no other agent's work moves.
    let pass = section(
        &text,
        "### Pass and commit",
        "### Every other exit leaves the tree clean",
    );
    let flat = pass.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "An absent baseline is a defect",
        "revert nothing",
        "stop the run for the human",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{pass}");
    }
    let other = section(
        &text,
        "### Every other exit leaves the tree clean",
        "### Needs a human",
    );
    let flat = other.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "An absent baseline is the same defect",
        "revert nothing",
        "stop the run",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{other}");
    }
}

#[test]
fn orchestrator_keeps_an_escalated_tasks_work() {
    // ITM23: each escalation reverted the task's code and a resume rebuilt from
    // HEAD, losing rounds 1-5 of reviewed work. The exit saves the tracked diff
    // and the created files as a patch beside the baseline, and Resume and Fix
    // put it back before the next job.
    let (_scratch, home) = fresh_home("keeps-work");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));

    let other = section(
        &text,
        "### Every other exit leaves the tree clean",
        "### Needs a human",
    );
    let flat = other.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "crew-baselines/<TSK>.patch",
        "git add --intent-to-add -- <paths>",
        "git diff --binary HEAD -- <paths> > \"$P.tmp\"",
        "the report names it and its path",
        "delete its patch too",
        // D1: the records the exit commits never enter the patch, because
        // `git apply --3way` refuses a path whose worktree copy differs from
        // the index, and their own commit rewrote them.
        "the code paths alone",
        "less its task file",
        "coding-crew/work/<TSK>-*.json",
        "coding-crew/activity.json",
        "coding-crew/runtime.json",
        "The patch holds no record",
        "never match the index when the patch is applied later",
        // D3: an exit with no new code keeps the earlier patch; an empty diff
        // never overwrites the reviewed work.
        "Write the diff to a temp file",
        "only when the diff is non-empty and names the task's code paths",
        "keeps the earlier patch",
        "says when the earlier patch was kept",
        "mv -- \"$P.tmp\" \"$P\"",
        // D1: a restore stages its patched paths, so the revert names HEAD
        // rather than the index, and a staged deletion is restored instead of
        // failing `git checkout`.
        "git checkout HEAD -- <paths>",
        "writes the staged content back",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{other}");
    }
    // The patch is saved before the revert, which would destroy the work.
    let patch = other
        .find("crew-baselines/<TSK>.patch")
        .expect("the saved patch");
    let revert = other.find("Revert the task's code").expect("the revert");
    assert!(patch < revert, "the patch follows the revert:\n{other}");

    // The exit names the patch, so the human knows the work is kept.
    let human = section(&text, "### Needs a human", "## Stop");
    let flat = human.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("name the saved patch and its path"),
        "§ Needs a human keeps the patch quiet:\n{human}"
    );

    // Resume applies it before the next job, only on a clean tree, and deletes
    // it once it lands; a patch that will not apply stops the run and asks the
    // human, never forced.
    let resume = section(&text, "### Resume", "### Brief");
    let flat = resume.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "crew-baselines/<TSK>.patch",
        "git apply --3way",
        "stops the run and asks the human",
        // D1: the apply implies the index, so a patched path that already
        // differs from it must stop the run instead of being applied over.
        "The apply runs only while the patched paths are clean in the tree",
        // D2: a restored patch is gone, so a later Fix cannot re-apply it over
        // the resumed builder's work.
        "deleted as soon as it lands",
        "must not put it back over the resumed builder's work",
        // D1: the apply implies the index, so it stages the patched paths; they
        // are unstaged at once, or the exit's revert reads them back.
        "the restore stages every patched path",
        "git reset -q -- $(git apply --numstat <patch> | cut -f3-)",
        "leaves the worktree alone",
        "writes the task's content back instead of HEAD's",
        // D1 (round 3): `git apply --3way` writes conflict markers and leaves
        // the index unmerged when HEAD moved under a patched path, so a failed
        // apply is undone, path by path, before the run stops.
        "is not atomic when HEAD moved under a patched path",
        "writes conflict markers into the file, leaves the index unmerged and exits 1",
        "git ls-files -u -- <patched paths>",
        "undo the restore before stopping",
        "git checkout HEAD -- <path>",
        "each path the patch created that HEAD lacks",
        "git reset -q -- <patched paths>",
        "The patch stays",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{resume}");
    }
    // D1 (round 4): the check for unmerged paths must come before the unstage
    // and the delete, because `git reset -q --` clears the stages it reads.
    for expected in [
        "The order after the apply is the guard",
        "before anything else",
        "clears the unmerged index stages",
        "Landed, the apply exited 0 and no path is unmerged",
        "Conflicted, it exited non-zero or any path is unmerged",
        "Never the reverse",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{resume}");
    }
    let check = flat
        .find("git ls-files -u -- <patched paths>")
        .expect("the unmerged check");
    let unstage = flat
        .find("git reset -q -- $(git apply --numstat <patch> | cut -f3-)")
        .expect("the unstage");
    let delete = flat
        .find("The patch is deleted as soon as it lands")
        .expect("the delete");
    assert!(
        check < unstage && check < delete,
        "Resume checks for unmerged paths after it unstages or deletes:\n{resume}"
    );
    assert!(
        unstage < delete,
        "Resume deletes the patch before it unstages:\n{resume}"
    );

    // Fix restores it too: the fresh baseline comes first, so the restored work
    // is the task's paths, and the patch lands before the fix builder's tab.
    let fix = section(&text, "### Fix", "### Pass and commit");
    let flat = fix.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "crew-baselines/<TSK>.patch",
        "git apply --3way",
        "the apply runs only while the patched paths are clean in the tree",
        "Delete the patch as soon as it lands",
        "no later Fix may re-apply it over that work",
        // D1: Fix unstages the restore too, so the exit it precedes reverts
        // from HEAD.
        "Unstage the restored paths as soon as it lands",
        "reverts from HEAD and not from the staged content",
        // D1 (round 3): Fix undoes a conflicted apply as Resume does.
        "A failed apply is not atomic either",
        "git ls-files -u -- <patched paths>",
        "undo a conflicted restore before stopping",
        "keeping the patch and naming it in the report",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{fix}");
    }
    let baseline = fix
        .find("Take and write a fresh one")
        .expect("the fresh baseline");
    let apply = fix.find("git apply --3way").expect("the restored patch");
    let tab = fix
        .find("the fix builder's tab opens")
        .expect("the fix builder's tab");
    assert!(
        baseline < apply && apply < tab,
        "Fix restores the patch in the wrong order:\n{fix}"
    );
    // D1 (round 4): Fix keeps the same order — the unmerged check first, then
    // the unstage and the delete, only when the apply landed.
    let check = flat
        .find("git ls-files -u -- <patched paths>")
        .expect("the unmerged check");
    let unstage = flat
        .find("Unstage the restored paths as soon as it lands")
        .expect("the unstage");
    let delete = flat
        .find("Delete the patch as soon as it lands")
        .expect("the delete");
    assert!(
        check < unstage && check < delete,
        "Fix checks for unmerged paths after it unstages or deletes:\n{fix}"
    );
    assert!(
        flat.contains("Only when the apply exited 0 and no path is unmerged"),
        "Fix does not make the check a condition of the restore:\n{fix}"
    );

    // A settled task keeps neither the baseline nor the patch.
    let pass = section(
        &text,
        "### Pass and commit",
        "### Every other exit leaves the tree clean",
    );
    let flat = pass.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("crew-baselines/<TSK>.patch"),
        "§ Pass keeps the patch:\n{pass}"
    );
}

#[test]
fn the_orchestrator_runs_the_projects_gate_by_the_name_agents_md_gives_it() {
    // D-F16: the gate is the project's, read from its `AGENTS.md`, not a
    // command the skill hard-codes.
    let (_scratch, home) = fresh_home("gate-name");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("the project's gate, as `AGENTS.md` names it"),
        "the skill does not read the gate's name:\n{text}"
    );
    assert!(
        !text.contains("make check"),
        "the gate is hard-coded:\n{text}"
    );
    let stop = section(&text, "## Stop", "## When it goes wrong");
    let flat = stop.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("the gate fails at Pass and commit"),
        "§ Stop names another gate:\n{stop}"
    );
}

#[test]
fn the_orchestrator_runs_the_gate_unpiped_and_reads_its_own_exit() {
    // TSK123 / ITM47: in BAT14 the orchestrator piped the gate into `tail` and
    // echoed `$?`, which was tail's, and reported every task's gate green. The
    // gate is the line's command, substituted whole — held in a variable it
    // would be word-split — and runs in the foreground with a `mktemp -d` TMPDIR
    // of its own, rooted at `/tmp` rather than at the ambient TMPDIR: short,
    // absolute and outside the round folder, so it cannot turn the gate red. The
    // template itself is fixed and the task id is not in it: the gate's tests
    // nest their folders under it, and a longer base turns raul's
    // a_missing_path_is_refused_by_name red through make's nesting. Its output
    // goes to a log in the round folder, and `rc=$?` is read straight after it,
    // before the log's tail is shown. A `mktemp -d` that fails stops the block,
    // so the gate is never run with an empty TMPDIR. The HEAD block makes the
    // TMPDIR before the worktree, checks the add and the way into it before the
    // gate, and removes the worktree in the one guard that can fire after a
    // successful add, so it leaves nothing behind and the exit it prints is
    // always the gate's.
    let (_scratch, home) = fresh_home("gate-unpiped");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    for (from, to) in [
        (
            "### Pass and commit",
            "### Every other exit leaves the tree clean",
        ),
        ("### A gate red on HEAD", "### Needs a human"),
    ] {
        let part = section(&text, from, to);
        let flat = part.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            flat.contains("a pipe would report the pipe's last command, not the gate"),
            "{from} carries no word on the pipe:\n{part}"
        );
        assert!(
            !part.contains("GATE=\""),
            "{from} holds the gate in a variable, so the shell word-splits what the agent substitutes:\n{part}"
        );
        let lines: Vec<&str> = part.lines().collect();
        let gate_index = lines
            .iter()
            .position(|line| line.contains("<the project's gate, as AGENTS.md names it>"))
            .unwrap_or_else(|| panic!("{from} runs no gate:\n{part}"));
        let gate = lines[gate_index];
        assert!(
            !gate.contains('|'),
            "{from} pipes the gate, so the exit is the pipe's last command's:\n{gate}"
        );
        assert!(
            gate.contains("TMPDIR=$GATE_TMP <the project's gate, as AGENTS.md names it>"),
            "{from} runs the placeholder somewhere other than its own line, so what the agent substitutes is not what runs:\n{gate}"
        );
        assert!(
            gate.contains("> <round>/<TSK>/gate"),
            "{from} keeps the gate's output out of the round folder:\n{gate}"
        );
        assert!(
            flat.contains("short, absolute and outside the round folder"),
            "{from} does not say its TMPDIR is short, absolute and outside the round folder:\n{part}"
        );
        assert!(
            flat.contains("rooted at `/tmp`"),
            "{from} does not name the base its TMPDIR is rooted at:\n{part}"
        );
        assert!(
            !part.contains("<round>/<TSK>/tmp"),
            "{from} pins the gate's TMPDIR in the round folder, where a long path turns raul's a_missing_path_is_refused_by_name red:\n{part}"
        );
        let tmp_line = part
            .lines()
            .find(|line| line.contains("GATE_TMP=$(mktemp -d"))
            .unwrap_or_else(|| {
                panic!("{from} makes no fresh TMPDIR for the gate, so it reruns over the last run's files:\n{part}")
            });
        let template = tmp_line
            .split("mktemp -d ")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .map(|word| word.trim_end_matches(')'))
            .unwrap_or_else(|| {
                panic!("{from} makes no fresh TMPDIR for the gate, so it reruns over the last run's files:\n{part}")
            });
        assert!(
            template.starts_with("/tmp/"),
            "{from} roots the gate's TMPDIR at the ambient TMPDIR, so a long one turns the gate red:\n{tmp_line}"
        );
        assert!(
            !template.contains("<TSK>"),
            "{from} grows the gate's TMPDIR with the task id, so a longer one turns raul's a_missing_path_is_refused_by_name red through make's nesting:\n{tmp_line}"
        );
        assert!(
            template.len() <= 13,
            "{from} makes the gate's TMPDIR {template}, but the gate's tests nest their own folders under it: a base longer than /tmp/g.XXXXXX turns raul's a_missing_path_is_refused_by_name red through make's nesting:\n{tmp_line}"
        );
        assert!(
            tmp_line.contains("|| {"),
            "{from} does not check mktemp -d, so a failed one runs the gate with an empty TMPDIR:\n{tmp_line}"
        );
        let tmp = part.find(template).unwrap_or_else(|| {
            panic!("{from} makes no fresh TMPDIR for the gate, so it reruns over the last run's files:\n{part}")
        });
        let run = part.find(gate).expect("the gate's line is in the section");
        assert!(
            tmp < run,
            "{from} makes the gate's TMPDIR after it runs the gate:\n{part}"
        );
        assert!(
            lines
                .get(gate_index + 1)
                .is_some_and(|next| next.trim_start().starts_with("rc=$?")),
            "{from} does not read rc=$? straight after the gate, so a command in between could answer for it:\n{part}"
        );
        let exit = part
            .find("rc=$?")
            .unwrap_or_else(|| panic!("{from} reads no rc=$?:\n{part}"));
        let tail = part
            .find("tail -n")
            .unwrap_or_else(|| panic!("{from} shows no log tail:\n{part}"));
        assert!(
            run < exit,
            "{from} reads the exit before the gate runs:\n{part}"
        );
        assert!(
            exit < tail,
            "{from} shows the log's tail before the exit is read:\n{part}"
        );
        if from == "### A gate red on HEAD" {
            let add = part
                .lines()
                .find(|line| line.contains("git worktree add"))
                .unwrap_or_else(|| panic!("{from} makes no worktree:\n{part}"));
            assert!(
                add.contains("|| {") && add.contains("did not run"),
                "{from} runs the gate after an unchecked git worktree add, so rc=$? is not the gate's:\n{add}"
            );
            assert!(
                !add.contains("worktree remove"),
                "{from} removes a worktree the add never made:\n{add}"
            );
            let added = part
                .find("git worktree add")
                .expect("the worktree's add is in the section");
            assert!(
                tmp < added,
                "{from} makes the gate's TMPDIR after it adds the worktree, so a guard on the TMPDIR leaves the worktree behind:\n{part}"
            );
            let enter = part
                .lines()
                .find(|line| line.contains("( cd <dir> ) || {"))
                .unwrap_or_else(|| {
                    panic!("{from} runs the gate without checking it can enter <dir>:\n{part}")
                });
            assert!(
                enter.contains("git worktree remove --force <dir>"),
                "{from} leaves the worktree it made behind when the cd fails:\n{enter}"
            );
            assert!(
                part.find("( cd <dir> ) || {").unwrap_or(usize::MAX) < run,
                "{from} checks the cd after it runs the gate:\n{part}"
            );
        }
    }
}

#[test]
fn the_orchestrator_attributes_a_red_gate_and_holds_on_a_serious_one() {
    // TSK43: a gate red on HEAD for a cause outside the task is repaired when
    // trivial and held for a question when serious. A hold commits nothing and
    // reverts nothing. A repair whose paths overlap the task's or the baseline's
    // work is not trivial, and the repair is its own commit.
    let (_scratch, home) = fresh_home("gate-red-head");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("attribute it first (§ A gate red on HEAD)"),
        "the gate is not attributed before the task settles:\n{text}"
    );
    let rule = section(&text, "### A gate red on HEAD", "### Needs a human");
    let flat = rule.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "git worktree add --detach <dir> HEAD",
        "The gate passes on HEAD: the failure is the task's.",
        "The gate fails on HEAD: it is outside the task.",
        "Name the breaking commit",
        "**Trivial**",
        "paths that overlap neither the task's paths nor the baseline's other work",
        "re-check HEAD for a fix already landed",
        "commit the repair alone, by name, as a `docs:` or `chore:` commit",
        "whose body names the breaking commit",
        "talita note add <TSK>",
        "re-run the gate with the task's diff",
        "**Serious** (anything else, including a repair whose paths overlap the task's paths or the baseline's other work): hold.",
        "Commit nothing and revert nothing: leave the task's diff and baseline in the tree, uncommitted, and settle nothing.",
        "a question to the human in the report",
        "naming the failing check and the breaking commit",
        "The human's answer resumes Pass and commit.",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{rule}");
    }
    let serious = flat.split("**Serious**").nth(1).unwrap_or_default();
    assert!(
        !serious.contains("Every other exit"),
        "a serious hold still settles the task by § Every other exit:\n{rule}"
    );
    let stop = section(&text, "## Stop", "## When it goes wrong");
    let flat = stop.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains(
            "the gate fails at Pass and commit and § A gate red on HEAD does not repair it"
        ),
        "§ Stop does not carry the repair exception:\n{stop}"
    );
}

#[test]
fn the_orchestrator_finishes_a_held_task_before_it_takes_new_work() {
    // TSK43: a serious hold leaves the task `done` with its diff and baseline in
    // the tree. It is journalled and named in the stop reason, and the next run's
    // Pick finds its baseline file and settles it before any queue item.
    let (_scratch, home) = fresh_home("held-resume");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let pick = section(&text, "### Pick", "### Resume");
    let flat = pick.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "A held task first.",
        "§ A gate red on HEAD",
        "`$(git rev-parse --git-dir)/crew-baselines/` whose `talita task show <TSK>` says `done`",
        "re-run the gate, then § Pass and commit",
        "Then Pick again.",
        "Its last note reads `held:`",
        "Its last note does not read `held:`: its Pass commit may have landed, and the file is stale or unclear.",
        "Stop the run for the human, touching nothing:",
        "`talita run stop --why \"stale baseline for <TSK>\"`",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{pick}");
    }
    assert!(
        !flat.contains("git log"),
        "§ Pick reads the git log to tell a stale baseline:\n{pick}"
    );
    assert!(
        flat.find("A held task first.") < flat.find("`talita queue show`."),
        "a held task does not come before the queue items:\n{pick}"
    );
    let rule = section(&text, "### A gate red on HEAD", "### Needs a human");
    let flat = rule.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("talita note add <TSK> --body \"held:")
            && flat.contains("held <TSK>: <check> fails on HEAD, broken by <sha>"),
        "a hold is not journalled on the task and named in the stop reason:\n{rule}"
    );
    assert!(
        flat.contains("The next run's Pick finishes the held task first."),
        "the human's answer does not name the Pick that resumes the hold:\n{rule}"
    );
}

#[test]
fn a_pass_deletes_the_baseline_before_the_push_and_journals_a_held_task() {
    // FIND-06: a committed task never keeps its baseline, so a refused push
    // cannot leave one behind. A held task's Pass journals a note before its
    // commit, so `held:` is no longer its last note.
    let (_scratch, home) = fresh_home("pass-baseline");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let pass = section(
        &text,
        "### Pass and commit",
        "### Every other exit leaves the tree clean",
    );
    let note = pass
        .find("talita note add <TSK> --body \"committed after hold\"")
        .expect("the held task's note");
    let commit = pass.find("git commit").expect("the commit");
    let delete = pass.find("Delete the baseline file").expect("the delete");
    let push = pass.find("git push").expect("the push");
    assert!(note < commit, "the held note is not in the commit:\n{pass}");
    assert!(
        commit < delete && delete < push,
        "the baseline is not deleted between the commit and the push:\n{pass}"
    );
}

#[test]
fn the_orchestrator_pushes_after_a_passed_task_and_a_refused_push_stops_the_run() {
    // TSK11: each passed task's commit goes to the remote. A refused push is
    // reported and stops the loop; it is never forced.
    let (_scratch, home) = fresh_home("push");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let pass = section(
        &text,
        "### Pass and commit",
        "### Every other exit leaves the tree clean",
    );
    let flat = pass.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in ["git push", "refused push", "reported", "stops the run"] {
        assert!(flat.contains(expected), "{expected} is missing:\n{pass}");
    }
    let commit = pass.find("git commit").expect("the commit");
    let push = pass.find("git push").expect("the push");
    assert!(commit < push, "the push precedes the commit:\n{pass}");
    assert!(
        flat.contains("Never `git add -A` or `git add .`"),
        "the skill stages the tree wholesale:\n{pass}"
    );
}

#[test]
fn the_orchestrator_watches_the_pushed_commits_ci_run_and_stops_on_red() {
    // TSK65: on 2026-12-02 five red commits and the v0.1.7 tag were pushed and
    // nobody looked at CI, which failed on macOS. § Pass and commit finds the
    // run for the pushed sha, watches it to its end, and stops the run on a red
    // result.
    let (_scratch, home) = fresh_home("ci-watch");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let pass = section(
        &text,
        "### Pass and commit",
        "### Every other exit leaves the tree clean",
    );
    let flat = pass.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "gh run list --commit",
        "gh run watch <id> --exit-status",
        "`talita run stop --why \"CI red after <TSK>\"`",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{pass}");
    }
    // A push CI does not cover is not a failure: no run to watch stops nothing.
    assert!(
        !flat.contains("no CI run for <TSK>"),
        "a push with no run to watch stops the run:\n{pass}"
    );
    // A list that comes back empty is the registration lag between the push and
    // GitHub creating the run: it has a rule of its own, and that rule never
    // stops the run and never watches an empty id.
    for expected in [
        "re-run the list for up to a minute",
        "reported and stops nothing",
        "no `gh run watch` on an empty `<id>`",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{pass}");
    }
    // The watch follows the push and comes before the loop goes on.
    let index = |needle: &str| {
        flat.find(needle)
            .unwrap_or_else(|| panic!("no {needle:?} in § Pass and commit:\n{pass}"))
    };
    let push = index("git push");
    let find = index("gh run list --commit");
    let watch = index("gh run watch");
    let empty = index("re-run the list for up to a minute");
    let pick = index("Back to Pick");
    assert!(
        push < find && find < watch && watch < empty && empty < pick,
        "the CI watch does not sit between the push and Pick:\n{pass}"
    );
}

#[test]
fn the_skills_leave_the_dead_reviewer_read_the_record_and_check_the_limit_once() {
    // TSK19: the Pick check binds a first start only, the dead reviewer is left
    // before its replacement joins, the budget is the record's and not the
    // runtime's, and the replacement files a fresh round that spends it.
    let (_scratch, home) = fresh_home("spent-budget");

    let orchestrator = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let pick = section(&orchestrator, "### Pick", "### Resume")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "On a first start, `review.max_rounds` must equal the round limit",
        "A task found in flight is not skipped for it",
    ] {
        assert!(pick.contains(expected), "{expected} is missing:\n{pick}");
    }

    let review = section(&orchestrator, "### Review", "### Fix")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        review.contains("A dead reviewer is `talita crew leave`d **before** its replacement joins"),
        "§ Review does not leave the dead reviewer:\n{review}"
    );

    let flat = orchestrator
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "files a fresh round",
        "that round spends budget like any other",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing:\n{orchestrator}"
        );
    }

    let reviewer = stdout_of(&run(Some(&home), &["--skill", "reviewer"]));
    let flat = reviewer.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "the external rounds the task holds, `talita round show <TSK>`",
        "`review.max_rounds` in `talita task show <TSK>`",
        "Do not read it from `run show`",
        "files a fresh round instead, which spends budget like any other",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing:\n{reviewer}"
        );
    }
}

#[test]
fn the_pick_skips_an_overlaid_item_and_the_waits_read_the_overlays() {
    // D-F3, D-F9: an in-flight item a human set aside is skipped, not resumed,
    // and the waits read `queue show`, so a cancel shows whatever the status.
    let (_scratch, home) = fresh_home("overlay-pick");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let pick = section(&text, "### Pick", "### Resume")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "`overlays` hold `blocked`, `deferred` or `cancelled`, whatever its status",
        "Name it in the report",
    ] {
        assert!(pick.contains(expected), "{expected} is missing:\n{pick}");
    }
    let build = section(&text, "### Build", "### Review")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        build.contains("Each poll also reads `talita queue show`: an `overlays.cancelled`"),
        "§ Build does not read the overlays:\n{build}"
    );
}

#[test]
fn a_build_that_stops_short_is_released_before_it_is_taken_over_or_blocked() {
    // D-F5: a REPORT with the task still executing releases the live claim
    // under the builder's identity and leaves the crew; a refusal releases
    // before it blocks.
    let (_scratch, home) = fresh_home("stopped-short");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let wrong = text
        .split("## When it goes wrong")
        .nth(1)
        .expect("a When it goes wrong section");
    let flat = wrong.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "**Builder REPORTs while still executing**",
        "`talita claim release <TSK> --reason \"build stopped short\" --as <builder> --role builder --session \"$S\"`",
        "`S=$(talita claim show <TSK> | jq -er .data.claim.session) || { echo \"no live claim\"; exit 1; }`",
        "then `talita crew leave <builder>`",
        "nothing the docs leave open, take over with a new builder",
        "no `task start`",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{wrong}");
    }
    let refusal = flat
        .split("**Builder refuses for a reason the docs settle**")
        .nth(1)
        .and_then(|rest| rest.split("- **Task cancelled").next())
        .unwrap_or_else(|| panic!("no refusal row:\n{wrong}"));
    let release = refusal.find("talita claim release").expect("the release");
    let block = refusal.find("talita task block").expect("the block");
    assert!(
        release < block,
        "the refusal blocks before it releases:\n{refusal}"
    );
    assert!(refusal.contains("talita crew leave <builder>"), "{refusal}");
}

#[test]
fn the_builder_says_what_a_self_round_verdict_is_for() {
    // The self round is the builder's progress report: ok when nothing was
    // found, changes-needed when something was found and fixed, then finish.
    // A stop short files no round, and a cancel is named, not retried.
    let (_scratch, home) = fresh_home("self-round");
    let text = stdout_of(&run(Some(&home), &["--skill", "builder"]));
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "`ok`: nothing found.",
        "`changes-needed`: found and fixed.",
        "Give `--notes` one line saying what you fixed.",
        "`task finish` follows the round.",
        "The round spends no budget",
        "A `changes-needed` round before a finish is normal.",
        "file no self round",
        "do not retry `task finish` to get past its refusal",
        "A refusal naming `task.cancelled` means the task was cancelled",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{text}");
    }
}

#[test]
fn the_builder_skill_writes_report_last() {
    // TSK142: REPORT came before the hand-back, so the orchestrator read a
    // REPORT that named a task still executing. The report comes after the
    // finish or the re-review, and the rules at the top write none.
    let (_scratch, home) = fresh_home("report-last");
    let text = stdout_of(&run(Some(&home), &["--skill", "builder"]));
    let rules = section(&text, "# Skill: builder", "## Your calls");
    assert!(
        !rules.contains("Write the report"),
        "the rules still write REPORT before the hand-back:\n{rules}"
    );

    let report_at = text
        .find("## Your report")
        .unwrap_or_else(|| panic!("no report section:\n{text}"));
    for hand_back in ["talita task finish <TSK>", "talita task re-review <TSK>"] {
        let at = text
            .find(hand_back)
            .unwrap_or_else(|| panic!("{hand_back} is missing:\n{text}"));
        assert!(
            at < report_at,
            "{hand_back} comes after the report section:\n{text}"
        );
    }

    let report = text[report_at..]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "`REPORT` is your last step, written after your hand-back",
        "after `talita task finish` has returned on a build",
        "`talita task re-review` on a fix",
        "a `REPORT` written first would name a hand-back not yet made",
        "Reply with one line: the report path.",
        "A stop short, a refusal or a cancel has no hand-back",
    ] {
        assert!(report.contains(expected), "{expected} is missing:\n{text}");
    }
}

#[test]
fn the_orchestrator_waits_for_report_after_the_status_moves() {
    // TSK142: the status ends the wait, but the builder writes REPORT after its
    // hand-back. The orchestrator gives REPORT a bounded grace, notes a missing
    // one, and closes the tab only after that.
    let (_scratch, home) = fresh_home("orchestrator-report-grace");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let build = section(&text, "### Build", "### Review")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "Wait for the job to end: the task leaves `executing`",
        "REPORT is read for the why, after the grace below.",
        "**REPORT grace.** The builder writes REPORT after its hand-back",
        "wait up to about 5 minutes for `<round>/<TSK>/report<k>.md`",
        "`talita note add <TSK> --body \"<agent> left no REPORT\"`",
        "Close the tab only after REPORT exists or the grace has run out.",
        "`agent.not_found`) with no REPORT while the task is still `executing`",
        "or `<round>/<TSK>/report<k>.md` exists while the task is still `executing`.",
        "A REPORT while still `executing` ends the wait at once, with no grace: the builder stopped short",
    ] {
        assert!(build.contains(expected), "{expected} is missing:\n{build}");
    }

    let fix = section(&text, "### Fix", "### Pass and commit")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        fix.contains(
            "Wait for the job's end by § Build's rule, with `remediating` for `executing`, the REPORT grace included."
        ),
        "the fix wait does not take the REPORT grace:\n{fix}"
    );
    assert!(
        fix.contains("A REPORT while still `remediating` ends the wait with no grace"),
        "the fix wait does not end on a REPORT while remediating:\n{fix}"
    );
}

#[test]
fn a_fix_that_stops_short_releases_no_claim_and_takes_none() {
    // FIND-04: a fix holds no claim, so its stop-short row neither releases
    // nor takes one; the takeover is § Fix again with the next job number.
    let (_scratch, home) = fresh_home("fix-stopped-short");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let row = section(
        &text,
        "**Fix builder REPORTs while still remediating**",
        "- **Reviewer gone before",
    )
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ");
    for expected in [
        "a fix holds no claim, so release none and take none.",
        "`talita crew leave <fix-builder>`",
        "run § Fix again with the next job number `k` (§ Names): `crew assign`, no `claim take`.",
        "`talita run stop --why \"<TSK> stopped short\"` and ask the human.",
    ] {
        assert!(row.contains(expected), "{expected} is missing:\n{row}");
    }
    assert!(
        !row.contains("claim release <TSK>"),
        "the fix stop-short row releases a claim:\n{row}"
    );
    let build_row = section(
        &text,
        "**Builder REPORTs while still executing**",
        "- **Fix builder REPORTs",
    );
    assert!(
        !build_row.contains("remediating"),
        "the build stop-short row still covers remediating:\n{build_row}"
    );
    let fix = section(&text, "### Fix", "### Pass and commit")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        fix.contains("the fix-builder stop-short row of § When it goes wrong (no claim release)"),
        "§ Fix does not point at the fix stop-short row:\n{fix}"
    );
}

#[test]
fn the_orchestrator_does_not_fault_a_changes_needed_self_round() {
    // A changes-needed self round before a finish that reached code-review is
    // the builder's fix, not a skipped gate.
    let (_scratch, home) = fresh_home("orchestrator-self-round");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "A `changes-needed` self round the builder filed before a finish that reached `code-review` is normal: it found and fixed something.",
        "It is not a skipped gate and not a fault.",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{text}");
    }
}

#[test]
fn reviewer_raises_a_failed_criterion_as_a_finding() {
    // ITM24: TSK24 reached done with ACCEPT-01 failed. The reviewer reads every
    // criterion's status; a failed one is a high finding, never a pass, and at
    // the budget's last round it escalates rather than settling as an item.
    let (_scratch, home) = fresh_home("failed-criterion");
    let text = stdout_of(&run(Some(&home), &["--skill", "reviewer"]));
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "Read every criterion's `status` in `talita task show`",
        "A `failed` criterion is a finding of severity `high`",
        "naming the criterion, its `failure_reason` and its `verification`",
        "never a pass",
        "it escalates like any high finding and is not settled as an item",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{text}");
    }
}

#[test]
fn the_reviewer_handles_a_refused_call() {
    // D-F9: a refusal is read by its remedy; a cancel gives no verdict, and
    // the reviewer replies `refused` or `cancelled`, which the orchestrator reads.
    let (_scratch, home) = fresh_home("reviewer-refusal");
    let text = stdout_of(&run(Some(&home), &["--skill", "reviewer"]));
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "A refused call: read `error.gates` and `error.remedy`.",
        "A refusal naming `task.cancelled` means the task was cancelled mid-review",
        "file no round and give no verdict",
        "`OUTFILE` and `last-round` for the refusal the orchestrator settles (above)",
        "`OUTFILE` and `refused` for any other refusal, or `cancelled`",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{text}");
    }
}

#[test]
fn reviewer_replies_last_round_at_the_spent_budget() {
    // TSK146: a refusal at the spent budget that the orchestrator settles
    // replies `last-round`, distinct from `refused`, so the orchestrator's wait
    // keys on the reply and not on a re-read of OUTFILE and the record.
    let (_scratch, home) = fresh_home("reviewer-reply");
    let text = stdout_of(&run(Some(&home), &["--skill", "reviewer"]));
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "Do not chase that refusal: give no transition, write `OUTFILE` naming the refused call, and report back for the orchestrator's settle",
        "reply with one line: `OUTFILE` and `last-round` for the refusal the orchestrator settles (above)",
        "`OUTFILE` and `refused` for any other refusal, or `cancelled`",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{text}");
    }
    // The reply word is the only one that names the settle; `refused` is
    // never the reply for it.
    assert!(
        !flat.contains("`OUTFILE` and `refused`, or `cancelled`"),
        "the reviewer still replies `refused` for every refusal:\n{text}"
    );
    let orchestrator = skill_text("orchestrator");
    let flat = orchestrator
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "the reviewer replied `last-round`, the reply for a call refused at the spent budget",
        "A reply of `refused` — `finding dismiss`, a harness permission prompt — keeps the refusal row's stop, to the human",
        "A `last-round` reply is a refusal at the spent budget",
        "A `refused` reply — `finding dismiss`, a harness permission prompt — is this row",
        // FIND-01: in the 3-agent crew the reply stays in the reviewer's
        // pane, so the orchestrator reads the OUTFILE's named call instead.
        "in the 3-agent crew the reply stays in the reviewer's pane and `hugo mux` gives only a state, so it reads which call the OUTFILE names instead: the verdict call or a call whose remedy is `talita task escalate` reads as `last-round`, `finding dismiss` or a permission prompt as `refused`",
        "is this row (3-agent: the call the OUTFILE names, § Review)",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing from the orchestrator skill:\n{orchestrator}"
        );
    }
}

/// The planner's text, its whitespace folded so a rule reads on one line.
fn planner_flat() -> String {
    skill_text("planner")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn planner_prints_its_text_alone_for_the_planner_role() {
    let (_scratch, home) = fresh_home("planner");
    let spaced = stdout_of(&run(Some(&home), &["--skill", "planner"]));
    let joined = stdout_of(&run(Some(&home), &["--skill=planner"]));
    assert_eq!(spaced, joined);
    assert_eq!(spaced, skill_text("planner"));
    assert!(!spaced.contains("# Crew"), "{spaced}");
    assert!(spaced.contains("--role planner"), "{spaced}");
}

#[test]
fn planner_keeps_its_session_in_a_file_and_never_types_one() {
    // D1: agent shells keep no variables between calls, so the captured id
    // lives in a file each block reads back, minting only when it is absent.
    // TSK118: the file lives in the state folder, created by the block, so a
    // /tmp cleaner cannot delete it mid-session (ITM21).
    let text = skill_text("planner");
    for line in [
        "D=\"${XDG_STATE_HOME:-$HOME/.local/state}/coding-crew\"",
        "mkdir -p \"$D\" || { echo \"cannot create $D\"; exit 1; }",
        "F=\"$D/talita-planner-<actor>.session\"",
        "[ -s \"$F\" ] || { S=$(talita session new --as <actor> --role planner | jq -er .data.session) || { echo \"session new refused\"; exit 1; }; printf '%s\\n' \"$S\" > \"$F\" || { echo \"cannot write $F\"; exit 1; }; }",
        "S=$(cat \"$F\")",
    ] {
        assert!(text.contains(line), "{line} is missing:\n{text}");
    }
    let flat = planner_flat();
    assert!(
        flat.contains("Open every block of writes with its first five lines"),
        "{text}"
    );
    assert!(
        !text.contains("${TMPDIR:-/tmp}/talita-planner"),
        "the planner's session file is still in /tmp:\n{text}"
    );
    // E1: one session per conversation (ADR 0015); a bad file is dropped.
    assert!(
        flat.contains("Run `rm -f \"${XDG_STATE_HOME:-$HOME/.local/state}/coding-crew/talita-planner-<actor>.session\"` at the start of a conversation, and when a write is refused with `identity.missing` or `identity.invalid`"),
        "{flat}"
    );
    for placeholder in ["<s>", "REPLACE", "ses-"] {
        assert!(!text.contains(placeholder), "planner carries {placeholder}");
    }
}

#[test]
fn planner_writes_runnable_verifications_that_print() {
    let flat = planner_flat();
    assert!(flat.contains("### Verifications are commands"), "{flat}");
    assert!(
        flat.contains(
            "exits 0 when the criterion holds and prints a line saying what held. Never prose."
        ),
        "{flat}"
    );
    assert!(
        flat.contains(
            "A command that prints nothing is summarized `exit <code>`: the run fills the summary itself, so exit 0 reads passed."
        ),
        "{flat}"
    );
    assert!(
        flat.contains("`read both files`"),
        "the TSK47 example is gone:\n{flat}"
    );
    assert!(flat.contains("&& echo \"both name OpenMono\""), "{flat}");
    // D5: a filter that matches no test passes with `0 passed`; prose after a
    // real first word passes talita's check.
    assert!(
        flat.contains("A `cargo test` filter that matches no test exits 0 with `0 passed`"),
        "{flat}"
    );
    assert!(
        flat.contains("-- --exact 2>&1 | grep -q 'ok. 1 passed'"),
        "{flat}"
    );
    assert!(
        flat.contains("The whole verification is a command. Prose after a real first word"),
        "{flat}"
    );
    assert!(
        flat.contains("`warnings` not empty: treat it as an error."),
        "{flat}"
    );
    assert!(
        flat.contains("`criterion.verification_not_command`"),
        "{flat}"
    );
}

#[test]
fn planner_covers_every_criterion_with_a_step() {
    let flat = planner_flat();
    assert!(
        flat.contains("Every criterion is covered by a step, on a small task too."),
        "{flat}"
    );
}

#[test]
fn planner_splits_a_task_per_independent_item() {
    // ITM22: TSK24 packed four independent full-review items into one rewrite
    // of the orchestrator skill and took seven rounds; each fix opened the next
    // round's finding. The planner splits a task per independent item.
    let text = skill_text("planner");
    let shape = section(&text, "## Shape", "## Plan");
    let flat = shape.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "### One task per independent item",
        "independent items — each its own rule, test or finding — is split into one task per item",
        "One task carries one rule and one test",
        "the task that needs it depends on it: `talita task depend <TSK> --on <OTHER>`",
        // FIND-01: a dependent left naming the cancelled wide task is
        // unclaimable for good, and cancel gates on nothing that catches it.
        "repoint each task that depends on it first — `talita task depend <DEP> --on <NEW>`, `talita task undepend <DEP> --on <TSK>`",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{flat}");
    }
    // The lesson that carries the example: the wide task that took seven rounds.
    let lesson = text
        .split("## Lessons, 2026-12-04")
        .nth(1)
        .expect("a 2026-12-04 lesson");
    let flat = lesson.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "TSK24 packed four independent full-review items",
        "it was split into TSK68-71 afterwards.",
        "Split a task per independent item.",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{flat}");
    }
}

#[test]
fn planner_checks_decisions_of_record_before_grooming() {
    let text = skill_text("planner");
    let check = section(&text, "## Check, before you write", "## Capture");
    let check = check.split_whitespace().collect::<Vec<_>>().join(" ");
    for needle in [
        "`AGENTS.md`",
        "`docs/decisions/`",
        "talita task list",
        "Read the code",
        "as a question first",
    ] {
        assert!(check.contains(needle), "the check lacks {needle}:\n{check}");
    }
    let flat = planner_flat();
    for example in [
        "TSK41",
        "ADR 0015",
        "TSK42",
        "ADR 0017",
        "TSK39",
        "seam rule",
    ] {
        assert!(flat.contains(example), "the lesson lacks {example}");
    }
    let hand_off = section(&text, "## Hand off", "## Approval");
    assert!(hand_off.contains("Re-run § Check"), "{hand_off}");
}

#[test]
fn planner_states_the_hands_on_rules() {
    // TSK60: the hands-on test of 2026-12-02 (a fresh agent with only this
    // skill, three trap requests) caught every trap but had to guess in places.
    // Each of the nine rules sits where the skill already talks about its
    // subject.
    let text = skill_text("planner");
    let flat = |from: &str, to: &str| {
        section(&text, from, to)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };

    // 1: a request already done, or already a task, creates nothing.
    let check = flat("## Check, before you write", "## Capture");
    for expected in [
        "A request whose work the code already does, or that a task already holds, is reported to the human and nothing is created: no task, no item.",
        // 2: a decision on work with no task yet is asked, or kept as an item.
        "A decision the human must make about work that has no task yet is asked in the conversation, or kept as an item",
        "`talita question ask <TSK>` is for a task that exists.",
        // 3: the ADRs are found from the index.
        "the ADR index `docs/decisions/README.md` and every ADR in `docs/decisions/` it lists that the work touches",
    ] {
        assert!(check.contains(expected), "{expected} is missing:\n{check}");
    }

    // 4: read-only work mints no session.
    let calls = flat("## Your calls", "## Check, before you write");
    assert!(
        calls.contains(
            "Read-only work mints no session: `talita task show`, `talita task list` and `talita item list` need no identity, so a conversation that only reads and answers never runs `session new`."
        ),
        "§ Your calls mints a session for reading:\n{calls}"
    );

    // 5: a verification is run once before it is written; 7: the docs' order.
    let shape = flat("## Shape", "## Plan");
    for expected in [
        "Run a verification once before you write it: see it exit 0 and print its line. A command you have not run is a guess.",
        "On a conflict `docs/tasks/task-model.md` wins, then `docs/skills/task-authoring.md`, then this skill.",
    ] {
        assert!(shape.contains(expected), "{expected} is missing:\n{shape}");
    }

    // 6: a groomed task's intent or scope changes on the human's word.
    let maintain = flat("## Maintain", "## Hand off");
    assert!(
        maintain.contains(
            "On a groomed task, changing the intent or the scope needs the human's word; a wording fix that leaves what the task asks unchanged does not."
        ),
        "§ Maintain regrooms a groomed task's intent on its own:\n{maintain}"
    );

    // 8: `--instructed-by` takes the name the human gave.
    let approval = flat("## Approval", "## Lessons, 2026-12-02");
    assert!(
        approval.contains(
            "`--instructed-by` takes the human's name as they gave it in the conversation; never a name you guessed."
        ),
        "§ Approval does not say whose name `--instructed-by` takes:\n{approval}"
    );

    // 9: the TSK39 lesson says how the clash was resolved.
    let lessons = flat("## Lessons, 2026-12-02", "## Lessons, 2026-12-04");
    assert!(
        lessons.contains(
            "The human ruled on TSK39: a title is a queue item's label, so ADR 0001 and `AGENTS.md` were amended."
        ),
        "the TSK39 lesson does not say the clash was resolved by the human's ruling:\n{lessons}"
    );
}

#[test]
fn planner_refines_a_started_task_with_a_child_and_replaces_only_a_wrong_brief() {
    // D2: ADR 0022/0013 route a refinement to a child; cancel-and-replace is
    // for a wrong brief, on the human's word, dependents repointed first.
    let text = skill_text("planner");
    let maintain = section(&text, "## Maintain", "## Hand off");
    let flat = maintain.split_whitespace().collect::<Vec<_>>().join(" ");
    for needle in [
        "a started task cannot be regroomed. A refinement is a child task: `talita task create --title <t> --parent <TSK>`.",
        "Cancel and replace only when the brief itself is wrong, on the human's word",
        "`task depend <DEP> --on <NEW>`",
        "`task undepend <DEP> --on <TSK>`",
        "--reason \"replaced by <NEW>: <why>\"",
        "Cancelling releases a running claim.",
        "TSK48",
        "`talita task unapprove <TSK> --instructed-by <human> --reason <t>`",
    ] {
        assert!(flat.contains(needle), "{needle} is missing:\n{flat}");
    }
    let depend = flat.find("task depend <DEP>").unwrap();
    let cancel = flat.find("talita task cancel <TSK>").unwrap();
    assert!(depend < cancel, "dependents are repointed after the cancel");
}

#[test]
fn planner_s_stale_example_is_the_half_done_finding() {
    // D6: TSK11 and TSK14 were cancelled by the human's picks, not found done.
    // E3: TSK24's D-F15 was never in builder.md; the rule stays generic.
    // TSK74: TSK24 is the planner's wide-task lesson, so the stale rule's pin
    // is on the section that holds it. The other ids stay out of the file.
    let flat = planner_flat();
    for id in ["TSK11", "TSK14", "D-F15"] {
        assert!(!flat.contains(id), "{id}: {flat}");
    }
    let text = skill_text("planner");
    let maintain = section(&text, "## Maintain", "## Hand off");
    assert!(
        !maintain.contains("TSK24"),
        "the stale rule cites TSK24:\n{maintain}"
    );
    assert!(
        flat.contains("Before grooming, check the code and docs for work already done."),
        "{flat}"
    );
}

#[test]
fn planner_never_approves_claims_or_dispatches() {
    let flat = planner_flat();
    assert!(
        flat.contains("Never approve on your own judgment."),
        "{flat}"
    );
    assert!(
        flat.contains(
            "Never approve unless the human, in this session, told you to approve the named task."
        ),
        "{flat}"
    );
    assert!(
        flat.contains("`talita task approve <TSK> --instructed-by <human>`"),
        "{flat}"
    );
    assert!(
        flat.contains("Never claim, start, dispatch, run evidence, review"),
        "{flat}"
    );
    for verb in [
        "claim take",
        "task start",
        "evidence run",
        "run start",
        "queue add",
        "crew join",
    ] {
        assert!(!flat.contains(verb), "the planner calls {verb}");
    }
}

#[test]
fn planner_proposes_a_run_order_hugo_can_queue() {
    let text = skill_text("planner");
    let plan = section(&text, "## Plan", "## Maintain");
    let flat = plan.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("every task comes after each task it depends on"),
        "{flat}"
    );
    assert!(
        flat.contains("a dependency outside the queue is `done`"),
        "{flat}"
    );
    assert!(flat.contains("TSK46"), "{flat}");
}

#[test]
fn the_orchestrator_opens_a_batch_with_run_start_batch() {
    let text = skill_text("orchestrator");
    let open = section(&text, "## Open the run", "## The loop, per task");
    let flat = open.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("A `BAT` id among the tasks given is a batch: pass it as `--batch BAT01` in its place among the `--task` flags"),
        "{flat}"
    );
    assert!(
        flat.contains("`talita run start --batch BAT01 --task TSK29`"),
        "{flat}"
    );
}

#[test]
fn planner_writes_its_run_order_as_a_batch() {
    let text = skill_text("planner");
    let plan = section(&text, "## Plan", "## Maintain");
    let flat = plan.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "write the run order as a batch",
        "`talita batch create --title <t>`, then `talita batch add <BAT> --task <TSK>…` in run order",
        "A task is in one open batch at most.",
        "never a started, blocked or deferred one",
        "approval stays the human's word",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{flat}");
    }
    let hand_off = section(&text, "## Hand off", "## Approval");
    let flat = hand_off.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("each batch id with its tasks in order"),
        "{flat}"
    );
}

#[test]
fn the_orchestrator_reports_by_batch_and_stops_when_a_member_fails() {
    let text = skill_text("orchestrator");
    let open = section(&text, "## Open the run", "## The loop, per task");
    let flat = open.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "A batch member fails when it leaves the batch `stuck`: escalated (`needs-human`, the round limit spent), or blocked, deferred or cancelled mid-run.",
        "A failed member stops the run; the rest of the batch stays queued",
        "`talita run stop --why \"<BAT>: <TSK> failed (<reason>)\"`",
        "the human first frees the member from a planner session (`talita task resume <TSK> --instructed-by <human> --reason \"…\"`, `talita task unblock <TSK>` for a blocked one, or `talita task undefer <TSK>` for a deferred one), then marks the batch again in hugo",
        "A member cancelled mid-run cannot come back: the human cancels the batch (`talita batch cancel <BAT> --reason \"…\"`) and plans a new batch with the members not done.",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{flat}");
    }
    let other = section(
        &text,
        "### Every other exit leaves",
        "### A gate red on HEAD",
    );
    let flat = other.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("A failed batch member → Stop"), "{flat}");
    let human = section(&text, "### Needs a human", "## Stop");
    let flat = human.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("unless it is a batch member, which stops the run"),
        "{flat}"
    );
    let stop = section(&text, "## Stop", "## When it goes wrong");
    let flat = stop.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("A run opened with `--batch` names each batch and `<n> of <m> done`"),
        "{flat}"
    );
    assert!(flat.contains("or a batch member fails"), "{flat}");
}

#[test]
fn orchestrator_settles_the_last_review_round() {
    // ITM22, ADR 0025: on the last round the reviewer reports back and the
    // orchestrator settles the low and medium findings as items; a high finding
    // is still the reviewer's escalation.
    let (_scratch, home) = fresh_home("settle-last-round");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let review = section(&text, "### Review", "### Fix")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "**The last round is yours.**",
        "the external rounds of `review.max_rounds` are filed",
        "the reviewer gave no transition",
        "still reads `code-review`",
        "the budget's last external round is filed in this `code-review`",
        "are low or medium, at least one. When it holds and the reviewer gave no transition",
        "`talita task settle <TSK>`",
        "turns each into an item and closes the task",
        "name the items in the report",
        "Pass and commit and the next task",
        "Any high open: the reviewer escalates instead",
        "`needs-human` is § Needs a human",
        // The record is the trigger: no OUTFILE is needed for the settle.
        "Settle on the record alone: the OUTFILE is the reviewer's report, not the gate",
        "when the last-round predicate above holds, it is settled as above with or without an OUTFILE",
        // D1: the reviewer's liveness is checked ahead of the settle, so a
        // reviewer still making calls is never settled under.
        "A reviewer still `working` re-arms the wait, even when the last round is filed. Settle on the record only once it has reported back or is gone (`crew leave`d, or out of `hugo mux agent list`)",
        // D1: only a call refused at the spent budget is settled; any
        // other named refusal keeps the refusal row's stop.
        "An OUTFILE with no `VERDICT` line after that last round file is settled only when the last-round predicate holds and the reviewer replied `last-round`, the reply for a call refused at the spent budget, with no high finding in the refused call's input: the verdict call itself — `request-changes` or `pass-review` — or any call whose remedy is `talita task escalate` (a `round file`, say)",
        // D2 (round 4): `escalate` is not among them: it passes every gate at
        // the spent budget, so a refusal of it cannot happen.
        "An OUTFILE naming `escalate` is not a refused call — `escalate` passes every gate at the spent budget — and is not settled here",
        "A reply of `refused` — `finding dismiss`, a harness permission prompt — keeps the refusal row's stop, to the human",
        // D2: the cancel carve-out survives the override.
        "A refusal naming `task.cancelled` is the cancel row whatever round was filed",
        "refusal row does not apply",
        // D3: the gates are task-wide, not the last round's.
        "the task's open findings — every open finding it lists, an earlier round's included — are low or medium",
    ] {
        assert!(
            review.contains(expected),
            "{expected} is missing:\n{review}"
        );
    }
    let human = section(&text, "### Needs a human", "## Stop")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        human.contains("the reviewer escalated a high finding at the last round of the budget"),
        "§ Needs a human does not name the high finding:\n{human}"
    );
    // A reviewer dead after its last round file leaves the round to the
    // orchestrator, not to a replacement whose only route is the escalation.
    let gone = section(
        &text,
        "Reviewer gone after `round file`, before its verdict",
        "Task not claimable",
    )
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ");
    for expected in [
        "When the last-round predicate (§ Review) holds, the last round is yours",
        "settle it under § Review's last round rule, with or without an OUTFILE",
        "send no replacement",
        // D3: a high finding left by an earlier round of the entry escalates.
        "A high finding open, at the last round or left by an earlier one, is the replacement's escalation",
    ] {
        assert!(gone.contains(expected), "{expected} is missing:\n{gone}");
    }
    // D1/D2: the refusal row orders the verdict refusal, the cancel row and
    // every other named refusal.
    let refused = section(
        &text,
        "Reviewer refused a call",
        "Same findings on an unchanged tree after a fix",
    )
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ");
    for expected in [
        "or any call whose remedy is `talita task escalate` (a `round file`, say): when the last-round predicate (§ Review) holds and no high finding is in the refused call's input, settle it under § Review",
        "with the predicate not holding otherwise (no round filed since the task entered `code-review`, or no finding open), it is this row's stop",
        "with a high finding open on the task or in the refused call's input, leave it to the reviewer's escalation",
        // D2: the cancel carve-out is the row's first clause, whatever round
        // was filed.
        "`task.cancelled` is the cancel row above, whatever round was filed",
        // D1: any other named refusal is this row's stop.
        "A `refused` reply — `finding dismiss`, a harness permission prompt — is this row",
        // D2 (round 4): `escalate` is not a refused verdict call either.
        "An OUTFILE naming `escalate` is not a refused call — `escalate` passes every gate at the spent budget — and is this row's stop",
    ] {
        assert!(
            refused.contains(expected),
            "{expected} is missing:\n{refused}"
        );
    }
}

/// TSK145, ADR 0025: the last-round predicate is stated once per file, with
/// its two conditions. A copy that drops `review.round_current` (the round
/// filed in this `code-review`) sends the orchestrator to a settle the gate
/// refuses; every other place refers to the statement.
#[test]
fn last_round_predicate_is_stated_once_per_file() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs");
    let files = [
        ("the orchestrator skill", skill_text("orchestrator")),
        (
            "docs/hugo/orchestrator.md",
            fs::read_to_string(docs.join("hugo/orchestrator.md")).expect("hugo's orchestrator"),
        ),
        (
            "docs/talita/flow.md",
            fs::read_to_string(docs.join("talita/flow.md")).expect("talita's flow"),
        ),
        ("the reviewer skill", skill_text("reviewer")),
    ];
    for (name, text) in files {
        let flat = text
            .replace('`', "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        for marker in ["filed in this code-review", "low or medium, at least one"] {
            assert_eq!(
                flat.matches(marker).count(),
                1,
                "{name} must state the last-round predicate once: `{marker}` is not in it exactly once"
            );
        }
        // FIND-01: a sentence that settles at the last round, or at the spent
        // budget, takes its condition from the predicate (flow names it W18a).
        for sentence in flat
            .split(". ")
            .flat_map(|s| s.split("; "))
            .flat_map(|s| s.split("| "))
        {
            let settles = sentence.contains("settle") && !sentence.contains("not settled");
            let last = sentence.contains("last round") || sentence.contains("budget");
            if settles && last {
                assert!(
                    sentence.contains("predicate") || sentence.contains("W18a"),
                    "{name} settles the last round without the predicate: {sentence}"
                );
            }
        }
        for shortened in [
            "only low and medium open",
            "is the last round: with no high finding",
            "the last round leaves only low and medium",
            "a call refused once they reach it is at the last round too",
        ] {
            assert!(
                !flat.contains(shortened),
                "{name} keeps a shortened last-round condition: {shortened}"
            );
        }
    }
}

#[test]
fn reviewer_leaves_the_last_round_to_the_orchestrator() {
    // ITM22, ADR 0025: the reviewer files the last round and its verdict and
    // gives no transition when only low and medium findings are open; the
    // orchestrator settles it. A high finding is still the reviewer's to escalate.
    let (_scratch, home) = fresh_home("reviewer-last-round");
    let text = stdout_of(&run(Some(&home), &["--skill", "reviewer"]));
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "File the round and its verdict",
        "When the round you file brings the external rounds filed to `review.max_rounds`, it is the last of the budget",
        "when its verdict is `changes-needed` and the predicate holds, give no transition",
        "The last-round predicate, the orchestrator's too: the budget's last external round is filed in this `code-review`",
        "an earlier round's included, as `talita task show` lists them",
        "give no transition",
        "report back",
        "the orchestrator settles it",
        "A high finding stays yours to escalate",
        "`talita task escalate <TSK>`",
        "changes-needed, budget spent, a high finding open",
        // D1: the refusal's OUTFILE names the refused call, so the orchestrator
        // can tell a verdict refused at the budget from any other refusal.
        "naming the call that was refused and its refusal",
        // D1 (round 4): the budget's last round is carved out of the remedy
        // rule — a refused verdict call there is not chased into round file and
        // escalate; the reviewer reports back and the orchestrator settles it.
        "Run the remedy if it is a reviewer's call — except a refusal at the budget's last round",
        "Do not chase that refusal",
        "give no transition, write `OUTFILE` naming the refused call, and report back for the orchestrator's settle",
        "A high finding escalates there, open on the task or carried by the refused call's input",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{text}");
    }
    // The trigger is read after `round file`; the condition before it is one
    // `round file` refuses at a spent budget.
    assert!(
        !flat.contains("the external rounds filed equal"),
        "the last-round trigger is stated before the round is filed:\n{text}"
    );
}

#[test]
fn reviewer_does_not_chase_any_escalation_remedy_at_the_last_round() {
    // TSK144: a refused `round file` at a spent budget names `task escalate` as
    // its remedy too. With only low or medium findings open the reviewer must
    // not chase it; the orchestrator settles the task, in both skills.
    let (_scratch, home) = fresh_home("reviewer-escalate-remedy");
    let text = stdout_of(&run(Some(&home), &["--skill", "reviewer"]));
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "except a refusal at the budget's last round, with the last-round predicate holding and no high finding in the refused call's own input",
        "a verdict call refused there, or any call whose remedy is `talita task escalate <TSK>`",
        "At the spent budget, with the predicate not holding and no high finding (no round filed since the task entered `code-review`, or no finding open), the refusal is not chased either: stop",
        "Do not chase that refusal: give no transition",
        "no high finding in the refused call's own input",
        "A high finding escalates there, open on the task or carried by the refused call's input",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{text}");
    }
    let orchestrator = skill_text("orchestrator");
    let flat = orchestrator
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "or any call whose remedy is `talita task escalate` (a `round file`, say)",
        "A `last-round` reply is a refusal at the spent budget — the verdict call itself",
        "with a high finding open on the task or in the refused call's input",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing from the orchestrator skill"
        );
    }
}

#[test]
fn orchestrator_preflight_goes_on_when_no_run_exists() {
    // D-F17: `run show` on a fresh project answers `run.absent` (exit 3), which
    // Preflight did not list, so a fresh project's first run had no rule.
    let (_scratch, home) = fresh_home("no-run");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let preflight = section(&text, "## Preflight", "## Names");
    let flat = preflight.split_whitespace().collect::<Vec<_>>().join(" ");

    let goes_on = "`run.absent` (exit 3, a fresh project) or `runs: false`: go on";
    assert!(flat.contains(goes_on), "{goes_on} is missing:\n{preflight}");
    // It comes before the stale and live branches: a record that does not run
    // is read first, whatever else it holds.
    let at = flat.find(goes_on).expect("the rule is in § Preflight");
    for later in [
        "`stale: true`: `talita run stop --why \"previous run stale\"`",
        "`runs: true`, `stale: false`: a run is live",
    ] {
        let branch = flat
            .find(later)
            .unwrap_or_else(|| panic!("{later} is missing:\n{preflight}"));
        assert!(at < branch, "{goes_on} comes after {later}:\n{preflight}");
    }
}

#[test]
fn the_orchestrator_preflight_checks_the_mux_before_it_reads_the_run() {
    // ADR 0027 decision 2: the skill names no mux. Preflight asks hugo whether
    // one hosts the caller, before it reads the run's record: a refusal, or
    // `hosted: false`, stops before anything is touched.
    let (_scratch, home) = fresh_home("preflight-mux");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let preflight = section(&text, "## Preflight", "## Names");
    let flat = preflight.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "Run `hugo mux check` once",
        "It answers the mux the verbs talk to and whether it hosts you",
        "a refusal, or `hosted: false`: stop and say so",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing from § Preflight:\n{preflight}"
        );
    }
    // The check comes before the record is read.
    let check = flat.find("hugo mux check").expect("the mux check");
    let record = flat.find("talita run show").expect("the record read");
    assert!(check < record, "the check follows the record:\n{preflight}");
    for gone in ["HERDR_ENV", "herdr --skill"] {
        assert!(
            !flat.contains(gone),
            "§ Preflight still runs {gone}:\n{preflight}"
        );
    }
}

#[test]
fn orchestrator_ignores_its_own_pane_and_never_stops_another_run() {
    // D-F10: hugo names every orchestrator `orchestrator`, so the mux lists
    // the caller too and neither Preflight branch was true. The live branch
    // reads each row's pane against the caller's own — the one `hugo mux
    // check` answered — so a second orchestrator counts whatever its `native`
    // id (TSK101 FIND-02: the mux answers `null` for an opencode pane, so a
    // real second orchestrator's null-native row was invisible to FIND-01's
    // fix), and the two early stops of § Stop touch no run that belongs to
    // another orchestrator: no `run stop`, no commit of the records. A run
    // whose only listed orchestrator row is the caller's own is still stopped
    // with `run stop`, as inherited.
    let (_scratch, home) = fresh_home("own-pane");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));

    let preflight = section(&text, "## Preflight", "## Names");
    let flat = preflight.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        // FIND-02: the count reads panes, never native ids.
        "an agent named `orchestrator` whose pane is not your own, whatever its `native` id",
        "hugo names every orchestrator `orchestrator`, so `hugo mux agent list` lists you too",
        "your own pane is the one `hugo mux check` answered (`data.pane`), never the second orchestrator's",
        // The gone-orchestrator branch still stops the run it inherits.
        "`talita run stop --why \"previous orchestrator gone\"`",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing:\n{preflight}"
        );
    }
    // The live branch no longer reads any named `orchestrator` as another one.
    assert!(
        !flat.contains("If herdr names another agent `orchestrator`, stop"),
        "§ Preflight still counts the caller's own pane:\n{preflight}"
    );

    let stop = section(&text, "## Stop", "## When it goes wrong");
    let flat = stop.split_whitespace().collect::<Vec<_>>().join(" ");
    // The two early cases report and end the turn; the run is not theirs.
    let turn = flat
        .split("Stop early, reporting to the human and ending the turn only, when")
        .nth(1)
        .and_then(|rest| rest.split("Either way").next())
        .unwrap_or_else(|| panic!("no turn-only early stop:\n{stop}"));
    for expected in [
        "`run start` refuses an active run",
        "an agent named `orchestrator` in a pane other than your own — the one `hugo mux check` answered (`data.pane`, § Preflight)",
        "The run is not yours",
        "no `talita run stop`, no commit of the records, and no tab closed",
    ] {
        assert!(turn.contains(expected), "{expected} is missing:\n{stop}");
    }
    // They are not in the list that runs `talita run stop`.
    let stopping = flat
        .split("Stop early, with `talita run stop")
        .nth(1)
        .and_then(|rest| rest.split("Stop early").next())
        .unwrap_or_else(|| panic!("no early stop list:\n{stop}"));
    for absent in ["`run start` refuses an active run", "orchestrator"] {
        assert!(
            !stopping.contains(absent),
            "a stop that runs `talita run stop` carries {absent}:\n{stop}"
        );
    }
    // The record's commit and the tabs follow a stop that ran `talita run stop`.
    assert!(
        flat.contains("A stop that ran `talita run stop` then commits the record the stop wrote"),
        "the stop record's commit is not scoped:\n{stop}"
    );
    assert!(
        flat.contains("Every stop that ran `talita run stop`, normal or early, closes them"),
        "the closing of the tabs is not scoped:\n{stop}"
    );
}

#[test]
fn orchestrator_resume_checks_the_builder_before_a_takeover() {
    // D-F15: § Resume took over an `executing` task with no live claim without
    // asking the mux, so it could take over a builder that still ran. It now reads
    // `hugo mux agent get "<claim.by>"` and takes one action per answer, each the
    // builder row of § When it goes wrong.
    let (_scratch, home) = fresh_home("resume-mux");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let resume = section(&text, "### Resume", "### Brief");
    let flat = resume.split_whitespace().collect::<Vec<_>>().join(" ");

    // The check stands between the claim read and the takeover's claim take.
    let claim = flat
        .find("talita claim show <TSK>")
        .expect("the claim read");
    let check = flat
        .find(r#"hugo mux agent get "<claim.by>""#)
        .expect("the mux check");
    let takeover = flat
        .find("talita claim take <TSK> --lease 2h")
        .expect("the takeover");
    assert!(
        claim < check && check < takeover,
        "the mux check is not between the claim read and the takeover:\n{resume}"
    );

    for expected in [
        "No claim at all names no builder, so there is nothing to ask",
        // Gone: the takeover, under the next job number.
        r#"`agent.not_found`: gone. Take it at Build with a new builder under the next job number `k` (§ Names)."#,
        // Alive and working: the task's status ends the job, not a REPORT this
        // run never briefed (D1, TSK82).
        r#"listed `working`: it holds the job. Poll `hugo mux agent get "<claim.by>"` and `talita task show <TSK>`"#,
        // Dead: one prompt with a brief of its own, then the takeover.
        "listed `idle` or `gone` while the task is still `executing`: dead. Prompt it once, as § Build prompts",
        r#"`talita crew leave "<claim.by>"` and take it at Build with the next job number `k`."#,
        // Blocked or unreadable: the human decides.
        r#"listed `blocked`: `talita run stop --why "<agent> blocked"` and ask the human"#,
        r#"The mux answering any other error: `talita run stop --why "hugo mux agent get failed for <claim.by>"` and ask the human."#,
        // No builder in the crew: nothing to ask the mux about.
        "A crew with no builder (you built in your own pane, § Build): no mux check; go on as the builder.",
        // A builder of an earlier run has no row to leave.
        "A `crew.unknown` refusal from that `talita crew leave` is not a stop",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{resume}");
    }

    // The two docs say the same in their own shapes.
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs");
    for (file, from, to) in [
        (
            "hugo/orchestrator.md",
            "### Resume — orchestrator",
            "### S3 Brief",
        ),
        ("talita/flow.md", "### W21 Takeover", "### W22"),
    ] {
        let path = docs.join(file);
        let body =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let part = section(&body, from, to);
        let flat = part.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            flat.contains(r#"hugo mux agent get "<claim.by>""#),
            "{file} does not ask the mux about the claim's builder:\n{part}"
        );
        for expected in [
            "`agent.not_found`",
            "listed `working`",
            "listed `idle` or `gone` while the task is still `executing`",
            "listed `blocked`",
            "no mux check",
            "`crew.unknown`",
        ] {
            assert!(
                flat.contains(expected),
                "{file}: {expected} is missing:\n{part}"
            );
        }
    }
}

#[test]
fn takeover_brief_carries_the_reopen_reason() {
    // D-F11: a takeover's brief named the task and the files, not why the task
    // came back, so a builder resumed after a reopen worked without the human's
    // reason. The takeover decision points at § Brief, and § Brief reads the
    // journal's latest reopen or resume.
    let (_scratch, home) = fresh_home("takeover-reason");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let resume = section(&text, "### Resume", "### Brief");
    let brief = section(&text, "### Brief", "### Build");
    let flat_resume = resume.split_whitespace().collect::<Vec<_>>().join(" ");
    let flat_brief = brief.split_whitespace().collect::<Vec<_>>().join(" ");

    assert!(
        flat_resume
            .contains("The takeover's brief carries the reason the task came back (§ Brief)"),
        "§ Resume does not carry the reason into the takeover's brief:\n{resume}"
    );
    for expected in [
        "A takeover's brief (`k` above zero, § Resume) also carries why the task came back",
        "talita journal show --task <TSK> --kind reopened --kind resumed --limit 1",
        "the brief gives that event's kind, `at` and note",
    ] {
        assert!(
            flat_brief.contains(expected),
            "§ Brief does not carry the reopen reason: {expected}\n{brief}"
        );
    }
    // The filter is `--task <TSK>`; a positional task is refused `usage.invalid`,
    // so the brief would lose the reason it points at.
    assert!(
        !flat_brief.contains("journal show <TSK>"),
        "§ Brief reads the journal with a positional task, which the CLI refuses:\n{brief}"
    );
}

#[test]
fn orchestrator_keeps_two_counters_and_prompts_the_reviewer_each_round() {
    // D-F14: one counter `n` named the builder's brief, its report and the review
    // round, so a review brief could point at another job's report and a later
    // round's reviewer was never prompted. `k` counts builder jobs per task, `r`
    // counts external rounds; the review brief names the last builder job's REPORT;
    // each round assigns the reviewer and sends the full prompt.
    let (_scratch, home) = fresh_home("two-counters");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));

    // § Names holds both counters, and each names its own files.
    let names = section(&text, "## Names", "## Native ids");
    let flat = names.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "`k` is the builder job number, per task, from 0",
        "each fix job, retry or takeover takes the next",
        "It names `brief<k>.md` and `report<k>.md`",
        "`r` is the external review round: the external rounds filed + 1",
        "`talita round show <TSK>`",
        "a `self` round does not count",
        "It names `review-brief<r>.md`, `review<r>.md` and `round<r>.json`",
        "No single counter serves both",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing from § Names:\n{names}"
        );
    }

    // The single counter is gone from every section that names a file.
    for (from, to) in [
        ("## Names", "## Native ids"),
        ("### Brief", "### Build"),
        ("### Build", "### Review"),
        ("### Review", "### Fix"),
        ("### Fix", "### Pass and commit"),
    ] {
        let part = section(&text, from, to);
        for gone in [
            "brief<n>.md",
            "report<n>.md",
            "review<n>.md",
            "round<n>.json",
            "round `n+1`",
        ] {
            assert!(!part.contains(gone), "{from} still carries {gone}:\n{part}");
        }
    }

    // § Brief: a builder job's brief is brief<k>.md, a review brief is
    // review-brief<r>.md and names the last builder job's REPORT.
    let brief = section(&text, "### Brief", "### Build");
    let flat = brief.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "`<round>/<TSK>/brief<k>.md`",
        "`REPORT=<round>/<TSK>/report<k>.md`",
        "`<round>/<TSK>/review-brief<r>.md`",
        "It names the `REPORT` of the last builder job",
        "`OUTFILE=<round>/<TSK>/review<r>.md`",
        "`INPUT=<round>/<TSK>/round<r>.json`",
        "A task resumed straight into Review, with no builder job in this run, names no REPORT and says so in the brief",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing from § Brief:\n{brief}"
        );
    }

    // § Review: every round assigns the reviewer and then sends the full prompt,
    // not only the first round and not only after a `/clear`.
    let review = section(&text, "### Review", "### Fix");
    let flat = review.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "Each round — the first, every later round, and each one after a `/clear`",
        "hugo mux agent prompt <reviewer> \"Run talita --skill reviewer and follow it. Task: <TSK>. Brief: <round>/<TSK>/review-brief<r>.md.\"",
        "--until working --until blocked",
        "The full prompt is sent every round, not only the first",
        "the reviewer's context carries no later round's brief, and a `/clear` empties it",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing from § Review:\n{review}"
        );
    }
    let assign = flat
        .find("talita crew assign <reviewer> <TSK>")
        .unwrap_or_else(|| panic!("§ Review does not assign the reviewer:\n{review}"));
    // TSK113: the reviewer's `/clear` is prompted before the assign, so the
    // round's prompt is named in full, not by its first words.
    let prompt = flat
        .find("hugo mux agent prompt <reviewer> \"Run talita --skill reviewer and follow it. Task: <TSK>. Brief: <round>/<TSK>/review-brief<r>.md.\"")
        .unwrap_or_else(|| panic!("§ Review sends no prompt:\n{review}"));
    assert!(
        assign < prompt,
        "§ Review prompts before it assigns the reviewer:\n{review}"
    );

    // § Fix: the fix job takes the next `k`, and Review comes back at `r+1`.
    let fix = section(&text, "### Fix", "### Pass and commit");
    let flat = fix.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "`brief<k+1>.md` naming `REPORT=<round>/<TSK>/report<k+1>.md`",
        "Back to Review with the next external round, `r+1`",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing from § Fix:\n{fix}"
        );
    }

    // The two docs say the same in their own shapes.
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs");
    for (file, from, to, expected) in [
        (
            "hugo/orchestrator.md",
            "### Names",
            "## The crew",
            vec![
                "`k`, the builder job number per task, from 0",
                "each fix job, retry or takeover takes the next",
                "It names `brief<k>.md` and `report<k>.md`",
                "`r`, the external review round: the external rounds filed + 1",
                "a self round does not count",
                "It names `review-brief<r>.md`, `review<r>.md` and `round<r>.json`",
                "No single counter serves both",
            ],
        ),
        (
            "hugo/orchestrator.md",
            "### S3 Brief",
            "### S4 Build",
            vec![
                "A builder job `k` writes `<round>/TSK04/brief<k>.md`",
                "`REPORT=<round>/TSK04/report<k>.md`",
                "An external review round `r` writes `<round>/TSK04/review-brief<r>.md`: the `REPORT` of the last builder job",
                "`OUTFILE=<round>/TSK04/review<r>.md`, `INPUT=<round>/TSK04/round<r>.json` and `FOCUS`",
                "names no REPORT and says so in the brief",
            ],
        ),
        (
            "hugo/orchestrator.md",
            "### S5 Review",
            "### S6 Fix",
            vec![
                "then the full prompt",
                "The prompt goes out every round — the first, each later round, and each one after a `/clear`",
                "Writes `review<r>.md` (the OUTFILE, in scratch) and `round<r>.json` (the input)",
            ],
        ),
        (
            "talita/flow.md",
            "Conventions in the step blocks",
            "## 1. Actors",
            vec![
                "`k` is the builder job number per task, from 0",
                "names `brief<k>.md` and `report<k>.md`",
                "`r` is the external review round, the external rounds filed + 1",
                "a self round does not count",
                "`review-brief<r>.md`, `review<r>.md` and `round<r>.json`",
            ],
        ),
        (
            "talita/flow.md",
            "### W11 Dispatch the review",
            "### W12 Review round",
            vec![
                "then the full prompt",
                "The prompt is sent every round — the first, each later round, and each one after a `/clear`",
                "writes `<round>/review-brief1.md`, the external round `r` = 1's brief: the `REPORT` of the last builder job (`REPORT=report0.md`, job `k` = 0)",
                "names no REPORT and says so",
            ],
        ),
        (
            "talita/flow.md",
            "### W15 Next round",
            "### W16 Pass and commit",
            vec![
                "writes `review-brief2.md`, the external round `r` = 2's brief",
                "the `REPORT` of the last builder job, `report1.md`",
                "then the full prompt again (W11)",
                "round `r+1`",
            ],
        ),
    ] {
        let path = docs.join(file);
        let body =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let part = section(&body, from, to);
        let flat = part.split_whitespace().collect::<Vec<_>>().join(" ");
        for needle in expected {
            assert!(
                flat.contains(needle),
                "{file}: {needle} is missing from {from}:\n{part}"
            );
        }
        for gone in [
            "brief<n>.md",
            "report<n>.md",
            "review<n>.md",
            "round<n>.json",
            "round `n+1`",
        ] {
            assert!(
                !flat.contains(gone),
                "{file}: {from} still carries {gone}:\n{part}"
            );
        }
    }
}

#[test]
fn orchestrator_resume_ends_an_earlier_builders_job_on_the_task_status() {
    // D1: § Resume waited on a REPORT from a builder of an earlier run, which
    // this run never briefed, so the wait never ended. The job ends when the
    // task leaves `executing`; a builder listed idle or gone while the task is
    // still executing is prompted once with a brief of its own, under the next
    // job number `k`; and the takeover happens only while the task is still
    // executing.
    let (_scratch, home) = fresh_home("resume-status");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let resume = section(&text, "### Resume", "### Brief");
    let flat = resume.split_whitespace().collect::<Vec<_>>().join(" ");

    for expected in [
        // Working: the status ends the job, not a REPORT.
        r#"listed `working`: it holds the job. Poll `hugo mux agent get "<claim.by>"` and `talita task show <TSK>`"#,
        "the task leaving `executing` ends the job",
        "`code-review`: go on at Review",
        "No REPORT is waited on: this run never briefed it",
        // Idle or gone while the task is still executing: one prompt, with a
        // brief and a REPORT of its own.
        "listed `idle` or `gone` while the task is still `executing`: dead. Prompt it once, as § Build prompts, with a fresh `brief<k>.md` — the next job number `k` — naming its own `REPORT=<round>/<TSK>/report<k>.md`",
        "Still `idle` or `gone` with the task still `executing`",
        // The takeover is gated on the status, not on the wait.
        "Take over only while `talita task show <TSK>` still reads `executing`",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{resume}");
    }
    assert!(
        !flat.contains("until its REPORT exists"),
        "§ Resume still waits on a REPORT this run never briefed:\n{resume}"
    );

    // The two docs say the same in their own shapes.
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs");
    for (file, from, to, expected) in [
        (
            "hugo/orchestrator.md",
            "### Resume — orchestrator",
            "### S3 Brief",
            vec![
                r#"listed `working`: it holds the job; poll `hugo mux agent get "<claim.by>"` and `talita task show TSK07`"#,
                "the task leaving `executing` ends the job",
                "`code-review`: go on at S5",
                "No REPORT is waited on: this run never briefed it.",
                "listed `idle` or `gone` while the task is still `executing`: dead. Prompt it once, as S4 prompts, with a fresh `brief<k>.md` — the next job number `k` — naming its own `REPORT=<round>/TSK07/report<k>.md`",
                "Take over only while `talita task show TSK07` still reads `executing`",
            ],
        ),
        (
            "talita/flow.md",
            "### W21 Takeover",
            "### W22",
            vec![
                r#"listed `working`: it holds the job; poll `hugo mux agent get "<claim.by>"` and `talita task show TSK04`"#,
                "the task leaving `executing` ends the job",
                "`code-review`: go on at W11",
                "No REPORT is waited on: this run never briefed it.",
                "listed `idle` or `gone` while the task is still `executing`: dead. Prompt it once, as W7 prompts, with a fresh `brief<k>.md` — the next job number `k` — naming its own `REPORT=<round>/TSK04/report<k>.md`",
                "Take over only while `talita task show TSK04` still reads `executing`",
            ],
        ),
    ] {
        let path = docs.join(file);
        let body =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let part = section(&body, from, to);
        let flat = part.split_whitespace().collect::<Vec<_>>().join(" ");
        for needle in expected {
            assert!(
                flat.contains(needle),
                "{file}: {needle} is missing from {from}:\n{part}"
            );
        }
        assert!(
            !flat.contains("until its REPORT exists"),
            "{file}: {from} still waits on a REPORT this run never briefed:\n{part}"
        );
    }
}

#[test]
fn orchestrator_resume_blocked_reaches_run_stop_without_crew_stall() {
    // D2: § Resume's blocked branch called `talita crew stall` on a builder of
    // an earlier run, which `run start`'s record holds no row for: talita refuses
    // it `crew.unknown` and the branch stops before the run is stopped. The
    // branch goes straight to `run stop --why` and the human.
    let (_scratch, home) = fresh_home("resume-blocked");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let resume = section(&text, "### Resume", "### Brief");
    let blocked = section(resume, "listed `blocked`", "A crew with no builder")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    for expected in [
        r#"`talita run stop --why "<agent> blocked"`"#,
        "ask the human",
        "never answer the prompt",
        "no row in the record `run start` wrote",
        "refused `crew.unknown`",
    ] {
        assert!(
            blocked.contains(expected),
            "§ Resume's blocked branch lacks {expected}:\n{blocked}"
        );
    }
    assert!(
        !blocked.contains("crew stall"),
        "§ Resume's blocked branch still stalls an earlier run's builder:\n{blocked}"
    );

    // The two docs say the same in their own shapes.
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs");
    for (file, from, to, stop) in [
        (
            "hugo/orchestrator.md",
            "### Resume — orchestrator",
            "### S3 Brief",
            r#"`talita run stop --why "<agent> blocked"`"#,
        ),
        (
            "talita/flow.md",
            "### W21 Takeover",
            "### W22",
            r#"`talita run stop --why "<b> blocked"`"#,
        ),
    ] {
        let path = docs.join(file);
        let body =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let part = section(&body, from, to);
        let flat = part.split_whitespace().collect::<Vec<_>>().join(" ");
        let blocked = flat
            .split("listed `blocked`")
            .nth(1)
            .and_then(|rest| rest.split("A crew with no builder").next())
            .unwrap_or_else(|| panic!("{file}: no blocked branch in {from}:\n{part}"));
        assert!(blocked.contains(stop), "{file}: no {stop}:\n{blocked}");
        assert!(
            blocked.contains("crew.unknown"),
            "{file}: the blocked branch does not name the refusal:\n{blocked}"
        );
        assert!(
            !blocked.contains("crew stall"),
            "{file}: the blocked branch still stalls an earlier run's builder:\n{blocked}"
        );
    }
}

#[test]
fn orchestrator_stopped_short_takeover_takes_the_next_job_number() {
    // D3: the stopped-short row sent the takeover builder to "the next suffix",
    // a herdr name collision rule, so the takeover reused the job number `k` and
    // overwrote the stopped builder's brief and report. The takeover takes the
    // next job number `k` (§ Names), as every other takeover does.
    let (_scratch, home) = fresh_home("stopped-short-k");
    let text = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let wrong = section(
        &text,
        "**Builder REPORTs while still executing**",
        "- **Reviewer gone before",
    )
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ");

    assert!(
        wrong.contains("take over with a new builder: the next job number `k` (§ Names)"),
        "§ When it goes wrong does not name the next job number:\n{wrong}"
    );
    assert!(
        !wrong.contains("the next suffix"),
        "§ When it goes wrong still sends the takeover to the next suffix:\n{wrong}"
    );

    // docs/hugo/orchestrator.md's table says the same in its own shape.
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs")
        .join("hugo")
        .join("orchestrator.md");
    let body =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let row = section(
        &body,
        "builder REPORTs while still executing",
        "| reviewer refused a call",
    )
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ");
    assert!(
        row.contains("take over with a new builder (the next job number `k`;"),
        "the table does not name the next job number:\n{row}"
    );
    assert!(
        !row.contains("next suffix"),
        "the table still sends the takeover to the next suffix:\n{row}"
    );
}

#[test]
fn the_builder_and_reviewer_forbid_resetting_the_shared_clone() {
    // ITM44: during TSK115's review a `git stash` in the shared clone took the
    // build's diff and the run's records (`coding-crew/`) out of the tree for
    // 2.5 minutes, and hugo and talita read the task as approved and the run as
    // stopped until the pop. Both skills forbid the commands in their own work
    // in the clone, and say what the clone holds.
    for role in ["builder", "reviewer"] {
        let flat = skill_text(role)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        for command in [
            "`git stash`",
            "`git checkout -- <path>`",
            "`git restore`",
            "`git reset`",
            "`git clean`",
        ] {
            assert!(
                flat.contains(command),
                "{role} does not forbid {command}:\n{flat}"
            );
        }
        for expected in [
            "the run's records (`coding-crew/`)",
            "the build's uncommitted diff",
        ] {
            assert!(
                flat.contains(expected),
                "{role} does not give the reason: {expected} is missing:\n{flat}"
            );
        }
    }
}

#[test]
fn the_reviewer_checks_a_test_against_head_in_a_throwaway_worktree() {
    // ITM44: reviewer.md asks the reviewer to check the tests added would fail
    // without the change and named no safe way to do it. The safe way is a
    // throwaway worktree at HEAD, outside the clone, holding only the new or
    // changed tests, removed when the check is done.
    let text = skill_text("reviewer");
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "git worktree add <tmp> HEAD",
        "outside the clone",
        "only the new or changed tests",
        "git worktree remove <tmp>",
    ] {
        assert!(flat.contains(expected), "{expected} is missing:\n{flat}");
    }
    let add = flat.find("git worktree add <tmp> HEAD").expect("the add");
    let remove = flat.find("git worktree remove <tmp>").expect("the remove");
    assert!(add < remove, "the worktree is removed before it is added");
}

#[test]
fn orchestrator_last_round_branch_names_filed_without_a_verdict_verb() {
    // TSK147: a round's verdict is always set on file, so "no verdict" named
    // the wrong state. The branch is the reviewer's missing verdict verb, and
    // it holds in the 3-agent crew, where a reviewer can be gone; the skill and
    // both docs say so.
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs");
    let files = [
        ("the orchestrator skill", skill_text("orchestrator")),
        (
            "docs/hugo/orchestrator.md",
            fs::read_to_string(docs.join("hugo/orchestrator.md")).expect("hugo's orchestrator"),
        ),
        (
            "docs/talita/flow.md",
            fs::read_to_string(docs.join("talita/flow.md")).expect("talita's flow"),
        ),
    ];
    for (name, text) in files {
        let flat = text
            .replace('`', "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            flat.contains(
                "in the 3-agent crew, a filed external round without a verdict verb is the Reviewer-gone-after-round-file row"
            ),
            "{name} does not name the verdict verb and the 3-agent crew:\n{flat}"
        );
        assert!(
            !flat.contains("an external round with no verdict"),
            "{name} still says a round has no verdict:\n{flat}"
        );
        assert!(
            !flat.contains("An external round filed with no verdict"),
            "{name} still says a filed round has no verdict:\n{flat}"
        );
    }
    let skill = skill_text("orchestrator");
    let flat = skill.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains(
            "When it holds and the reviewer gave no transition (in the 3-agent crew it reports back or is gone; see the wait below)"
        ),
        "the last-round settle does not name its 3-agent scope:\n{flat}"
    );
}

#[test]
fn later_rounds_review_the_fixes() {
    // TSK176, ADR 0025 amended 2026-12-14: round 1 is the full review; from
    // round 2 the focus is `fixes` — the diff since the last external round and
    // its regressions. The rotation is retired, and a new low or medium defect
    // outside the fixes diff is an observation in the notes, not a finding.
    let (_scratch, home) = fresh_home("later-rounds-fixes");
    let orchestrator = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let flat = orchestrator
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "Focus: round 1 is `spec-compliance`, the full review of the whole change; from round 2 the brief names `FOCUS=fixes` and the diff since the last external round",
        "A new low or medium defect outside that diff is recorded in the round's `notes` as an observation, not as a finding, in this shape: `observation (low|medium): where; defect; scenario; fix`.",
        "A new high defect is filed as a finding wherever it is, and escalated as before.",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing:\n{orchestrator}"
        );
    }

    let reviewer = stdout_of(&run(Some(&home), &["--skill", "reviewer"]));
    let flat = reviewer.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "Round 1 is the full review with the `spec-compliance` focus: read the whole change through both CODE and SPEC, every criterion, the tests and the gate",
        "From round 2 the focus is `fixes`: read the diff since the last external round — the remediation the previous round asked for — and the regressions it caused",
        "The verdict rests on that fixes diff alone: `ok` when the fixes and their regressions are sound, `changes-needed` when they are not.",
        "A new low or medium defect outside the fixes diff is not a finding: record it in the round's `notes` as an observation, in this shape: `observation (low|medium): where; defect; scenario; fix`.",
        "A new high defect is filed as a finding wherever it is, and escalated as before.",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing:\n{reviewer}"
        );
    }

    let builder = stdout_of(&run(Some(&home), &["--skill", "builder"]));
    let flat = builder.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains(
            "A round's focus is one of `spec-compliance`, `fixes`, `edge-cases`, `security`, `empirical`, `design`: round 1 is `spec-compliance`, and from round 2 it is `fixes`, the diff since the last external round and its regressions."
        ),
        "the builder's focus list is missing `fixes`:\n{builder}"
    );

    for (name, text) in [
        ("orchestrator", orchestrator),
        ("reviewer", reviewer),
        ("builder", builder),
    ] {
        for retired in [
            "first unused",
            "rotates through the five",
            "Pick the focus the previous round did not",
        ] {
            assert!(
                !text.contains(retired),
                "{name} still carries the retired rotation, {retired}:\n{text}"
            );
        }
    }
}

#[test]
fn later_rounds_read_the_fixes_diff_the_brief_names() {
    // TSK176 FIND-01: the task's code stays uncommitted in the shared clone
    // until § Pass and commit, so `git diff` and `git status` return the whole
    // change from HEAD on every round. The orchestrator snapshots the tree at
    // each external round and writes the diff against the previous round's
    // snapshot into the round folder; the brief names it at FIXES, and the
    // reviewer reads that file for a `fixes` round while round 1 keeps
    // `git diff` and `git status`.
    let (_scratch, home) = fresh_home("fixes-diff");
    let orchestrator = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let flat = orchestrator
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "`FIXES=<round>/<TSK>/fixes<r>.diff`, the fixes diff the round reads",
        "Before its brief, each external round `r` snapshots the tree into `$(git rev-parse --git-dir)/crew-baselines/<TSK>.tree<r>`, beside the task's baseline in the git dir rather than in the round folder, so a later run reads it back",
        "From round 2 the round's tree is diffed against the previous round's snapshot (`<TSK>.tree<r-1>`) into `<round>/<TSK>/fixes<r>.diff`, the fixes diff the brief names at `FIXES`.",
        "The task's code stays uncommitted in the shared clone until § Pass and commit, so `git diff` there returns the whole change from HEAD at every round; the snapshot diff is the fixes diff a later round reads.",
        "GIT_INDEX_FILE=\"$IDX\" git read-tree HEAD",
        "GIT_INDEX_FILE=\"$IDX\" git add -A",
        "GIT_INDEX_FILE=\"$IDX\" git write-tree",
        "git diff --binary \"$PREV\" \"$TREE\" > <round>/<TSK>/fixes$r.diff",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing:\n{orchestrator}"
        );
    }

    let reviewer = stdout_of(&run(Some(&home), &["--skill", "reviewer"]));
    let flat = reviewer.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "and from round 2 the fixes diff `FIXES`",
        "Round 1 is the full review with the `spec-compliance` focus: read the whole change through both CODE and SPEC, every criterion, the tests and the gate, using `git diff` and `git status` for new files",
        "That diff is the one the brief names at `FIXES=<round>/<TSK>/fixes<r>.diff`; read it, not `git diff` or `git status`",
        "round 1 keeps `git diff` and `git status` for the whole change",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing:\n{reviewer}"
        );
    }

    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs");
    let path = docs.join("hugo/orchestrator.md");
    let body =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let s3 = section(&body, "### S3 Brief", "### S4 Build");
    let flat = s3.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "`FIXES=<round>/TSK04/fixes<r>.diff`, the fixes diff the round reads",
        "`$(git rev-parse --git-dir)/crew-baselines/TSK04.tree<r>`",
        "`<round>/TSK04/fixes<r>.diff`, the fixes diff the brief names at `FIXES`",
        "the shared clone stays uncommitted until S7, so `git diff` there returns the whole change from HEAD at every round",
    ] {
        assert!(flat.contains(expected), "S3 is missing {expected}:\n{s3}");
    }
    let s5 = section(&body, "### S5 Review", "### S6 Fix");
    let flat = s5.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains(
            "a `fixes` round reads the fixes diff the brief names at `FIXES`, not `git diff` or `git status`, which return the whole uncommitted change from HEAD"
        ),
        "S5 does not name the fixes diff the reviewer reads:\n{s5}"
    );

    let path = docs.join("skills/task-review.md");
    let body =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let flat = body.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "the reviewer reads the fixes diff the brief names at `FIXES` (`<round>/<TSK>/fixes<r>.diff`)",
        "A `fixes` round does not use `git diff` or `git status` for that diff: the shared clone stays uncommitted until the pass, so they return the whole change from HEAD.",
    ] {
        assert!(
            flat.contains(expected),
            "task-review.md is missing {expected}:\n{body}"
        );
    }
}

#[test]
fn fixes_diff_snapshot_lives_in_the_git_dir_and_fails_when_missing() {
    // TSK176 FIND-02/FIND-03: the round's tree id lives beside the task's
    // baseline in the git dir, not in the scratch round folder, so a later run
    // reads it back. The snippet assigns `r`, names a missing previous
    // snapshot as a stop for the human, and fails loudly when the fixes diff
    // is missing.
    let (_scratch, home) = fresh_home("fixes-snapshot");
    let orchestrator = stdout_of(&run(Some(&home), &["--skill", "orchestrator"]));
    let flat = orchestrator
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "the round's tree snapshot in `$(git rev-parse --git-dir)/crew-baselines/<TSK>.tree<r>`",
        "Before its brief, each external round `r` snapshots the tree into `$(git rev-parse --git-dir)/crew-baselines/<TSK>.tree<r>`, beside the task's baseline in the git dir rather than in the round folder, so a later run reads it back",
        "From round 2 the round's tree is diffed against the previous round's snapshot (`<TSK>.tree<r-1>`) into `<round>/<TSK>/fixes<r>.diff`, the fixes diff the brief names at `FIXES`.",
        "If the previous round's snapshot is missing even there — a fresh clone, whose git dir holds no baseline either — stop the run for the human (`talita run stop --why \"<TSK>'s tree snapshot for round <r-1> is missing\"`) and name it in the report; never brief a fixes round without its fixes diff.",
        "r=<r> # external review round, from talita round show <TSK>",
        "BASE=\"$(git rev-parse --git-dir)/crew-baselines\"",
        "printf '%s\\n' \"$TREE\" > \"$BASE/<TSK>.tree$r\" || { echo \"tree snapshot write failed\"; exit 1; }",
        "if [ \"$r\" -gt 1 ]; then",
        "PREV=$(cat \"$BASE/<TSK>.tree$((r-1))\") || { echo \"tree snapshot for round $((r-1)) is missing\"; exit 1; }",
        "git diff --binary \"$PREV\" \"$TREE\" > <round>/<TSK>/fixes$r.diff || { echo \"fixes diff failed\"; exit 1; }",
        "[ -s <round>/<TSK>/fixes$r.diff ] || { echo \"no fixes diff\"; exit 1; }",
    ] {
        assert!(
            flat.contains(expected),
            "{expected} is missing:\n{orchestrator}"
        );
    }

    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs");
    let path = docs.join("hugo/orchestrator.md");
    let body =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let s3 = section(&body, "### S3 Brief", "### S4 Build");
    let flat = s3.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        "`$(git rev-parse --git-dir)/crew-baselines/TSK04.tree<r>`",
        "`<round>/TSK04/fixes<r>.diff`, the fixes diff the brief names at `FIXES`",
        "(`TSK04.tree<r-1>`)",
        "If the previous round's snapshot is missing even there — a fresh clone holds no baseline either — stop the run for the human (`talita run stop --why \"TSK04's tree snapshot for round <r-1> is missing\"`) and name it in the report; never brief a fixes round without its fixes diff.",
    ] {
        assert!(flat.contains(expected), "S3 is missing {expected}:\n{s3}");
    }

    let snippet = orchestrator
        .split("```sh\n")
        .skip(1)
        .filter_map(|rest| rest.split("\n```").next())
        .find(|block| block.contains("r=<r>"))
        .expect("the tree snapshot snippet");

    let scratch = tempfile::tempdir().expect("a scratch repo");
    let repo = scratch.path().join("repo");
    fs::create_dir(&repo).expect("the repo folder");
    let round_one = scratch.path().join("round-one");
    let round_two = scratch.path().join("round-two");
    fs::create_dir_all(round_one.join("TSK04")).expect("the first round folder");
    fs::create_dir_all(round_two.join("TSK04")).expect("the second round folder");

    let git = |args: &[&str]| -> String {
        let output = Command::new("git")
            .current_dir(&repo)
            .args(args)
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("git prints UTF-8")
    };
    git(&["init", "-q"]);
    fs::write(repo.join("base.txt"), "base\n").expect("the base file");
    git(&["add", "base.txt"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-q",
        "-m",
        "base",
    ]);

    let run_snapshot = |r: &str, round_root: &Path| {
        let script = snippet
            .replace(
                "<round>",
                round_root.to_str().expect("the round path is UTF-8"),
            )
            .replace("<TSK>", "TSK04")
            .replace("<r>", r);
        let path = scratch.path().join(format!("snapshot-{r}.sh"));
        fs::write(&path, script).expect("the snapshot script");
        Command::new("bash")
            .arg(&path)
            .current_dir(&repo)
            .output()
            .expect("bash runs")
    };

    let output = run_snapshot("1", &round_one);
    assert!(
        output.status.success(),
        "round 1 snapshot failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let tree_file = repo.join(".git/crew-baselines/TSK04.tree1");
    let tree1 = fs::read_to_string(&tree_file).expect("the tree id in the git dir");
    assert!(
        !tree1.trim().is_empty() && tree1.trim().chars().all(|c| c.is_ascii_hexdigit()),
        "not a tree id: {tree1:?}"
    );
    assert!(
        !round_one.join("TSK04/tree1").exists(),
        "the tree snapshot was written in the scratch round folder"
    );

    fs::write(repo.join("base.txt"), "base\nfix\n").expect("the fix");
    fs::write(repo.join("new.txt"), "new\n").expect("an untracked file");
    let output = run_snapshot("2", &round_two);
    assert!(
        output.status.success(),
        "round 2 snapshot failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(repo.join(".git/crew-baselines/TSK04.tree2").exists());
    let fixes = fs::read_to_string(round_two.join("TSK04/fixes2.diff")).expect("the fixes diff");
    assert!(
        fixes.contains("base.txt") && fixes.contains("new.txt"),
        "the fixes diff does not hold the round's change:\n{fixes}"
    );

    let output = run_snapshot("3", &round_two);
    assert!(
        !output.status.success(),
        "an empty fixes diff exited 0: {:?}",
        output.status
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("no fixes diff"),
        "an empty fixes diff was not named: {}",
        String::from_utf8_lossy(&output.stdout)
    );

    fs::remove_file(repo.join(".git/crew-baselines/TSK04.tree3")).expect("remove the snapshot");
    let output = run_snapshot("4", &round_two);
    assert!(
        !output.status.success(),
        "a missing previous snapshot exited 0: {:?}",
        output.status
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("tree snapshot for round 3 is missing"),
        "a missing snapshot was not named: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}
