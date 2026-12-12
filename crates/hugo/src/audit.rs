//! The audit mode of the main pane: the runs the journal names, each expanding
//! to the agents that wrote for it, and the key that opens an agent's session
//! again.
//!
//! The runs are talita's (`journal show`): hugo reads the runtime and talita,
//! never the work folder. A session's entry is the task's (`task show`), as
//! ADR 0021 records it, and the resume command is the harness table's, so a
//! harness added later resumes with no change here.
//!
//! The read is the window's to place beside it, so no key waits on talita; a
//! task's record is kept once it is read, so a refresh asks for the journal
//! alone.

use std::collections::HashMap;
use std::path::Path;

use coding_crew_core::actor::{AGENT_NAME_MAX, Role, run_tag};
use coding_crew_core::harness;
use coding_crew_core::task::SessionEntry;
use serde_json::Value;

use crate::launch::ResumeRequest;
use crate::tasks;

/// The call the runs are read with, as the pane names it when it fails.
pub const JOURNAL_CALL: &str = "talita journal show";

/// The call a session's entry is confirmed with, as the note names it when it
/// fails.
pub const TASK_CALL: &str = "talita task show";

/// The prefix of a resumed session's tab label, so a human tells the tab from
/// the agent's first one.
pub const RESUME_PREFIX: &str = "resume-";

/// One agent of a run: a session that wrote for it, with the session's harness
/// and its own id, so its transcript can be opened again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// The talita session, the key of the task's sessions map.
    pub session: String,
    /// The role the session acted in, as the journal names it.
    pub role: String,
    /// The task the session wrote for.
    pub task: String,
    /// The harness that ran it, as the session's entries name it.
    pub harness: String,
    /// The model that ran it.
    pub model: String,
    /// The harness's own session id: what its resume command takes.
    pub native: String,
}

/// One run: its tag, the instant it first and last wrote, and its agents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub tag: String,
    /// The first and last instants its agents wrote, RFC 3339.
    pub first: String,
    pub last: String,
    pub agents: Vec<Agent>,
}

/// The runs the journal names, newest first: one per run tag, each with the
/// sessions that carry a harness session id. A session with no native id has
/// nothing to resume, and is no agent of the audit.
///
/// The run tag is the naming rule's (`<tag>-b-<tsk>-<k>`, `<tag>-r`): a
/// builder's or a reviewer's actor carries it. The orchestrator's actor does
/// not, so its run is the tag of its own session, which is the same tag hugo
/// mints for the run. An act written under the orchestrator's identity keeps
/// no tag either: `unnamed` names the run the task's record gives it (see
/// [`read`]).
pub fn runs(journal: &Value, unnamed: &HashMap<String, String>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for event in journal["events"].as_array().into_iter().flatten() {
        let Some(session) = event["session"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(agent) = agent_of(event, session) else {
            continue;
        };
        let tag = unnamed
            .get(session)
            .cloned()
            .unwrap_or_else(|| run_of(actor_of(session).unwrap_or_default(), session));
        let at = event["at"].as_str().unwrap_or_default();
        match runs.iter_mut().find(|run| run.tag == tag) {
            Some(run) => run.take(agent, at),
            None => {
                let mut run = Run {
                    tag,
                    first: at.to_string(),
                    last: at.to_string(),
                    agents: Vec::new(),
                };
                run.take(agent, at);
                runs.push(run);
            }
        }
    }
    // The newest run leads. An instant that does not parse sorts oldest, so a
    // journal with a bad stamp is still drawn.
    runs.sort_by(|one, other| {
        let at = |run: &Run| coding_crew_core::parse_rfc3339(&run.last).unwrap_or(i64::MIN);
        at(other)
            .cmp(&at(one))
            .then_with(|| one.tag.cmp(&other.tag))
    });
    for run in &mut runs {
        run.agents.sort_by(|one, other| {
            role_rank(&one.role)
                .cmp(&role_rank(&other.role))
                .then_with(|| one.task.cmp(&other.task))
                .then_with(|| one.session.cmp(&other.session))
        });
    }
    runs
}

impl Run {
    /// Take an agent of the run, or the fields a later event fills in. A
    /// session writes many events: it is one agent, with the first name it
    /// gave each part.
    fn take(&mut self, agent: Agent, at: &str) {
        if at < self.first.as_str() {
            self.first = at.to_string();
        }
        if at > self.last.as_str() {
            self.last = at.to_string();
        }
        match self
            .agents
            .iter_mut()
            .find(|held| held.session == agent.session)
        {
            Some(held) => {
                fill(&mut held.harness, &agent.harness);
                fill(&mut held.model, &agent.model);
                fill(&mut held.native, &agent.native);
                fill(&mut held.role, &agent.role);
                fill(&mut held.task, &agent.task);
            }
            None => self.agents.push(agent),
        }
    }
}

/// Keep `value` when the field is empty: an event that names less than another
/// of the same session does not erase what the run already knows.
fn fill(field: &mut String, value: &str) {
    if field.is_empty() {
        *field = value.to_string();
    }
}

/// Agent `session` as `event` names it, when it carries a harness's own id and
/// names a task. A batch event names no task: it is no agent of the audit.
fn agent_of(event: &Value, session: &str) -> Option<Agent> {
    let native = event["native"].as_str().unwrap_or_default();
    let task = event["task"].as_str().unwrap_or_default();
    if native.is_empty() || task.is_empty() {
        return None;
    }
    Some(Agent {
        session: session.to_string(),
        role: event["by"].as_str().unwrap_or_default().to_string(),
        task: task.to_string(),
        harness: event["harness"].as_str().unwrap_or_default().to_string(),
        model: event["model"].as_str().unwrap_or_default().to_string(),
        native: native.to_string(),
    })
}

/// The actor a session was minted for: its id is `ses-<role>-<actor>-<12>`, so
/// the actor is what sits between the role word and the session's random tail —
/// the last hyphen-separated part.
fn actor_of(session: &str) -> Option<&str> {
    let rest = session.strip_prefix("ses-")?;
    let rest = rest.split_once('-')?.1;
    let (actor, tail) = rest.rsplit_once('-')?;
    (!actor.is_empty() && !tail.is_empty()).then_some(actor)
}

/// The run a session belongs to: its actor's run tag, or the session's own
/// tag when the actor keeps none. The orchestrator's own session keeps none,
/// and its own tag is the run.
fn run_of(actor: &str, session: &str) -> String {
    tag_of(actor).map_or_else(|| run_tag(session), str::to_string)
}

/// The run tag an actor's name carries: `<tag>-b-<tsk>-<k>` or `<tag>-r`. The
/// orchestrator's actor (`orchestrator`) and an act written before the rule
/// carry none.
fn tag_of(actor: &str) -> Option<&str> {
    let mut parts = actor.split('-');
    let first = parts.next().unwrap_or_default();
    let name = parts.next();
    (is_tag(first) && matches!(name, Some("b" | "r"))).then_some(first)
}

/// Whether `word` is a run tag: six lowercase letters or digits, a letter
/// first, as [`run_tag`] forms one.
fn is_tag(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && word.len() == 6
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// The agents' order: the orchestrator first, then the builder and the
/// reviewer, then a role the flow does not know.
fn role_rank(role: &str) -> u8 {
    match role {
        "orchestrator" => 0,
        "builder" | "runner" => 1,
        "reviewer" => 2,
        _ => 3,
    }
}

/// The runs talita's journal names, newest first. A refusal is talita's words.
///
/// The task records the tagless acts are placed by are read once and kept in
/// `records`, so a refresh asks talita for the journal alone.
pub fn read(program: &str, root: &Path, records: &mut Records) -> Result<Vec<Run>, String> {
    let journal = tasks::ask(program, root, &["journal", "show"])
        .map_err(|error| format!("{JOURNAL_CALL}: {error}"))?;
    Ok(runs(
        &journal,
        &unnamed_runs(program, root, &journal, records),
    ))
}

/// What the audit's read answers: the runs talita's journal named, and the
/// task records they were placed by, kept for the next read.
pub struct Answer {
    /// The runs, or talita's refusal.
    pub runs: Result<Vec<Run>, String>,
    /// The task records the runs were placed by.
    pub records: Records,
}

impl Answer {
    /// The answer of a read that stopped.
    pub fn stopped() -> Self {
        Self {
            runs: Err("the runs' reader stopped".to_string()),
            records: Records::default(),
        }
    }
}

/// The task records the tagless acts are placed by, kept once they are read:
/// a refresh asks talita for the journal alone.
///
/// A task talita cannot answer is not kept: it is asked again at the next
/// refresh, so a record that comes later is read.
#[derive(Default)]
pub struct Records {
    entries: HashMap<String, Vec<(String, SessionEntry)>>,
}

impl Records {
    /// The sessions a task records, read once and kept: a refresh does not
    /// ask talita again for a task it has read.
    pub fn sessions(
        &mut self,
        program: &str,
        root: &Path,
        task: &str,
    ) -> Option<&[(String, SessionEntry)]> {
        if !self.entries.contains_key(task) {
            let sessions = recorded_sessions(program, root, task)?;
            self.entries.insert(task.to_string(), sessions);
        }
        self.entries.get(task).map(|sessions| sessions.as_slice())
    }
}

/// The runs the journal does not name, keyed by session: an act the
/// orchestrator writes under its own identity carries no tag in its actor, so
/// the task's record names the run it acted for (ADR 0021). The record's
/// orchestrator session, or a builder's or reviewer's actor, carries the run
/// tag; the act joins the latest such run that began before it. A task talita
/// cannot answer leaves its acts unnamed, and they keep their own tags.
fn unnamed_runs(
    program: &str,
    root: &Path,
    journal: &Value,
    records: &mut Records,
) -> HashMap<String, String> {
    // The instant each session first wrote, and the first task each tagless
    // act wrote. Both come from the journal, oldest event first.
    let mut first: HashMap<&str, &str> = HashMap::new();
    let mut acts: HashMap<&str, Vec<&str>> = HashMap::new();
    for event in journal["events"].as_array().into_iter().flatten() {
        let Some(session) = event["session"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        first
            .entry(session)
            .or_insert_with(|| event["at"].as_str().unwrap_or_default());
        if agent_of(event, session).is_none() || !is_act(event) {
            continue;
        }
        let actor = actor_of(session).unwrap_or_default();
        if tag_of(actor).is_some() {
            continue;
        }
        let task = event["task"].as_str().unwrap_or_default();
        if task.is_empty() {
            continue;
        }
        let sessions = acts.entry(task).or_default();
        if !sessions.contains(&session) {
            sessions.push(session);
        }
    }
    let mut unnamed = HashMap::new();
    for (task, sessions) in acts {
        let Some(entries) = records.sessions(program, root, task) else {
            continue;
        };
        for session in sessions {
            if let Some(tag) = recorded_run(entries, session, &first) {
                unnamed.insert(session.to_string(), tag);
            }
        }
    }
    unnamed
}

/// Whether `event` is an act a crew role writes: a builder's (`runner`, before
/// the rename) or a reviewer's. The orchestrator's own events are not acts.
fn is_act(event: &Value) -> bool {
    matches!(
        event["by"].as_str(),
        Some("builder" | "runner" | "reviewer")
    )
}

/// The sessions a task records, as talita answers `task show` (ADR 0021), or
/// none when the task cannot be read.
fn recorded_sessions(
    program: &str,
    root: &Path,
    task: &str,
) -> Option<Vec<(String, SessionEntry)>> {
    let data = tasks::ask(program, root, &["task", "show", task]).ok()?;
    let sessions = data["task"]["sessions"].as_object()?;
    Some(
        sessions
            .iter()
            .filter_map(|(session, entry)| {
                serde_json::from_value(entry.clone())
                    .ok()
                    .map(|entry| (session.clone(), entry))
            })
            .collect(),
    )
}

/// The run a session's task record names for it. A candidate is the
/// orchestrator's own session, whose last six characters are the run tag, or a
/// builder's or reviewer's actor, which carries it. The act itself is no
/// candidate. The latest run that began before the act wins; a record whose
/// runs all began after it — a clock that is not this journal's — takes the
/// earliest, so the act still joins a run the record names.
fn recorded_run(
    entries: &[(String, SessionEntry)],
    session: &str,
    first: &HashMap<&str, &str>,
) -> Option<String> {
    let act = first.get(session).copied().unwrap_or_default();
    let mut candidates: Vec<(&str, String)> = entries
        .iter()
        .filter(|(held, _)| held != session)
        .filter_map(|(held, entry)| {
            let tag = if entry.role == Role::Orchestrator {
                Some(run_tag(held))
            } else {
                tag_of(&entry.actor).map(str::to_string)
            }?;
            Some((first.get(held.as_str()).copied().unwrap_or_default(), tag))
        })
        .collect();
    candidates.sort_by(|one, other| one.0.cmp(other.0).then_with(|| one.1.cmp(&other.1)));
    candidates
        .iter()
        .rfind(|(at, _)| !at.is_empty() && !act.is_empty() && *at <= act)
        .or_else(|| candidates.iter().find(|(at, _)| !at.is_empty()))
        .map(|(_, tag)| tag.clone())
}

/// The tab a session is resumed in: the task's record of the session is read
/// first, so only a session the task names is opened, and the harness's resume
/// command is the table's.
pub fn resume(program: &str, root: &Path, agent: &Agent) -> Result<ResumeRequest, String> {
    let entry = recorded(program, root, &agent.task, &agent.session)?;
    if entry.native.is_empty() {
        return Err(format!(
            "{} records no session id for {}: it cannot be resumed",
            agent.task, agent.session
        ));
    }
    if entry.harness.is_empty() {
        return Err(format!(
            "{} records no harness for {}: it cannot be resumed",
            agent.task, agent.session
        ));
    }
    let harness = harness::find(&entry.harness)
        .ok_or_else(|| format!("{} is not a harness", entry.harness))?;
    let args = harness.resume_args(&entry.native).ok_or_else(|| {
        format!(
            "{} has no resume command: {} cannot be opened",
            harness.name, agent.session
        )
    })?;
    Ok(ResumeRequest {
        label: label_of(&entry.actor),
        kind: harness.herdr_kind.to_string(),
        args,
        project: root.to_path_buf(),
    })
}

/// The session's entry on its task, as the task records it (ADR 0021).
fn recorded(program: &str, root: &Path, task: &str, session: &str) -> Result<SessionEntry, String> {
    let data = tasks::ask(program, root, &["task", "show", task])
        .map_err(|error| format!("{TASK_CALL} {task}: {error}"))?;
    let entry = data["task"]["sessions"]
        .get(session)
        .cloned()
        .ok_or_else(|| format!("{task} records no session {session}"))?;
    serde_json::from_value(entry)
        .map_err(|_| format!("{task} records no readable session {session}"))
}

/// The label a resumed session's tab and agent take: `resume-<actor>`, in the
/// characters both muxes take and no longer than the name rule allows.
fn label_of(actor: &str) -> String {
    let raw: String = format!("{RESUME_PREFIX}{actor}")
        .chars()
        .map(|c| match c {
            'A'..='Z' => c.to_ascii_lowercase(),
            'a'..='z' | '0'..='9' | '_' | '-' => c,
            _ => '-',
        })
        .collect();
    raw.chars().take(AGENT_NAME_MAX).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs;

    /// The journal two runs wrote: a run of four agents, led by its
    /// orchestrator and one builder writing twice, and an older run of a lone
    /// reviewer. The planner sessions carry no harness session and are no
    /// agents of the audit.
    const JOURNAL: &str = r#"{"ok":true,"data":{"events":[
      {"at":"2026-12-12T20:29:42Z","kind":"claimed","task":"TSK15","by":"builder",
       "harness":"opencode","model":"opencode-go/deepseek-v4.1-flash",
       "session":"ses-builder-k3f9ds-b-tsk15-0-abcdefghijkl","native":"ses_alpha"},
      {"at":"2026-12-12T20:31:00Z","kind":"started","task":"TSK15","by":"builder",
       "harness":"opencode","model":"opencode-go/deepseek-v4.1-flash",
       "session":"ses-builder-k3f9ds-b-tsk15-0-abcdefghijkl","native":"ses_alpha"},
      {"at":"2026-12-12T20:29:00Z","kind":"claimed","task":"TSK15","by":"orchestrator",
       "harness":"claude","model":"claude-opus-5-5",
       "session":"ses-orchestrator-orchestrator-abc1dek3f9ds","native":"2f0c1111-2222-4333-8444-555566667777"},
      {"at":"2026-12-12T21:02:00Z","kind":"round_filed","task":"TSK15","by":"reviewer",
       "harness":"pi","model":"minimax/MiniMax-M3",
       "session":"ses-reviewer-k3f9ds-r-mnopqrstuvwx","native":"pi-probe-1"},
      {"at":"2026-12-11T09:00:00Z","kind":"claimed","task":"TSK09","by":"reviewer",
       "harness":"claude","model":"claude-opus-5-5",
       "session":"ses-reviewer-m92c1e-r-zyxwvutsrqpo","native":"m92c1e11-2222-4333-8444-555566667777"},
      {"at":"2026-12-10T08:00:00Z","kind":"created","task":"TSK15","by":"planner",
       "session":"ses-planner-planner-xh3lbswrjnk3"},
      {"at":"2026-12-10T08:05:00Z","kind":"approved","task":"TSK15","by":"human"},
      {"at":"2026-12-12T20:30:00Z","kind":"batch_created","task":"","by":"orchestrator",
       "harness":"claude","model":"claude-opus-5-5",
       "session":"ses-orchestrator-orchestrator-zzzzzq","native":"zzzzzq11-2222-4333-8444-555566667777"}
    ]}}"#;

    /// The task's record of the three sessions: the resume command is built
    /// from these entries, one per harness.
    const TASK: &str = r#"{"ok":true,"data":{"task":{"id":"TSK15","sessions":{
      "ses-builder-k3f9ds-b-tsk15-0-abcdefghijkl":{"actor":"k3f9ds-b-tsk15-0","role":"builder",
        "harness":"opencode","model":"opencode-go/deepseek-v4.1-flash","native":"ses_alpha"},
      "ses-orchestrator-orchestrator-abc1dek3f9ds":{"actor":"orchestrator","role":"orchestrator",
        "harness":"claude","model":"claude-opus-5-5","native":"2f0c1111-2222-4333-8444-555566667777"},
      "ses-reviewer-k3f9ds-r-mnopqrstuvwx":{"actor":"k3f9ds-r","role":"reviewer",
        "harness":"pi","model":"minimax/MiniMax-M3","native":"pi-probe-1"}
    }}}}"#;

    fn journal() -> Value {
        // The journal as talita answers it: the envelope's data.
        serde_json::from_str::<Value>(JOURNAL).expect("a journal")["data"].clone()
    }

    fn agent(task: &str, session: &str) -> Agent {
        Agent {
            session: session.to_string(),
            role: "builder".to_string(),
            task: task.to_string(),
            harness: String::new(),
            model: String::new(),
            native: String::new(),
        }
    }

    #[test]
    fn audit_lists_runs_and_agents() {
        let runs = runs(&journal(), &HashMap::new());
        let tags: Vec<&str> = runs.iter().map(|run| run.tag.as_str()).collect();
        assert_eq!(tags, ["k3f9ds", "m92c1e"], "the newest run leads");
        let run = &runs[0];
        assert_eq!(run.first, "2026-12-12T20:29:00Z");
        assert_eq!(run.last, "2026-12-12T21:02:00Z");
        // The orchestrator leads, then the builder that wrote twice (one
        // agent), then the reviewer; every part the journal names is there.
        let rows: Vec<(&str, &str, &str, &str, &str)> = run
            .agents
            .iter()
            .map(|agent| {
                (
                    agent.role.as_str(),
                    agent.task.as_str(),
                    agent.harness.as_str(),
                    agent.model.as_str(),
                    agent.native.as_str(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "orchestrator",
                    "TSK15",
                    "claude",
                    "claude-opus-5-5",
                    "2f0c1111-2222-4333-8444-555566667777"
                ),
                (
                    "builder",
                    "TSK15",
                    "opencode",
                    "opencode-go/deepseek-v4.1-flash",
                    "ses_alpha"
                ),
                (
                    "reviewer",
                    "TSK15",
                    "pi",
                    "minimax/MiniMax-M3",
                    "pi-probe-1"
                ),
            ]
        );
        // A session that named less on one event keeps what the run knows,
        // and a session with no harness id is no agent of the audit.
        assert_eq!(runs[1].agents.len(), 1);
        assert_eq!(runs[1].agents[0].role, "reviewer");
        assert!(
            runs.iter()
                .flat_map(|run| &run.agents)
                .all(|agent| agent.role != "planner")
        );
        // A batch event names no task, so it is no agent of a run, whatever
        // identity wrote it.
        assert_eq!(runs.iter().map(|run| run.agents.len()).sum::<usize>(), 4);
        assert!(runs.iter().all(|run| run.tag != "zzzzzq"));
    }

    #[test]
    fn audit_resume_command_per_harness() {
        // The session's entry on its task is the record, and the harness table
        // builds the command: claude `--resume`, opencode `-s`, pi `--session`.
        let (guard, dir) = crate::fake_talita::folder("audit-resume");
        crate::fake_talita::answer(&dir, "task-show-TSK15", TASK);
        let program = dir.join("talita").display().to_string();
        let root = dir.join("project");
        fs::create_dir_all(&root).expect("the project's folder");
        let expected = [
            (
                "ses-orchestrator-orchestrator-abc1dek3f9ds",
                "orchestrator",
                "claude",
                "--resume",
                "2f0c1111-2222-4333-8444-555566667777",
            ),
            (
                "ses-builder-k3f9ds-b-tsk15-0-abcdefghijkl",
                "k3f9ds-b-tsk15-0",
                "opencode",
                "-s",
                "ses_alpha",
            ),
            (
                "ses-reviewer-k3f9ds-r-mnopqrstuvwx",
                "k3f9ds-r",
                "pi",
                "--session",
                "pi-probe-1",
            ),
        ];
        for (session, actor, kind, flag, native) in expected {
            let launch = resume(&program, &root, &agent("TSK15", session)).expect("a resume");
            assert_eq!(launch.kind, kind, "{session}");
            assert_eq!(launch.args, [flag, native], "{session}");
            assert_eq!(launch.project, root, "{session}");
            // The tab is named for the agent the task records, so it is read
            // in the mux beside the agent's first tab.
            assert_eq!(launch.label, label_of(actor), "{session}");
        }
        // A session the task does not name is not resumed, and empty ids say
        // which part is missing.
        let error = resume(
            &program,
            &root,
            &agent("TSK15", "ses-unknown-k3f9ds-b-tsk15-9-ponmlkjihgfe"),
        )
        .expect_err("an unknown session");
        assert!(error.contains("records no session"), "{error}");
        drop(guard);
    }

    #[test]
    fn an_orchestrators_acting_session_joins_the_run_it_acted_for() {
        // A 2-agent crew's reviewer acts under the orchestrator's identity
        // (`session new --as orchestrator --role reviewer`), whose actor keeps
        // no tag: its own session is no run, so the task's record names the
        // run through the builder the act worked beside.
        let (guard, dir) = crate::fake_talita::folder("audit-acting");
        crate::fake_talita::answer(&dir, "journal-show", crate::fake_talita::ACTING_JOURNAL);
        crate::fake_talita::answer(&dir, "task-show-TSK04", crate::fake_talita::ACTING_TASK);
        let program = dir.join("talita").display().to_string();
        let root = dir.join("project");
        fs::create_dir_all(&root).expect("the project's folder");
        let runs = read(&program, &root, &mut Records::default()).expect("the runs");
        let tags: Vec<&str> = runs.iter().map(|run| run.tag.as_str()).collect();
        assert_eq!(tags, ["k3f9ds", "m92c1e"], "the act makes no second run");
        let agents: Vec<(&str, &str)> = runs[0]
            .agents
            .iter()
            .map(|agent| (agent.role.as_str(), agent.session.as_str()))
            .collect();
        assert_eq!(
            agents,
            [
                ("orchestrator", "ses-orchestrator-orchestrator-abc1dek3f9ds"),
                ("builder", "ses-builder-k3f9ds-b-tsk04-0-abcdefghijkl"),
                ("reviewer", "ses-reviewer-orchestrator-q7m2x9k4vnzb"),
            ],
            "the reviewer joins the run it reviewed for"
        );
        drop(guard);
    }

    #[test]
    fn a_task_record_is_read_once_and_kept() {
        // A refresh asks talita for the journal alone: the task's record,
        // read to place the tagless acts, is kept once it is read.
        let (guard, dir) = crate::fake_talita::folder("audit-records");
        crate::fake_talita::answer(&dir, "journal-show", crate::fake_talita::ACTING_JOURNAL);
        crate::fake_talita::answer(&dir, "task-show-TSK04", crate::fake_talita::ACTING_TASK);
        // The fake counts the task records it is asked for.
        let script = dir.join("talita");
        crate::tasks::tests::write_script(
            &script,
            "#!/bin/sh\n\
             here=$(dirname \"$0\")\n\
             if [ \"$3 $4\" = \"journal show\" ]; then cat \"$here/journal-show.json\"; exit 0; fi\n\
             if [ \"$3 $4\" = \"task show\" ]; then echo x >> \"$here/task-shows\"; cat \"$here/task-show-$5.json\"; exit 0; fi\n\
             echo '{\"ok\":false,\"error\":{\"message\":\"the fake has no\"}}'\n\
             exit 3\n",
        );
        let program = script.display().to_string();
        let root = dir.join("project");
        fs::create_dir_all(&root).expect("the project's folder");
        let mut records = Records::default();
        let first = read(&program, &root, &mut records).expect("the runs");
        let second = read(&program, &root, &mut records).expect("the runs again");
        assert_eq!(first, second, "the runs are the same");
        let asked = fs::read_to_string(dir.join("task-shows")).unwrap_or_default();
        assert_eq!(
            asked.lines().count(),
            1,
            "the task's record is read once: {asked:?}"
        );
        drop(guard);
    }

    #[test]
    fn the_acts_that_keep_no_tag_are_the_ones_the_naming_rule_mints_tagless() {
        // The orchestrator's naming rule: the 1-agent crew's build act is
        // minted with a tagged actor, and only the review acts are minted
        // `--as orchestrator`.
        let naming = include_str!("../../../docs/hugo/orchestrator.md");
        assert!(
            naming.contains("session new --as k3f9ds-b-tsk04-0 --role builder"),
            "the 1-agent crew's build act is minted with a tagged actor"
        );
        assert!(
            naming.contains("session new --as orchestrator --role reviewer"),
            "the review acts are minted without a tag"
        );
        // The audit's rule names the same acts: the review, and only it.
        let doc = include_str!("../../../docs/hugo/audit.md");
        let rule = doc
            .split("\n\n")
            .find(|paragraph| paragraph.contains("keeps no tag of its own"))
            .expect("the audit names the acts that keep no tag");
        let sentence = rule.split(". ").next().expect("the rule's sentence");
        // The rule is wrapped across the lines of the page: its words are
        // read as one sentence.
        let words = sentence.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            words.contains("--as orchestrator --role reviewer"),
            "the rule names the acts that keep no tag: {words}"
        );
        assert!(
            !words.contains("builder"),
            "the rule names a tagless act the naming rule does not mint: {words}"
        );
        // The code agrees: the 1-agent crew's builder actor carries a tag,
        // and the orchestrator's carries none.
        assert_eq!(tag_of("k3f9ds-b-tsk04-0"), Some("k3f9ds"));
        assert_eq!(tag_of("orchestrator"), None);
    }

    #[test]
    fn a_session_is_read_back_to_the_actor_that_wrote_it() {
        // The session's own id names its actor and its run: `ses-<role>-
        // <actor>-<12 random>`.
        assert_eq!(
            actor_of("ses-builder-k3f9ds-b-tsk15-0-abcdefghijkl"),
            Some("k3f9ds-b-tsk15-0")
        );
        assert_eq!(
            actor_of("ses-orchestrator-orchestrator-abc1dek3f9ds"),
            Some("orchestrator")
        );
        // A session id is text a journal holds: a strange one is read, not a
        // crash, and one with no actor is no run.
        assert_eq!(
            actor_of("ses-builder-ünïcode-b-tsk15-0-abcdefghijkl"),
            Some("ünïcode-b-tsk15-0")
        );
        assert_eq!(actor_of("ses-builder-x"), None);
        assert_eq!(actor_of("not-a-session"), None);
        assert_eq!(
            run_of(
                "k3f9ds-b-tsk15-0",
                "ses-builder-k3f9ds-b-tsk15-0-abcdefghijkl"
            ),
            "k3f9ds"
        );
        assert_eq!(
            run_of("k3f9ds-r", "ses-reviewer-k3f9ds-r-mnopqrstuvwx"),
            "k3f9ds"
        );
        // The orchestrator's actor keeps no tag: its session's own tag is the
        // run's.
        assert_eq!(
            run_of("orchestrator", "ses-orchestrator-orchestrator-abc1dek3f9ds"),
            "k3f9ds"
        );
    }

    #[test]
    fn a_resumed_tab_label_is_a_name_the_muxes_take() {
        assert_eq!(label_of("k3f9ds-b-tsk15-0"), "resume-k3f9ds-b-tsk15-0");
        assert_eq!(label_of("a".repeat(40).as_str()).len(), AGENT_NAME_MAX);
        assert_eq!(label_of("Upper.Case"), "resume-upper-case");
    }
}
