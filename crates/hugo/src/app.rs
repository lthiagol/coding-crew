//! The window: one sidebar, one main pane, a title line and a footer.
//!
//! The sidebar is the configuration and the main pane is what is running.
//! There is no tab and no tab bar. The main pane leads with the crew — the
//! reading the human picked — then the queue, the round, the budget and the
//! findings, with the stamp at its foot. `tab` moves the keys to the queue,
//! where a task is marked for the next start.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::thread::JoinHandle;

use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use coding_crew_core::config::{Agent, Config, MuxKind, OrderStep};
use coding_crew_core::harness::{self, HARNESSES, Harness};
use coding_crew_core::runtime::{
    AgentState, Composition, CrewMember, QueueItem, Runtime, composition_with,
};
use coding_crew_core::{Role, Status, age_text, parse_rfc3339};
use coding_crew_theme::picker::Picked;
use coding_crew_theme::text::{cut_to, head_to, tail_to, text_width};
use coding_crew_theme::{
    Icon, IconSet, Slot, Theme, chrome, phase_style, picker, role_style, selected_line,
};

use crate::audit;
use crate::catalog::Catalog;
use crate::config::{self, ConfigRead, ConfigState};
use crate::launch::{self, LaunchRequest, Muxes, Start};
use crate::on_path;
use crate::pick;
use crate::sidebar::{self, Field, Pick, role_icon};
use crate::tasks::{self, BatchRow};

/// The scripted rex the tests start through, shared with the mux verbs' own
/// tests.
#[cfg(test)]
#[path = "../tests/support/fake_rex.rs"]
mod fake_rex;

/// The rows one notch of the wheel moves.
const WHEEL_ROWS: isize = 3;
/// The columns the sidebar takes when it is shown, its border included.
pub const SIDEBAR_WIDTH: u16 = 32;
/// The narrowest the main pane is drawn beside the sidebar.
pub const MAIN_MIN_WIDTH: u16 = 48;
/// The narrowest window that holds both panes: the sidebar and a main pane
/// that is not squeezed. Below it the sidebar is dropped, whole.
pub const SIDEBAR_MIN_WIDTH: u16 = SIDEBAR_WIDTH + MAIN_MIN_WIDTH;

/// The instant a plain render draws at: a pinned screen must not move with
/// the wall clock. Named in `docs/hugo/screens.md`.
pub const RENDER_NOW: &str = "2026-11-19T09:00:00Z";

/// The title line's text: the name of the tool, which takes its icon.
const NAME: &str = "hugo";

/// The key that reads the configuration again.
pub const RELOAD_KEY: &str = "r";
/// The key that opens the choice of the cursor's row.
pub const CHOOSE_KEY: &str = "enter";
/// The key that leaves the choice without saving.
pub const CLOSE_KEY: &str = "esc";
/// The key that starts the orchestrator over the queue.
pub const START_KEY: &str = "s";
/// The key that opens the crew-size selector.
pub const CREW_KEY: &str = "c";
/// The crew-size selector's title.
pub const CREW_SIZE_TITLE: &str = "crew size";
/// The roles a crew is made of, in the order the crew reads them: the
/// orchestrator is always there, and a crew of size N is the first N.
const CREW_ORDER: [Role; 3] = [Role::Orchestrator, Role::Builder, Role::Reviewer];
/// The hint each crew size carries in the selector, by size from one.
const CREW_HINTS: [&str; 3] = [
    "single agent",
    "orchestrator also reviews",
    "one agent per role",
];
/// The notice when `s` is pressed outside both muxes.
pub const START_NEEDS_MUX: &str = "start needs herdr or rex";
/// The notice when `s` is pressed with no task in the queue.
pub const QUEUE_EMPTY: &str = "the queue is empty";
/// The notice when `s` is pressed with tasks waiting, none of them claimable.
pub const NONE_CLAIMABLE: &str = "no waiting task is claimable";
/// The note while the orchestrator's start runs.
pub const STARTING: &str = "starting the orchestrator…";
/// The note when `q` is pressed while a start is in flight: the window quits
/// when the start answers, so no orchestrator is left named and unprompted.
pub const QUIT_WAITING: &str = "waiting for the start to finish: hugo quits after it";
/// The notice when `s` is pressed while the crew's catalogues are being read:
/// the levels are not known yet, so a start would decide on a guess.
pub const LEVELS_READING: &str = "reading the crew's catalogs: try s again";
/// What a failed read's refusal adds: `s` reads the failed catalogues again,
/// where the user already is, rather than `r`, which drops the session's
/// picks and marks.
pub const LEVELS_RETRYING: &str = "reading the crew's catalogs again: try s again";
/// The first row of a note too long for the window: its start is cut, and its
/// last rows, the prompt to send by hand among them, are what is kept.
pub const NOTE_CUT: &str = "… cut: the note's start does not fit";
/// The notice when the mux already names an orchestrator: the mux's name
/// follows it.
pub const ALREADY_RUNNING: &str = "an orchestrator is already running in";
/// The note's prefix when the start fails: the error follows it.
pub const START_FAILED: &str = "the orchestrator did not start";
/// The mark a harness the machine does not have carries in its choice.
pub const NOT_INSTALLED: &str = "not installed";
/// The line under the id input, while the id typed is a model id.
pub const TYPE_HINT: &str = "a model id, such as provider/model";
/// The line under the id input, while the id typed is not a model id.
pub const NOT_A_MODEL_ID: &str = "not a model id";
/// The line under the level input, while no level is typed yet or the level
/// typed has the shape of one.
pub const TYPE_LEVEL_HINT: &str = "a level, such as high";
/// The line under the level input, while the level typed is not one word.
pub const NOT_A_LEVEL: &str = "not a level";
/// The help's block title.
pub const HELP_TITLE: &str = "keys";
/// The choice's state when the catalogue cannot be read.
pub const CATALOG_UNREADABLE: &str = "the model catalog cannot be read";
/// The choice's state while the catalogue's tool runs.
pub const CATALOG_READING: &str = "reading the model catalog";
/// The choice's state when the catalogue lists no model.
pub const NO_MODELS: &str = "no models in the catalog";
/// The line an effort choice says when the agent has no model to take levels
/// from.
pub const NO_MODEL_FIRST: &str = "pick a model first";
/// The line an effort choice says when the model takes no level.
pub const NO_LEVELS: &str = "this model takes no effort level";

/// The sidebar's block title.
pub const SIDEBAR_TITLE: &str = "configuration";
/// The main pane's block title.
pub const FLOW_TITLE: &str = "flow";
/// The main pane's named empty state.
pub const FLOW_EMPTY: &str = "nothing is running";
/// The main pane's state when the record is there but cannot be read.
pub const FLOW_UNREADABLE: &str = "the runtime record cannot be read";
/// The main pane's state when no run is live and talita cannot list the tasks.
pub const FLOW_NO_QUEUE: &str = "talita cannot list the tasks to queue";
/// The key that opens the audit, and gives the flow back.
pub const AUDIT_KEY: &str = "h";
/// The key that resumes the session under the audit's cursor.
pub const RESUME_KEY: &str = "o";
/// The key that moves the keys between the configuration and the queue.
pub const FOCUS_KEY: &str = "tab";
/// The key that marks the queue's task under the cursor.
pub const MARK_KEY: &str = "space";
/// The key that marks every waiting task, or unmarks them.
pub const MARK_ALL_KEY: &str = "a";
/// The keys that move the task under the queue's cursor up and down the run order.
pub const ORDER_KEYS: &str = "+ -";
/// The step of the flow that runs while the task in flight is executing, and
/// the name an order falls back to when its gates say nothing of the sort.
const FLOW_BUILD: &str = "build";
/// The step of the flow that runs while the task in flight is in review, and
/// the name an order falls back to when its gates say nothing of the sort.
const FLOW_REVIEW: &str = "review";
/// The step of the flow that runs while the task in flight is being fixed,
/// and the name an order falls back to when its gates say nothing of the
/// sort.
const FLOW_REMEDIATE: &str = "remediate";
/// The end of the flow: the task is done.
const FLOW_DONE: &str = "done";
/// The arrow between two steps of the flow.
const FLOW_ARROW: &str = " → ";
/// The captions the main pane's blocks open with: one dim line each, saying
/// what the block counts.
pub const CREW_CAPTION: &str = "the session's crew, and what each agent holds";
pub const QUEUE_CAPTION: &str = "the run's tasks, in order";
pub const ROUND_CAPTION: &str = "where the task in flight is in its build/review loop";
pub const BUDGET_CAPTION: &str = "build/review rounds used of the limit";
pub const FINDINGS_CAPTION: &str = "the task in flight's open findings, by severity";

/// The audit mode's block title and caption, its named empty state, and the
/// two states of a journal talita cannot give.
pub const AUDIT_TITLE: &str = "audit";
pub const AUDIT_CAPTION: &str = "past runs, newest first";
pub const AUDIT_EMPTY: &str = "no run is recorded";
pub const AUDIT_UNREADABLE: &str = "talita cannot list the runs";
/// The note while a session is being opened in a tab.
pub const RESUMING: &str = "opening the session…";
/// The note's prefix when a session cannot be opened: the reason follows it.
pub const RESUME_FAILED: &str = "the session did not open";
/// The notice when `o` is pressed on a row that is no resumable session.
pub const RESUME_NEEDS_AGENT: &str = "pick an agent to resume";
/// The word the audit's cut lines use: how many rows are not shown.
pub const AUDIT_MORE: &str = "more";
/// The queue's marks: a marked task and an unmarked one.
const MARKED: &str = "[x]";
const UNMARKED: &str = "[ ]";

/// What hugo found when it looked for the runtime record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeRead {
    /// No project, or no record in it: the empty state.
    Absent,
    /// The record, as read.
    Record(Runtime),
    /// The record is there but cannot be read.
    Unreadable(ReadError),
    /// No run is live, and talita could not list the tasks to queue: the
    /// call and its error. Nothing is queued, so `s` stays off.
    Talita(ReadError),
}

/// A file that could not be read: the file and the error, as raul names a
/// file it cannot read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError {
    pub file: String,
    pub error: String,
}

/// The main pane's blocks, in the order they are read.
pub const CREW_TITLE: &str = "crew";
pub const QUEUE_TITLE: &str = "queue";
pub const ROUND_TITLE: &str = "round";
pub const BUDGET_TITLE: &str = "budget";
pub const FINDINGS_TITLE: &str = "findings";
/// A role the configured crew leaves out: it is listed and not used.
pub const NOT_USED: &str = "not used";
/// A role the configured crew has, with no agent now: it is listed and absent.
pub const ABSENT: &str = "absent";
/// The orchestrator's state while the run is on: it drives the run even when
/// it does nothing the record can call executing or reviewing.
pub const DRIVING: &str = "driving";

/// The narrowest the main pane draws its blocks with boxes. Under it the
/// words matter more than the chrome.
const MIN_BOXED_WIDTH: u16 = 20;
/// The cells of the budget's progress bar.
const BUDGET_CELLS: usize = 10;
/// The columns of the crew table: role, model, task, hold and state.
const CREW_COLUMNS: usize = 5;
/// The space between two cells of the crew table.
const CREW_GAP: usize = 1;

/// What a key asks the window to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Quit,
    Redraw,
    /// Nothing changed: the loop waits on without a draw.
    Idle,
}

/// A choice: the list of one agent's field — or of the mux — and the cursor
/// on it.
struct Choice {
    /// The agent the choice is for, by its place in the configuration. The
    /// mux belongs to no agent: its choice reads no agent's row.
    agent: usize,
    /// The choice's title: the agent's name and the field's name, or `mux`.
    title: String,
    /// The icon the choice's popup is titled with.
    icon: Icon,
    /// What the choice picks: an agent's harness, model or effort, or the
    /// mux.
    field: Pick,
    /// The entries of the list, in order.
    entries: Vec<Entry>,
    /// The catalogue a model pick is checked against.
    catalog: Catalog,
    /// The entry the cursor is on.
    cursor: usize,
    /// What the choice has to show.
    state: ChoiceState,
    /// The state the id input opened from, so esc goes back to it: a failed
    /// catalogue keeps its reason.
    before_typing: Option<ChoiceState>,
}

/// One entry of a choice's list.
struct Entry {
    /// What the entry says: a harness's name, a model id, an effort level, or
    /// `type an id…`.
    text: String,
    /// Whether enter picks it. A harness the machine does not have is listed,
    /// and cannot be picked.
    pickable: bool,
}

impl Entry {
    fn new(text: &str, pickable: bool) -> Self {
        Self {
            text: text.to_string(),
            pickable,
        }
    }
}

/// What the choice has to show.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ChoiceState {
    /// A catalogue is being read: nothing to pick yet.
    Reading,
    /// The list is the entries.
    Listed,
    /// The catalogue is there and lists no model: only `type an id…` is listed.
    Empty,
    /// The catalogue cannot be read, or the switch cannot be made: why. A model
    /// choice that failed still lists `type an id…` under the reason.
    Failed(String),
    /// The inline input for an id is open, with the id typed so far. It takes
    /// every key but ctrl-c.
    Typing(String),
}

impl Choice {
    /// Whether enter picks what the choice has: the entry under the cursor, or
    /// the id typed.
    fn pickable(&self) -> bool {
        match &self.state {
            ChoiceState::Listed | ChoiceState::Empty => self.entry_pickable(),
            // A model that cannot be listed can still be typed.
            ChoiceState::Failed(_) if self.field == Pick::Field(Field::Model) => {
                self.entry_pickable()
            }
            ChoiceState::Typing(text) if self.field == Pick::Field(Field::Effort) => {
                pick::is_typed_level(text)
            }
            ChoiceState::Typing(text) => pick::is_typed_id(text),
            ChoiceState::Reading | ChoiceState::Failed(_) => false,
        }
    }

    /// Whether the entry under the cursor can be picked.
    fn entry_pickable(&self) -> bool {
        self.entries
            .get(self.cursor)
            .is_some_and(|entry| entry.pickable)
    }

    /// Whether the cursor moves over the list: it is listed, and has more than
    /// one entry.
    fn moves(&self) -> bool {
        self.state == ChoiceState::Listed && self.entries.len() > 1
    }

    fn typing(&self) -> bool {
        matches!(self.state, ChoiceState::Typing(_))
    }

    /// The lines the choice's body takes, before its popup is sized.
    fn rows(&self) -> usize {
        match &self.state {
            ChoiceState::Reading | ChoiceState::Typing(_) => 2,
            ChoiceState::Failed(_) if self.field == Pick::Field(Field::Model) => {
                2 + self.entries.len()
            }
            ChoiceState::Failed(_) => 2,
            ChoiceState::Listed => self.entries.len(),
            ChoiceState::Empty => 1 + self.entries.len(),
        }
    }
}

/// What the note says about a start: a notice, a success, or a failure.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Note {
    /// Nothing started, or a start is running: dim.
    Notice(String),
    /// The orchestrator started: the tab it runs in.
    Done(String),
    /// The start failed: the error, named.
    Failed(String),
}

/// The pane the keys go to: the configuration in the sidebar, or the queue in
/// the main pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    Configuration,
    Queue,
}

/// The audit mode's state: the runs talita's journal names, the row the cursor
/// is on, and the runs the human opened.
#[derive(Debug, Default)]
struct Audit {
    /// The runs, newest first, as the journal names them.
    runs: Vec<audit::Run>,
    /// Why the runs could not be read, in talita's words.
    error: Option<String>,
    /// The row the cursor is on, as [`App::audit_rows`] numbers them.
    cursor: usize,
    /// The tags of the runs the human opened, so their agents are rows.
    open: Vec<String>,
    /// Whether the first list has been drawn: the newest run opens itself once,
    /// so the audit opens on a run's agents rather than on a list of tags.
    booted: bool,
}

/// One row of the audit's list: a run, or one of its agents.
#[derive(Debug, Clone, Copy)]
enum AuditRow<'a> {
    Run(&'a audit::Run),
    Agent(&'a audit::Agent),
}

/// The roles a crew of `size` agents has: the first `size` of the crew's order.
fn crew_roles(size: usize) -> &'static [Role] {
    &CREW_ORDER[..size.clamp(1, CREW_ORDER.len())]
}

/// The size of the crew a configuration runs, when it is one the selector
/// offers: the roles it has are exactly the roles of that size.
fn crew_size_of(config: &Config) -> Option<usize> {
    (1..=CREW_ORDER.len()).find(|size| {
        let roles = crew_roles(*size);
        config.agents.len() == roles.len()
            && roles
                .iter()
                .all(|role| config.agents.iter().any(|agent| agent.role == *role))
    })
}

/// The crew a session starts from: the file's, or none when the file is not
/// there to be read.
fn session_of(state: &ConfigState) -> Option<Config> {
    match state {
        ConfigState::Config(config) => Some(config.clone()),
        _ => None,
    }
}

/// Take the agent of a role out of a crew, when the crew has one.
fn take_role(agents: &mut Vec<Agent>, role: Role) -> Option<Agent> {
    let at = agents.iter().position(|agent| agent.role == role)?;
    Some(agents.remove(at))
}

/// A copy of the agent of a role, when the list has one.
fn agent_of(agents: &[Agent], role: Role) -> Option<Agent> {
    agents.iter().find(|agent| agent.role == role).cloned()
}

/// The regions the last frame drew, where the pointer can reach them. The draw
/// stores them and a mouse event is answered from them, so a click lands on what
/// is on screen and nothing is recomputed.
#[derive(Debug, Default)]
struct Hits {
    /// The sidebar's pane, its border included, when one is drawn.
    sidebar: Rect,
    /// The sidebar's lines a click picks, each with the cursor position it is.
    picks: Vec<(Rect, usize)>,
    /// The queue's section, its heading included, when one is drawn.
    queue_area: Rect,
    /// The queue's lines, each with the waiting task it is.
    queue: Vec<(Rect, usize)>,
    /// The choice's popup and the entries it drew, when a choice is open.
    choice: Picked,
    /// The crew-size selector's popup and the entries it drew, when it is open.
    crew: Picked,
    /// The audit's pane, its border included, when it is open.
    audit: Rect,
    /// The audit's rows, each with the row it is.
    audit_rows: Vec<(Rect, usize)>,
}

/// The state of the window.
pub struct App {
    /// The colours of the window.
    pub theme: Theme,
    /// The icon set in force: every pane's title and every role draws with it.
    pub icons: IconSet,
    /// The configuration as read from the file. A reload reads it again.
    pub config: ConfigRead,
    /// The crew this session runs: the file's configuration with hugo's picks
    /// made on it. It is never written back; a reload starts it again from the
    /// file. `None` when there is no configuration to start from.
    session: Option<Config>,
    /// The agents a crew-size pick has taken off the session's crew. A role
    /// the crew takes back comes with the values it had.
    parked: Vec<Agent>,
    /// The user's home, when there is one: the configuration lives under it.
    home: Option<PathBuf>,
    /// The sidebar's row the cursor is on, as [`sidebar::cursor_of`] numbers
    /// it: an agent's harness, model or effort.
    cursor: usize,
    /// The agents group is drawn, so the cursor has rows on screen.
    agents_drawn: bool,
    /// The mux group is drawn, so the cursor can be on its row.
    mux_drawn: bool,
    /// The open model choice, when one is open.
    choice: Option<Choice>,
    /// The catalogue read in flight, when the choice waits on one. It runs
    /// off the window's thread, so no key handling waits on a harness tool.
    reading: Option<JoinHandle<Result<Catalog, String>>>,
    /// The crew's command harnesses' catalogues, read beside the window: the
    /// levels a no-level model is known to take, before `s` is asked.
    levels_reading: Vec<(&'static str, JoinHandle<Result<Catalog, String>>)>,
    /// The levels each harness's models take, as the reads so far have said.
    levels: pick::Levels,
    /// The help overlay is open.
    help: bool,
    /// The crew-size selector is open, with its cursor on this size minus one.
    crew_cursor: Option<usize>,
    /// The crew in force is no size the selector names, so the cursor starts
    /// on no pick: enter does nothing until a key or a click moves it.
    crew_unsized: bool,
    /// The muxes `s` starts the orchestrator through: which ones host hugo,
    /// and the backend the session's `[mux] kind` chooses against them.
    mux: Muxes,
    /// The mux the start in flight was made through, for the note that names
    /// it when the start answers that one is already running.
    starting_in: &'static str,
    /// Whether `hugo` on PATH is the running hugo, which `s` checks before it
    /// starts: agents run `hugo --native-id`. A refusal names the folder to
    /// add to PATH.
    hugo_on_path: fn() -> Result<(), String>,
    /// Whether `talita` resolves on PATH, which `s` checks before it starts:
    /// agents run `talita --skill <role>`.
    talita_on_path: fn() -> Result<(), String>,
    /// The orchestrator's start in flight. It runs off the window's thread,
    /// as the catalogue read does, so no key handling waits on herdr.
    starting: Option<JoinHandle<Result<Start, String>>>,
    /// A quit was asked for while a start was in flight: the window quits
    /// when the start answers.
    quit_after_start: bool,
    /// The claimable waiting tasks' ids, as the last frame drew them: the work
    /// `s` hands the orchestrator, in queue order. A waiting task that is not
    /// claimable is drawn and not picked.
    queued: Vec<String>,
    /// The ids of `queued` that are in flight: `s` hands them over first, as
    /// talita offers resumable work ahead of the approved.
    in_flight: Vec<String>,
    /// The ids of talita's last offer, in its order: `s` hands the picked
    /// tasks over in it, whatever order the rows keep.
    pub offer: Vec<String>,
    /// Each task's title, by id, as talita's list last named it: a queue row
    /// reads its title beside its id, and a task with none shows its id alone.
    pub titles: HashMap<String, String>,
    /// Each task's unmet dependencies, by id, as talita's list last named
    /// them: a queued task with any reads `waits on TSKnn`, and `s` hands it
    /// over only after them.
    pub waits: HashMap<String, Vec<String>>,
    /// The open batches talita's batch list last named, by id: a batch is
    /// one queue row, its title, status and count from here.
    pub batches: HashMap<String, BatchRow>,
    /// talita's refusal of the batch list, in the note's words.
    pub batch_error: Option<String>,
    /// How many tasks wait, claimable or not, as the last frame drew them.
    waiting: usize,
    /// The pane the keys go to.
    focus: Focus,
    /// The queue row the cursor is on, as the waiting tasks number them.
    queue_cursor: usize,
    /// The waiting tasks marked with `space`, in the order they were marked.
    /// Session-only: a reload or a restart drops them.
    marked: Vec<String>,
    /// The run order the human set with `+` and `-`, empty until a move: the
    /// rows and `s` follow it. Session-only, never written.
    order: Vec<String>,
    /// Whether the record says a run is live: the order cannot change then.
    runs: bool,
    /// The regions the last frame drew, that a mouse event is answered from.
    hits: Hits,
    /// The audit mode, when it is open: the main pane draws the journal's runs
    /// in place of the flow's blocks.
    audit: Option<Audit>,
    /// The session being opened in a tab, when a resume is in flight. It runs
    /// off the window's thread, as a start does.
    resuming: Option<JoinHandle<Result<String, String>>>,
    /// The line the start last said, in the note.
    note: Option<Note>,
    /// The project's folder as the title line names it, when one is found.
    pub project: Option<String>,
    /// The project's root: the folder the orchestrator's tab opens in.
    pub root: Option<PathBuf>,
    /// The program the catalogue is read from, in place of the harness's own
    /// list: a test's stand-in for it.
    #[cfg(test)]
    catalog_tool: Option<PathBuf>,
    /// Which harnesses the machine has, in place of `PATH`: a test's stand-in.
    #[cfg(test)]
    present: Option<fn(&Harness) -> bool>,
    /// The program the audit asks talita as, in place of the one on PATH: a
    /// test's stand-in for it.
    #[cfg(test)]
    talita_program: Option<String>,
}

/// The warnings for agents whose model's levels are not known, so their
/// efforts cannot be checked: one line per such agent, naming its role. An
/// agent with no model, or with a harness the table does not hold, says that
/// instead.
fn unknown_level_warnings(
    config: &Config,
    levels: &pick::Levels,
    reading: impl Fn(&str) -> bool,
) -> Vec<String> {
    config
        .agents
        .iter()
        .filter(|agent| {
            !agent.model.is_empty()
                && harness::find(&agent.harness).is_some()
                && !reading(&agent.harness)
                && levels.of(agent).is_none()
        })
        .map(|agent| format!("{}: model levels unknown", agent.role.as_str()))
        .collect()
}

/// The row the cursor starts on: the builder's harness, when the crew has a
/// builder; otherwise the orchestrator's, the first row.
fn first_cursor(config: &Config) -> usize {
    config
        .agents
        .iter()
        .position(|agent| agent.role == Role::Builder)
        .map_or(0, |agent| sidebar::cursor_of(agent, Field::Harness))
}

impl App {
    /// A window with a theme and a configuration of its own.
    pub fn new(theme: Theme, icons: IconSet, config: ConfigRead, home: Option<PathBuf>) -> Self {
        let session = session_of(&config.state);
        let cursor = first_cursor(session.as_ref().unwrap_or(&Config::default()));
        Self {
            theme,
            icons,
            config,
            session,
            parked: Vec::new(),
            home,
            cursor,
            agents_drawn: true,
            mux_drawn: true,
            choice: None,
            reading: None,
            levels_reading: Vec::new(),
            levels: pick::Levels::new(),
            help: false,
            crew_cursor: None,
            crew_unsized: false,
            mux: launch::none(),
            starting_in: "",
            hugo_on_path: on_path::check_current,
            talita_on_path: on_path::check_talita_current,
            starting: None,
            quit_after_start: false,
            queued: Vec::new(),
            in_flight: Vec::new(),
            offer: Vec::new(),
            titles: HashMap::new(),
            waits: HashMap::new(),
            batches: HashMap::new(),
            batch_error: None,
            waiting: 0,
            focus: Focus::Configuration,
            queue_cursor: 0,
            marked: Vec::new(),
            order: Vec::new(),
            runs: false,
            hits: Hits::default(),
            audit: None,
            resuming: None,
            note: None,
            project: None,
            root: None,
            #[cfg(test)]
            catalog_tool: None,
            #[cfg(test)]
            present: None,
            #[cfg(test)]
            talita_program: None,
        }
    }

    /// The window with the muxes `s` finds the orchestrator's mux among: the
    /// environment's own, or a test's stand-in.
    pub fn with_mux(mut self, mux: Muxes) -> Self {
        self.mux = mux;
        self
    }

    /// `q` and `ctrl-c`: quit, or, while a start is in flight, say so and quit
    /// when it answers. A start names an orchestrator and prompts it, so a
    /// quit that left it in flight would leave one named and unprompted. A
    /// start that fails answers with a note, and that note is read before the
    /// window goes (see `quit_due`).
    fn quit(&mut self) -> Action {
        if self.start_pending() {
            self.quit_after_start = true;
            self.note = Some(Note::Notice(QUIT_WAITING.to_string()));
            return Action::Redraw;
        }
        Action::Quit
    }

    /// Whether a quit asked for during a start is due: the start answered
    /// without failing, so nothing is left named and unprompted. A start that
    /// failed has a note to read first, and `poll_start` gives the quit back to
    /// the user, who presses `q` again once the reason and the prompt by hand
    /// are read.
    pub fn quit_due(&self) -> bool {
        self.quit_after_start && !self.start_pending()
    }

    /// Handle a key. The window shows; it acts on its configuration, and `s`
    /// starts the orchestrator over the queue.
    ///
    /// `q` and `ctrl-c` quit from anywhere, as in raul. The sidebar's keys
    /// move the cursor between the agents' harness, model and effort rows,
    /// open the choice of the row, reload the configuration, and open the
    /// help. The choice's keys move its cursor, pick an entry, and close it.
    /// No other key does anything.
    pub fn on_key(&mut self, key: KeyEvent) -> Action {
        if key.kind != KeyEventKind::Press {
            return Action::Redraw;
        }
        // The id input takes every key but ctrl-c: a letter typed into an id
        // is text, not the window's `q`.
        if self.typing() {
            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                return self.quit();
            }
            self.typing_key(key);
            return Action::Redraw;
        }
        // Quit is the one key that works in every place.
        if key.code == KeyCode::Char('q')
            || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
        {
            return self.quit();
        }
        if self.help {
            // The help is a dismissal: any key closes it, and the choice it
            // was opened over is still there.
            self.help = false;
            return Action::Redraw;
        }
        if self.choice.is_some() {
            self.choice_key(key);
            return Action::Redraw;
        }
        if self.crew_cursor.is_some() {
            self.crew_key(key);
            return Action::Redraw;
        }
        if self.audit.is_some() {
            self.audit_key(key);
            return Action::Redraw;
        }
        if self.focus == Focus::Queue {
            self.queue_key(key);
            return Action::Redraw;
        }
        match key.code {
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char('r') => self.reload(),
            KeyCode::Char('c') => self.open_crew(),
            KeyCode::Char('h') => self.open_audit(),
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::Enter => self.open_choice(),
            KeyCode::Tab => self.focus_queue(),
            KeyCode::Char('s') => self.start_orchestrator(),
            _ => {}
        }
        Action::Redraw
    }

    /// Open the audit: the main pane draws the runs the journal names in place
    /// of the flow's blocks. The sidebar stays where it is.
    pub fn open_audit(&mut self) {
        self.audit = Some(Audit::default());
    }

    /// Handle a key while the audit has the pane: the cursor moves over the
    /// runs and the agents of the ones opened, `enter` opens or closes a run,
    /// `o` resumes the agent's session in a tab, and `h` or `esc` gives the
    /// flow back. The configuration's keys do nothing here.
    fn audit_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('?') => self.help = true,
            KeyCode::Esc | KeyCode::Char('h') => self.audit = None,
            KeyCode::Up | KeyCode::Char('k') => self.move_audit(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_audit(1),
            KeyCode::Enter => self.open_audit_row(),
            KeyCode::Char('o') => self.resume_audit(),
            _ => {}
        }
    }

    /// The rows the audit draws: a run, and the agents of every run the human
    /// opened.
    fn audit_rows(&self) -> Vec<AuditRow<'_>> {
        let Some(audit) = &self.audit else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for run in &audit.runs {
            rows.push(AuditRow::Run(run));
            if audit.open.contains(&run.tag) {
                rows.extend(run.agents.iter().map(AuditRow::Agent));
            }
        }
        rows
    }

    /// The audit's row under the cursor.
    fn audit_row(&self) -> Option<AuditRow<'_>> {
        self.audit_rows().get(self.audit.as_ref()?.cursor).copied()
    }

    /// Whether the row under the audit's cursor is a session that can be
    /// resumed: an agent of an open run whose harness the table holds and whose
    /// session id it can open.
    fn audit_resumable(&self) -> bool {
        match self.audit_row() {
            Some(AuditRow::Agent(agent)) => harness::find(&agent.harness)
                .is_some_and(|harness| harness.resume.is_some() && !agent.native.is_empty()),
            _ => false,
        }
    }

    /// Move the audit's cursor over the rows it draws, and no further.
    fn move_audit(&mut self, delta: isize) {
        let last = self.audit_rows().len().saturating_sub(1);
        if let Some(audit) = &mut self.audit {
            audit.cursor = audit.cursor.saturating_add_signed(delta).min(last);
        }
    }

    /// Whether the run under the audit's cursor is open.
    fn audit_row_open(&self) -> bool {
        match self.audit_row() {
            Some(AuditRow::Run(run)) => self
                .audit
                .as_ref()
                .is_some_and(|audit| audit.open.contains(&run.tag)),
            _ => false,
        }
    }

    /// Open or close the run under the audit's cursor; an agent's row is its
    /// run's, and enter on it changes nothing.
    fn open_audit_row(&mut self) {
        let Some(AuditRow::Run(run)) = self.audit_row() else {
            return;
        };
        let tag = run.tag.clone();
        let Some(audit) = &mut self.audit else {
            return;
        };
        match audit.open.iter().position(|open| *open == tag) {
            Some(at) => {
                audit.open.remove(at);
            }
            None => audit.open.push(tag),
        }
        let last = self.audit_rows().len().saturating_sub(1);
        if let Some(audit) = &mut self.audit {
            audit.cursor = audit.cursor.min(last);
        }
    }

    /// The runs the audit draws, when talita answered: the list, the cursor on
    /// a row it has, and no error.
    pub fn set_audit_runs(&mut self, runs: Result<Vec<audit::Run>, String>) {
        let Some(audit) = &mut self.audit else {
            return;
        };
        match runs {
            Ok(runs) => {
                audit.runs = runs;
                audit.error = None;
                // The newest run opens once, when the list first answers.
                if !audit.booted {
                    audit.booted = true;
                    if let Some(run) = audit.runs.first() {
                        audit.open.push(run.tag.clone());
                    }
                }
            }
            Err(error) => {
                audit.runs = Vec::new();
                audit.error = Some(error);
            }
        }
        // The opened runs that are gone are dropped, so a later run of the
        // same tag does not open itself.
        audit
            .open
            .retain(|tag| audit.runs.iter().any(|run| run.tag == *tag));
        // The cursor stays on its row: the rows are the runs and the agents of
        // the ones opened, not the runs alone.
        let rows: usize = audit
            .runs
            .iter()
            .map(|run| 1 + usize::from(audit.open.contains(&run.tag)) * run.agents.len())
            .sum();
        audit.cursor = audit.cursor.min(rows.saturating_sub(1));
    }

    /// Whether the audit is open, so the window reads its runs.
    pub fn audit_open(&self) -> bool {
        self.audit.is_some()
    }

    /// Handle a key while the queue has focus: the cursor moves over the
    /// waiting tasks, `space` marks the one under it, `a` marks them all, `s`
    /// starts the orchestrator over the marked, and `tab` gives the keys back
    /// to the configuration. The configuration's keys do nothing here.
    fn queue_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('?') => self.help = true,
            KeyCode::Tab => self.focus = Focus::Configuration,
            KeyCode::Up | KeyCode::Char('k') => self.move_queue(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_queue(1),
            KeyCode::Char(' ') => self.mark_cursor(),
            KeyCode::Char('a') => self.mark_all(),
            KeyCode::Char('s') => self.start_orchestrator(),
            KeyCode::Char('+') => self.move_task(-1),
            KeyCode::Char('-') => self.move_task(1),
            _ => {}
        }
    }

    /// Whether `+` and `-` can act: no run is live and two tasks are queued.
    fn can_order(&self) -> bool {
        !self.runs && self.queued.len() >= 2
    }

    /// Move the task under the cursor one place up (`delta` -1) or down (1)
    /// in the run order, the cursor with it. The first row does not move up
    /// nor the last down, and a task never passes one it waits on.
    fn move_task(&mut self, delta: isize) {
        if !self.can_order() {
            return;
        }
        let Some(id) = self.queued.get(self.queue_cursor).cloned() else {
            return;
        };
        // The rows as drawn: a move swaps two of them and nothing else.
        let mut order = self.queued.clone();
        let Some(at) = order.iter().position(|queued| *queued == id) else {
            return;
        };
        let Some(to) = at.checked_add_signed(delta).filter(|to| *to < order.len()) else {
            return;
        };
        let (upper, lower) = (&order[at.min(to)], &order[at.max(to)]);
        if self.row_waits_on(lower, upper) {
            self.note = Some(Note::Notice(format!(
                "{lower} waits on {upper}: it runs after"
            )));
            return;
        }
        order.swap(at, to);
        self.queued = order.clone();
        self.order = order;
        self.queue_cursor = to;
    }

    /// The tasks a queue row stands for: a batch's members, or the task.
    fn row_tasks<'a>(&'a self, id: &'a str) -> Vec<&'a str> {
        match self.batches.get(id) {
            Some(batch) => batch.tasks.iter().map(String::as_str).collect(),
            None => vec![id],
        }
    }

    /// Whether a task of the row `lower` waits on a task of the row `upper`.
    fn row_waits_on(&self, lower: &str, upper: &str) -> bool {
        let upper = self.row_tasks(upper);
        self.row_tasks(lower).iter().any(|task| {
            self.waits
                .get(*task)
                .is_some_and(|deps| deps.iter().any(|dep| upper.contains(&dep.as_str())))
        })
    }

    /// Move the keys to the queue, when it has a waiting task to pick.
    fn focus_queue(&mut self) {
        if !self.queued.is_empty() {
            self.focus = Focus::Queue;
        }
    }

    /// Move the queue's cursor over the waiting tasks, and no further.
    fn move_queue(&mut self, delta: isize) {
        let last = self.queued.len().saturating_sub(1);
        self.queue_cursor = self.queue_cursor.saturating_add_signed(delta).min(last);
    }

    /// Mark the waiting task under the cursor, or unmark it when it is marked.
    fn mark_cursor(&mut self) {
        let Some(id) = self.queued.get(self.queue_cursor).cloned() else {
            return;
        };
        match self.marked.iter().position(|marked| *marked == id) {
            Some(at) => {
                self.marked.remove(at);
            }
            None => self.marked.push(id),
        }
    }

    /// Mark every waiting task, or unmark them all when they are all marked.
    fn mark_all(&mut self) {
        if self.queued.iter().all(|id| self.marked.contains(id)) {
            self.marked.retain(|id| !self.queued.contains(id));
        } else {
            for id in &self.queued {
                if !self.marked.contains(id) {
                    self.marked.push(id.clone());
                }
            }
        }
    }

    /// The tasks `s` hands the orchestrator, in talita's offer order: the
    /// in-flight ones first, then the rest by their place in the offer (a task
    /// it does not hold keeps its queue order, last); the marked ones, or the
    /// whole queue when none is marked.
    /// Once the human sets an order with `+` and `-`, it is the order handed.
    fn starting_tasks(&self) -> Vec<String> {
        let marked: Vec<&String> = self
            .queued
            .iter()
            .filter(|id| self.marked.contains(id))
            .collect();
        let picked = if marked.is_empty() {
            self.queued.iter().collect()
        } else {
            marked
        };
        if !self.order.is_empty() {
            // `queued` already holds the human's order.
            return picked.into_iter().cloned().collect();
        }
        self.handed_in(picked)
    }

    /// `picked` in talita's offer order, in-flight first, each waiting task
    /// after the tasks it waits on.
    fn handed_in(&self, mut picked: Vec<&String>) -> Vec<String> {
        picked.sort_by_key(|id| {
            self.offer
                .iter()
                .position(|offered| offered == *id)
                .unwrap_or(usize::MAX)
        });
        let (mut first, rest): (Vec<&String>, Vec<&String>) = picked
            .into_iter()
            .partition(|id| self.in_flight.contains(id));
        first.extend(rest);
        self.after_dependencies(first)
    }

    /// `first` in its order, each waiting task moved after the tasks it waits
    /// on.
    fn after_dependencies(&self, first: Vec<&String>) -> Vec<String> {
        // A task that waits is handed over after each task it waits on. In-flight
        // work is resumed whatever its dependencies say.
        let mut handed: Vec<String> = Vec::new();
        let mut later: Vec<&String> = Vec::new();
        for id in first {
            if self.in_flight.contains(id) || self.unmet(id, &handed).is_empty() {
                handed.push(id.clone());
            } else {
                later.push(id);
            }
        }
        handed.extend(later.into_iter().cloned());
        handed
    }

    /// The tasks `id` waits on that are not in `handed`, nor members of a
    /// batch in `handed`.
    fn unmet<'a>(&'a self, id: &str, handed: &[String]) -> Vec<&'a str> {
        self.waits
            .get(id)
            .into_iter()
            .flatten()
            .filter(|dep| {
                !handed.contains(dep)
                    && !handed.iter().any(|id| {
                        self.batches
                            .get(id)
                            .is_some_and(|batch| batch.tasks.contains(dep))
                    })
            })
            .map(String::as_str)
            .collect()
    }

    /// Why `s` refuses the hand-over: a waiting task handed over without a
    /// task it waits on, as `TSK21 waits on TSK20: mark it too`.
    fn missing_dependency(&self) -> Option<String> {
        let handed = self.starting_tasks();
        handed
            .iter()
            .filter(|id| !self.in_flight.contains(id))
            .find_map(|id| {
                let unmet = self.unmet(id, &handed);
                (!unmet.is_empty())
                    .then(|| format!("{id} waits on {}: mark it too", unmet.join(", ")))
            })
    }

    /// Handle a key while the crew-size selector is open: the cursor moves
    /// over the sizes, enter picks the size under it, and esc closes it.
    fn crew_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('?') => self.help = true,
            KeyCode::Esc => self.crew_cursor = None,
            KeyCode::Up | KeyCode::Char('k') => self.move_crew(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_crew(1),
            KeyCode::Enter => {
                if !self.crew_unsized
                    && let Some(cursor) = self.crew_cursor.take()
                {
                    self.set_crew(cursor + 1);
                }
            }
            _ => {}
        }
    }

    /// Handle a key while a choice covers the sidebar.
    fn choice_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('?') => self.help = true,
            KeyCode::Esc => self.close_choice(),
            KeyCode::Up | KeyCode::Char('k') => self.move_choice(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_choice(1),
            // Enter picks only what can be picked: while a catalogue is read,
            // or when a harness switch failed, enter does nothing.
            KeyCode::Enter => self.pick(),
            _ => {}
        }
    }

    /// Handle a key while the id input is open. `esc` goes back to the list;
    /// enter picks the id once it has the shape of a model id.
    fn typing_key(&mut self, key: KeyEvent) {
        let Some(choice) = self.choice.as_mut() else {
            return;
        };
        if key.code == KeyCode::Esc {
            choice.state = choice.before_typing.take().unwrap_or(ChoiceState::Listed);
            return;
        }
        let agent = choice.agent;
        let field = choice.field.field();
        let ChoiceState::Typing(text) = &mut choice.state else {
            return;
        };
        match key.code {
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                text.push(character)
            }
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Enter if field == Some(Field::Effort) && pick::is_typed_level(text) => {
                let level = text.trim().to_string();
                self.store_effort(agent, &level, false);
                self.close_choice();
            }
            KeyCode::Enter if field == Some(Field::Model) && pick::is_typed_id(text) => {
                let model = text.trim().to_string();
                let levels = self.levels_of(agent, &model);
                self.set_model(agent, model, levels.as_deref());
                self.close_choice();
            }
            _ => {}
        }
    }

    /// Handle a mouse event. The wheel scrolls what is under the pointer by
    /// `WHEEL_ROWS` a notch: the sidebar's rows, the queue, or a picker's
    /// entries. A left click picks a sidebar row, a queue row or a picker entry;
    /// a second click on the row the cursor is on answers as `enter` does (a
    /// sidebar row opens its choice) or as `space` does (a queue row marks its
    /// task). A click anywhere else does nothing.
    ///
    /// The regions are the ones the last frame drew. While the help or the id
    /// input takes the keys, the pointer waits for them. A move or a drag, and
    /// a button's release, change nothing: they answer `Idle`, so a pointer
    /// passing over the window costs no redraw.
    pub fn on_mouse(&mut self, mouse: MouseEvent) -> Action {
        if self.help || self.typing() {
            return Action::Idle;
        }
        let at = Position::new(mouse.column, mouse.row);
        let step = match mouse.kind {
            MouseEventKind::ScrollDown => WHEEL_ROWS,
            MouseEventKind::ScrollUp => -WHEEL_ROWS,
            MouseEventKind::Down(MouseButton::Left) => return self.click(at),
            _ => return Action::Idle,
        };
        if self.choice.is_some() {
            if self.hits.choice.area.contains(at) {
                self.move_choice(step);
            }
        } else if self.crew_cursor.is_some() {
            if self.hits.crew.area.contains(at) {
                self.move_crew(step);
            }
        } else if self.audit.is_some() {
            if self.hits.audit.contains(at) {
                self.move_audit(step);
            }
        } else if self.hits.sidebar.contains(at) {
            // The pointer takes the focus, as a click does.
            self.focus = Focus::Configuration;
            self.move_cursor(step);
        } else if self.hits.queue_area.contains(at) && !self.queued.is_empty() {
            self.focus = Focus::Queue;
            self.move_queue(step);
        }
        Action::Redraw
    }

    /// Answer a left click at `at` from the regions the last frame drew.
    fn click(&mut self, at: Position) -> Action {
        if self.choice.is_some() {
            if let Some(index) = hit(&self.hits.choice.entries, at) {
                let cursor = self.choice.as_ref().map_or(0, |choice| choice.cursor);
                if index == cursor {
                    self.pick();
                } else {
                    self.move_choice(index as isize - cursor as isize);
                }
            }
            return Action::Redraw;
        }
        if self.crew_cursor.is_some() {
            if let Some(index) = hit(&self.hits.crew.entries, at) {
                if self.crew_cursor == Some(index) && !self.crew_unsized {
                    if let Some(cursor) = self.crew_cursor.take() {
                        self.set_crew(cursor + 1);
                    }
                } else {
                    self.crew_cursor = Some(index);
                    self.crew_unsized = false;
                }
            }
            return Action::Redraw;
        }
        if self.audit.is_some() {
            if let Some(row) = hit(&self.hits.audit_rows, at) {
                // The second click on the row the cursor is on opens or closes
                // its run, as `enter` does on it.
                let selected = self.audit.as_ref().is_some_and(|audit| audit.cursor == row);
                if let Some(audit) = &mut self.audit {
                    audit.cursor = row;
                }
                if selected {
                    self.open_audit_row();
                }
            }
            return Action::Redraw;
        }
        if let Some(row) = hit(&self.hits.picks, at) {
            // The second click on the row the cursor is on opens its choice,
            // as `enter` does on it.
            let selected = self.focus == Focus::Configuration && self.cursor == row;
            self.focus = Focus::Configuration;
            self.cursor = row;
            if selected {
                self.open_choice();
            }
        } else if let Some(task) = hit(&self.hits.queue, at) {
            // The second click on the task the cursor is on marks it, as
            // `space` does on it.
            let selected = self.focus == Focus::Queue && self.queue_cursor == task;
            self.focus = Focus::Queue;
            self.queue_cursor = task;
            if selected {
                self.mark_cursor();
            }
        }
        Action::Redraw
    }

    /// Draw the window. `now` is the instant holds are measured at, and `tick`
    /// is the frame the spinner shows.
    pub fn draw(&mut self, frame: &mut Frame, runtime: &RuntimeRead, now: &str, tick: usize) {
        // The regions are the ones this frame draws: a click answers to them.
        self.hits = Hits::default();
        // The queue `s` starts the orchestrator over is the one drawn: the
        // claimable work no agent holds, in order. Held, done and stuck tasks
        // are rows of the stack, never picked.
        self.queued = match runtime {
            RuntimeRead::Record(runtime) => runtime
                .queue
                .iter()
                .filter(|item| is_pickable(runtime, item))
                .map(|item| item.id.clone())
                .collect(),
            _ => Vec::new(),
        };
        self.in_flight = match runtime {
            RuntimeRead::Record(runtime) => runtime
                .queue
                .iter()
                .filter(|item| {
                    is_pickable(runtime, item)
                        && matches!(stage_of(runtime, item), Stage::Running | Stage::Waiting)
                })
                .map(|item| item.id.clone())
                .collect(),
            _ => Vec::new(),
        };
        self.runs = matches!(runtime, RuntimeRead::Record(runtime) if runtime.stamp.runs);
        // A live run draws its stack. Before one, the order the human set
        // holds; a task it does not name goes first when in flight, last
        // otherwise; each waiting task after its dependencies.
        if self.runs {
        } else if !self.order.is_empty() {
            let order = &self.order;
            let in_flight = &self.in_flight;
            self.queued
                .sort_by_key(|id| match order.iter().position(|o| o == id) {
                    Some(at) => (1, at),
                    None if in_flight.contains(id) => (0, 0),
                    None => (2, 0),
                });
            self.queued = self.after_dependencies(self.queued.iter().collect());
        } else {
            // Before a run the rows show what `s` hands over.
            self.queued = self.handed_in(self.queued.iter().collect());
        }
        self.waiting = match runtime {
            RuntimeRead::Record(runtime) => runtime.waiting().count(),
            _ => 0,
        };
        // The queue keeps the keys only while it has a task to pick, and its
        // cursor stays on a row it has.
        if self.queued.is_empty() {
            self.focus = Focus::Configuration;
        }
        self.queue_cursor = self.queue_cursor.min(self.queued.len().saturating_sub(1));
        // The footer is one line, or two when its keys do not fit on one. A
        // window too narrow for the sidebar draws no agent, so the choice is
        // off before the footer is measured; a window wide enough holds the
        // footer on one line whatever the choice is.
        let area = frame.area();
        if area.width < SIDEBAR_MIN_WIDTH {
            self.agents_drawn = false;
            self.mux_drawn = false;
        }
        let footer_rows = if area.height <= 8 { 1 } else { 2 };
        let footer_rows = self.footer_lines(area.width, footer_rows).len();
        let mut note = self.note_lines(area.width);
        let note_rows = u16::try_from(note.len()).unwrap_or(u16::MAX);
        let screen = screen(area, note_rows, u16::try_from(footer_rows).unwrap_or(2));
        frame.render_widget(self.title_line(screen.title.width, runtime), screen.title);
        if let Some(area) = screen.announcement {
            frame.render_widget(self.hidden_line(area.width), area);
        }
        match screen.sidebar {
            Some(area) => {
                let (agents, mux) = self.config_pane(frame, area);
                self.agents_drawn = agents;
                self.mux_drawn = mux;
            }
            None => {
                self.agents_drawn = false;
                self.mux_drawn = false;
            }
        }
        match runtime {
            _ if self.audit.is_some() => self.audit_pane(frame, screen.flow),
            RuntimeRead::Record(runtime) => self.flow(frame, screen.flow, runtime, now, tick),
            RuntimeRead::Absent => self.empty_pane(frame, screen.flow, FLOW_TITLE, FLOW_EMPTY),
            RuntimeRead::Unreadable(error) => {
                self.unreadable_pane(frame, screen.flow, FLOW_UNREADABLE, error)
            }
            RuntimeRead::Talita(error) => {
                self.unreadable_pane(frame, screen.flow, FLOW_NO_QUEUE, error)
            }
        }
        if let Some(area) = screen.note {
            // A note longer than the window keeps its last rows under a line
            // that says the rest is cut: the prompt to send by hand is the last
            // thing the note says, so that is what a short window must keep.
            let room = usize::from(area.height);
            if note.len() > room {
                note.drain(..note.len() - room.saturating_sub(1));
                note.insert(
                    0,
                    Line::from(Span::styled(format!(" {NOTE_CUT}"), self.theme.text.dim)),
                );
            }
            frame.render_widget(Paragraph::new(note), area);
        }
        frame.render_widget(
            Line::from(chrome::rule(screen.rule.width, &self.theme)),
            screen.rule,
        );
        let lines = self.footer_lines(screen.footer.width, screen.footer.height);
        frame.render_widget(Paragraph::new(lines), screen.footer);
        if self.help {
            self.help_pane(frame, frame.area());
        } else if self.choice.is_some() {
            self.choice_pane(frame, frame.area());
        } else if self.crew_cursor.is_some() {
            self.crew_pane(frame, frame.area());
        }
    }

    /// The configuration: the sidebar's content, with the cursor on an agent
    /// or on the mux.
    ///
    /// A pane too short for a box gives the box up and keeps the words, as the
    /// main pane does. Returns whether the agents group and the mux group —
    /// the cursor's rows — are on screen.
    fn config_pane(&mut self, frame: &mut Frame, area: Rect) -> (bool, bool) {
        if area.height == 0 || area.width == 0 {
            return (false, false);
        }
        self.hits.sidebar = area;
        let (inner, width, height) = if area.height >= 3 && area.width >= 4 {
            let block = chrome::pane(SIDEBAR_TITLE, Icon::Config, self.icons, false, &self.theme)
                .style(self.theme.chrome.surface);
            let inner = block.inner(area);
            frame.render_widget(block, area);
            (inner, inner.width, inner.height)
        } else {
            (area, area.width, area.height)
        };
        let cursor = if self.session().is_some() && self.focus == Focus::Configuration {
            self.cursor
        } else {
            usize::MAX
        };
        let mut config = self.config.clone();
        if let Some(session) = self.session() {
            for warning in unknown_level_warnings(session, &self.levels, |harness| {
                self.levels_reading.iter().any(|(name, _)| *name == harness)
            }) {
                if !config.warnings.contains(&warning) {
                    config.warnings.push(warning);
                }
            }
        }
        let drawn = sidebar::lines(
            &config,
            self.session(),
            &self.levels,
            &self.theme,
            self.icons,
            usize::from(width),
            usize::from(height),
            cursor,
        );
        // Each line of a cursor's row is a row a click picks.
        self.hits.picks = drawn
            .picks
            .iter()
            .filter_map(|(line, pick)| {
                let line = u16::try_from(*line)
                    .ok()
                    .filter(|line| *line < inner.height)?;
                let rect = Rect {
                    x: inner.x,
                    y: inner.y + line,
                    width: inner.width,
                    height: 1,
                };
                Some((rect, *pick))
            })
            .collect();
        frame.render_widget(
            Paragraph::new(drawn.lines).style(self.theme.chrome.surface),
            inner,
        );
        (drawn.agents, drawn.mux)
    }

    /// The configuration as loaded, when the file parsed.
    fn session(&self) -> Option<&Config> {
        self.session.as_ref()
    }

    /// The row the cursor is on, when the configuration has it: an agent's
    /// field, or the mux.
    fn cursor_row(&self) -> Option<sidebar::CursorRow> {
        sidebar::row_at(self.session()?, self.cursor)
    }

    /// Whether the cursor's row is on screen: the cursor must not act on a
    /// row the pane does not draw.
    fn cursor_drawn(&self) -> bool {
        match self.cursor_row() {
            Some(sidebar::CursorRow::Agent(..)) => self.agents_drawn,
            Some(sidebar::CursorRow::Mux) => self.mux_drawn,
            None => false,
        }
    }

    /// Whether `enter` has a choice to open: the cursor is on a row that is
    /// drawn.
    fn can_choose(&self) -> bool {
        self.cursor_drawn()
    }

    /// Move the cursor over the rows drawn, and no further: each agent's
    /// fields, then the mux when its group is on screen.
    fn move_cursor(&mut self, delta: isize) {
        let Some(config) = self.session() else {
            return;
        };
        let rows = match (self.agents_drawn, self.mux_drawn) {
            (false, _) => 0,
            (true, false) => sidebar::mux_cursor(config),
            (true, true) => sidebar::pick_rows(config),
        };
        if rows == 0 {
            return;
        }
        let next = self.cursor as isize + delta;
        self.cursor = next.clamp(0, rows as isize - 1) as usize;
    }

    /// Read the configuration again, and start the session over from it.
    ///
    /// The file is the session's start, so the picks made this session are
    /// dropped and the sidebar shows the file as it is now. This is the
    /// configuration only. The runtime record is already read on every redraw,
    /// and a catalogue is read when a choice opens.
    fn reload(&mut self) {
        self.config = config::load(self.home.as_deref());
        self.session = session_of(&self.config.state);
        self.parked.clear();
        self.marked.clear();
        self.order.clear();
        self.cursor = match self.session() {
            Some(config) => self
                .cursor
                .min(sidebar::pick_rows(config).saturating_sub(1)),
            None => 0,
        };
        // The reloaded crew's command harnesses are read again, as at launch:
        // a hand-edited harness brings its own models' levels.
        self.read_levels();
    }

    /// Open the choice of the cursor's row.
    ///
    /// A harness is listed from the table, and an effort from its harness's
    /// levels. A model is read off the window's thread: the choice opens at
    /// once and says it is reading, and takes the list — or the error — when
    /// the harness's tool answers. A tool that hangs is bounded by
    /// [`Catalog::read`], and the window keeps drawing and taking keys
    /// meanwhile.
    fn open_choice(&mut self) {
        if !self.can_choose() {
            return;
        }
        let Some(row) = self.cursor_row() else {
            return;
        };
        match row {
            sidebar::CursorRow::Agent(agent, Field::Harness) => self.open_harness_choice(agent),
            sidebar::CursorRow::Agent(agent, Field::Model) => self.open_model_choice(agent),
            sidebar::CursorRow::Agent(agent, Field::Effort) => self.open_effort_choice(agent),
            sidebar::CursorRow::Mux => self.open_mux_choice(),
        }
    }

    /// Open the mux choice: the three kinds a configuration may name, with the
    /// kind in force under the cursor.
    fn open_mux_choice(&mut self) {
        let entries: Vec<Entry> = MuxKind::names()
            .iter()
            .map(|kind| Entry::new(kind, true))
            .collect();
        let cursor = entries
            .iter()
            .position(|entry| entry.text == self.mux_kind().as_str())
            .unwrap_or(0);
        self.help = false;
        self.choice = Some(Choice {
            // The mux is no agent's: nothing reads an agent's row for it.
            agent: usize::MAX,
            title: Pick::Mux.label().to_string(),
            icon: Icon::Config,
            field: Pick::Mux,
            entries,
            catalog: Catalog::default(),
            cursor,
            state: ChoiceState::Listed,
            before_typing: None,
        });
    }

    /// The `[mux] kind` in force: the file's, or the one picked this session.
    /// A window with no configuration to read starts from `auto`, and `s`
    /// refuses it for the gaps it names.
    fn mux_kind(&self) -> MuxKind {
        self.session()
            .map(|config| config.mux.kind)
            .unwrap_or(MuxKind::Auto)
    }

    /// Open the crew-size selector, with its cursor on the crew in force. A
    /// window with no configuration has no crew to size. A crew no size names
    /// (an orchestrator and a reviewer, say) has no size in force: the cursor
    /// starts on the first size, unpicked, and enter waits for a move.
    fn open_crew(&mut self) {
        let Some(size) = self.session().map(crew_size_of) else {
            return;
        };
        self.crew_unsized = size.is_none();
        self.crew_cursor = Some(size.unwrap_or(1) - 1);
    }

    /// Move the crew-size selector's cursor over the three sizes. A real move is
    /// the first pick of a crew no size names; a move at the end of the list is
    /// no move and leaves it unpicked.
    fn move_crew(&mut self, delta: isize) {
        if let Some(cursor) = self.crew_cursor.as_mut() {
            let last = CREW_ORDER.len() as isize - 1;
            let moved = (*cursor as isize + delta).clamp(0, last) as usize;
            if moved != *cursor {
                *cursor = moved;
                self.crew_unsized = false;
            }
        }
    }

    /// Set the session's crew to the roles of `size`.
    ///
    /// A role the crew keeps keeps its values. A role it takes back comes with
    /// the values it was taken off with, else the file's, else the defaults.
    /// A role it leaves off is parked, not lost. The file is not written.
    fn set_crew(&mut self, size: usize) {
        let wanted = crew_roles(size);
        let file = session_of(&self.config.state).unwrap_or_default();
        // The mux row moves with the crew's size: the cursor that was on it
        // stays on it, not on the agent's row that takes its index.
        let on_mux = matches!(self.cursor_row(), Some(sidebar::CursorRow::Mux));
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let mut agents = Vec::new();
        for role in CREW_ORDER {
            let present = take_role(&mut session.agents, role);
            if !wanted.contains(&role) {
                if let Some(agent) = present {
                    self.parked.push(agent);
                }
                continue;
            }
            agents.extend(
                present
                    .or_else(|| take_role(&mut self.parked, role))
                    .or_else(|| agent_of(&file.agents, role))
                    .or_else(|| agent_of(&Config::default().agents, role)),
            );
        }
        session.agents = agents;
        if on_mux {
            self.cursor = sidebar::mux_cursor(session);
        } else {
            let rows = sidebar::pick_rows(session);
            self.cursor = self.cursor.min(rows.saturating_sub(1));
        }
    }

    /// Open the harness choice: every harness the table holds, and one the
    /// machine does not have listed dim and unpickable.
    fn open_harness_choice(&mut self, agent: usize) {
        let Some(current) = self
            .session()
            .and_then(|config| config.agents.get(agent))
            .map(|row| row.harness.clone())
        else {
            return;
        };
        let entries: Vec<Entry> = HARNESSES
            .iter()
            .map(|harness| Entry::new(harness.name, self.installed(harness)))
            .collect();
        let cursor = entries
            .iter()
            .position(|entry| entry.text == current)
            .unwrap_or(0);
        self.show(agent, Field::Harness, entries, cursor, ChoiceState::Listed);
    }

    /// Open the model choice, reading the agent's harness's catalogue beside
    /// the window: the models are the ids the harness's own command prints —
    /// `opencode models` for opencode.
    fn open_model_choice(&mut self, agent: usize) {
        let Some(harness) = self
            .session()
            .and_then(|config| config.agents.get(agent))
            .and_then(|row| harness::find(&row.harness))
        else {
            return;
        };
        let reading = self.read_catalog(harness);
        self.reading = Some(reading);
        self.show(agent, Field::Model, Vec::new(), 0, ChoiceState::Reading);
    }

    /// Open the effort choice: the levels the agent's model takes, read from
    /// its harness's catalogue beside the window.
    fn open_effort_choice(&mut self, agent: usize) {
        let Some(harness) = self
            .session()
            .and_then(|config| config.agents.get(agent))
            .and_then(|row| harness::find(&row.harness))
        else {
            return;
        };
        let reading = self.read_catalog(harness);
        self.reading = Some(reading);
        self.show(agent, Field::Effort, Vec::new(), 0, ChoiceState::Reading);
    }

    /// Whether a harness is on the machine. A harness the machine does not
    /// have cannot run, so it cannot be picked.
    fn installed(&self, harness: &Harness) -> bool {
        #[cfg(test)]
        {
            if let Some(present) = self.present {
                return present(harness);
            }
        }
        harness.on_path()
    }

    /// Open a choice for an agent's field, on the entries and the cursor given.
    fn show(
        &mut self,
        agent: usize,
        field: Field,
        entries: Vec<Entry>,
        cursor: usize,
        state: ChoiceState,
    ) {
        let Some((title, role)) = self
            .session()
            .and_then(|config| config.agents.get(agent))
            .map(|row| (format!("{} {}", row.role.as_str(), field.label()), row.role))
        else {
            return;
        };
        self.help = false;
        self.choice = Some(Choice {
            agent,
            title,
            icon: role_icon(role),
            field: Pick::Field(field),
            entries,
            catalog: Catalog::default(),
            cursor,
            state,
            before_typing: None,
        });
    }

    /// Read a harness's catalogue beside the window.
    ///
    /// The ids come from the harness's own model command — `opencode models`
    /// for opencode — and the levels from `model.list` when it answers.
    fn read_catalog(&self, harness: &'static Harness) -> JoinHandle<Result<Catalog, String>> {
        #[cfg(test)]
        {
            if let Some(tool) = self.catalog_tool.clone() {
                return std::thread::spawn(move || {
                    let tool = tool.to_string_lossy();
                    match harness.models {
                        // A curated harness has no command to run: a test's
                        // tool stands in for the list it prints.
                        harness::Models::Curated(_) => Catalog::read_command(
                            &tool,
                            &[],
                            harness::Listing::Lines,
                            crate::catalog::READ_BOUND,
                        ),
                        harness::Models::Command { .. } => {
                            Catalog::read_with(harness, &tool, crate::catalog::READ_BOUND)
                        }
                    }
                });
            }
        }
        std::thread::spawn(move || Catalog::read(harness))
    }

    /// Read the crew's command harnesses' catalogues beside the window.
    ///
    /// The table curates some harnesses' models, and those are known from the
    /// start; a command harness's models are known only once its own command
    /// answers. The read is beside the window, so no key waits on a tool, and
    /// it runs at launch and on `r`: a model that takes no level is then no
    /// false effort gap.
    pub fn read_levels(&mut self) {
        self.read_levels_of(|_| true);
    }

    /// Read beside the window the catalogue of each command harness the crew
    /// names that `want` takes, each harness once.
    fn read_levels_of(&mut self, want: impl Fn(&str) -> bool) {
        let Some(config) = self.session() else {
            return;
        };
        let mut harnesses: Vec<&'static Harness> = Vec::new();
        for agent in &config.agents {
            let Some(harness) = harness::find(&agent.harness) else {
                continue;
            };
            if !matches!(harness.models, harness::Models::Command { .. }) {
                continue;
            }
            if !want(harness.name) {
                continue;
            }
            if harnesses.iter().any(|read| read.name == harness.name) {
                continue;
            }
            harnesses.push(harness);
        }
        self.levels_reading = harnesses
            .into_iter()
            .map(|harness| (harness.name, self.read_catalog(harness)))
            .collect();
    }

    /// The harnesses of the session's agents whose catalogue read failed: the
    /// one set `s` reads again and the footer offers `s retry` for.
    fn failed_harnesses(&self) -> Vec<String> {
        self.session()
            .map(|config| {
                config
                    .agents
                    .iter()
                    .map(|agent| agent.harness.clone())
                    .filter(|harness| self.levels.failure(harness.as_str()).is_some())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Read again the catalogues whose read failed, and say whether any is
    /// being read. `s` is where the user already is, so the retry is there:
    /// `r` would drop the picks and marks they made this session.
    fn retry_failed_levels(&mut self) -> bool {
        let failed = self.failed_harnesses();
        if failed.is_empty() {
            return false;
        }
        self.read_levels_of(move |harness| failed.iter().any(|name| name.as_str() == harness));
        true
    }

    /// Whether the crew's catalogues are being read.
    pub fn levels_pending(&self) -> bool {
        !self.levels_reading.is_empty()
    }

    /// Keep the catalogues that have answered, without waiting on a tool: one
    /// that failed keeps its reason, so the next refusal names it. Returns
    /// whether any answered, so the caller can draw at once.
    pub fn poll_levels(&mut self) -> bool {
        if self.levels_reading.is_empty() {
            return false;
        }
        let mut waiting = Vec::new();
        let mut answered = false;
        for (harness, reading) in std::mem::take(&mut self.levels_reading) {
            if !reading.is_finished() {
                waiting.push((harness, reading));
                continue;
            }
            answered = true;
            match reading.join() {
                Ok(Ok(catalog)) => self.levels.insert(harness, catalog),
                Ok(Err(why)) => self.levels.fail(harness, why),
                Err(_) => self
                    .levels
                    .fail(harness, "the catalog reader stopped".to_string()),
            }
        }
        self.levels_reading = waiting;
        answered
    }

    /// Whether a choice is waiting on a catalogue.
    pub fn catalog_pending(&self) -> bool {
        self.reading.is_some()
    }

    /// Take the catalogue when the read has finished, without waiting on it.
    ///
    /// Returns whether the read finished, so the caller can draw at once. A
    /// choice the human closed while the read ran stays closed: its answer is
    /// dropped, not reopened.
    pub fn poll_choice(&mut self) -> bool {
        let Some(reading) = self.reading.as_ref() else {
            return false;
        };
        if !reading.is_finished() {
            return false;
        }
        let reading = self.reading.take().expect("the read in flight");
        let loaded = reading
            .join()
            .unwrap_or_else(|_| Err("the model catalog reader stopped".to_string()));
        match self.choice.as_ref().and_then(|choice| choice.field.field()) {
            Some(Field::Harness) => self.finish_switch(loaded),
            Some(Field::Effort) => self.fill_effort(loaded),
            Some(Field::Model) => self.fill_choice(loaded),
            // The mux reads no catalogue.
            None => {}
        }
        true
    }

    /// Close the choice, abandoning a read in flight with it.
    fn close_choice(&mut self) {
        self.choice = None;
        self.reading = None;
    }

    /// Put a catalogue — or the reason there is none — in the open model
    /// choice.
    ///
    /// The list is the catalogue's models, with `type an id…` last. The cursor
    /// starts on the model in force, so a pick is a move from where the
    /// configuration is rather than from the top of the list.
    fn fill_choice(&mut self, loaded: Result<Catalog, String>) {
        let Some(agent) = self.choice.as_ref().map(|choice| choice.agent) else {
            return;
        };
        let current = self
            .session()
            .and_then(|config| config.agents.get(agent))
            .map(|row| row.model.clone())
            .unwrap_or_default();
        let harness = self.harness_of(agent);
        let (catalog, state) = match loaded {
            Ok(catalog) => {
                if let Some(harness) = harness {
                    self.levels.insert(harness, catalog.clone());
                }
                let state = if catalog.ids().is_empty() {
                    ChoiceState::Empty
                } else {
                    ChoiceState::Listed
                };
                (catalog, state)
            }
            Err(error) => (Catalog::default(), ChoiceState::Failed(error)),
        };
        let entries: Vec<Entry> = catalog
            .ids()
            .into_iter()
            .map(|model| Entry::new(model, true))
            .chain([Entry::new(pick::TYPE_AN_ID, true)])
            .collect();
        let cursor = catalog.index_of(&current).unwrap_or(0);
        if let Some(choice) = self.choice.as_mut() {
            choice.entries = entries;
            choice.catalog = catalog;
            choice.cursor = cursor;
            choice.state = state;
        }
    }

    /// Put the levels of the open effort choice's model in it, from the
    /// catalogue the read brought, or the reason there are none.
    ///
    /// The list is the model's levels, with the level in force under the
    /// cursor. A model that takes none says so in place of a list; a model the
    /// catalogue does not list is offered the harness's levels, `none` and
    /// `type a level…`.
    fn fill_effort(&mut self, loaded: Result<Catalog, String>) {
        let Some(agent) = self.choice.as_ref().map(|choice| choice.agent) else {
            return;
        };
        let Some((harness, model, effort)) = self.session().and_then(|config| {
            let row = config.agents.get(agent)?;
            Some((row.harness.clone(), row.model.clone(), row.effort.clone()))
        }) else {
            return;
        };
        let (entries, cursor, state) = match loaded {
            Ok(catalog) => {
                // A model the catalogue does not list has no levels of its own:
                // it is offered the harness's, then `none` and a typed level. A
                // listed model is offered its levels.
                let offered = match catalog.efforts_of(&model) {
                    _ if model.is_empty() => Vec::new(),
                    // A model that takes no level is offered none to pick.
                    Some([]) => Vec::new(),
                    Some(levels) => levels.to_vec(),
                    None => catalog.unlisted_choices(),
                };
                self.levels.insert(&harness, catalog);
                if offered.is_empty() {
                    (Vec::new(), 0, ChoiceState::Empty)
                } else {
                    let wanted = effort.as_deref().map(pick::effort_word);
                    let cursor = offered
                        .iter()
                        .position(|level| Some(level.as_str()) == wanted)
                        .unwrap_or(0);
                    let entries = offered
                        .iter()
                        .map(|level| Entry::new(level, true))
                        .collect();
                    (entries, cursor, ChoiceState::Listed)
                }
            }
            Err(error) => (Vec::new(), 0, ChoiceState::Failed(error)),
        };
        if let Some(choice) = self.choice.as_mut() {
            choice.entries = entries;
            choice.cursor = cursor;
            choice.state = state;
        }
    }

    /// Finish a harness switch once the new harness's catalogue has answered.
    ///
    /// The model and the effort are checked against the new harness's list
    /// before the switch is saved, so the configuration never keeps a model its
    /// harness does not list.
    fn finish_switch(&mut self, loaded: Result<Catalog, String>) {
        let Some((agent, name)) = self.entry_under_cursor() else {
            return;
        };
        match loaded {
            Ok(catalog) => {
                self.close_choice();
                let Some(target) = harness::find(&name) else {
                    return;
                };
                self.levels.insert(target.name, catalog.clone());
                self.change(move |config| {
                    if let Some(row) = config.agents.get_mut(agent) {
                        pick::switch_harness(row, target, &catalog);
                    }
                });
            }
            Err(error) => self.set_state(ChoiceState::Failed(error)),
        }
    }

    /// Set the open choice's state, when a choice is open.
    fn set_state(&mut self, state: ChoiceState) {
        if let Some(choice) = self.choice.as_mut() {
            choice.state = state;
        }
    }

    /// Open the id input over the open choice, keeping the state it opened
    /// from for esc.
    fn open_typing(&mut self) {
        if let Some(choice) = self.choice.as_mut() {
            choice.before_typing = Some(choice.state.clone());
            choice.state = ChoiceState::Typing(String::new());
        }
    }

    /// The agent of the open choice, and the text of the entry under its
    /// cursor.
    fn entry_under_cursor(&self) -> Option<(usize, String)> {
        let choice = self.choice.as_ref()?;
        let entry = choice.entries.get(choice.cursor)?;
        Some((choice.agent, entry.text.clone()))
    }

    /// Pick what the open choice's cursor is on, when it can be picked.
    fn pick(&mut self) {
        let Some(choice) = self.choice.as_ref() else {
            return;
        };
        if !choice.pickable() {
            return;
        }
        match choice.field {
            Pick::Field(Field::Harness) => self.pick_harness(),
            Pick::Field(Field::Model) => self.pick_model(),
            Pick::Field(Field::Effort) => self.pick_effort(),
            Pick::Mux => self.pick_mux(),
        }
    }

    /// Pick the mux kind under the cursor. The pick is the session's, as an
    /// agent's pick is: the file is not written.
    fn pick_mux(&mut self) {
        let Some(kind) = self
            .entry_under_cursor()
            .and_then(|(_, text)| MuxKind::named(&text))
        else {
            return;
        };
        self.change(move |config| config.mux.kind = kind);
        self.close_choice();
    }

    /// Pick the harness under the cursor. A harness that is not the one in
    /// force is switched once its catalogue has answered: its models decide
    /// what the switch keeps.
    fn pick_harness(&mut self) {
        let Some((agent, name)) = self.entry_under_cursor() else {
            return;
        };
        let Some(target) = harness::find(&name) else {
            return;
        };
        let current = self
            .session()
            .and_then(|config| config.agents.get(agent))
            .map(|row| row.harness.clone());
        if current.as_deref() == Some(name.as_str()) {
            self.close_choice();
            return;
        }
        let reading = self.read_catalog(target);
        self.reading = Some(reading);
        self.set_state(ChoiceState::Reading);
    }

    /// Pick the model under the cursor. `type an id…` opens the id input
    /// instead.
    fn pick_model(&mut self) {
        let Some((agent, model)) = self.entry_under_cursor() else {
            return;
        };
        if model == pick::TYPE_AN_ID {
            self.open_typing();
            return;
        }
        let levels = self
            .choice
            .as_ref()
            .and_then(|choice| choice.catalog.efforts_of(&model))
            .map(<[String]>::to_vec);
        self.set_model(agent, model, levels.as_deref());
        self.close_choice();
    }

    /// Pick the effort under the cursor. `type a level…` opens the level input
    /// instead.
    fn pick_effort(&mut self) {
        let Some((agent, entry)) = self.entry_under_cursor() else {
            return;
        };
        if entry == pick::TYPE_A_LEVEL {
            self.open_typing();
            return;
        }
        // A model that takes no level stores `none` as no level, as an
        // unlisted model does.
        let listed = self.effort_listed(agent) && !self.takes_none_of(agent);
        self.store_effort(agent, &entry, listed);
        self.close_choice();
    }

    /// Whether an agent's model runs with no level, as its catalogue reads.
    fn takes_none_of(&self, agent: usize) -> bool {
        self.session()
            .and_then(|config| config.agents.get(agent))
            .is_some_and(|row| self.levels.takes_none(row))
    }

    /// Save an agent's effort as a picked entry: `none` on a model the
    /// catalogue does not list is stored as no effort (see
    /// [`pick::stored_effort`]).
    fn store_effort(&mut self, agent: usize, entry: &str, listed: bool) {
        let effort = pick::stored_effort(entry, listed);
        self.change(move |config| {
            if let Some(row) = config.agents.get_mut(agent) {
                row.effort = Some(effort);
            }
        });
    }

    /// Whether the catalogue lists the model an agent runs, so its levels are
    /// known.
    fn effort_listed(&self, agent: usize) -> bool {
        self.session()
            .and_then(|config| config.agents.get(agent))
            .and_then(|row| self.levels.catalog(&row.harness)?.efforts_of(&row.model))
            .is_some()
    }

    /// Save an agent's model. The effort stays only when the model takes it:
    /// `levels` are the model's, and `None` when they are not known, which
    /// clears it.
    fn set_model(&mut self, agent: usize, model: String, levels: Option<&[String]>) {
        self.change(move |config| {
            if let Some(row) = config.agents.get_mut(agent) {
                if !pick::keeps_effort(row.effort.as_deref(), levels) {
                    row.effort = None;
                }
                row.model = model.clone();
            }
        });
    }

    /// The levels an agent's model takes, as the reads so far have them: none
    /// when the harness's catalogue has not listed the model, or lists it
    /// without its levels.
    fn levels_of(&self, agent: usize, model: &str) -> Option<Vec<String>> {
        self.session()
            .and_then(|config| config.agents.get(agent))
            .and_then(|row| self.levels.catalog(&row.harness))
            .and_then(|catalog| catalog.efforts_of(model))
            .map(<[String]>::to_vec)
    }

    /// The harness an agent runs in, when the table holds it.
    fn harness_of(&self, agent: usize) -> Option<&'static str> {
        let name = self.session()?.agents.get(agent)?.harness.clone();
        harness::find(&name).map(|harness| harness.name)
    }

    /// Apply one pick to the session's crew. The file is not written: a pick
    /// lasts the session, and a reload starts the session over from the file.
    fn change(&mut self, change: impl FnOnce(&mut Config)) {
        if let Some(session) = self.session.as_mut() {
            change(session);
        }
    }

    /// Move the open choice's cursor along its list, while the list is shown.
    fn move_choice(&mut self, delta: isize) {
        let Some(choice) = self.choice.as_mut() else {
            return;
        };
        if choice.state != ChoiceState::Listed {
            return;
        }
        let last = choice.entries.len().saturating_sub(1) as isize;
        choice.cursor = (choice.cursor as isize + delta).clamp(0, last) as usize;
    }

    /// Whether the id input is open.
    fn typing(&self) -> bool {
        self.choice.as_ref().is_some_and(Choice::typing)
    }

    /// What the configuration lacks before the flow can start.
    fn gaps(&self) -> Vec<String> {
        self.session()
            .map(|config| pick::gaps(config, &self.levels, &|harness| self.installed(harness)))
            .unwrap_or_default()
    }

    /// Whether `s` can act: the session's `[mux] kind` chooses a mux that
    /// hosts hugo, the queue has work, the configuration can be read, the
    /// crew's catalogues have answered, every agent has its harness, model and
    /// effort, and no start is in flight.
    fn can_start(&self) -> bool {
        self.mux.chosen(self.mux_kind()).is_ok()
            && !self.queued.is_empty()
            && self.starting.is_none()
            && !self.levels_pending()
            && self.session().is_some()
            && self.gaps().is_empty()
            && (self.hugo_on_path)().is_ok()
            && (self.talita_on_path)().is_ok()
    }

    /// Whether `s` reads a failed catalogue again: the same state in which
    /// [`App::start_orchestrator`] retries, so the footer offers `s retry`
    /// exactly where `s` acts on the failure.
    fn can_retry(&self) -> bool {
        self.mux.chosen(self.mux_kind()).is_ok()
            && !self.queued.is_empty()
            && self.starting.is_none()
            && !self.levels_pending()
            && !self.failed_harnesses().is_empty()
    }

    /// The label of `s` in the footer: `start` when it can act, `retry` when
    /// it reads a failed catalogue again, and none when it does neither.
    fn start_says(&self) -> Option<&'static str> {
        if self.can_start() {
            Some("start")
        } else if self.can_retry() {
            Some("retry")
        } else {
            None
        }
    }

    /// Start the orchestrator over the queue, from `s`.
    ///
    /// Outside both muxes, or with nothing queued, the key says why and starts
    /// nothing; so does a `[mux] kind` that leaves hugo no mux to start
    /// through. The start runs beside the window, and [`App::poll_start`]
    /// takes its answer.
    fn start_orchestrator(&mut self) {
        if self.starting.is_some() {
            self.note = Some(Note::Notice(STARTING.to_string()));
            return;
        }
        // Outside both muxes the key cannot act at all, whatever the setting
        // names: the notice says what a start needs.
        let (rex, herdr) = self.mux.hosts();
        if !rex && !herdr {
            self.note = Some(Note::Notice(START_NEEDS_MUX.to_string()));
            return;
        }
        // The choice's own refusal is the notice: it names the setting.
        let mux = match self.mux.chosen(self.mux_kind()) {
            Ok(mux) => mux,
            Err(unchosen) => {
                self.note = Some(Note::Notice(unchosen.says()));
                return;
            }
        };
        if self.queued.is_empty() {
            let notice = if self.waiting > 0 {
                NONE_CLAIMABLE
            } else {
                QUEUE_EMPTY
            };
            self.note = Some(Note::Notice(notice.to_string()));
            return;
        }
        // The crew's catalogues are read beside the window: until they answer,
        // a start would decide on levels hugo does not have.
        if self.levels_pending() {
            self.note = Some(Note::Notice(LEVELS_READING.to_string()));
            return;
        }
        // A read that failed is retried where the user already is: `s` reads
        // the failed harnesses again, so the refusal is not a dead end and no
        // reload — which would drop the picks and marks of this session — is
        // needed. The footer's `s retry` is this same predicate.
        let retried = self.can_retry() && self.retry_failed_levels();
        let gaps = self.gaps();
        if !gaps.is_empty() {
            let gaps = gaps.join(", ");
            let note = if retried {
                format!("{START_FAILED}: {gaps}. {LEVELS_RETRYING}")
            } else {
                format!("{START_FAILED}: {gaps}")
            };
            self.note = Some(Note::Failed(note));
            return;
        }
        if let Some(notice) = self.missing_dependency() {
            self.note = Some(Note::Notice(notice));
            return;
        }
        if let Err(why) = (self.hugo_on_path)() {
            self.note = Some(Note::Failed(format!("{START_FAILED}: {why}")));
            return;
        }
        if let Err(why) = (self.talita_on_path)() {
            self.note = Some(Note::Failed(format!("{START_FAILED}: {why}")));
            return;
        }
        let request = match self.launch_request() {
            Ok(request) => request,
            Err(why) => {
                self.note = Some(Note::Failed(format!("{START_FAILED}: {why}")));
                return;
            }
        };
        self.note = Some(Note::Notice(STARTING.to_string()));
        self.starting_in = mux.name();
        self.starting = Some(std::thread::spawn(move || {
            launch::start(mux.as_ref(), &request).map_err(|error| format!("{error:#}"))
        }));
    }

    /// The request a start is made with: the orchestrator's agent kind and
    /// the invocation that starts it in its harness, as the configuration
    /// holds them — with the harness's own session id, minted here — the
    /// project's root, and the queue in order.
    fn launch_request(&self) -> Result<LaunchRequest, String> {
        let config = self
            .session()
            .ok_or_else(|| "the configuration cannot be read".to_string())?;
        let agent = config
            .agents
            .iter()
            .find(|agent| agent.role == Role::Orchestrator)
            .ok_or_else(|| "the configuration names no orchestrator".to_string())?;
        let harness = harness::find(&agent.harness)
            .ok_or_else(|| format!("{} is not a harness", agent.harness))?;
        // The harness's own session id, minted before the tab opens: the
        // orchestrator's first write records it, and a closed tab loses no
        // transcript (ADR 0021). A harness with no flag has none to mint.
        let native = harness
            .mint_native()
            .map_err(|error| format!("no native session id: {error}"))?;
        let start = harness.invocation(
            agent.role.as_str(),
            &agent.model,
            agent.effort.as_deref(),
            native.as_deref(),
        );
        let project = self
            .root
            .clone()
            .ok_or_else(|| "the project's folder is not known".to_string())?;
        // The orchestrator's `talita --skill` prints the crew this session runs,
        // so the session's picks reach the agents it starts.
        let mut env = start.env;
        env.push((config::CREW_ENV.to_string(), config::encode_crew(config)));
        // The model and harness its talita events name, as its skill's start
        // env carries them.
        env.push(("TALITA_MODEL".to_string(), agent.model.clone()));
        env.push(("TALITA_HARNESS".to_string(), agent.harness.clone()));
        // The orchestrator's talita identity: a session minted now, for this
        // start (ADR 0015, Q7), and the native id minted above (ADR 0021).
        env.extend(launch::orchestrator_identity(native.as_deref()));
        // The agents run `hugo --native-id` and `talita --skill <role>`: the
        // tab carries the PATH the window checked them on, or the mux's own
        // PATH would start them with tools hugo does not know.
        if let Some(path) = std::env::var_os(launch::ENV_PATH) {
            env.push((
                launch::ENV_PATH.to_string(),
                path.to_string_lossy().into_owned(),
            ));
        }
        Ok(LaunchRequest {
            kind: harness.herdr_kind.to_string(),
            args: start.args,
            env,
            project,
            tasks: self.starting_tasks(),
        })
    }

    /// Whether the orchestrator's start is in flight.
    pub fn start_pending(&self) -> bool {
        self.starting.is_some()
    }

    /// Open the session under the audit's cursor in a tab of the mux in force:
    /// the tab starts the harness on its own resume command, and the human
    /// takes it from there. The call runs beside the window, as a start does.
    ///
    /// Outside both muxes, or with no resumable row under the cursor, the key
    /// says why and opens nothing. A session's record is talita's: the tab is
    /// opened only for a session its task names.
    fn resume_audit(&mut self) {
        if self.resuming.is_some() {
            self.note = Some(Note::Notice(RESUMING.to_string()));
            return;
        }
        let (rex, herdr) = self.mux.hosts();
        if !rex && !herdr {
            self.note = Some(Note::Notice(START_NEEDS_MUX.to_string()));
            return;
        }
        let mux = match self.mux.chosen(self.mux_kind()) {
            Ok(mux) => mux,
            Err(unchosen) => {
                self.note = Some(Note::Notice(unchosen.says()));
                return;
            }
        };
        let Some(AuditRow::Agent(agent)) = self.audit_row() else {
            self.note = Some(Note::Notice(RESUME_NEEDS_AGENT.to_string()));
            return;
        };
        let agent = agent.clone();
        let Some(root) = self.root.clone() else {
            self.note = Some(Note::Failed(format!(
                "{RESUME_FAILED}: the project's folder is not known"
            )));
            return;
        };
        let program = self.talita_tool();
        self.note = Some(Note::Notice(RESUMING.to_string()));
        self.resuming = Some(std::thread::spawn(move || {
            let request = audit::resume(&program, &root, &agent)?;
            launch::resume(mux.as_ref(), &request)
                .map(|launched| launched.tab)
                .map_err(|error| format!("{error:#}"))
        }));
    }

    /// The program talita is asked as: the one on PATH, or a test's stand-in.
    fn talita_tool(&self) -> String {
        #[cfg(test)]
        if let Some(program) = &self.talita_program {
            return program.clone();
        }
        tasks::TALITA.to_string()
    }

    /// Whether a session is being opened in a tab.
    pub fn resume_pending(&self) -> bool {
        self.resuming.is_some()
    }

    /// Take the resume's answer when it has finished, without waiting on it.
    ///
    /// Returns whether the resume finished, so the caller can draw at once.
    pub fn poll_resume(&mut self) -> bool {
        let Some(resuming) = self.resuming.as_ref() else {
            return false;
        };
        if !resuming.is_finished() {
            return false;
        }
        let resuming = self.resuming.take().expect("the resume in flight");
        let outcome = resuming
            .join()
            .unwrap_or_else(|_| Err("the session's start stopped".to_string()));
        self.note = Some(match outcome {
            Ok(tab) => Note::Done(format!("session opened in tab {tab}")),
            Err(error) => Note::Failed(format!("{RESUME_FAILED}: {error}")),
        });
        true
    }

    /// Take the start's answer when it has finished, without waiting on it.
    ///
    /// Returns whether the start finished, so the caller can draw at once.
    pub fn poll_start(&mut self) -> bool {
        let Some(starting) = self.starting.as_ref() else {
            return false;
        };
        if !starting.is_finished() {
            return false;
        }
        let starting = self.starting.take().expect("the start in flight");
        let outcome = starting
            .join()
            .unwrap_or_else(|_| Err("the orchestrator's start stopped".to_string()));
        self.note = Some(match outcome {
            Ok(Start::Started(launched)) => {
                // The order is handed over; the run's stack takes its place.
                self.order.clear();
                Note::Done(format!("orchestrator started in tab {}", launched.tab))
            }
            Ok(Start::AlreadyRunning) => {
                Note::Notice(format!("{ALREADY_RUNNING} {}", self.starting_in))
            }
            Err(error) => {
                // A failed start has a note to read — the reason, the tab, and
                // the prompt to send by hand. A quit asked for during the start
                // is not taken now: the window draws the note and quits on the
                // user's own `q`, so the failure is not swallowed.
                self.quit_after_start = false;
                Note::Failed(format!("{START_FAILED}: {error}"))
            }
        });
        true
    }

    /// The note: what the last start said, or the batch list's refusal,
    /// wrapped whole to the window's width. A failed start carries the mux's
    /// reason and the prompt to send by hand, so the note takes as many rows
    /// as they need rather than cutting them at the window's edge; a window
    /// still too short keeps its last rows under `NOTE_CUT`.
    fn note_lines(&self, width: u16) -> Vec<Line<'static>> {
        let failed;
        let note = match (&self.note, &self.batch_error) {
            (Some(note), _) => note,
            (None, Some(error)) => {
                failed = Note::Failed(error.clone());
                &failed
            }
            (None, None) => return Vec::new(),
        };
        let (text, style) = match note {
            Note::Notice(text) => (text, self.theme.text.dim),
            Note::Done(text) => (text, self.theme.semantic.ok),
            Note::Failed(text) => (text, self.theme.semantic.error),
        };
        wrap_to(text, usize::from(width).saturating_sub(1))
            .into_iter()
            .map(|row| Line::from(Span::styled(format!(" {row}"), style)))
            .collect()
    }

    /// A block of the main pane: its title on the accent.
    fn main_title(&self, title: &'static str, icon: Icon) -> Block<'static> {
        chrome::pane_titled(
            title,
            icon,
            self.icons,
            false,
            self.theme.chrome.tab_active,
            &self.theme,
        )
    }

    /// The title line: the app's icon and name, the commit the build came
    /// from in parentheses — its seven characters, so the line's columns do
    /// not move with the build — a dim `·` and the project folder, and on the
    /// right edge the status pill: whether the automation runs.
    ///
    /// A terminal too narrow for the name shows nothing rather than a cut of
    /// it: the parts of the line are dropped whole. The commit goes first,
    /// then the pill — `--version` names the commit too, and the window's own
    /// state is the line's — then the folder is cut from the front, so the
    /// folder that names the project is kept, and the name is the last to
    /// give way. A part that has gone stays gone as the window narrows.
    fn title_line(&self, width: u16, runtime: &RuntimeRead) -> Line<'static> {
        let name = format!(" {} {NAME}", Icon::AppHugo.glyph(self.icons));
        let width = usize::from(width);
        if width < text_width(&name) {
            return Line::from("");
        }
        let name = Span::styled(name, self.theme.chrome.title);
        let commit = Span::styled(
            format!(" ({})", env!("BUILD_COMMIT_SHORT")),
            self.theme.text.dim,
        );
        let separator = " · ";
        let project = self.project.as_deref();
        let head = text_width(&name.content);
        let commit_width = text_width(&commit.content);
        let project_width =
            project.map_or(0, |project| text_width(separator) + text_width(project));

        // The pill keeps the right edge, and the commit comes before it: the
        // line is drawn whole, then without the commit, and the folder is cut
        // only after both have given way.
        let pill = self.pill(runtime);
        if let Some(pill) = &pill {
            for with_commit in [true, false] {
                let whole = head + if with_commit { commit_width } else { 0 } + project_width;
                if let Some(gap) = width
                    .checked_sub(whole + pill.width())
                    .filter(|gap| *gap >= 1)
                {
                    let mut spans = vec![name.clone()];
                    if with_commit {
                        spans.push(commit.clone());
                    }
                    if let Some(project) = project {
                        spans.push(Span::styled(separator, self.theme.text.dim));
                        spans.push(Span::styled(project.to_string(), self.theme.text.dim));
                    }
                    spans.push(Span::raw(" ".repeat(gap)));
                    spans.push(pill.clone());
                    return Line::from(spans);
                }
            }
        }
        // A part that has gone stays gone: the commit gave way to keep the
        // pill, so it does not come back now the pill has gone too, and the
        // folder is cut from the front instead.
        let keep_commit = pill.is_none();
        let Some(project) = project else {
            let mut spans = vec![name];
            if keep_commit && width >= head + commit_width {
                spans.push(commit);
            }
            return Line::from(spans);
        };
        // The commit is drawn when the name, the commit and the separator
        // still leave the folder a column; otherwise it goes and the folder
        // keeps the line it had.
        let taken = head + commit_width + text_width(separator);
        if keep_commit && width > taken {
            let path = tail_to(project, width - taken);
            return Line::from(vec![
                name,
                commit,
                Span::styled(separator, self.theme.text.dim),
                Span::styled(path, self.theme.text.dim),
            ]);
        }
        let room = width.saturating_sub(head + text_width(separator));
        if room == 0 {
            return Line::from(name);
        }
        let path = tail_to(project, room);
        Line::from(vec![
            name,
            Span::styled(separator, self.theme.text.dim),
            Span::styled(path, self.theme.text.dim),
        ])
    }

    /// The header's status pill: whether the automation runs, in words with
    /// its icon. None when the record cannot be read, since then the state
    /// is not known. No record means nothing runs.
    fn pill(&self, runtime: &RuntimeRead) -> Option<Span<'static>> {
        let (icon, word, style) = match runtime {
            RuntimeRead::Record(runtime) if runtime.stamp.runs => {
                (Icon::Running, "running", self.theme.semantic.ok)
            }
            RuntimeRead::Record(_) | RuntimeRead::Absent | RuntimeRead::Talita(_) => {
                (Icon::Stopped, "not running", self.theme.semantic.warn)
            }
            RuntimeRead::Unreadable(_) => return None,
        };
        Some(chrome::pill(
            &format!("{} {word}", icon.glyph(self.icons)),
            style,
        ))
    }

    /// The line that says the sidebar is not shown, and what it holds.
    ///
    /// The drop is never silent. The full line names the width the sidebar
    /// needs; where that does not fit, the short line still names the
    /// configuration; where even that does not fit, the cut is marked.
    fn hidden_line(&self, width: u16) -> Line<'static> {
        let full =
            format!(" sidebar not shown: {SIDEBAR_TITLE} (it needs {SIDEBAR_MIN_WIDTH} columns)");
        let short = format!(" sidebar not shown: {SIDEBAR_TITLE}");
        let text = if text_width(&full) <= usize::from(width) {
            full
        } else {
            short
        };
        Line::from(Span::styled(
            cut_to(&text, usize::from(width)),
            self.theme.text.dim,
        ))
    }

    /// A pane with nothing in it yet: its border, its name, and the state in
    /// one line on the dim slot.
    ///
    /// A pane too short for a box gives the box up and keeps the state: the
    /// words matter more than the frame, as on raul's Overview.
    fn empty_pane(&self, frame: &mut Frame, area: Rect, title: &'static str, says: &'static str) {
        if area.height == 0 {
            return;
        }
        if area.height < 3 {
            let line = Line::from(Span::styled(
                cut_to(says, usize::from(area.width)),
                self.theme.text.dim,
            ));
            frame.render_widget(Paragraph::new(line), area);
            return;
        }
        // No record means nothing runs, so the pane wears the stopped icon.
        let block = self.main_title(title, Icon::Stopped);
        // The inner width is the pane's own: a state that does not fit is
        // cut and marked, never drawn past the border.
        let inner = area.width.saturating_sub(2);
        let line = Line::from(Span::styled(
            cut_to(says, usize::from(inner)),
            self.theme.text.dim,
        ));
        frame.render_widget(Paragraph::new(line).block(block), area);
    }

    /// The record is there but cannot be read: the pane names the file and
    /// the error, as raul names a file it cannot read.
    ///
    /// This is not the empty state: a record that cannot be read is not a run
    /// that says nothing.
    fn unreadable_pane(
        &self,
        frame: &mut Frame,
        area: Rect,
        headline: &'static str,
        error: &ReadError,
    ) {
        if area.height == 0 || area.width == 0 {
            return;
        }
        let inner = if area.height >= 3 && area.width >= 4 {
            // Whether it runs is not known, so the pane keeps hugo's icon.
            let block = self.main_title(FLOW_TITLE, Icon::Config);
            let inner = block.inner(area);
            frame.render_widget(block, area);
            inner
        } else {
            area
        };
        let detail = format!("{}: {}", error.file, error.error);
        let lines = vec![
            Line::from(Span::styled(
                cut_to(headline, usize::from(inner.width)),
                self.theme.text.normal,
            )),
            Line::from(Span::styled(
                cut_to(&detail, usize::from(inner.width)),
                self.theme.semantic.error,
            )),
        ];
        frame.render_widget(Paragraph::new(lines), inner);
    }

    /// The main pane: the flow's blocks, with the stamp at the foot.
    fn flow(&mut self, frame: &mut Frame, area: Rect, runtime: &Runtime, now: &str, tick: usize) {
        if area.height == 0 || area.width == 0 {
            return;
        }
        if area.height < 3 || area.width < 4 {
            self.flow_body(frame, area, runtime, now, tick);
            return;
        }
        let block = self.main_title(FLOW_TITLE, run_icon(runtime.stamp.runs));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        self.flow_body(frame, inner, runtime, now, tick);
    }

    /// The blocks inside the flow's box, and the stamp on the last row.
    fn flow_body(
        &mut self,
        frame: &mut Frame,
        inner: Rect,
        runtime: &Runtime,
        now: &str,
        tick: usize,
    ) {
        if inner.height == 0 || inner.width == 0 {
            return;
        }
        // The stamp is the foot of the pane: it says whether the automation
        // runs, and why when it does not.
        let stamp = Rect {
            y: inner.y + inner.height - 1,
            height: 1,
            ..inner
        };
        let body = Rect {
            height: inner.height - 1,
            ..inner
        };
        frame.render_widget(Paragraph::new(self.stamp_line(runtime, inner.width)), stamp);
        if body.height == 0 || body.width == 0 {
            return;
        }

        // The blocks keep their boxes while there is room for them. Under
        // that, the words stay and the chrome goes.
        if body.width >= MIN_BOXED_WIDTH {
            let sections = self.sections(runtime, body.width.saturating_sub(2), now, tick);
            let boxed: usize = sections.iter().map(|section| section.lines.len() + 2).sum();
            if boxed <= usize::from(body.height) {
                self.draw_boxed(frame, body, &sections);
                return;
            }
        }
        let sections = self.sections(runtime, body.width, now, tick);
        self.draw_words(frame, body, &sections);
    }

    /// The audit: the journal's runs, each opened one's agents under it, with
    /// the cursor on the row the keys act on. A pane too short or too narrow
    /// for a box keeps the words.
    fn audit_pane(&mut self, frame: &mut Frame, area: Rect) {
        if area.height == 0 || area.width == 0 {
            return;
        }
        self.hits.audit = area;
        let body = if area.height >= 3 && area.width >= 4 {
            let block = self.main_title(AUDIT_TITLE, Icon::Clock);
            let inner = block.inner(area);
            frame.render_widget(block, area);
            inner
        } else {
            area
        };
        let (lines, picks) = self.audit_lines(body.width, body.height);
        frame.render_widget(Paragraph::new(lines), body);
        for (line, row) in picks {
            if line >= body.height {
                continue;
            }
            let rect = Rect {
                x: body.x,
                y: body.y + line,
                width: body.width,
                height: 1,
            };
            self.hits.audit_rows.push((rect, row));
        }
    }

    /// The audit's lines and the rows they draw: the caption, then the window
    /// of rows the pane holds, with a dim line above the window when rows are
    /// not shown above it and below it when they are not shown after it.
    ///
    /// The row under the cursor leads the window, so opening a run shows its
    /// agents at once and moving down reads the rows after it.
    fn audit_lines(&self, width: u16, height: u16) -> (Vec<Line<'static>>, Vec<(u16, usize)>) {
        let width = usize::from(width);
        let mut lines = vec![self.fit(
            vec![(AUDIT_CAPTION.to_string(), self.theme.text.dim)],
            width,
        )];
        if width == 0 || height == 0 {
            return (lines, Vec::new());
        }
        if let Some(error) = self.audit.as_ref().and_then(|audit| audit.error.as_deref()) {
            lines.push(self.fit(
                vec![(AUDIT_UNREADABLE.to_string(), self.theme.semantic.error)],
                width,
            ));
            lines.push(self.fit(vec![(error.to_string(), self.theme.text.dim)], width));
            return (lines, Vec::new());
        }
        let rows = self.audit_rows();
        if rows.is_empty() {
            lines.push(self.fit(vec![(AUDIT_EMPTY.to_string(), self.theme.text.dim)], width));
            return (lines, Vec::new());
        }
        let cursor = self.audit.as_ref().map_or(0, |audit| audit.cursor);
        let blocks: Vec<Vec<Line<'static>>> = rows
            .iter()
            .enumerate()
            .map(|(at, row)| self.audit_block(*row, at == cursor, width))
            .collect();
        let heights: Vec<usize> = blocks.iter().map(Vec::len).collect();
        // The window: the cursor's row first, then the rows after it while they
        // fit, with a line for each end that hides rows.
        let room = usize::from(height).saturating_sub(lines.len());
        let start = cursor.min(blocks.len() - 1);
        let top = usize::from(start > 0);
        let mut end = start;
        let mut used = top;
        while end < blocks.len() {
            let bottom = usize::from(end + 1 < blocks.len());
            if used + heights[end] + bottom > room {
                break;
            }
            used += heights[end];
            end += 1;
        }
        // A pane too short even for one row draws its first lines, cut.
        if end == start && room < used + heights[start] {
            end = start + 1;
        }
        if top == 1 {
            lines.push(self.fit(
                vec![(format!("↑ {start} {AUDIT_MORE}"), self.theme.text.dim)],
                width,
            ));
        }
        let mut picks = Vec::new();
        for (at, block) in blocks.iter().enumerate().skip(start).take(end - start) {
            let row_selected = at == cursor;
            picks.push((u16::try_from(lines.len()).unwrap_or(u16::MAX), at));
            for line in block {
                lines.push(if row_selected {
                    selected_line(line.clone(), width, &self.theme)
                } else {
                    line.clone()
                });
                if usize::from(height) <= lines.len() {
                    return (lines, picks);
                }
            }
        }
        if end < blocks.len() {
            lines.push(self.fit(
                vec![(
                    format!("↓ {} {AUDIT_MORE}", blocks.len() - end),
                    self.theme.text.dim,
                )],
                width,
            ));
        }
        (lines, picks)
    }

    /// One row of the audit, in the lines it draws: a run says its tag, its
    /// agents and its day under a cursor bar and the marker of its state; an
    /// agent takes two lines, its role, task and harness, then its model and
    /// session id. A line too wide for the pane is cut with `…`, never wrapped.
    fn audit_block(&self, row: AuditRow<'_>, selected: bool, width: usize) -> Vec<Line<'static>> {
        let bar = if selected {
            Icon::CursorBar.glyph(self.icons).to_string()
        } else {
            " ".to_string()
        };
        let bar_style = if selected {
            self.theme.chrome.border_focus
        } else {
            Style::default()
        };
        match row {
            AuditRow::Run(run) => {
                let open = self
                    .audit
                    .as_ref()
                    .is_some_and(|audit| audit.open.contains(&run.tag));
                let marker = if open { "▾" } else { "▸" };
                let agents = match run.agents.len() {
                    1 => "1 agent".to_string(),
                    count => format!("{count} agents"),
                };
                let day = run.last.get(..10).unwrap_or(&run.last).to_string();
                vec![self.fit(
                    vec![
                        (bar, bar_style),
                        (format!("{marker} "), self.theme.text.dim),
                        (format!("run {}", run.tag), self.theme.text.strong),
                        (format!(" · {agents} · {day}"), self.theme.text.dim),
                    ],
                    width,
                )]
            }
            AuditRow::Agent(agent) => {
                let first = vec![
                    (bar, bar_style),
                    ("  ".to_string(), Style::default()),
                    (agent.role.clone(), self.theme.text.normal),
                    ("  ".to_string(), Style::default()),
                    (agent.task.clone(), self.theme.text.normal),
                    ("  ".to_string(), Style::default()),
                    (agent.harness.clone(), self.theme.text.dim),
                ];
                let second = vec![
                    ("   ".to_string(), Style::default()),
                    (agent.model.clone(), self.theme.text.dim),
                    (" · ".to_string(), self.theme.text.dim),
                    (agent.native.clone(), self.theme.text.dim),
                ];
                vec![self.fit(first, width), self.fit(second, width)]
            }
        }
    }

    /// The blocks in boxes, one under another, in the order they are read.
    fn draw_boxed(&mut self, frame: &mut Frame, body: Rect, sections: &[Section]) {
        let mut constraints: Vec<Constraint> = sections
            .iter()
            .map(|section| Constraint::Length((section.lines.len() + 2) as u16))
            .collect();
        constraints.push(Constraint::Min(0));
        let areas = Layout::vertical(constraints).split(body);
        for (section, area) in sections.iter().zip(areas.iter()) {
            let block = self.main_title(section.title, section.icon);
            frame.render_widget(Paragraph::new(section.lines.clone()).block(block), *area);
            // The box's border is one cell all round: its lines sit inside it.
            let inner = Rect {
                x: area.x + 1,
                y: area.y + 1,
                width: area.width.saturating_sub(2),
                height: area.height.saturating_sub(2),
            };
            self.record_section(section, *area, inner);
        }
    }

    /// Record where a drawn section's lines are, for the pointer: the queue's
    /// section and each of its rows. `area` is the section as drawn, `inner` its
    /// lines.
    fn record_section(&mut self, section: &Section, area: Rect, inner: Rect) {
        if section.title == QUEUE_TITLE {
            self.hits.queue_area = area;
        }
        for (line, index) in &section.picks {
            let line = u16::try_from(*line).unwrap_or(u16::MAX);
            if line >= inner.height {
                continue;
            }
            let rect = Rect {
                x: inner.x,
                y: inner.y + line,
                width: inner.width,
                height: 1,
            };
            self.hits.queue.push((rect, *index));
        }
    }

    /// The blocks without their boxes: a title and its lines.
    ///
    /// A block that does not fit is left out whole, and one line names what
    /// is not shown. A block is never cut in the middle without a word.
    fn draw_words(&mut self, frame: &mut Frame, body: Rect, sections: &[Section]) {
        let heights: Vec<usize> = sections
            .iter()
            .map(|section| section.lines.len() + 1)
            .collect();
        let total: usize = heights.iter().sum();
        let room = usize::from(body.height);
        let (shown, hidden) = if total <= room {
            (sections.len(), &sections[sections.len()..])
        } else {
            // One row is the announcement's: find the prefix that fits
            // beside it.
            let mut used = 0;
            let mut shown = 0;
            for height in &heights {
                if used + height + 1 > room {
                    break;
                }
                used += height;
                shown += 1;
            }
            (shown, &sections[shown..])
        };
        let mut lines: Vec<Line<'static>> = Vec::new();
        for section in &sections[..shown] {
            // Each block's heading is the row its lines start below.
            let heading_row = lines.len();
            let heading = format!("{} {}", section.icon.glyph(self.icons), section.title);
            lines.push(Line::from(Span::styled(
                heading,
                self.theme.chrome.tab_active,
            )));
            lines.extend(section.lines.clone());
            let area = Rect {
                x: body.x,
                y: body.y + heading_row as u16,
                width: body.width,
                height: (section.lines.len() + 1) as u16,
            };
            let inner = Rect {
                y: area.y + 1,
                height: section.lines.len() as u16,
                ..area
            };
            self.record_section(section, area, inner);
        }
        if !hidden.is_empty() {
            // Each block gives way whole: its count is the rows it held.
            let names: Vec<String> = hidden
                .iter()
                .map(|section| format!("{} ({} hidden)", section.title, section.lines.len()))
                .collect();
            let says = format!("not shown: {}", names.join(", "));
            lines.push(Line::from(Span::styled(
                cut_to(&says, usize::from(body.width)),
                self.theme.text.dim,
            )));
        }
        frame.render_widget(Paragraph::new(lines), body);
    }

    /// The blocks of the main pane, in the order they are read: the crew
    /// first, then the queue, the round, the budget and the findings.
    fn sections(&self, runtime: &Runtime, width: u16, now: &str, tick: usize) -> Vec<Section> {
        let width = usize::from(width);
        let (queue, queue_picks) =
            self.captioned_picks(QUEUE_CAPTION, self.queue_lines(runtime, width), width);
        vec![
            Section {
                title: CREW_TITLE,
                icon: Icon::RoleOrchestrator,
                lines: self.captioned(
                    CREW_CAPTION,
                    self.crew_lines(runtime, width, now, tick),
                    width,
                ),
                picks: Vec::new(),
            },
            Section {
                title: QUEUE_TITLE,
                icon: Icon::TabBacklog,
                lines: queue,
                picks: queue_picks,
            },
            Section {
                title: ROUND_TITLE,
                icon: Icon::RoleReviewer,
                lines: self.captioned(ROUND_CAPTION, self.round_lines(runtime, width, tick), width),
                picks: Vec::new(),
            },
            Section {
                title: BUDGET_TITLE,
                icon: Icon::Clock,
                lines: self.captioned(BUDGET_CAPTION, self.budget_lines(runtime, width), width),
                picks: Vec::new(),
            },
            Section {
                title: FINDINGS_TITLE,
                icon: Icon::Finding,
                lines: self.captioned(FINDINGS_CAPTION, self.findings_lines(runtime, width), width),
                picks: Vec::new(),
            },
        ]
    }

    /// A block's lines under its caption: the one dim line that says what the
    /// block counts.
    fn captioned(
        &self,
        caption: &str,
        lines: Vec<Line<'static>>,
        width: usize,
    ) -> Vec<Line<'static>> {
        self.captioned_picks(caption, (lines, Vec::new()), width).0
    }

    /// Like `captioned` for a block with rows a click picks: the picks move down
    /// by the lines the caption takes, so each is the line it is drawn on.
    fn captioned_picks(
        &self,
        caption: &str,
        (lines, picks): (Vec<Line<'static>>, Vec<(usize, usize)>),
        width: usize,
    ) -> (Vec<Line<'static>>, Vec<(usize, usize)>) {
        let mut out = vec![self.fit(vec![(caption.to_string(), self.theme.text.dim)], width)];
        let at = out.len();
        out.extend(lines);
        let picks = picks
            .into_iter()
            .map(|(line, index)| (line + at, index))
            .collect();
        (out, picks)
    }

    /// The crew: every role the session's crew is made of, a table with one
    /// row per role, and the composition that says who reviews.
    ///
    /// The session's configured crew names the roles and their models; the
    /// record says what each agent does now. A role the crew leaves out is
    /// `not used`; one it has with no agent now is `absent`. The orchestrator
    /// reads `driving` while the run is on, when it has no live state of its
    /// own.
    ///
    /// The columns line up while the table fits the pane, under a dim header
    /// that names them. Where it does not, every row is drawn alone, with its
    /// task and hold in words, in one form for the whole crew. No fact is
    /// dropped with the width.
    fn crew_lines(
        &self,
        runtime: &Runtime,
        width: usize,
        now: &str,
        tick: usize,
    ) -> Vec<Line<'static>> {
        let rows = self.crew_entries(runtime, now, tick);
        let header = self.crew_header();
        let columns: Vec<[(String, Style); CREW_COLUMNS]> =
            rows.iter().map(CrewRow::columns).collect();
        let mut widths = [0; CREW_COLUMNS];
        for cells in std::iter::once(&header).chain(&columns) {
            for (column_width, (text, _)) in widths.iter_mut().zip(cells) {
                *column_width = (*column_width).max(text_width(text));
            }
        }
        let aligned = columns_width(&widths) <= width;
        let mut lines = Vec::new();
        if aligned {
            lines.push(self.fit(row_spans(&header, &widths), width));
            for cells in &columns {
                lines.push(self.fit(row_spans(cells, &widths), width));
            }
        } else {
            lines.extend(self.crew_unaligned(&rows, width));
        }
        // A run that is over claims no crew size: its composition is said
        // only while it runs.
        if runtime.stamp.runs {
            lines.push(self.fit(
                vec![(
                    self.composition(runtime).says().to_string(),
                    self.theme.text.dim,
                )],
                width,
            ));
        }
        lines
    }

    /// The crew's rows: every role, always, in the crew's order. The session's
    /// crew names the roles; the record says which of them has an agent now.
    /// With no configuration to name a crew, the record's own crew is drawn.
    ///
    /// The configured roles lead, one row each. Every agent the record holds
    /// that they do not cover gets a row of its own: a second agent in a
    /// role, and an agent in a role the crew leaves out. A held task is named
    /// by the row of the agent that holds it, whatever the crew's roles are.
    fn crew_entries(&self, runtime: &Runtime, now: &str, tick: usize) -> Vec<CrewRow> {
        let Some(config) = self.session() else {
            return runtime
                .crew
                .iter()
                .map(|member| self.crew_row(member, runtime.stamp.runs, now, tick))
                .collect();
        };
        let mut drawn = vec![false; runtime.crew.len()];
        let mut rows = Vec::new();
        for role in CREW_ORDER {
            let agent = agent_of(&config.agents, role);
            let member = runtime
                .crew
                .iter()
                .enumerate()
                .find(|(at, member)| !drawn[*at] && member.role == role);
            match (agent, member) {
                // A role the crew size leaves out is not used, whatever the
                // record holds: the session's crew is the pane's. The agents
                // the record holds in that role are drawn after these rows.
                (None, _) => rows.push(self.empty_row(role, None, runtime.stamp.runs)),
                (Some(_), Some((at, member))) => {
                    drawn[at] = true;
                    rows.push(self.crew_row(member, runtime.stamp.runs, now, tick));
                }
                (Some(agent), None) => {
                    rows.push(self.empty_row(role, Some(&agent), runtime.stamp.runs))
                }
            }
        }
        // The agents the configured roles do not cover: a second agent in a
        // role, and an agent in a role the crew leaves out.
        for (at, member) in runtime.crew.iter().enumerate() {
            if !drawn[at] {
                rows.push(self.crew_row(member, runtime.stamp.runs, now, tick));
            }
        }
        rows
    }

    /// A role with no agent now: a role the crew leaves out is `not used`;
    /// one it has is `absent`, with the model the configuration gives it. The
    /// orchestrator drives a live run even when no agent has joined it.
    fn empty_row(&self, role: Role, agent: Option<&Agent>, runs: bool) -> CrewRow {
        let driving = role == Role::Orchestrator && runs;
        let state = match (driving, agent.is_some()) {
            (true, _) => DRIVING,
            (false, true) => ABSENT,
            (false, false) => NOT_USED,
        };
        let model = agent
            .map(|agent| short_model(&agent.model))
            .filter(|model| !model.is_empty())
            .unwrap_or("—");
        let state_style = if driving {
            self.theme.semantic.agent
        } else {
            self.theme.text.dim
        };
        CrewRow {
            role: (
                format!("{} {}", role_icon(role).glyph(self.icons), role.as_str()),
                if driving || agent.is_some() {
                    role_style(&self.theme, role)
                } else {
                    self.theme.text.dim
                },
            ),
            model: (model.to_string(), self.theme.text.dim),
            holds: ("—".to_string(), self.theme.text.dim),
            hold: ("—".to_string(), self.theme.text.dim),
            state: (state.to_string(), state_style),
            phrase: ("holds nothing".to_string(), self.theme.text.dim),
        }
    }

    /// Who reviews, from the session's crew size: the roles the configuration
    /// gives it, not the agents present. A role the record holds more agents
    /// in than the crew has agents for has more than one agent in it, and no
    /// rule for who reviews. With no configuration to name a crew, the
    /// record's own crew is read.
    fn composition(&self, runtime: &Runtime) -> Composition {
        match self.session() {
            Some(config) => {
                let roles: Vec<Role> = config.agents.iter().map(|agent| agent.role).collect();
                composition_with(&roles, &runtime.crew)
            }
            None => runtime.composition(),
        }
    }

    /// The crew table's header: the name of each column, dim.
    fn crew_header(&self) -> [(String, Style); CREW_COLUMNS] {
        ["role", "model", "task", "held", "state"]
            .map(|name| (name.to_string(), self.theme.text.dim))
    }

    /// One agent's row of the crew table.
    ///
    /// A working agent carries the spinner's frame before its state; an idle
    /// one is dim, the row and its state alike. A blocked agent is drawn on
    /// the warning slot, under the theme's blocked icon. The orchestrator
    /// reads `driving` while the run is on, but only when it has no live
    /// state of its own: a working orchestrator shows what it is doing.
    fn crew_row(&self, member: &CrewMember, runs: bool, now: &str, tick: usize) -> CrewRow {
        // `driving` stands in for an orchestrator that is not doing anything
        // of its own. One that is executing, reviewing or blocked keeps its
        // live state, and the spinner with it.
        let driving = member.role == Role::Orchestrator && runs && member.state == AgentState::Idle;
        let working = member.state.is_working();
        let blocked = member.state == AgentState::Blocked;
        let normal = if working || blocked || driving {
            self.theme.text.normal
        } else {
            self.theme.text.dim
        };
        // A blocked agent names itself on the warning slot, with its own icon.
        let state = if driving {
            DRIVING.to_string()
        } else {
            match member.state {
                AgentState::Blocked => format!(
                    "{} {}",
                    Icon::Blocked.glyph(self.icons),
                    member.state.as_str()
                ),
                _ if working => {
                    format!("{} {}", chrome::spinner_frame(tick), member.state.as_str())
                }
                _ => member.state.as_str().to_string(),
            }
        };
        let state_style = if driving {
            self.theme.semantic.agent
        } else {
            match member.state {
                AgentState::Blocked => self.theme.semantic.warn,
                _ if working => self.theme.semantic.agent,
                _ => self.theme.text.dim,
            }
        };
        let held = held_length(member.since.as_deref(), now);
        let phrase = match &member.holds {
            Some(task) => format!("holds {task} · held {held}"),
            None => "holds nothing".to_string(),
        };
        let hold = if member.since.is_none() {
            held
        } else {
            format!("{} {held}", Icon::Clock.glyph(self.icons))
        };
        CrewRow {
            role: (
                format!(
                    "{} {}",
                    role_icon(member.role).glyph(self.icons),
                    member.role.as_str()
                ),
                role_style(&self.theme, member.role),
            ),
            model: (short_model(&member.model).to_string(), self.theme.text.dim),
            holds: (
                member.holds.clone().unwrap_or_else(|| "—".to_string()),
                normal,
            ),
            hold: (hold, self.theme.text.dim),
            state: (state, state_style),
            phrase: (phrase, normal),
        }
    }

    /// The crew without its header: one form for every row, the widest that
    /// every row fits, so the rows share one shape and one separator. Each row
    /// is one line if they all fit, else two, else three.
    fn crew_unaligned(&self, rows: &[CrewRow], width: usize) -> Vec<Line<'static>> {
        let forms: [CrewForm; 3] = [
            CrewRow::on_one_line,
            CrewRow::on_two_lines,
            CrewRow::on_three_lines,
        ];
        let fits = |form: CrewForm| {
            rows.iter()
                .all(|row| form(row).iter().all(|line| spans_width(line) <= width))
        };
        let form = forms
            .into_iter()
            .find(|form| fits(*form))
            .unwrap_or(CrewRow::on_three_lines);
        rows.iter()
            .flat_map(form)
            .map(|spans| self.fit(spans, width))
            .collect()
    }

    /// The queue: the run's tasks, in queue order, each with its id, its
    /// title and its status as the stack shows it, under a tally of them. A
    /// held task is running whatever its status says, and its agent's row
    /// names it too. The
    /// task under the cursor carries the cursor's bar while the queue has
    /// focus; a pickable task that is marked carries `[x]`. Also returns the
    /// line each pickable task is drawn on, counted from the tally line, with
    /// the task's place among the pickable ones.
    fn queue_lines(
        &self,
        runtime: &Runtime,
        width: usize,
    ) -> (Vec<Line<'static>>, Vec<(usize, usize)>) {
        let stages: Vec<Stage> = runtime
            .queue
            .iter()
            .map(|item| stage_of(runtime, item))
            .collect();
        let count = |wanted: Stage| stages.iter().filter(|stage| **stage == wanted).count();
        // The tally counts tasks: a batch's row before a run counts its
        // members, as talita's count names them.
        // In a run, a batch talita lists counts once from its list, so members
        // done before the run count too.
        let (mut done, mut total) = (0, 0);
        let mut counted: Vec<&str> = Vec::new();
        for (item, stage) in runtime.queue.iter().zip(&stages) {
            let batch = match item.batch() {
                None => self.batches.get(&item.id).map(|batch| (batch, false)),
                Some(id) => self
                    .batches
                    .get(id)
                    .map(|batch| (batch, counted.contains(&id))),
            };
            if let Some(id) = item.batch()
                && batch.is_some()
            {
                counted.push(id);
            }
            match batch {
                Some((_, true)) => {}
                Some((batch, false)) => {
                    done += usize::try_from(batch.done).unwrap_or(0);
                    total += usize::try_from(batch.total).unwrap_or(0);
                }
                None => {
                    done += usize::from(*stage == Stage::Done);
                    total += 1;
                }
            }
        }
        let mut tally = vec![
            (done.to_string(), self.theme.text.strong),
            (format!(" of {total} done"), self.theme.text.dim),
        ];
        for (stage, word) in [(Stage::Running, "running"), (Stage::Stuck, "stuck")] {
            let n = count(stage);
            if n > 0 {
                tally.push((" · ".to_string(), self.theme.text.dim));
                tally.push((n.to_string(), self.theme.text.strong));
                tally.push((format!(" {word}"), self.theme.text.dim));
            }
        }
        let mut lines = vec![self.fit(tally, width)];
        let mut picks = Vec::new();
        let focused = self.focus == Focus::Queue;
        let mut index = 0;
        for (at, (slot, stage)) in runtime.queue.iter().zip(stages).enumerate() {
            // A run's batch is one row, in the place of its first member.
            if let Some(batch) = slot.batch() {
                if runtime.queue[..at]
                    .iter()
                    .all(|row| row.batch() != Some(batch))
                {
                    lines.push(self.batch_run_line(runtime, batch, width));
                }
                continue;
            }
            // Before a run the pickable rows take the hand-over order in their
            // places; the other rows keep theirs. A live run draws its stack.
            let item = match self.queued.get(index) {
                Some(id) if !self.runs && is_pickable(runtime, slot) => runtime
                    .queue
                    .iter()
                    .find(|item| item.id == *id)
                    .unwrap_or(slot),
                _ => slot,
            };
            let stage = if std::ptr::eq(item, slot) {
                stage
            } else {
                stage_of(runtime, item)
            };
            // A batch before a run reads its own status and count.
            let batch = self
                .batches
                .get(&item.id)
                .filter(|_| item.batch().is_none());
            let word = match self.waits.get(&item.id) {
                _ if batch.is_some() => batch
                    .map(|batch| batch_words(runtime, batch))
                    .unwrap_or_default(),
                Some(deps) if stage == Stage::Queued && is_pickable(runtime, item) => {
                    format!("waits on {}", deps.join(", "))
                }
                _ => stage_text(runtime, item, stage),
            };
            // A row the pane does not pick is drawn with no mark and no cursor.
            // A queued task the record does not call claimable is dim.
            if !is_pickable(runtime, item) {
                let (id_style, word_style) = if stage == Stage::Queued {
                    (self.theme.text.dim, self.theme.text.dim)
                } else {
                    (self.theme.text.normal, stage_style(&self.theme, stage))
                };
                let head = vec![
                    (" ".to_string(), Style::default()),
                    ("  ".to_string(), Style::default()),
                    (item.id.clone(), id_style),
                ];
                let word = fitted_word(runtime, item, stage, word, spans_width(&head), width);
                let mut tail = vec![("  ".to_string(), Style::default()), (word, word_style)];
                if stage == Stage::Queued && batch.is_none() {
                    tail.push(("  not claimable".to_string(), self.theme.text.dim));
                }
                let row = self.titled(head, tail, &item.id, id_style, width);
                lines.push(self.fit(row, width));
                continue;
            }
            picks.push((lines.len(), index));
            let selected = focused && index == self.queue_cursor;
            let (bar, bar_style) = if selected {
                (
                    Icon::CursorBar.glyph(self.icons).to_string(),
                    self.theme.chrome.border_focus,
                )
            } else {
                (" ".to_string(), Style::default())
            };
            let (mark, mark_style) = if self.marked.contains(&item.id) {
                (MARKED, self.theme.text.strong)
            } else {
                (UNMARKED, self.theme.text.dim)
            };
            let head = vec![
                (bar, bar_style),
                (format!("{mark} "), mark_style),
                (item.id.clone(), self.theme.text.normal),
            ];
            let word = fitted_word(runtime, item, stage, word, spans_width(&head), width);
            let tail = vec![
                ("  ".to_string(), Style::default()),
                (word, stage_style(&self.theme, stage)),
            ];
            let row = self.fit(
                self.titled(head, tail, &item.id, self.theme.text.normal, width),
                width,
            );
            lines.push(if selected {
                selected_line(row, width, &self.theme)
            } else {
                row
            });
            index += 1;
        }
        (lines, picks)
    }

    /// A run's batch as its one row: the member in flight by its id and its
    /// stage, a stuck member by its id and why, or the batch's state, then
    /// the count. The title gives way first, then the member's stage.
    fn batch_run_line(&self, runtime: &Runtime, batch: &str, width: usize) -> Line<'static> {
        let members: Vec<&QueueItem> = runtime
            .queue
            .iter()
            .filter(|item| item.batch() == Some(batch))
            .collect();
        let stages: Vec<Stage> = members.iter().map(|item| stage_of(runtime, item)).collect();
        // talita's count when it lists the batch; the queue's own members
        // only when it does not.
        let (done, total) = match self.batches.get(batch) {
            Some(row) => (row.done, row.total),
            None => (
                stages.iter().filter(|stage| **stage == Stage::Done).count() as u64,
                members.len() as u64,
            ),
        };
        let count = format!("{done} of {total} done");
        let find = |wanted: Stage| {
            members
                .iter()
                .zip(&stages)
                .find(|(_, stage)| **stage == wanted)
                .map(|(item, _)| *item)
        };
        let (stage, full, short) = if let Some(item) = find(Stage::Running) {
            let step = if item.status == Status::CodeReview {
                "review"
            } else {
                "build"
            };
            (
                Stage::Running,
                format!("running · {} · {step} · {count}", item.id),
                format!("running · {} · {count}", item.id),
            )
        } else if let Some(item) = find(Stage::Stuck) {
            let word = format!(
                "stuck · {} · {}",
                item.id,
                stuck_why(item).unwrap_or_default()
            );
            (Stage::Stuck, word.clone(), word)
        } else if let Some(item) = find(Stage::Waiting) {
            (
                Stage::Waiting,
                format!("waiting · {} · review · {count}", item.id),
                format!("waiting · {} · {count}", item.id),
            )
        } else if stages.iter().all(|stage| *stage == Stage::Done) {
            let word = format!("done · {count}");
            (Stage::Done, word.clone(), word)
        } else if match self.batches.get(batch) {
            Some(row) => batch_runs_between_members(runtime, row),
            None => queue_batch_runs_between_members(runtime, &members),
        } {
            let word = format!("running · {count}");
            (Stage::Running, word.clone(), word)
        } else {
            let word = format!("queued · {count}");
            (Stage::Queued, word.clone(), word)
        };
        let head = vec![
            (" ".to_string(), Style::default()),
            ("  ".to_string(), Style::default()),
            (batch.to_string(), self.theme.text.normal),
        ];
        let used = 3 + text_width(batch) + 2;
        let word = if used + text_width(&full) <= width {
            full
        } else {
            short
        };
        let tail = vec![
            ("  ".to_string(), Style::default()),
            (word, stage_style(&self.theme, stage)),
        ];
        self.fit(
            self.titled(head, tail, batch, self.theme.text.normal, width),
            width,
        )
    }

    /// A queue row's cells, with the task's title between its id and its word.
    /// The title is cut to the columns the row has left, and it is the first
    /// thing cut: a row with no room for a title, or a task with none, shows
    /// its id alone. When the id and the word do not fit either, the word is
    /// cut with `…` and the title is left out; the id is kept.
    fn titled(
        &self,
        mut head: Vec<(String, Style)>,
        tail: Vec<(String, Style)>,
        id: &str,
        style: Style,
        width: usize,
    ) -> Vec<(String, Style)> {
        let used: usize = head
            .iter()
            .chain(&tail)
            .map(|(text, _)| text_width(text))
            .sum();
        let room = width.saturating_sub(used + 2);
        let title = self
            .titles
            .get(id)
            .or_else(|| self.batches.get(id).map(|batch| &batch.title))
            .filter(|title| !title.is_empty());
        if let Some(title) = title.filter(|_| room > 0) {
            head.push(("  ".to_string(), Style::default()));
            head.push((cut_to(title, room), style));
        }
        head.extend(tail);
        head
    }

    /// The review in flight, as a timeline of the task in flight: the task and
    /// its stage, then each round's build and review, and the findings each
    /// review raised. The review under way carries the spinner. A timeline too
    /// wide for one line gives each round a line of its own.
    ///
    /// The flow comes first: the order's steps on one line, with the step in
    /// flight marked.
    fn round_lines(&self, runtime: &Runtime, width: usize, tick: usize) -> Vec<Line<'static>> {
        let mut lines = Vec::new();
        if let Some(flow) = self.flow_line(runtime, width, tick) {
            lines.push(flow);
        }
        let Some(round) = &runtime.round else {
            lines.push(self.fit(
                vec![("no review in flight".to_string(), self.theme.text.dim)],
                width,
            ));
            return lines;
        };
        // Whoever reviews carries the review: the reviewer, or the
        // orchestrator in a crew without one.
        let reviewing = runtime
            .crew
            .iter()
            .any(|member| member.state == AgentState::Reviewing);
        let head = vec![
            (round.task.clone(), self.theme.text.normal),
            (
                format!(" · {}", stage_word(round.stage)),
                self.theme.text.dim,
            ),
        ];
        // The round names its task; the queue holds that task's status. The
        // build is done from code-review on: in code-review, in needs-human
        // and in done. Every status before code-review reads the build under
        // way: the builder executing, a fix remediating, or the task still
        // to be built. A task the queue holds no row for keeps the built
        // glyph: there is no row to read the build from.
        let built = runtime
            .queue
            .iter()
            .find(|item| item.id == round.task)
            .is_none_or(|item| {
                matches!(
                    item.status,
                    Status::CodeReview | Status::NeedsHuman | Status::Done
                )
            });
        let mut rounds: Vec<Vec<(String, Style)>> = round
            .earlier
            .iter()
            .map(|earlier| self.finished_round(earlier.number, earlier.raised))
            .collect();
        rounds.push(self.current_round(round.number, built, reviewing, tick));
        lines.extend(self.timeline(head, &rounds, width));
        lines
    }

    /// The flow: the order's build/review loop on one line, with the step in
    /// flight marked by the icon of the role that holds it and the spinner.
    ///
    /// The step in flight is the one the task in flight's status names, and
    /// the order says which of its steps that is; with no task in flight the
    /// flow is drawn as it is. The strip shows no round count: the queue's
    /// row keeps it.
    fn flow_line(&self, runtime: &Runtime, width: usize, tick: usize) -> Option<Line<'static>> {
        let steps = self.flow_steps(runtime);
        if steps.is_empty() {
            return None;
        }
        let names = flow_names(&steps, width)?;
        let mut spans: Vec<(String, Style)> = Vec::new();
        for (step, name) in steps.iter().zip(names) {
            if !spans.is_empty() {
                spans.push((FLOW_ARROW.to_string(), self.theme.text.dim));
            }
            match (step.flying, step.role) {
                (true, Some(role)) => {
                    spans.push((
                        chrome::spinner_frame(tick).to_string(),
                        self.theme.semantic.agent,
                    ));
                    spans.push((" ".to_string(), Style::default()));
                    spans.push((
                        role_icon(role).glyph(self.icons).to_string(),
                        role_style(&self.theme, role),
                    ));
                    spans.push((" ".to_string(), Style::default()));
                    spans.push((name, self.theme.text.normal));
                }
                _ => spans.push((name, self.theme.text.dim)),
            }
        }
        Some(self.fit(spans, width))
    }

    /// The steps the flow draws: the configured order's build/review loop —
    /// from the build step on — and the end it runs to.
    ///
    /// The order is the session's configuration's, the one the sidebar lists;
    /// a session with none reads the project's own. The steps before the
    /// build are the grooming, and the loop does not draw them. The step in
    /// flight is the one the task's status names, read by the order's gates
    /// and marked by its place in the order: one step is in flight, even
    /// where the order names two of its steps the same.
    fn flow_steps(&self, runtime: &Runtime) -> Vec<FlowStep> {
        let order = self.order();
        if order.is_empty() {
            // An order with no step has no flow to draw.
            return Vec::new();
        }
        let start = loop_start(order);
        let flying = flying_step(runtime).and_then(|flying| flying_at(order, flying));
        let mut steps: Vec<FlowStep> = order
            .iter()
            .skip(start)
            .enumerate()
            .map(|(at, step)| FlowStep {
                name: step.step.clone(),
                role: Some(step.role),
                flying: flying == Some(start + at),
            })
            .collect();
        steps.push(FlowStep {
            name: FLOW_DONE.to_string(),
            role: None,
            flying: false,
        });
        steps
    }

    /// The order the flow draws: the session's configuration's, or the
    /// project's own when the session has none.
    fn order(&self) -> &[OrderStep] {
        match self.session() {
            Some(config) => &config.order,
            None => default_order(),
        }
    }

    /// A round that is finished: its build and review, and the findings the
    /// review raised.
    fn finished_round(&self, number: u32, raised: u32) -> Vec<(String, Style)> {
        let (verdict, style) = match raised {
            0 => ("clean".to_string(), self.theme.text.dim),
            1 => ("1 finding".to_string(), self.theme.semantic.warn),
            _ => (format!("{raised} findings"), self.theme.semantic.warn),
        };
        vec![
            (format!("round {number} "), self.theme.text.dim),
            (
                Icon::StatusDone.glyph(self.icons).to_string(),
                self.theme.semantic.ok,
            ),
            (" build".to_string(), self.theme.text.normal),
            (" · ".to_string(), self.theme.text.dim),
            (
                Icon::StatusDone.glyph(self.icons).to_string(),
                self.theme.semantic.ok,
            ),
            (" review ".to_string(), self.theme.text.normal),
            (verdict, style),
        ]
    }

    /// The round in flight: its build is done from code-review on, and under
    /// way before that; its review is under way when the crew's reviewer
    /// reviews, and waits until the build is done and the reviewer takes it.
    fn current_round(
        &self,
        number: u32,
        built: bool,
        reviewing: bool,
        tick: usize,
    ) -> Vec<(String, Style)> {
        let (build, build_style, build_word) = if built {
            (
                Icon::StatusDone.glyph(self.icons).to_string(),
                self.theme.semantic.ok,
                self.theme.text.normal,
            )
        } else {
            (
                chrome::spinner_frame(tick).to_string(),
                self.theme.semantic.agent,
                self.theme.text.normal,
            )
        };
        let (review, review_style, word_style) = if built && reviewing {
            (
                chrome::spinner_frame(tick).to_string(),
                self.theme.semantic.agent,
                self.theme.text.normal,
            )
        } else {
            (
                Icon::TaskOpen.glyph(self.icons).to_string(),
                self.theme.text.dim,
                self.theme.text.dim,
            )
        };
        vec![
            (format!("round {number} "), self.theme.text.dim),
            (build, build_style),
            (" build".to_string(), build_word),
            (" · ".to_string(), self.theme.text.dim),
            (review, review_style),
            (" review".to_string(), word_style),
        ]
    }

    /// The timeline: the head, then the rounds in order, on one line while
    /// they fit and one round to a line once they do not. A round that starts
    /// a line after the first is led by the arrow.
    fn timeline(
        &self,
        head: Vec<(String, Style)>,
        rounds: &[Vec<(String, Style)>],
        width: usize,
    ) -> Vec<Line<'static>> {
        let arrow = Icon::TabMarkerRight.glyph(self.icons);
        let mut lines = Vec::new();
        let mut line = head;
        for (index, round) in rounds.iter().enumerate() {
            let sep = if index == 0 {
                "  ".to_string()
            } else {
                format!(" {arrow} ")
            };
            if spans_width(&line) + text_width(&sep) + spans_width(round) <= width {
                line.push((sep, self.theme.text.dim));
                line.extend(round.iter().cloned());
            } else {
                lines.push(self.fit(line, width));
                line = if index == 0 {
                    round.clone()
                } else {
                    let mut next = vec![(format!("{arrow} "), self.theme.text.dim)];
                    next.extend(round.iter().cloned());
                    next
                };
            }
        }
        lines.push(self.fit(line, width));
        lines
    }

    /// The external rounds spent of their budget, as a bar and the numbers in
    /// words. A line too narrow for both wraps the bar under its label.
    fn budget_lines(&self, runtime: &Runtime, width: usize) -> Vec<Line<'static>> {
        let spent = runtime.budget.spent as usize;
        let total = self.budget_limit(runtime) as usize;
        let bar = chrome::progress_bar(
            spent,
            total,
            BUDGET_CELLS,
            budget_slot(spent, total),
            &self.theme,
        )
        .into_iter()
        .map(|span| (span.content.into_owned(), span.style));
        let numbers = vec![
            (" ".to_string(), Style::default()),
            (spent.to_string(), self.theme.text.strong),
            (" of ".to_string(), self.theme.text.dim),
            (total.to_string(), self.theme.text.strong),
        ];
        let label = ("rounds ".to_string(), self.theme.text.dim);
        let bar_and_numbers: Vec<(String, Style)> = bar.chain(numbers).collect();
        let mut one = vec![label.clone()];
        one.extend(bar_and_numbers.iter().cloned());
        if spans_width(&one) <= width {
            return vec![self.fit(one, width)];
        }
        vec![
            self.fit(vec![label], width),
            self.fit(bar_and_numbers, width),
        ]
    }

    /// The limit the budget reads. The record holds the task in flight's limit,
    /// and holds none when no task is in flight: the configured limit stands in,
    /// so the budget never reads `0 of 0`.
    fn budget_limit(&self, runtime: &Runtime) -> u32 {
        if runtime.budget.total > 0 {
            return runtime.budget.total;
        }
        self.session()
            .map_or(Config::default().round_limit, |config| config.round_limit)
    }

    /// The open findings, as a count and, when the record holds them, the
    /// count of each severity on its own slot. A line too narrow for both
    /// wraps the severities under the count.
    fn findings_lines(&self, runtime: &Runtime, width: usize) -> Vec<Line<'static>> {
        if runtime.findings == 0 {
            return vec![self.fit(
                vec![("no open findings".to_string(), self.theme.text.dim)],
                width,
            )];
        }
        let noun = if runtime.findings == 1 {
            " open finding"
        } else {
            " open findings"
        };
        let count = vec![
            (runtime.findings.to_string(), self.theme.text.strong),
            (noun.to_string(), self.theme.text.normal),
        ];
        let Some(severities) = runtime.severities else {
            return vec![self.fit(count, width)];
        };
        let parts = [
            (severities.high, self.theme.semantic.error, "high"),
            (severities.medium, self.theme.semantic.warn, "medium"),
            (severities.low, self.theme.semantic.info, "low"),
        ]
        .map(|(number, slot, word)| {
            vec![
                (number.to_string(), slot),
                (format!(" {word}"), self.theme.text.normal),
            ]
        });
        let mut breakdown = Vec::new();
        for (index, part) in parts.into_iter().enumerate() {
            if index > 0 {
                breakdown.push((" · ".to_string(), self.theme.text.dim));
            }
            breakdown.extend(part);
        }
        let mut one = count.clone();
        one.push((" · ".to_string(), self.theme.text.dim));
        one.extend(breakdown.iter().cloned());
        if spans_width(&one) <= width {
            return vec![self.fit(one, width)];
        }
        vec![self.fit(count, width), self.fit(breakdown, width)]
    }

    /// The stamp: whether the automation runs, and why when it does not.
    fn stamp_line(&self, runtime: &Runtime, width: u16) -> Line<'static> {
        let (icon, says, style) = if runtime.stamp.runs {
            (
                Icon::Running,
                format!("running since {}", runtime.started_at),
                self.theme.semantic.ok,
            )
        } else {
            let why = runtime.stamp.why.as_deref().unwrap_or("no reason given");
            (
                Icon::Stopped,
                format!("not running: {why}"),
                self.theme.semantic.warn,
            )
        };
        let says = format!("{} {says}", icon.glyph(self.icons));
        self.fit(vec![(says, style)], usize::from(width))
    }

    /// A line of spans, cut to the width with the cut marked. A line that
    /// fits is kept whole. One that does not keeps the spans that fit beside
    /// the marker, and the span that runs out is cut with it: a span that
    /// fills the width exactly is never the end of a line that had more.
    fn fit(&self, spans: Vec<(String, Style)>, width: usize) -> Line<'static> {
        if width == 0 {
            return Line::from(Vec::<Span<'static>>::new());
        }
        let total: usize = spans.iter().map(|(text, _)| text_width(text)).sum();
        if total <= width {
            let out: Vec<Span<'static>> = spans
                .into_iter()
                .map(|(text, style)| Span::styled(text, style))
                .collect();
            return Line::from(out);
        }
        let mut room = width - 1;
        let mut out = Vec::new();
        for (text, style) in spans {
            let used = text_width(&text);
            if used <= room {
                room -= used;
                out.push(Span::styled(text, style));
            } else {
                out.push(Span::styled(format!("{}…", head_to(&text, room)), style));
                break;
            }
        }
        Line::from(out)
    }

    /// A read's error with the reason first: the catalogue names the tool, then
    /// why it failed (`{tool} failed: {why}`), so a long tool path would push
    /// the reason past the popup's edge. The tool follows the reason, its
    /// program cut to its file name.
    fn reason_first(error: &str) -> String {
        let split = error
            .split_once(" failed: ")
            .map(|(tool, why)| (format!("failed: {why}"), tool))
            .or_else(|| {
                error
                    .strip_suffix(" failed")
                    .map(|tool| ("failed".to_string(), tool))
            })
            .or_else(|| {
                error
                    .split_once(": ")
                    .map(|(tool, why)| (why.to_string(), tool))
            });
        match split {
            Some((reason, tool)) => format!("{reason} · {}", tool_name(tool)),
            None => error.to_string(),
        }
    }

    /// The choice: a small list centred over the window, with its title on the
    /// agent's role.
    ///
    /// The list scrolls to keep its cursor on screen; the entry under the cursor
    /// takes the selection's paint. A choice the catalogue has not answered yet
    /// says it is reading; one that cannot be filled says why on the failure
    /// slot rather than opening empty. The id input shows the id typed, and
    /// whether it has the shape of one.
    fn choice_pane(&mut self, frame: &mut Frame, area: Rect) {
        let Some(choice) = &self.choice else {
            return;
        };
        let row = |text: &str, style: Style| picker::Row {
            text: text.to_string(),
            style,
        };
        let (lead, entries) = match &choice.state {
            ChoiceState::Reading => (vec![row(CATALOG_READING, self.theme.text.dim)], Vec::new()),
            ChoiceState::Failed(error) => {
                let lead = vec![
                    row(CATALOG_UNREADABLE, self.theme.text.normal),
                    row(&Self::reason_first(error), self.theme.semantic.error),
                ];
                let entries = if choice.field == Pick::Field(Field::Model) {
                    self.entry_rows(choice)
                } else {
                    Vec::new()
                };
                (lead, entries)
            }
            ChoiceState::Typing(text) => {
                let level = choice.field == Pick::Field(Field::Effort);
                let shaped = if level {
                    pick::is_typed_level(text)
                } else {
                    pick::is_typed_id(text)
                };
                let (hint, style) = match (level, text.is_empty() || shaped) {
                    (true, true) => (TYPE_LEVEL_HINT, self.theme.text.dim),
                    (true, false) => (NOT_A_LEVEL, self.theme.semantic.error),
                    (false, true) => (TYPE_HINT, self.theme.text.dim),
                    (false, false) => (NOT_A_MODEL_ID, self.theme.semantic.error),
                };
                let lead = vec![
                    row(&format!("> {text}_"), self.theme.text.normal),
                    row(hint, style),
                ];
                (lead, Vec::new())
            }
            ChoiceState::Listed => (Vec::new(), self.entry_rows(choice)),
            ChoiceState::Empty => (
                vec![row(self.empty_lead(choice), self.theme.text.dim)],
                self.entry_rows(choice),
            ),
        };
        let picked = picker::draw(
            frame,
            picker::popup(area, choice.rows()),
            &choice.title,
            choice.icon,
            self.icons,
            &self.theme,
            &lead,
            &entries,
            Some(choice.cursor),
        );
        self.hits.choice = picked;
    }

    /// The crew-size selector: one line per size, the roles it has drawn as
    /// their icons and the roles it leaves out as empty circles, then the hint.
    fn crew_pane(&mut self, frame: &mut Frame, area: Rect) {
        let Some(cursor) = self.crew_cursor else {
            return;
        };
        let entries: Vec<picker::Row> = (1..=CREW_ORDER.len())
            .map(|size| picker::Row {
                text: self.crew_entry(size),
                style: self.theme.text.normal,
            })
            .collect();
        let picked = picker::draw(
            frame,
            picker::popup(area, entries.len()),
            CREW_SIZE_TITLE,
            Icon::Config,
            self.icons,
            &self.theme,
            &[],
            &entries,
            (!self.crew_unsized).then_some(cursor),
        );
        self.hits.crew = picked;
    }

    /// One size's line in the selector: the glyph of each role the size has,
    /// then the glyph of each it leaves out, then the size's hint.
    fn crew_entry(&self, size: usize) -> String {
        let roles = crew_roles(size);
        let glyphs: String = CREW_ORDER
            .iter()
            .map(|role| {
                if roles.contains(role) {
                    role_icon(*role).glyph(self.icons)
                } else {
                    Icon::RoleAbsent.glyph(self.icons)
                }
            })
            .collect();
        format!("{glyphs} {}", CREW_HINTS[size - 1])
    }

    /// The choice's entries as the picker draws them: a harness the machine
    /// does not have is dim and says so.
    /// The line an empty choice shows in place of its list. An effort choice
    /// says why it has no levels: no model yet, or one that takes none. A model
    /// the catalogue does not list is offered levels, so it is never empty.
    fn empty_lead(&self, choice: &Choice) -> &'static str {
        if choice.field == Pick::Field(Field::Model) {
            return NO_MODELS;
        }
        match self
            .session()
            .and_then(|config| config.agents.get(choice.agent))
        {
            Some(row) if row.model.is_empty() => NO_MODEL_FIRST,
            _ => NO_LEVELS,
        }
    }

    fn entry_rows(&self, choice: &Choice) -> Vec<picker::Row> {
        choice
            .entries
            .iter()
            .map(|entry| {
                if entry.pickable {
                    picker::Row {
                        text: entry.text.clone(),
                        style: self.theme.text.normal,
                    }
                } else {
                    picker::Row {
                        text: format!("{} {NOT_INSTALLED}", entry.text),
                        style: self.theme.text.dim,
                    }
                }
            })
            .collect()
    }

    /// The help: the keys that work, in the sidebar and in the choice, with
    /// the least useful lines giving way first on a small window.
    fn help_pane(&self, frame: &mut Frame, area: Rect) {
        let popup = help_popup(area);
        if popup.width < 4 || popup.height < 3 {
            return;
        }
        frame.render_widget(Clear, popup);
        let block = chrome::pane(HELP_TITLE, Icon::Config, self.icons, true, &self.theme);
        let inner = block.inner(popup);
        frame.render_widget(block, popup);
        let width = usize::from(inner.width);
        let room = usize::from(inner.height);
        if width == 0 || room == 0 {
            return;
        }
        let mut lines = self.help_lines(width);
        if lines.len() > room {
            // The lines give way from the least to the most useful: the keys
            // a human who is stuck needs most stay to the end.
            let mut order: Vec<usize> = (0..lines.len()).collect();
            order.sort_by_key(|index| lines[*index].0);
            let mut dropped = vec![false; lines.len()];
            let mut held = lines.len();
            for index in order {
                if held <= room {
                    break;
                }
                if lines[index].0 == u8::MAX {
                    continue;
                }
                dropped[index] = true;
                held -= 1;
            }
            lines = lines
                .into_iter()
                .enumerate()
                .filter(|(index, _)| !dropped[*index])
                .map(|(_, pair)| pair)
                .collect();
        }
        let shown: Vec<Line<'static>> = lines.into_iter().map(|(_, line)| line).collect();
        frame.render_widget(Paragraph::new(shown), inner);
    }

    /// The help's lines, with the rank that decides which one gives way
    /// first. Zero gives way first; `u8::MAX` never gives way.
    ///
    /// The keys are the ones that work where the help was opened: the
    /// sidebar's in the window, the choice's over the choice. `enter` is
    /// named only when the cursor is on the row it opens.
    fn help_lines(&self, width: usize) -> Vec<(u8, Line<'static>)> {
        let line = |key: &str, says: &str| {
            let key = cut_to(&format!(" {key} "), width);
            let used = text_width(&key);
            let says = cut_to(&format!(" {says}"), width.saturating_sub(used));
            Line::from(vec![
                Span::styled(key, self.theme.chrome.key),
                Span::styled(says, self.theme.text.normal),
            ])
        };
        if let Some(choice) = &self.choice {
            let mut lines = Vec::new();
            if choice.moves() {
                lines.push((0, line("↑↓ j/k", "move")));
            }
            lines.push((1, line("ctrl-c", "quit")));
            lines.push((2, line(CLOSE_KEY, "close")));
            if choice.pickable() {
                lines.push((3, line(CHOOSE_KEY, "pick")));
            }
            lines.push((u8::MAX, line("q", "quit")));
            lines.push((u8::MAX, line("?", "this help")));
            return lines;
        }
        if self.crew_cursor.is_some() {
            return vec![
                (0, line("↑↓ j/k", "move")),
                (1, line("ctrl-c", "quit")),
                (2, line(CLOSE_KEY, "close")),
                (3, line(CHOOSE_KEY, "pick")),
                (u8::MAX, line("q", "quit")),
                (u8::MAX, line("?", "this help")),
            ];
        }
        if self.audit.is_some() {
            let mut lines = vec![(0, line("↑↓ j/k", "move")), (1, line("ctrl-c", "quit"))];
            if matches!(self.audit_row(), Some(AuditRow::Run(_))) {
                let says = if self.audit_row_open() {
                    "close the run"
                } else {
                    "expand the run"
                };
                lines.push((2, line(CHOOSE_KEY, says)));
            }
            if self.audit_resumable() {
                lines.push((2, line(RESUME_KEY, "resume the session in a tab")));
            }
            lines.push((2, line(AUDIT_KEY, "back to the flow")));
            lines.push((u8::MAX, line("q", "quit")));
            lines.push((u8::MAX, line("?", "this help")));
            return lines;
        }
        if self.focus == Focus::Queue {
            return vec![
                (0, line("↑↓ j/k", "move")),
                (1, line("ctrl-c", "quit")),
                (2, line(MARK_KEY, "mark the task under the cursor")),
                (
                    2,
                    line(
                        ORDER_KEYS,
                        "move the task up or down the run order, before a run",
                    ),
                ),
                (
                    2,
                    line(MARK_ALL_KEY, "mark every claimable task, or unmark them"),
                ),
                (
                    3,
                    line(START_KEY, "start the orchestrator over the marked tasks"),
                ),
                (3, line(FOCUS_KEY, "back to the configuration")),
                (u8::MAX, line("q", "quit")),
                (u8::MAX, line("?", "this help")),
            ];
        }
        let mut lines = Vec::new();
        if self.agents_drawn
            && self
                .session()
                .is_some_and(|config| !config.agents.is_empty())
        {
            lines.push((0, line("↑↓ j/k", "move")));
        }
        lines.push((1, line("ctrl-c", "quit")));
        lines.push((2, line(RELOAD_KEY, "reload")));
        if self.can_choose() {
            lines.push((3, line(CHOOSE_KEY, "choose")));
        }
        if self.session().is_some() {
            lines.push((3, line(CREW_KEY, "crew size")));
        }
        if !self.queued.is_empty() {
            lines.push((3, line(FOCUS_KEY, "the queue")));
        }
        lines.push((3, line(START_KEY, "start the orchestrator")));
        lines.push((u8::MAX, line("q", "quit")));
        lines.push((u8::MAX, line("?", "this help")));
        lines
    }

    /// The footer at `width`, in `rows` rows: the keys that work, then the
    /// closing keys, which answer wherever `?` opens the help. `ctrl-c` quits
    /// as in raul, and the navigation keys are named in the help alone.
    fn footer_lines(&self, width: u16, rows: u16) -> Vec<Line<'static>> {
        let part = |key: &str, says: &str| chrome::key_chip(key, says, &self.theme);
        let closing = vec![part("?", "help"), part("q", "quit")];
        if self.help {
            let actions = vec![part(CLOSE_KEY, "close help")];
            return chrome::footer(&actions, &closing, width, rows, &self.theme);
        }
        if self.crew_cursor.is_some() {
            let actions = vec![part(CLOSE_KEY, "close"), part(CHOOSE_KEY, "pick")];
            return chrome::footer(&actions, &closing, width, rows, &self.theme);
        }
        if self.audit.is_some() {
            let mut actions = Vec::new();
            if matches!(self.audit_row(), Some(AuditRow::Run(_))) {
                let says = if self.audit_row_open() {
                    "close"
                } else {
                    "expand"
                };
                actions.push(part(CHOOSE_KEY, says));
            }
            if self.audit_resumable() {
                actions.push(part(RESUME_KEY, "resume"));
            }
            actions.push(part(AUDIT_KEY, "flow"));
            return chrome::footer(&actions, &closing, width, rows, &self.theme);
        }
        if let Some(choice) = &self.choice {
            if choice.typing() {
                // The id input takes the letters, so `q` and `?` are text here.
                let mut actions = vec![part(CLOSE_KEY, "back")];
                if choice.pickable() {
                    actions.push(part(CHOOSE_KEY, "pick"));
                }
                actions.push(part("ctrl-c", "quit"));
                return chrome::footer(&actions, &[], width, rows, &self.theme);
            }
            let mut actions = vec![part(CLOSE_KEY, "close")];
            if choice.pickable() {
                actions.push(part(CHOOSE_KEY, "pick"));
            }
            return chrome::footer(&actions, &closing, width, rows, &self.theme);
        }
        let mut actions = Vec::new();
        if self.focus == Focus::Queue {
            actions.push(part(MARK_KEY, "mark"));
            actions.push(part(MARK_ALL_KEY, "mark all"));
            if self.can_order() {
                actions.push(part(ORDER_KEYS, "order"));
            }
            if let Some(says) = self.start_says() {
                actions.push(part(START_KEY, says));
            }
            actions.push(part(FOCUS_KEY, "configuration"));
            return chrome::footer(&actions, &closing, width, rows, &self.theme);
        }
        if self.can_choose() {
            actions.push(part(CHOOSE_KEY, "choose"));
        }
        actions.push(part(RELOAD_KEY, "reload"));
        if self.session().is_some() {
            actions.push(part(CREW_KEY, "crew size"));
        }
        actions.push(part(AUDIT_KEY, "audit"));
        if !self.queued.is_empty() {
            actions.push(part(FOCUS_KEY, "queue"));
        }
        if let Some(says) = self.start_says() {
            actions.push(part(START_KEY, says));
        }
        chrome::footer(&actions, &closing, width, rows, &self.theme)
    }
}

/// The tool an error names: its program cut to the file name, its arguments
/// kept.
fn tool_name(command: &str) -> String {
    let mut words = command.split(' ');
    let program = words.next().unwrap_or_default();
    let name = Path::new(program)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| program.to_string());
    std::iter::once(name.as_str())
        .chain(words)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The index a click at `at` picks, from the regions a frame drew.
fn hit(regions: &[(Rect, usize)], at: Position) -> Option<usize> {
    regions
        .iter()
        .find(|(rect, _)| rect.contains(at))
        .map(|(_, index)| *index)
}

/// Where the help sits: three fifths of the window, centred.
fn help_popup(area: Rect) -> Rect {
    let width = area.width.saturating_mul(3) / 5;
    let height = area.height.saturating_mul(3) / 5;
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}

/// One block of the main pane, before it is drawn.
struct Section {
    title: &'static str,
    icon: Icon,
    lines: Vec<Line<'static>>,
    /// The lines a click picks, each with the queue row it is: the queue's
    /// only.
    picks: Vec<(usize, usize)>,
}

/// One step of the flow strip: the order's name for it, the role that holds
/// it, and whether it is the step in flight.
struct FlowStep {
    /// The step's name, as the order spells it.
    name: String,
    /// The role that holds the step: the end of the flow has none.
    role: Option<Role>,
    /// Whether the step is the one in flight.
    flying: bool,
}

/// The step of the flow that runs while the task in flight is in that status.
///
/// The status names the step: the build while the task executes, the review
/// while it is in review, and the fix while it is being remediated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flying {
    /// The build: the task is executing.
    Build,
    /// The review: the task is in review.
    Review,
    /// The fix: the task is being remediated.
    Remediate,
}

impl Flying {
    /// The step's name in the project's own order: what an order whose gates
    /// say nothing of the sort falls back to.
    fn name(self) -> &'static str {
        match self {
            Flying::Build => FLOW_BUILD,
            Flying::Review => FLOW_REVIEW,
            Flying::Remediate => FLOW_REMEDIATE,
        }
    }
}

/// The step of the flow that runs while the task in flight is in that status.
///
/// The task in flight is the one the round names, and the queue holds its
/// status. A status that names no step — a task waiting for a human, or one
/// the queue holds no row for — leaves the flow as it is.
fn flying_step(runtime: &Runtime) -> Option<Flying> {
    let round = runtime.round.as_ref()?;
    let status = runtime
        .queue
        .iter()
        .find(|item| item.id == round.task)
        .map(|item| item.status)?;
    match status {
        Status::Executing => Some(Flying::Build),
        Status::CodeReview => Some(Flying::Review),
        Status::Remediating => Some(Flying::Remediate),
        _ => None,
    }
}

/// The place in the order of the step that runs while the task in flight is
/// in that status.
///
/// The order's gates say which of its steps that is: the step that reaches
/// executing is the build, the one whose gates leave code-review is the
/// review, and the one that leaves remediating is the fix. An order that
/// names its steps otherwise is read by its gates too; an order whose gates
/// say nothing of the sort falls back to the step's own name.
///
/// The step is one the strip draws: the search starts where the loop starts,
/// so the step in flight is always a step on the line.
fn flying_at(order: &[OrderStep], flying: Flying) -> Option<usize> {
    let start = loop_start(order);
    let drawn = &order[start..];
    let by_gate = match flying {
        Flying::Build => drawn
            .iter()
            .position(|step| step.gates.iter().any(|gate| gate.to == Status::Executing)),
        Flying::Review => drawn.iter().position(|step| {
            step.gates
                .iter()
                .any(|gate| gate.from == Status::CodeReview)
        }),
        Flying::Remediate => drawn.iter().position(|step| {
            step.gates
                .iter()
                .any(|gate| gate.from == Status::Remediating)
        }),
    };
    by_gate
        .or_else(|| drawn.iter().position(|step| step.step == flying.name()))
        .map(|at| start + at)
}

/// The project's own order, read once: a session with no configuration draws
/// the flow from it.
fn default_order() -> &'static [OrderStep] {
    static ORDER: OnceLock<Vec<OrderStep>> = OnceLock::new();
    ORDER.get_or_init(|| Config::default().order)
}

/// Where the loop starts in the order: the build step, the one the task runs
/// once it is approved. An order that names no build step is read by its
/// gate, and an order that names neither is the loop itself.
///
/// The strip draws the order from here on, and the step in flight is one of
/// these steps.
fn loop_start(order: &[OrderStep]) -> usize {
    order
        .iter()
        .position(|step| step.step == FLOW_BUILD)
        .or_else(|| {
            order.iter().position(|step| {
                step.gates
                    .iter()
                    .any(|gate| gate.from == Status::Approved && gate.to == Status::Executing)
            })
        })
        .unwrap_or(0)
}

/// The flow's step names, as the strip draws them.
///
/// The names are whole while they fit. When they do not, they share the
/// columns that are left: each name keeps the same width, the longest keeps
/// one more when the share does not use them all, and every cut is marked.
/// Every step stays on the line, and the line never wraps.
///
/// A pane too narrow to leave a column for every name draws no strip at all:
/// a strip that keeps every step is the whole of it.
fn flow_names(steps: &[FlowStep], width: usize) -> Option<Vec<String>> {
    let arrows = text_width(FLOW_ARROW) * steps.len().saturating_sub(1);
    // The spinner, the role's icon and the space on each side of them, for
    // every step marked.
    let marked = steps.iter().filter(|step| step.flying).count() * 4;
    let count = steps.len();
    let room = width.saturating_sub(arrows).saturating_sub(marked);
    if room < count {
        // No column for a name each: the strip would drop its last steps.
        return None;
    }
    let names: Vec<String> = steps.iter().map(|step| step.name.clone()).collect();
    let whole: usize = names.iter().map(|name| text_width(name)).sum();
    if whole <= room {
        return Some(names);
    }
    let share = room / count;
    let mut widths = vec![share; count];
    let mut left = room.saturating_sub(share * count);
    // The columns the share does not use go to the names it cuts: the step
    // in flight first, then the longest.
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by_key(|at| {
        (
            !steps[*at].flying,
            std::cmp::Reverse(text_width(&names[*at])),
        )
    });
    for at in order {
        if left == 0 {
            break;
        }
        if text_width(&names[at]) <= widths[at] {
            continue;
        }
        widths[at] += 1;
        left -= 1;
    }
    Some(
        names
            .iter()
            .zip(widths)
            .map(|(name, at)| cut_to(name, at))
            .collect(),
    )
}

/// Where a task of the run stands, as the queue shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Waiting for an agent: approved, with no hold.
    Queued,
    /// In code review with no agent holding it: waiting for a reviewer.
    Waiting,
    /// An agent holds it, or it is being built or fixed.
    Running,
    /// Finished.
    Done,
    /// It cannot go on without a human: needs-human, or an overlay holds it.
    Stuck,
}

/// Where a queue row stands. A held task is running, whatever its status; an
/// unheld one in code review is waiting for a reviewer.
fn stage_of(runtime: &Runtime, item: &QueueItem) -> Stage {
    if item.status == Status::Done {
        Stage::Done
    } else if stuck_why(item).is_some() {
        Stage::Stuck
    } else if runtime.is_held(&item.id)
        || matches!(item.status, Status::Executing | Status::Remediating)
    {
        Stage::Running
    } else if item.status == Status::CodeReview {
        Stage::Waiting
    } else {
        Stage::Queued
    }
}

/// Why a task is stuck: cancelled first, as it is final; then needs-human,
/// or the overlay that holds it.
fn stuck_why(item: &QueueItem) -> Option<&'static str> {
    if item.overlays.cancelled.is_some() {
        Some("cancelled")
    } else if item.status == Status::NeedsHuman {
        Some("needs-human")
    } else if item.overlays.blocked.is_some() {
        Some("blocked")
    } else if item.overlays.deferred.is_some() {
        Some("deferred")
    } else {
        None
    }
}

/// Whether a row is picked by `s` and the marks: a task the record calls
/// claimable, that no agent holds and that is not done or stuck. Unheld
/// in-flight work is picked too: before a run, talita's resumable tasks are
/// handed to it.
fn is_pickable(runtime: &Runtime, item: &QueueItem) -> bool {
    // A run's member of a batch is drawn in its batch's row, never picked.
    item.batch().is_none()
        && item.claimable
        && !runtime.is_held(&item.id)
        && matches!(
            stage_of(runtime, item),
            Stage::Queued | Stage::Waiting | Stage::Running
        )
}

/// The words of a queue row: `queued`, `running · build` (with the round when
/// the task is the one in flight), `waiting · review`, `done`, or
/// `stuck · <why>`.
fn stage_text(runtime: &Runtime, item: &QueueItem, stage: Stage) -> String {
    match stage {
        Stage::Queued => "queued".to_string(),
        Stage::Waiting => format!("waiting · {}", step_word(item)),
        Stage::Done => "done".to_string(),
        Stage::Stuck => format!("stuck · {}", stuck_why(item).unwrap_or_default()),
        Stage::Running => {
            let step = step_word(item);
            match &runtime.round {
                Some(round) if round.task == item.id => format!(
                    "running · {step} · {}",
                    round_of(round.number, runtime.budget.total)
                ),
                _ => format!("running · {step}"),
            }
        }
    }
}

/// The word a running row's step reads: `review` in code review, else
/// `build`.
fn step_word(item: &QueueItem) -> &'static str {
    if item.status == Status::CodeReview {
        "review"
    } else {
        "build"
    }
}

/// A running row's short status: the stage and the round, `review · 2/5`, for
/// the task in flight; its stage alone otherwise.
fn short_stage_text(runtime: &Runtime, item: &QueueItem) -> String {
    let step = step_word(item);
    match &runtime.round {
        Some(round) if round.task == item.id => {
            format!("{step} · {}/{}", round.number, runtime.budget.total)
        }
        _ => step.to_string(),
    }
}

/// A row's word at its width: the long status while the id and the word fit,
/// else a running row's short form before anything is cut. Another stage keeps
/// its word, and `fit` cuts it as it always has.
fn fitted_word(
    runtime: &Runtime,
    item: &QueueItem,
    stage: Stage,
    word: String,
    head: usize,
    width: usize,
) -> String {
    if head + 2 + text_width(&word) <= width || stage != Stage::Running {
        return word;
    }
    short_stage_text(runtime, item)
}

/// Whether a member row of `batch` is in the runtime's queue.
fn batch_in_run(runtime: &Runtime, batch: &str) -> bool {
    runtime.queue.iter().any(|item| item.batch() == Some(batch))
}

/// Whether a batch reads running between its members: talita derives ready,
/// the run is open, and the batch's members are in the run's queue. ADR 0024
/// keeps the runtime out of talita's rule; hugo reads it itself.
fn batch_runs_between_members(runtime: &Runtime, batch: &BatchRow) -> bool {
    batch.status == "ready" && runtime.stamp.runs && batch_in_run(runtime, &batch.id)
}

/// Whether a batch hugo has no row for reads running between its members:
/// the run is open, the queue holds its members, none is in flight, stuck,
/// waiting or draft, and not every member is done.
fn queue_batch_runs_between_members(runtime: &Runtime, members: &[&QueueItem]) -> bool {
    runtime.stamp.runs
        && !members.is_empty()
        && !members.iter().all(|item| item.status == Status::Done)
        && members.iter().all(|item| {
            !matches!(
                stage_of(runtime, item),
                Stage::Running | Stage::Stuck | Stage::Waiting
            ) && !matches!(item.status, Status::Draft | Status::Groomed)
        })
}

/// A batch's status as hugo draws it: talita's derived status, except that a
/// batch in an open run's queue reads running between its members, when the
/// members alone would derive ready.
fn batch_status<'a>(runtime: &Runtime, batch: &'a BatchRow) -> &'a str {
    if batch_runs_between_members(runtime, batch) {
        "running"
    } else {
        &batch.status
    }
}

/// A batch's words: its status as hugo draws it and its count,
/// `ready · 0 of 3 done`.
fn batch_words(runtime: &Runtime, batch: &BatchRow) -> String {
    format!(
        "{} · {} of {} done",
        batch_status(runtime, batch),
        batch.done,
        batch.total
    )
}

/// `round n of max`: a task's place in its review budget. The round strip
/// reuses it.
pub fn round_of(number: u32, max: u32) -> String {
    format!("round {number} of {max}")
}

/// The style of a queue row's words: the phase's colour, stuck in warn.
fn stage_style(theme: &Theme, stage: Stage) -> Style {
    match stage {
        Stage::Queued => phase_style(theme, Status::Approved),
        Stage::Waiting => phase_style(theme, Status::CodeReview),
        Stage::Running => phase_style(theme, Status::Executing),
        Stage::Done => phase_style(theme, Status::Done),
        Stage::Stuck => theme.semantic.warn,
    }
}

/// The slot the budget bar is filled in: `semantic.ok` under half spent,
/// `semantic.warn` up to four fifths, and `semantic.error` above that.
fn budget_slot(spent: usize, total: usize) -> Slot {
    if total == 0 || spent * 2 < total {
        Slot::SemanticOk
    } else if spent * 5 <= total * 4 {
        Slot::SemanticWarn
    } else {
        Slot::SemanticError
    }
}

/// The model's own name, without the provider the configuration names.
fn short_model(model: &str) -> &str {
    model.rsplit('/').next().unwrap_or(model)
}

/// How long an agent has held what it holds: `10d`, `5h`, `12m`, or
/// `under a minute`. `—` when it holds nothing.
///
/// The length is derived from the record's `since` and the frame's one
/// instant; the pane does not read a clock of its own.
fn held_length(since: Option<&str>, now: &str) -> String {
    let Some(since) = since else {
        return "—".to_string();
    };
    let (Some(since), Some(now)) = (parse_rfc3339(since), parse_rfc3339(now)) else {
        return "unknown".to_string();
    };
    age_text(now - since)
}

/// One agent's cells in the crew table: the text of each and its paint. The
/// phrase is the same task and hold in words, for a row drawn alone.
struct CrewRow {
    role: (String, Style),
    model: (String, Style),
    holds: (String, Style),
    hold: (String, Style),
    state: (String, Style),
    phrase: (String, Style),
}

impl CrewRow {
    /// The cells in the table's column order.
    fn columns(&self) -> [(String, Style); CREW_COLUMNS] {
        [
            self.role.clone(),
            self.model.clone(),
            self.holds.clone(),
            self.hold.clone(),
            self.state.clone(),
        ]
    }

    /// The cells of a row drawn alone, where no header names the columns.
    fn alone(&self) -> [(String, Style); 4] {
        [
            self.role.clone(),
            self.model.clone(),
            self.phrase.clone(),
            self.state.clone(),
        ]
    }

    /// The row on one line: the agent, its model, what it holds, its state.
    fn on_one_line(&self) -> Vec<Vec<(String, Style)>> {
        vec![joined(&self.alone())]
    }

    /// The row on two lines: the agent, its model and state, then what it
    /// holds under them.
    fn on_two_lines(&self) -> Vec<Vec<(String, Style)>> {
        let [role, model, phrase, state] = self.alone();
        vec![joined(&[role, model, state]), continuation(phrase)]
    }

    /// The row on three lines: the agent and its state, then its model and
    /// what it holds under them.
    fn on_three_lines(&self) -> Vec<Vec<(String, Style)>> {
        let [role, model, phrase, state] = self.alone();
        vec![
            joined(&[role, state]),
            continuation(model),
            continuation(phrase),
        ]
    }
}

/// One way of drawing a crew row: the lines it takes, each a line of spans.
type CrewForm = fn(&CrewRow) -> Vec<Vec<(String, Style)>>;

/// A row's cells one gap apart, with no padding.
fn joined(cells: &[(String, Style)]) -> Vec<(String, Style)> {
    let widths: Vec<usize> = cells.iter().map(|(text, _)| text_width(text)).collect();
    row_spans(cells, &widths)
}

/// A line under a crew row: one cell, indented the two columns under the agent.
fn continuation(cell: (String, Style)) -> Vec<(String, Style)> {
    vec![("  ".to_string(), Style::default()), cell]
}

/// A row's cells padded to the columns' widths. The last column is not
/// padded: nothing follows it.
fn row_spans(cells: &[(String, Style)], widths: &[usize]) -> Vec<(String, Style)> {
    let mut spans = Vec::new();
    for (column, (text, style)) in cells.iter().enumerate() {
        if column > 0 {
            spans.push((" ".repeat(CREW_GAP), Style::default()));
        }
        let text = if column + 1 == cells.len() {
            text.clone()
        } else {
            let pad = widths[column].saturating_sub(text_width(text));
            format!("{text}{}", " ".repeat(pad))
        };
        spans.push((text, *style));
    }
    spans
}

/// The width of a crew table's columns with the gaps between them.
fn columns_width(widths: &[usize]) -> usize {
    widths.iter().sum::<usize>() + CREW_GAP * widths.len().saturating_sub(1)
}

/// The width of a line of spans.
fn spans_width(spans: &[(String, Style)]) -> usize {
    spans.iter().map(|(text, _)| text_width(text)).sum()
}

/// The icon of a run: the automation runs, or it stopped.
fn run_icon(runs: bool) -> Icon {
    if runs { Icon::Running } else { Icon::Stopped }
}

/// The stage of a review, in words.
fn stage_word(stage: coding_crew_core::RoundKind) -> &'static str {
    match stage {
        coding_crew_core::RoundKind::SelfReview => "self",
        coding_crew_core::RoundKind::External => "external",
    }
}

/// Where the window puts its parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    /// The title line.
    pub title: Rect,
    /// The line that says the sidebar is not shown, when it is not.
    pub announcement: Option<Rect>,
    /// The configuration, when there is room for it.
    pub sidebar: Option<Rect>,
    /// What is running.
    pub flow: Rect,
    /// The note's rows, above the rule, when there is a note to say.
    pub note: Option<Rect>,
    /// The thin rule over the footer.
    pub rule: Rect,
    /// The footer: one row, or two when its keys do not fit on one.
    pub footer: Rect,
}

/// Break `text` into rows no wider than `width`, at spaces where it can: a
/// word wider than the row is cut at the width, so no row overruns the
/// window. Nothing is dropped, so the text reads whole.
fn wrap_to(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut rows: Vec<String> = Vec::new();
    let mut row = String::new();
    let mut row_width = 0;
    let push = |rows: &mut Vec<String>, row: &mut String, row_width: &mut usize| {
        rows.push(std::mem::take(row));
        *row_width = 0;
    };
    for word in text.split_whitespace() {
        let word_width = text_width(word);
        if row_width > 0 && row_width + 1 + word_width <= width {
            row.push(' ');
            row.push_str(word);
            row_width += 1 + word_width;
            continue;
        }
        if row_width > 0 {
            push(&mut rows, &mut row, &mut row_width);
        }
        if word_width <= width {
            row.push_str(word);
            row_width = word_width;
            continue;
        }
        for character in word.chars() {
            let character_width = text_width(&character.to_string());
            if row_width + character_width > width && row_width > 0 {
                push(&mut rows, &mut row, &mut row_width);
            }
            row.push(character);
            row_width += character_width;
        }
    }
    if !row.is_empty() || rows.is_empty() {
        rows.push(row);
    }
    rows
}

/// The layout of a window: the title, the panes, and the footer.
///
/// The sidebar sits on the left and the main pane takes the rest. A narrow
/// window drops the sidebar whole before the main pane is squeezed: the
/// sidebar is there only while the main pane keeps its own least width, so
/// the window narrows by losing the sidebar, not by squeezing the flow.
///
/// The announcement of a dropped sidebar is charged to the body, not to the
/// chrome: a screen too short for everything loses its title and its footer
/// first, and the fact that the configuration is not shown is the last line
/// to give way. The note takes `note` rows, and the footer `footer`.
pub fn screen(area: Rect, note: u16, footer: u16) -> Screen {
    let sidebar_shown = area.width >= SIDEBAR_MIN_WIDTH;
    // The note is there only while a start has something to say: a window
    // without one keeps the rows it always had. While a note is present the
    // body has no least height: the note's rows come first, and a short window
    // gives up the panes rather than a word of the note. What still does not
    // fit is dropped by the caller from the top, so the rows kept are the
    // note's last ones.
    let note = note.min(area.height.saturating_sub(2).saturating_sub(footer));
    let body_min = if note > 0 { 0 } else { 3 };
    let mut constraints = vec![Constraint::Length(1), Constraint::Min(body_min)];
    if note > 0 {
        constraints.push(Constraint::Length(note));
    }
    constraints.push(Constraint::Length(1));
    constraints.push(Constraint::Length(footer));
    let rows = Layout::vertical(constraints).split(area);
    let last = rows.len() - 1;
    let footer = rows[last];
    let rule = rows[last - 1];
    let note = (note > 0).then(|| rows[2]);
    let (announcement, body) = if sidebar_shown {
        (None, rows[1])
    } else {
        // The fact takes the first row of the body whenever the body has
        // one: it is the last line to give way, not the first.
        let announcement = Rect {
            height: u16::from(rows[1].height > 0),
            ..rows[1]
        };
        let body = Rect {
            y: rows[1].y + announcement.height,
            height: rows[1].height - announcement.height,
            ..rows[1]
        };
        ((announcement.height > 0).then_some(announcement), body)
    };
    let (sidebar, flow) = if sidebar_shown {
        let panes = Layout::horizontal([
            Constraint::Length(SIDEBAR_WIDTH),
            Constraint::Min(MAIN_MIN_WIDTH),
        ])
        .split(body);
        (Some(panes[0]), panes[1])
    } else {
        (None, body)
    };
    Screen {
        title: rows[0],
        announcement,
        sidebar,
        flow,
        note,
        rule,
        footer,
    }
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;

    use std::fs;
    use std::sync::Arc;

    use coding_crew_core::config::CONFIG_FILE;
    use coding_crew_core::config::Gate;

    use super::*;
    use coding_crew_core::RoundKind;
    use coding_crew_core::config::LEGACY_CONFIG_FILE;
    use coding_crew_core::runtime::AgentState;
    use coding_crew_core::runtime::{
        Budget, Composition, CrewMember, EarlierRound, QueueItem, RuntimeRound, Severities, Stamp,
    };
    use coding_crew_core::{Role, Status};
    use coding_crew_theme::Preset;
    use std::path::Path;

    use crate::mux::{FakeMux, Mux, Rex, Unchosen};

    fn theme() -> Theme {
        Theme::preset(Preset::Dark)
    }

    /// A key press with no modifier.
    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    /// A scratch home folder for one test, removed when the guard drops.
    fn scratch(name: &str) -> (tempfile::TempDir, PathBuf) {
        let scratch = tempfile::Builder::new()
            .prefix(&format!("hugo-app-{name}-"))
            .tempdir()
            .expect("a scratch home");
        let dir = scratch.path().to_path_buf();
        (scratch, dir)
    }

    /// Whether `id` is a uuid v4: 36 characters, with the version and variant
    /// seats as RFC 4122 sets them.
    fn is_uuid_v4(id: &str) -> bool {
        let bytes = id.as_bytes();
        let hyphens = [8, 13, 18, 23];
        bytes.len() == 36
            && hyphens.iter().all(|index| bytes[*index] == b'-')
            && bytes[14] == b'4'
            && matches!(bytes[19], b'8' | b'9' | b'a' | b'b')
            && bytes
                .iter()
                .enumerate()
                .all(|(index, byte)| hyphens.contains(&index) || byte.is_ascii_hexdigit())
    }

    fn member(
        role: Role,
        model: &str,
        holds: Option<&str>,
        since: Option<&str>,
        state: AgentState,
    ) -> CrewMember {
        CrewMember {
            extra: Default::default(),
            role,
            model: model.to_string(),
            actor: None,
            holds: holds.map(str::to_string),
            since: since.map(str::to_string),
            state,
        }
    }

    fn queue_item(id: &str, status: Status) -> QueueItem {
        QueueItem {
            extra: Default::default(),
            id: id.to_string(),
            status,
            claimable: true,
            overlays: Default::default(),
        }
    }

    /// The record the mock writes, in its shape: three agents, one held task
    /// each for the runner and the reviewer, and one claimable task.
    fn runtime() -> Runtime {
        Runtime {
            extra: Default::default(),
            schema_version: None,
            started_at: "2026-11-09T08:30Z".to_string(),
            updated_at: None,
            crew: vec![
                member(
                    Role::Orchestrator,
                    "opencode-go/glm-5.3#high",
                    None,
                    None,
                    AgentState::Idle,
                ),
                member(
                    Role::Builder,
                    "opencode-go/deepseek-v4.1-flash#high",
                    Some("TSK10"),
                    Some("2026-11-09T09:00Z"),
                    AgentState::Executing,
                ),
                member(
                    Role::Reviewer,
                    "opencode-go/glm-5.3#high",
                    Some("TSK13"),
                    Some("2026-11-10T16:00Z"),
                    AgentState::Reviewing,
                ),
            ],
            queue: vec![queue_item("TSK29", Status::Approved)],
            round: Some(RuntimeRound {
                task: "TSK13".to_string(),
                stage: RoundKind::External,
                number: 2,
                earlier: vec![EarlierRound {
                    number: 1,
                    raised: 3,
                }],
            }),
            budget: Budget {
                spent: 18,
                total: 45,
            },
            findings: 17,
            severities: Some(Severities {
                high: 8,
                medium: 8,
                low: 1,
            }),
            stamp: Stamp {
                runs: true,
                why: None,
            },
        }
    }

    /// The paint of one cell.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    struct Paint {
        fg: Color,
        bg: Color,
    }

    /// Draw the window and return the rows and the paint of every cell.
    fn render_with(
        width: u16,
        height: u16,
        runtime: &RuntimeRead,
    ) -> (Vec<String>, Vec<Vec<Paint>>) {
        render_all(width, height, runtime, &sidebar_config())
    }

    /// The configuration the window draws: the project's own flow.
    fn sidebar_config() -> ConfigRead {
        ConfigRead::of(ConfigState::Config(Config::default()))
    }

    /// The model an agent runs, as the window's configuration holds it.
    fn model_of<'a>(window: &'a App, name: &str) -> Option<&'a str> {
        window
            .session()?
            .agents
            .iter()
            .find(|agent| agent.role.as_str() == name)
            .map(|agent| agent.model.as_str())
    }

    /// Open the orchestrator's model choice as a catalogue read that answered
    /// with `loaded` would open it.
    fn answer_choice(window: &mut App, loaded: Result<Catalog, String>) {
        window.show(0, Field::Model, Vec::new(), 0, ChoiceState::Reading);
        window.fill_choice(loaded);
    }

    /// A window on the project's own configuration.
    fn app() -> App {
        App::new(theme(), IconSet::Nerd, sidebar_config(), None)
    }

    /// Draw the window with a configuration of its own.
    fn render_all(
        width: u16,
        height: u16,
        runtime: &RuntimeRead,
        config: &ConfigRead,
    ) -> (Vec<String>, Vec<Vec<Paint>>) {
        let mut app = App::new(theme(), IconSet::Nerd, config.clone(), None);
        render_app(&mut app, width, height, runtime)
    }

    /// Draw a window of the caller's own, at the first frame of the spinner.
    fn render_app(
        app: &mut App,
        width: u16,
        height: u16,
        runtime: &RuntimeRead,
    ) -> (Vec<String>, Vec<Vec<Paint>>) {
        render_frame(app, width, height, runtime, 0)
    }

    /// Draw a window of the caller's own at a frame of the spinner.
    fn render_frame(
        app: &mut App,
        width: u16,
        height: u16,
        runtime: &RuntimeRead,
        tick: usize,
    ) -> (Vec<String>, Vec<Vec<Paint>>) {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        terminal
            .draw(|frame| app.draw(frame, runtime, RENDER_NOW, tick))
            .expect("drawing the window");
        let buffer = terminal.backend().buffer();
        let area = *buffer.area();
        let rows = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buffer.cell((x, y)).map(|cell| cell.symbol()).unwrap_or(" "))
                    .collect::<String>()
            })
            .collect();
        let paint = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| {
                        buffer
                            .cell((x, y))
                            .map(|cell| Paint {
                                fg: cell.fg,
                                bg: cell.bg,
                            })
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .collect();
        (rows, paint)
    }

    fn render(width: u16, height: u16) -> (Vec<String>, Vec<Vec<Paint>>) {
        render_with(width, height, &RuntimeRead::Absent)
    }

    fn render_runtime(
        width: u16,
        height: u16,
        runtime: &Runtime,
    ) -> (Vec<String>, Vec<Vec<Paint>>) {
        render_with(width, height, &RuntimeRead::Record(runtime.clone()))
    }

    /// The colour of the first cell of `needle`, on the row that holds it.
    fn colour_of(rows: &[String], paint: &[Vec<Paint>], needle: &str) -> Color {
        for (y, row) in rows.iter().enumerate() {
            if let Some(at) = row.find(needle) {
                let column = row[..at].chars().count();
                return paint[y][column].fg;
            }
        }
        panic!("{needle} is not on screen: {}", rows.join("\n"));
    }

    /// One row's index, the first that holds `needle`.
    fn row_of(rows: &[String], needle: &str) -> usize {
        rows.iter()
            .position(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("{needle} is not on screen: {}", rows.join("\n")))
    }

    /// The column where `needle` starts on row `row`.
    fn column_at(rows: &[String], row: usize, needle: &str) -> usize {
        rows[row]
            .find(needle)
            .map(|at| rows[row][..at].chars().count())
            .unwrap_or_else(|| panic!("{needle} is not on row {row}"))
    }

    /// The column where a row's content starts, past the borders and the gap.
    fn leading(row: &str) -> usize {
        row.chars()
            .position(|c| c != '│' && c != ' ')
            .unwrap_or_else(|| panic!("{row:?} has no content"))
    }

    #[test]
    fn the_sidebar_is_on_the_left_and_the_main_pane_takes_the_rest() {
        let screen = screen(Rect::new(0, 0, 100, 40), 0, 1);
        let sidebar = screen.sidebar.expect("the sidebar");
        assert_eq!(sidebar.x, 0);
        assert_eq!(sidebar.width, SIDEBAR_WIDTH);
        assert_eq!(screen.flow.x, SIDEBAR_WIDTH);
        assert_eq!(screen.flow.width, 100 - SIDEBAR_WIDTH);
        assert_eq!(screen.announcement, None);
        assert_eq!(screen.title.height, 1);
        assert_eq!(screen.footer.height, 1);
    }

    #[test]
    fn the_sidebar_is_dropped_at_the_width_that_squeezes_the_main_pane() {
        // The sidebar is shown while the main pane keeps its own least
        // width: at the boundary both are there, one column narrower the
        // sidebar is gone and the main pane takes the window.
        let both = screen(Rect::new(0, 0, SIDEBAR_MIN_WIDTH, 40), 0, 1);
        let sidebar = both.sidebar.expect("the sidebar at the boundary");
        assert_eq!(sidebar.width, SIDEBAR_WIDTH);
        assert_eq!(both.flow.width, MAIN_MIN_WIDTH);

        let narrow = screen(Rect::new(0, 0, SIDEBAR_MIN_WIDTH - 1, 40), 0, 1);
        assert_eq!(narrow.sidebar, None, "the sidebar is still drawn");
        assert_eq!(narrow.flow.width, SIDEBAR_MIN_WIDTH - 1);
        assert!(narrow.flow.width > both.flow.width, "the main pane shrank");
        assert_eq!(
            narrow.announcement.map(|area| area.height),
            Some(1),
            "the drop is not announced"
        );

        // Narrowing past the boundary never squeezes the main pane: it grows
        // by the sidebar's width.
        for width in 1..SIDEBAR_MIN_WIDTH {
            let screen = screen(Rect::new(0, 0, width, 40), 0, 1);
            assert_eq!(screen.sidebar, None, "{width}");
            assert_eq!(screen.flow.width, width, "{width}");
            assert!(screen.announcement.is_some(), "{width}: silent drop");
        }
    }

    #[test]
    fn the_dropped_sidebar_is_announced_by_a_line_that_names_it() {
        for width in [40u16, 60, 79] {
            let (rows, paint) = render(width, 12);
            let says = rows
                .iter()
                .find(|row| row.contains("sidebar not shown"))
                .unwrap_or_else(|| panic!("{width}: no line says the sidebar is not shown"));
            assert!(says.contains("configuration"), "{width}: {says}");
            assert!(
                says.chars().count() <= usize::from(width),
                "{width}: {says}"
            );
            // The line is secondary text, like raul's empty states.
            let column = says.find("sidebar").expect("the line");
            assert_eq!(
                paint[rows.iter().position(|row| row == says).expect("the row")][column].fg,
                theme().text.dim.fg.expect("the dim colour")
            );
        }
        // Where there is room, the line names the width the sidebar needs.
        let (rows, _) = render(60, 12);
        let says = rows
            .iter()
            .find(|row| row.contains("sidebar not shown"))
            .expect("the announcement");
        assert!(says.contains("needs 80 columns"), "{says}");
    }

    #[test]
    fn the_empty_states_are_named_on_the_dim_slot() {
        // No home to hold a configuration, and no runtime record: both states
        // are named, and both are painted on the dim slot.
        let (rows, paint) = render_all(
            100,
            40,
            &RuntimeRead::Absent,
            &ConfigRead::of(ConfigState::Absent),
        );
        let text = rows.join("\n");
        assert!(text.contains("no configuration yet"), "{text}");
        assert!(text.contains("nothing is running"), "{text}");
        let dim = theme().text.dim.fg.expect("the dim colour");
        assert_eq!(colour_of(&rows, &paint, "no configuration yet"), dim);
        assert_eq!(colour_of(&rows, &paint, "nothing is running"), dim);
        // The panes are named, and there is no tab bar.
        assert!(text.contains("configuration"), "{text}");
        assert!(text.contains("flow"), "{text}");
        assert!(!text.contains("Overview"), "{text}");
        assert!(!text.contains("Settings"), "{text}");
        assert!(!text.contains("1-5"), "{text}");
    }

    #[test]
    fn the_narrow_window_keeps_the_flow_and_says_the_sidebar_is_gone() {
        let (rows, _) = render(40, 12);
        let text = rows.join("\n");
        assert!(text.contains("sidebar not shown"), "{text}");
        assert!(text.contains("configuration"), "{text}");
        assert!(text.contains("nothing is running"), "{text}");
        assert!(!text.contains("no configuration yet"), "{text}");
    }

    #[test]
    fn the_footer_names_the_keys_that_work_and_no_key_that_does_nothing() {
        // The cursor starts on the builder's harness row, where enter opens a
        // choice: the footer names reload, choose, help and quit. The movement
        // keys are the help's, not the footer's.
        let (rows, _) = render(100, 20);
        let footer = rows.last().expect("a footer row");
        for works in ["q", "quit", "r", "reload", "?", "help", "choose"] {
            assert!(footer.contains(works), "{footer}: {works}");
        }
        for dead in ["open", "tab", "esc", "pick", "↑↓", "move"] {
            assert!(!footer.contains(dead), "{footer}: {dead}");
        }
        // On the orchestrator's model row, enter has a choice to open.
        let mut app = App::new(theme(), IconSet::Nerd, sidebar_config(), None);
        app.cursor = sidebar::cursor_of(0, Field::Model);
        app.agents_drawn = true;
        let line: String = app
            .footer_lines(100, 1)
            .iter()
            .flat_map(|line| line.spans.iter())
            .map(|span| span.content.as_ref())
            .collect();
        assert!(line.contains("enter") && line.contains("choose"), "{line}");
        // With the sidebar dropped, the move keys would do nothing: they are
        // not named.
        app.agents_drawn = false;
        let line: String = app
            .footer_lines(100, 1)
            .iter()
            .flat_map(|line| line.spans.iter())
            .map(|span| span.content.as_ref())
            .collect();
        assert!(!line.contains("move"), "{line}");
        // A window too narrow for the key shows no half footer.
        let (rows, _) = render(4, 8);
        assert_eq!(rows.last().expect("a footer row").trim(), "");
    }

    #[test]
    fn q_quits_and_other_keys_do_nothing() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut app = app();
        assert_eq!(
            app.on_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE)),
            Action::Quit
        );
        // `+` and `-` order the queue only while it has focus.
        for code in [
            KeyCode::Char('x'),
            KeyCode::Char('+'),
            KeyCode::Char('-'),
            KeyCode::Char('h'),
            KeyCode::Char('l'),
            KeyCode::Esc,
            KeyCode::PageUp,
            KeyCode::PageDown,
        ] {
            assert_eq!(
                app.on_key(KeyEvent::new(code, KeyModifiers::NONE)),
                Action::Redraw,
                "{code:?}"
            );
        }
    }

    #[test]
    fn ctrl_c_quits_as_it_does_in_raul() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut app = app();
        assert_eq!(
            app.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Action::Quit
        );
        // A plain c is not the chord: nothing behind it.
        assert_eq!(
            app.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE)),
            Action::Redraw
        );
    }

    #[test]
    fn the_title_names_the_tool_and_a_narrow_one_is_dropped_whole() {
        let app = app();
        let name = format!(" {} {NAME}", Icon::AppHugo.glyph(IconSet::Nerd));
        let named = format!("{name} ({})", env!("BUILD_COMMIT_SHORT"));
        for width in 0..=22u16 {
            let line = app.title_line(width, &RuntimeRead::Absent);
            let text: String = line
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect();
            assert!(
                text.chars().count() <= usize::from(width),
                "{width}: {text}"
            );
            assert!(
                ["", name.as_str(), named.as_str()].contains(&text.as_str()),
                "{width}: a cut of the name: {text}"
            );
        }
        assert_eq!(
            app.title_line(100, &RuntimeRead::Absent).spans[0]
                .content
                .as_ref(),
            name
        );
    }

    #[test]
    fn the_header_names_the_build_commit() {
        // The pinned screens mask the commit, which moves with every build;
        // this is the line naming the build this binary came from.
        let app = app();
        let text: String = app
            .title_line(100, &RuntimeRead::Absent)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        let stamp = env!("BUILD_COMMIT_SHORT");
        assert_eq!(
            stamp.len(),
            7,
            "the header's field is seven characters: {stamp}"
        );
        assert!(
            stamp == "unknown" || stamp.chars().all(|digit| digit.is_ascii_hexdigit()),
            "the stamp is a short sha or unknown: {stamp}"
        );
        // Beside the name, and before the project's folder.
        let name = format!(" {} {NAME}", Icon::AppHugo.glyph(IconSet::Nerd));
        assert!(text.starts_with(&format!("{name} ({stamp})")), "{text}");
    }

    #[test]
    fn the_title_names_the_project_folder_and_cuts_its_head_to_fit() {
        let mut app = app();
        app.project = Some("/home/agent/coding/coding-crew".to_string());
        let text = |line: Line<'static>| -> String {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        };
        // A record that cannot be read has no pill, so the commit and the
        // folder have the line to themselves.
        let unreadable = RuntimeRead::Unreadable(ReadError {
            file: "runtime.json".to_string(),
            error: "unexpected end of file".to_string(),
        });
        let whole = text(app.title_line(100, &unreadable));
        assert!(
            whole.contains(" · /home/agent/coding/coding-crew"),
            "{whole}"
        );
        // The folder that names the project is kept: the head is what goes,
        // behind the commit the build is named by.
        let narrow = text(app.title_line(45, &unreadable));
        assert!(
            narrow.starts_with(&format!(
                " {} {NAME} ({}) · …",
                Icon::AppHugo.glyph(IconSet::Nerd),
                env!("BUILD_COMMIT_SHORT")
            )),
            "{narrow}"
        );
        assert!(narrow.ends_with("coding-crew"), "{narrow}");
        assert!(narrow.chars().count() <= 45, "{narrow}");
        // With no columns left for the folder, the name keeps the line and
        // the dot goes.
        let name_only = text(app.title_line(9, &unreadable));
        assert_eq!(
            name_only,
            format!(" {} hugo", Icon::AppHugo.glyph(IconSet::Nerd))
        );
    }

    #[test]
    fn the_title_pill_says_whether_the_automation_runs() {
        let app = app();
        let text = |line: Line<'static>| -> String {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        };
        let mut runtime = runtime();
        let running = text(app.title_line(100, &RuntimeRead::Record(runtime.clone())));
        let running_pill = format!(" {} running ", Icon::Running.glyph(IconSet::Nerd));
        assert!(running.ends_with(&running_pill), "{running}");

        runtime.stamp = Stamp {
            runs: false,
            why: Some("the review budget is spent".to_string()),
        };
        let stopped = text(app.title_line(100, &RuntimeRead::Record(runtime)));
        let stopped_pill = format!(" {} not running ", Icon::Stopped.glyph(IconSet::Nerd));
        assert!(stopped.ends_with(&stopped_pill), "{stopped}");

        // A record that cannot be read does not say whether anything runs.
        let unreadable = RuntimeRead::Unreadable(ReadError {
            file: "runtime.json".to_string(),
            error: "unexpected end of file".to_string(),
        });
        let unknown = text(app.title_line(100, &unreadable));
        assert!(!unknown.contains("running"), "{unknown}");
    }

    #[test]
    fn the_title_pill_goes_before_the_folder_is_cut() {
        let mut app = app();
        app.project = Some("/home/agent/coding/coding-crew".to_string());
        let text = |width: u16| -> String {
            app.title_line(width, &RuntimeRead::Record(runtime()))
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        };
        // The name, the separator and the folder take 40 columns; the pill
        // takes 11, and a column between them: 52 in all.
        let whole = text(52);
        assert!(whole.ends_with(" 󰑮 running "), "{whole}");
        let narrow = text(51);
        assert!(!narrow.contains("running"), "{narrow}");
        assert!(
            narrow.ends_with(" · /home/agent/coding/coding-crew"),
            "{narrow}"
        );
    }

    #[test]
    fn the_title_drops_the_commit_once_and_it_stays_dropped() {
        let mut app = app();
        app.project = Some("/home/agent/coding/coding-crew".to_string());
        let commit = format!(" ({})", env!("BUILD_COMMIT_SHORT"));
        let text = |app: &App, width: u16| -> String {
            app.title_line(width, &RuntimeRead::Record(runtime()))
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        };
        assert!(text(&app, 100).contains(&commit), "a wide window names it");
        // The parts are dropped whole and in one order, the commit first:
        // once it has gone it does not come back as the window narrows.
        let mut gone = false;
        for width in (0..=100u16).rev() {
            let line = text(&app, width);
            let named = line.contains(&commit);
            assert!(
                !(gone && named),
                "{width}: the commit came back as the window narrowed: {line}"
            );
            gone |= !named;
        }
        assert!(gone, "a narrow window drops it");
        // Just past the pill: the commit is gone and the pill with it, and
        // the folder keeps the line.
        for width in [32, 33] {
            let line = text(&app, width);
            assert!(!line.contains(&commit), "{width}: {line}");
            assert!(!line.contains("running"), "{width}: {line}");
            assert!(line.ends_with("coding-crew"), "{width}: {line}");
            assert!(
                line.chars().count() <= usize::from(width),
                "{width}: {line}"
            );
        }
    }

    #[test]
    fn a_short_window_keeps_the_announcement_and_the_state() {
        // The chrome gives way first: however short the screen, a dropped
        // sidebar is never silent, and the flow still says it is not
        // running. The box goes before the words do.
        for height in 1..=6u16 {
            let (rows, _) = render(60, height);
            let text = rows.join("\n");
            assert!(text.contains("sidebar not shown"), "{height}: {text}");
            if height >= 2 {
                assert!(text.contains("nothing is running"), "{height}: {text}");
            }
        }
    }

    #[test]
    fn the_crew_leads_the_main_pane_and_the_stamp_is_at_the_foot() {
        let runtime = runtime();
        let (rows, _) = render_runtime(100, 40, &runtime);
        // The block titles, on their borders: a bare word also matches the
        // sidebar's text on the same row.
        let crew = row_of(&rows, "crew ─");
        let queue = row_of(&rows, "queue ─");
        let round = row_of(&rows, "round ─");
        let budget = row_of(&rows, "budget ─");
        let findings = row_of(&rows, "findings ─");
        let stamp = row_of(&rows, "running since");
        assert!(crew < queue, "{crew} {queue}");
        assert!(queue < round, "{queue} {round}");
        assert!(round < budget, "{round} {budget}");
        assert!(budget < findings, "{budget} {findings}");
        assert!(findings < stamp, "{findings} {stamp}");
        // The stamp is the last line of the main pane, above its border.
        let footer = rows.len() - 1;
        assert!(stamp < footer);
        assert!(
            !rows[stamp..footer]
                .iter()
                .any(|row| row.contains("findings"))
        );
    }

    #[test]
    fn one_row_per_agent_carries_its_role_model_and_holding() {
        let runtime = runtime();
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        for fact in [
            "orchestrator",
            "builder",
            "reviewer",
            "deepseek-v4.1-flash#high",
            "glm-5.3#high",
            "TSK10",
            "TSK13",
            "executing",
            "reviewing",
            "driving",
        ] {
            assert!(text.contains(fact), "{fact} is not on screen: {text}");
        }
        // The provider is the configuration's; the crew row names the model.
        assert!(!text.contains("opencode-go/"), "{text}");
        // One entry per agent: each role is on its own row.
        for role in ["orchestrator", "builder", "reviewer"] {
            let row = rows
                .iter()
                .find(|row| row.contains(role))
                .unwrap_or_else(|| panic!("{role} has no row"));
            assert!(row.contains(role), "{row}");
        }
    }

    #[test]
    fn the_composition_says_who_reviews_and_never_counts_agents() {
        let runtime = runtime();
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        assert!(
            text.contains("one per role · the reviewer reviews"),
            "{text}"
        );
        for bare in ["3 agents", "2 agents", "1 agent", "agents:"] {
            assert!(!text.contains(bare), "{bare}: {text}");
        }

        // The composition is the configured crew's, not the record's: a record
        // that holds only the builder still runs a three-role crew.
        let mut one_present = runtime.clone();
        one_present
            .crew
            .retain(|member| member.role == Role::Builder);
        let (rows, _) = render_runtime(100, 40, &one_present);
        let text = rows.join("\n");
        assert!(
            text.contains("one per role · the reviewer reviews"),
            "{text}"
        );

        // A two-role crew is the orchestrator's to review.
        let mut config = Config::default();
        config.agents.retain(|agent| agent.role != Role::Reviewer);
        let (rows, _) = render_all(
            100,
            40,
            &RuntimeRead::Record(runtime.clone()),
            &ConfigRead::of(ConfigState::Config(config)),
        );
        let text = rows.join("\n");
        assert!(text.contains("the orchestrator reviews"), "{text}");
        assert!(!text.contains("the human reviews"), "{text}");

        // The orchestrator alone builds and reviews.
        let mut config = Config::default();
        config
            .agents
            .retain(|agent| agent.role == Role::Orchestrator);
        let (rows, _) = render_all(
            100,
            40,
            &RuntimeRead::Record(runtime.clone()),
            &ConfigRead::of(ConfigState::Config(config)),
        );
        let text = rows.join("\n");
        assert!(
            text.contains("the orchestrator builds and reviews"),
            "{text}"
        );

        // A role filled twice is not one per role, and the pane says what
        // the crew is rather than claiming a rule it does not follow. The
        // doubling is in the record: a configuration file holds one agent per
        // role.
        let mut four = runtime.clone();
        four.crew.push(member(
            Role::Builder,
            "opencode-go/deepseek-v4.1-flash#high",
            Some("TSK11"),
            Some("2026-11-10T09:00Z"),
            AgentState::Executing,
        ));
        let (rows, _) = render_all(
            100,
            40,
            &RuntimeRead::Record(four),
            &ConfigRead::of(ConfigState::Config(Config::default())),
        );
        let text = rows.join("\n");
        assert!(text.contains("more than one agent per role"), "{text}");
        assert!(
            !text.contains("one per role · the reviewer reviews"),
            "{text}"
        );
    }

    #[test]
    fn crew_lists_every_role_with_only_builder_joined() {
        // ACCEPT-01: a three-role crew with only the builder in the record.
        // The orchestrator drives the run, the builder holds its task, and the
        // reviewer is absent; the composition is still one per role.
        let mut runtime = runtime();
        runtime.crew.retain(|member| member.role == Role::Builder);
        runtime.stamp = Stamp {
            runs: true,
            why: None,
        };
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        let crew = row_of(&rows, CREW_CAPTION);
        let end = row_of(&rows, "queue ─");
        // The main pane's half of each line: the sidebar shares the rows, and
        // it names the roles too.
        let pane: Vec<String> = rows[crew..end]
            .iter()
            .map(|row| row.chars().skip(usize::from(SIDEBAR_WIDTH)).collect())
            .collect();
        let row = |role: &str| {
            pane.iter()
                .find(|row| row.contains(role))
                .unwrap_or_else(|| panic!("{role} has no crew row: {text}"))
                .clone()
        };
        assert!(
            row("orchestrator").contains("driving"),
            "{}",
            row("orchestrator")
        );
        let builder = row("builder");
        assert!(builder.contains("executing"), "{builder}");
        assert!(builder.contains("TSK10"), "{builder}");
        assert!(row("reviewer").contains("absent"), "{}", row("reviewer"));
        assert!(
            text.contains("one per role · the reviewer reviews"),
            "{text}"
        );
    }

    #[test]
    fn a_working_orchestrator_keeps_its_live_state() {
        // `driving` stands in for an orchestrator with no live state of its
        // own. A working one shows what it is doing, with the spinner's frame
        // before its state, so the pane can say whether the only worker is
        // building or reviewing.
        let mut config = Config::default();
        config
            .agents
            .retain(|agent| agent.role == Role::Orchestrator);
        let mut runtime = runtime();
        runtime.crew[0] = member(
            Role::Orchestrator,
            "opencode-go/glm-5.3#high",
            Some("TSK13"),
            Some("2026-11-10T16:00Z"),
            AgentState::Reviewing,
        );
        let (rows, _) = render_all(
            100,
            40,
            &RuntimeRead::Record(runtime),
            &ConfigRead::of(ConfigState::Config(config)),
        );
        let text = rows.join("\n");
        let crew = row_of(&rows, CREW_CAPTION);
        let end = row_of(&rows, "queue ─");
        // The main pane's half of each line: the sidebar shares the rows, and
        // it names the roles too.
        let pane: Vec<String> = rows[crew..end]
            .iter()
            .map(|row| row.chars().skip(usize::from(SIDEBAR_WIDTH)).collect())
            .collect();
        let orchestrator = pane
            .iter()
            .find(|row| row.contains("orchestrator"))
            .unwrap_or_else(|| panic!("the orchestrator has no crew row: {text}"));
        let spinner = chrome::spinner_frame(0);
        assert!(
            orchestrator.contains(&format!("{spinner} reviewing")),
            "{orchestrator}"
        );
        assert!(!orchestrator.contains(DRIVING), "{orchestrator}");
        assert!(!text.contains(DRIVING), "{text}");
    }

    #[test]
    fn two_agent_crew_reviewer_not_used() {
        // ACCEPT-02: the two-agent size leaves the reviewer out, and the
        // orchestrator reviews.
        let mut config = Config::default();
        config.agents.retain(|agent| agent.role != Role::Reviewer);
        let (rows, _) = render_all(
            100,
            40,
            &RuntimeRead::Record(runtime()),
            &ConfigRead::of(ConfigState::Config(config)),
        );
        let text = rows.join("\n");
        let crew = row_of(&rows, CREW_CAPTION);
        let end = row_of(&rows, "queue ─");
        // The main pane's half of each line: the sidebar shares the rows.
        let pane: Vec<String> = rows[crew..end]
            .iter()
            .map(|row| row.chars().skip(usize::from(SIDEBAR_WIDTH)).collect())
            .collect();
        let reviewer = pane
            .iter()
            .find(|row| row.contains("reviewer"))
            .unwrap_or_else(|| panic!("the reviewer has no crew row: {text}"));
        assert!(reviewer.contains(NOT_USED), "{reviewer}");
        assert!(text.contains("the orchestrator reviews"), "{text}");
    }

    #[test]
    fn no_run_no_row_reads_driving() {
        // ACCEPT-02: with no run on, the orchestrator does not drive.
        let mut runtime = runtime();
        runtime.stamp = Stamp {
            runs: false,
            why: Some("the human stopped it".to_string()),
        };
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        assert!(!text.contains(DRIVING), "{text}");
        let orchestrator = rows
            .iter()
            .find(|row| row.contains("orchestrator") && row.contains("idle"))
            .unwrap_or_else(|| panic!("the orchestrator has no idle row: {text}"));
        assert!(orchestrator.contains("idle"), "{orchestrator}");
    }

    #[test]
    fn orchestrator_alone_crew_builder_and_reviewer_not_used() {
        // ACCEPT-03: the orchestrator-alone size leaves the other two roles
        // out, and the orchestrator builds and reviews.
        let mut config = Config::default();
        config
            .agents
            .retain(|agent| agent.role == Role::Orchestrator);
        let (rows, _) = render_all(
            100,
            40,
            &RuntimeRead::Record(runtime()),
            &ConfigRead::of(ConfigState::Config(config)),
        );
        let text = rows.join("\n");
        let crew = row_of(&rows, CREW_CAPTION);
        let end = row_of(&rows, "queue ─");
        // The main pane's half of each line: the sidebar shares the rows, and
        // it names the roles too.
        let pane: Vec<String> = rows[crew..end]
            .iter()
            .map(|row| row.chars().skip(usize::from(SIDEBAR_WIDTH)).collect())
            .collect();
        let row = |role: &str| {
            pane.iter()
                .find(|row| row.contains(role))
                .unwrap_or_else(|| panic!("{role} has no crew row: {text}"))
                .clone()
        };
        assert!(row("builder").contains(NOT_USED), "{}", row("builder"));
        assert!(row("reviewer").contains(NOT_USED), "{}", row("reviewer"));
        assert!(
            text.contains("the orchestrator builds and reviews"),
            "{text}"
        );
    }

    #[test]
    fn a_doubled_role_draws_a_row_for_every_agent() {
        // A record can hold two agents in one role: `crew join` refuses only
        // a repeated actor, so a stale row and a fresh join leave two
        // builders in the crew. Every agent of the record gets a row of its
        // own, so the task the second one holds is named, and a crew with
        // more than one agent in a role has no rule for who reviews.
        let mut runtime = runtime();
        runtime.crew.push(member(
            Role::Builder,
            "opencode-go/deepseek-v4.1-flash#high",
            Some("TSK29"),
            Some("2026-11-11T09:00Z"),
            AgentState::Executing,
        ));
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        let crew = row_of(&rows, CREW_CAPTION);
        let end = row_of(&rows, "queue ─");
        // The main pane's half of each line: the sidebar shares the rows, and
        // it names the roles too.
        let pane: Vec<String> = rows[crew..end]
            .iter()
            .map(|row| row.chars().skip(usize::from(SIDEBAR_WIDTH)).collect())
            .collect();
        let builders: Vec<&String> = pane.iter().filter(|row| row.contains("builder")).collect();
        assert_eq!(builders.len(), 2, "{text}");
        assert!(builders[0].contains("TSK10"), "{}", builders[0]);
        assert!(builders[1].contains("TSK29"), "{}", builders[1]);
        assert!(text.contains("more than one agent per role"), "{text}");
        assert!(
            !text.contains("one per role · the reviewer reviews"),
            "{text}"
        );
    }

    #[test]
    fn an_agent_in_a_role_the_crew_leaves_out_is_drawn() {
        // The session's crew leaves the builder out, but the record holds a
        // builder that works: the role keeps its `not used` row, and the agent
        // the record holds in it is drawn with its own state and task, so the
        // task the queue shows running is named by a crew row.
        let mut config = Config::default();
        config
            .agents
            .retain(|agent| agent.role == Role::Orchestrator);
        let mut runtime = runtime();
        runtime.queue.push(queue_item("TSK10", Status::Approved));
        let (rows, _) = render_all(
            100,
            40,
            &RuntimeRead::Record(runtime),
            &ConfigRead::of(ConfigState::Config(config)),
        );
        let text = rows.join("\n");
        let crew = row_of(&rows, CREW_CAPTION);
        let end = row_of(&rows, "queue ─");
        // The main pane's half of each line: the sidebar shares the rows, and
        // it names the roles too.
        let pane: Vec<String> = rows[crew..end]
            .iter()
            .map(|row| row.chars().skip(usize::from(SIDEBAR_WIDTH)).collect())
            .collect();
        assert!(
            pane.iter()
                .any(|row| row.contains("builder") && row.contains(NOT_USED)),
            "{text}"
        );
        let builder = pane
            .iter()
            .find(|row| row.contains("builder") && row.contains("TSK10"))
            .unwrap_or_else(|| panic!("the builder has no crew row: {text}"));
        assert!(builder.contains("executing"), "{builder}");
        assert!(builder.contains("TSK10"), "{builder}");
        // The reviewer the record holds is drawn as well.
        assert!(
            pane.iter()
                .any(|row| row.contains("reviewer") && row.contains("TSK13")),
            "{text}"
        );
    }

    #[test]
    fn a_held_task_is_in_the_crew_and_in_the_queue_as_running() {
        // The crew names the task its agent holds; the queue keeps the row
        // with its running status, once in each.
        let mut runtime = runtime();
        runtime.round = None;
        runtime.crew[1] = member(
            Role::Builder,
            "opencode-go/deepseek-v4.1-flash#high",
            Some("TSK29"),
            Some("2026-11-09T09:00Z"),
            AgentState::Executing,
        );
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        assert_eq!(text.matches("TSK29").count(), 2, "{text}");
        let queue = row_of(&rows, "queue ─");
        let item = rows[queue..]
            .iter()
            .find(|row| row.contains("TSK29"))
            .expect("the queue row");
        assert!(item.contains("running · build"), "{item}");
        assert!(text.contains("0 of 1 done · 1 running"), "{text}");
    }

    #[test]
    fn an_unheld_row_in_code_review_waits_for_a_reviewer_and_is_no_running_task() {
        // No agent holds TSK29 in review: it reads waiting, the tally counts it
        // as no running task, and `s` still hands it over. Held, it runs.
        let mut runtime = runtime();
        runtime.round = None;
        runtime.crew[2].holds = None;
        runtime.queue = vec![queue_item("TSK29", Status::CodeReview)];
        assert!(is_pickable(&runtime, &runtime.queue[0]));
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        assert!(text.contains("TSK29  waiting · review"), "{text}");
        assert!(text.contains("0 of 1 done"), "{text}");
        assert!(!text.contains("running · review"), "{text}");
        assert!(!text.contains("1 running"), "{text}");
        runtime.crew[2] = member(
            Role::Reviewer,
            "opencode-go/glm-5.3#high",
            Some("TSK29"),
            Some("2026-11-10T16:00Z"),
            AgentState::Reviewing,
        );
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        assert!(text.contains("TSK29  running · review"), "{text}");
        assert!(text.contains("0 of 1 done · 1 running"), "{text}");
    }

    #[test]
    fn an_unheld_batch_member_in_code_review_reads_waiting_in_the_batch_row() {
        let mut runtime = runtime();
        let mut first = queue_item("TSK41", Status::CodeReview);
        first.set_batch(Some("BAT01"));
        let mut second = queue_item("TSK42", Status::Approved);
        second.set_batch(Some("BAT01"));
        runtime.queue = vec![first, second];
        let mut window = app();
        window.batches = HashMap::from([(
            "BAT01".to_string(),
            batch_row(
                "BAT01",
                "The Batches tab",
                "running",
                1,
                &["TSK40", "TSK41", "TSK42"],
            ),
        )]);
        let line = window.batch_run_line(&runtime, "BAT01", 120);
        let text: String = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert!(
            text.contains("BAT01  The Batches tab  waiting · TSK41 · review · 1 of 3 done"),
            "{text}"
        );
    }

    #[test]
    fn the_queue_tally_names_the_run_and_its_queued_row_says_queued() {
        let runtime = runtime();
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        assert!(text.contains("0 of 1 done"), "{text}");
        let queue_row = row_of(&rows, "0 of 1 done");
        let item_row = row_of(&rows, "TSK29");
        assert!(queue_row < item_row, "{queue_row} {item_row}");
        assert!(rows[item_row].contains("queued"), "{}", rows[item_row]);
    }

    #[test]
    fn the_queue_lists_the_run_in_order_with_each_status_and_the_round() {
        // ACCEPT-01: a run of four, one each queued, running at round 1 of 5,
        // done and stuck, under the tally.
        let mut runtime = runtime();
        runtime.crew[1].holds = Some("TSK02".to_string());
        runtime.round = Some(RuntimeRound {
            task: "TSK02".to_string(),
            stage: RoundKind::SelfReview,
            number: 1,
            earlier: Vec::new(),
        });
        runtime.budget = Budget { spent: 1, total: 5 };
        runtime.queue = vec![
            queue_item("TSK01", Status::Approved),
            queue_item("TSK02", Status::Executing),
            queue_item("TSK03", Status::Done),
            queue_item("TSK04", Status::NeedsHuman),
        ];
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        assert!(text.contains("1 of 4 done · 1 running · 1 stuck"), "{text}");
        let queue = row_of(&rows, "queue ─");
        let row = |id: &str| {
            rows[queue..]
                .iter()
                .find(|row| row.contains(id))
                .unwrap_or_else(|| panic!("no queue row for {id}: {text}"))
                .clone()
        };
        assert!(row("TSK01").contains("queued"), "{}", row("TSK01"));
        assert!(
            row("TSK02").contains("running · build · round 1 of 5"),
            "{}",
            row("TSK02")
        );
        assert!(row("TSK03").contains("done"), "{}", row("TSK03"));
        assert!(
            row("TSK04").contains("stuck · needs-human"),
            "{}",
            row("TSK04")
        );
        let order: Vec<usize> = ["TSK01", "TSK02", "TSK03", "TSK04"]
            .iter()
            .map(|id| queue + rows[queue..].iter().position(|r| r.contains(id)).unwrap())
            .collect();
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    }

    #[test]
    fn narrow_status_keeps_stage_and_round() {
        // ACCEPT-01: at 40 columns the running row reads its short status
        // whole, so the stage and the round stay; 80 and 120 keep the long
        // form.
        let mut runtime = runtime();
        runtime.crew[1].holds = Some("TSK02".to_string());
        runtime.round = Some(RuntimeRound {
            task: "TSK02".to_string(),
            stage: RoundKind::External,
            number: 2,
            earlier: Vec::new(),
        });
        runtime.budget = Budget { spent: 2, total: 5 };
        runtime.queue = vec![queue_item("TSK02", Status::CodeReview)];
        let queue_row = |width: u16| {
            let (rows, _) = render_runtime(width, 40, &runtime);
            let queue = row_of(&rows, "of 1 done");
            rows[queue..]
                .iter()
                .find(|row| row.contains("TSK02"))
                .unwrap_or_else(|| panic!("no queue row at {width}: {}", rows.join("\n")))
                .clone()
        };
        let narrow = queue_row(40);
        assert!(
            narrow.contains("review · 2/5"),
            "the short status is not whole: {narrow}"
        );
        assert!(!narrow.contains("running"), "{narrow}");
        for width in [80u16, 120] {
            let wide = queue_row(width);
            assert!(
                wide.contains("running · review · round 2 of 5"),
                "{width}: {wide}"
            );
            assert!(!wide.contains("review · 2/5"), "{width}: {wide}");
        }
    }

    #[test]
    fn a_blocked_or_deferred_queue_row_is_stuck_and_never_picked() {
        let runtime = runtime();
        let mut blocked = queue_item("TSK05", Status::Approved);
        blocked.overlays.blocked = Some(Default::default());
        let mut deferred = queue_item("TSK06", Status::Approved);
        deferred.overlays.deferred = Some(Default::default());
        assert_eq!(stage_of(&runtime, &blocked), Stage::Stuck);
        assert_eq!(
            stage_text(&runtime, &blocked, Stage::Stuck),
            "stuck · blocked"
        );
        assert_eq!(stage_of(&runtime, &deferred), Stage::Stuck);
        assert!(!is_pickable(&runtime, &blocked));
        assert!(!is_pickable(&runtime, &deferred));
    }

    #[test]
    fn a_cancelled_row_reads_cancelled_even_when_it_is_also_blocked() {
        let runtime = runtime();
        let mut both = queue_item("TSK41", Status::Approved);
        both.overlays.blocked = Some(Default::default());
        both.overlays.cancelled = Some(Default::default());
        assert_eq!(
            stage_text(&runtime, &both, Stage::Stuck),
            "stuck · cancelled"
        );
    }

    #[test]
    fn s_hands_the_in_flight_tasks_first_whatever_the_rows_order() {
        // The rows keep the stack's order; the hand-over follows talita's
        // offer: resumable in-flight work ahead of the approved.
        let mut window = on_orchestrator(None);
        window.queued = vec!["TSK29".to_string(), "TSK14".to_string()];
        window.in_flight = vec!["TSK14".to_string()];
        assert_eq!(window.starting_tasks(), ["TSK14", "TSK29"]);
        window.marked = vec!["TSK29".to_string()];
        assert_eq!(window.starting_tasks(), ["TSK29"]);
    }

    #[test]
    fn s_hands_a_stopped_stack_over_in_talitas_offer_order() {
        // The stack keeps TSK05 (low) ahead of TSK02 (urgent); talita offers
        // TSK02 first, and the hand-over follows the offer.
        let mut window = on_orchestrator(None);
        window.queued = vec!["TSK05".to_string(), "TSK02".to_string()];
        window.offer = vec!["TSK02".to_string(), "TSK05".to_string()];
        assert_eq!(window.starting_tasks(), ["TSK02", "TSK05"]);
    }

    #[test]
    fn the_round_the_budget_and_the_findings_are_one_fact_each() {
        let mut runtime = runtime();
        runtime.queue = vec![queue_item("TSK13", Status::CodeReview)];
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        // The timeline: the task and its stage, then each round's build and
        // review, the review under way with the spinner. Too wide for one line
        // at 100 columns, so the second round leads its own line.
        let done = Icon::StatusDone.glyph(IconSet::Nerd);
        let spinner = coding_crew_theme::chrome::spinner_frame(0);
        assert!(text.contains("TSK13 · external"), "{text}");
        assert!(
            text.contains(&format!("round 1 {done} build · {done} review 3 findings")),
            "{text}"
        );
        assert!(
            text.contains(&format!("› round 2 {done} build · {spinner} review")),
            "{text}"
        );
        assert!(text.contains("rounds ████░░░░░░ 18 of 45"), "{text}");
        assert!(
            text.contains("17 open findings · 8 high · 8 medium · 1 low"),
            "{text}"
        );

        // An empty review and no findings still have words.
        let mut empty = runtime.clone();
        empty.round = None;
        empty.findings = 0;
        let (rows, _) = render_runtime(100, 40, &empty);
        let text = rows.join("\n");
        assert!(text.contains("no review in flight"), "{text}");
        assert!(text.contains("no open findings"), "{text}");
    }

    #[test]
    fn a_run_that_is_over_claims_no_crew_size_and_its_budget_reads_the_limit() {
        // After the run stops, the record holds no task in flight: no
        // composition is claimed, and the budget reads the configured limit.
        let mut runtime = runtime();
        runtime.stamp = Stamp {
            runs: false,
            why: Some("queue done".to_string()),
        };
        runtime.round = None;
        runtime.budget = Budget { spent: 0, total: 0 };
        runtime.findings = 0;
        runtime.severities = None;
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        for says in [
            "one per role",
            "the reviewer reviews",
            "the orchestrator reviews",
            "the human reviews",
        ] {
            assert!(!text.contains(says), "{says}: {text}");
        }
        assert!(text.contains("rounds ░░░░░░░░░░ 0 of 5"), "{text}");
        assert!(!text.contains("0 of 0"), "{text}");
        assert!(text.contains("not running: queue done"), "{text}");
    }

    #[test]
    fn the_stamp_says_whether_it_runs_and_why_when_it_does_not() {
        let mut runtime = runtime();
        let (rows, paint) = render_runtime(100, 40, &runtime);
        let stamp = rows
            .iter()
            .find(|row| row.contains("running since"))
            .expect("the stamp");
        assert!(stamp.contains("2026-11-09T08:30Z"), "{stamp}");
        assert!(
            stamp.contains(Icon::Running.glyph(IconSet::Nerd)),
            "{stamp}"
        );
        assert_eq!(
            colour_of(&rows, &paint, "running since"),
            theme().semantic.ok.fg.expect("the ok colour")
        );

        runtime.stamp = Stamp {
            runs: false,
            why: Some("the review budget is spent".to_string()),
        };
        let (rows, paint) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        assert!(
            text.contains("not running: the review budget is spent"),
            "{text}"
        );
        assert!(!text.contains("running since"), "{text}");
        assert_eq!(
            colour_of(&rows, &paint, "not running"),
            theme().semantic.warn.fg.expect("the warn colour")
        );
        assert!(
            text.contains(Icon::Stopped.glyph(IconSet::Nerd)),
            "the stopped icon is not on screen: {text}"
        );

        // A stop with no reason still says a word.
        runtime.stamp = Stamp {
            runs: false,
            why: None,
        };
        let (rows, _) = render_runtime(100, 40, &runtime);
        assert!(
            rows.join("\n").contains("not running: no reason given"),
            "{}",
            rows.join("\n")
        );
    }

    #[test]
    fn the_flow_title_wears_the_icon_the_stamp_names() {
        // A live record shows running; a stopped one and no record show
        // stopped; an unreadable record shows hugo's own icon.
        let running = format!("{} flow", Icon::Running.glyph(IconSet::Nerd));
        let stopped = format!("{} flow", Icon::Stopped.glyph(IconSet::Nerd));
        let mut runtime = runtime();
        let (rows, _) = render_runtime(100, 40, &runtime);
        assert!(rows.iter().any(|row| row.contains(&running)), "{rows:?}");

        runtime.stamp = Stamp {
            runs: false,
            why: Some("the review budget is spent".to_string()),
        };
        let (rows, _) = render_runtime(100, 40, &runtime);
        assert!(rows.iter().any(|row| row.contains(&stopped)), "{rows:?}");
        assert!(!rows.iter().any(|row| row.contains(&running)), "{rows:?}");

        let (rows, _) = render(100, 40);
        assert!(rows.iter().any(|row| row.contains(&stopped)), "{rows:?}");

        let read = RuntimeRead::Unreadable(ReadError {
            file: "runtime.json".to_string(),
            error: "expected value".to_string(),
        });
        let (rows, _) = render_with(100, 40, &read);
        let config = format!("{} flow", Icon::Config.glyph(IconSet::Nerd));
        assert!(rows.iter().any(|row| row.contains(&config)), "{rows:?}");
    }

    #[test]
    fn the_crew_is_a_table_whose_columns_line_up_while_they_fit() {
        // At 100 the five columns fit the pane, so every task and hold starts
        // in the same column whichever agent holds it.
        let runtime = runtime();
        let (rows, _) = render_runtime(100, 40, &runtime);
        let runner = row_of(&rows, "TSK10 󰥔 10d");
        let reviewer = row_of(&rows, "TSK13 󰥔 8d");
        assert_eq!(
            column_at(&rows, runner, "TSK10"),
            column_at(&rows, reviewer, "TSK13"),
            "{rows:?}"
        );
        assert_eq!(
            column_at(&rows, runner, "󰥔 10d"),
            column_at(&rows, reviewer, "󰥔 8d"),
            "{rows:?}"
        );
    }

    #[test]
    fn the_aligned_crew_table_names_its_columns_in_a_dim_header() {
        // The header sits over the columns it names: a task starts under
        // `task`, a hold under `held`, and the header is dim.
        let runtime = runtime();
        let (rows, paint) = render_runtime(100, 40, &runtime);
        let header = rows
            .iter()
            .position(|row| row.contains("held") && row.contains("state"))
            .unwrap_or_else(|| panic!("no header: {rows:?}"));
        let runner = row_of(&rows, "TSK10 󰥔 10d");
        assert_eq!(
            column_at(&rows, header, "task"),
            column_at(&rows, runner, "TSK10"),
            "{rows:?}"
        );
        assert_eq!(
            column_at(&rows, header, "held"),
            column_at(&rows, runner, "󰥔 10d"),
            "{rows:?}"
        );
        let at = column_at(&rows, header, "held");
        assert_eq!(
            paint[header][at].fg,
            theme().text.dim.fg.expect("the dim colour"),
            "{}",
            rows[header]
        );
    }

    #[test]
    fn a_row_drawn_alone_says_what_it_holds_in_words() {
        // With no header to name the columns, the task and the hold are words
        // in the row at 60 and 40, and nothing says `—` for the hold.
        for width in [60u16, 40] {
            let runtime = runtime();
            let (rows, _) = render_runtime(width, 40, &runtime);
            let text = rows.join("\n");
            assert!(text.contains("holds TSK10 · held 10d"), "{width}: {text}");
            assert!(text.contains("holds TSK13 · held 8d"), "{width}: {text}");
            assert!(text.contains("holds nothing"), "{width}: {text}");
            assert!(!text.contains("model"), "{width}: {text}");
        }
    }

    #[test]
    fn the_crew_takes_one_form_for_every_row_with_one_gap() {
        // Where the table does not fit, every agent takes the same number of
        // lines and its cells share one gap: two lines each at 60, three at 40.
        let runtime = runtime();
        let (rows, _) = render_runtime(60, 40, &runtime);
        let orchestrator = row_of(&rows, "orchestrator");
        let runner = row_of(&rows, "builder");
        let reviewer = row_of(&rows, "reviewer");
        assert_eq!(runner - orchestrator, 2, "{rows:?}");
        assert_eq!(reviewer - runner, 2, "{rows:?}");
        assert!(
            rows[runner].contains("builder deepseek-v4.1-flash#high ⠋ executing"),
            "{rows:?}"
        );

        let (rows, _) = render_runtime(40, 40, &runtime);
        let orchestrator = row_of(&rows, "orchestrator");
        let runner = row_of(&rows, "builder");
        let reviewer = row_of(&rows, "reviewer");
        assert_eq!(runner - orchestrator, 3, "{rows:?}");
        assert_eq!(reviewer - runner, 3, "{rows:?}");
        assert!(rows[runner].contains("builder ⠋ executing"), "{rows:?}");
    }

    #[test]
    fn every_line_under_a_wrapped_agent_is_indented_under_it() {
        // The runner takes two lines at 60 and three at 40; each line under
        // the runner's first sits the same two columns in, so none reads as
        // an agent of its own.
        for width in [60u16, 40] {
            let runtime = runtime();
            let (rows, _) = render_runtime(width, 40, &runtime);
            let runner = row_of(&rows, "builder");
            let reviewer = row_of(&rows, "reviewer");
            assert!(reviewer > runner + 1, "{width}: {rows:?}");
            let agent = leading(&rows[runner]);
            for row in &rows[runner + 1..reviewer] {
                assert_eq!(leading(row), agent + 2, "{width}: {row:?}");
            }
        }
    }

    #[test]
    fn a_working_agent_turns_the_spinner_and_an_idle_one_does_not() {
        let runtime = runtime();
        let mut app = app();
        // The spinner turns with the frame: the third frame is ⠸.
        let (rows, paint) =
            render_frame(&mut app, 100, 40, &RuntimeRead::Record(runtime.clone()), 3);
        assert!(
            rows.join("\n").contains("⠸ executing"),
            "{}",
            rows.join("\n")
        );
        assert_eq!(
            colour_of(&rows, &paint, "⠸"),
            theme().semantic.agent.fg.expect("the agent colour")
        );
        // The idle orchestrator has no spinner, on any frame.
        let idle = row_of(&rows, "orchestrator glm-5.3#high");
        let frames = chrome::SPINNER.concat();
        assert!(
            !rows[idle].chars().any(|c| frames.contains(c)),
            "{}",
            rows[idle]
        );
        // A render is the first frame, so a pinned screen does not move.
        let (first, _) = render_runtime(100, 40, &runtime);
        assert!(
            first.join("\n").contains("⠋ executing"),
            "{}",
            first.join("\n")
        );
    }

    #[test]
    fn the_findings_name_each_severity_on_its_own_slot() {
        let runtime = runtime();
        let (rows, paint) = render_runtime(100, 40, &runtime);
        assert_eq!(
            colour_of(&rows, &paint, "8 high"),
            theme().semantic.error.fg.expect("the error colour")
        );
        assert_eq!(
            colour_of(&rows, &paint, "8 medium"),
            theme().semantic.warn.fg.expect("the warn colour")
        );
        assert_eq!(
            colour_of(&rows, &paint, "1 low"),
            theme().semantic.info.fg.expect("the info colour")
        );
    }

    #[test]
    fn a_record_without_severities_names_the_plain_count() {
        let mut runtime = runtime();
        runtime.severities = None;
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        assert!(text.contains("17 open findings"), "{text}");
        assert!(!text.contains("8 high"), "{text}");
    }

    #[test]
    fn a_narrow_pane_wraps_the_severities_and_keeps_them() {
        // At 40 the count and the breakdown do not share a line: the breakdown
        // wraps under the count, and no severity is cut.
        let runtime = runtime();
        let (rows, _) = render_runtime(40, 40, &runtime);
        let text = rows.join("\n");
        assert!(text.contains("17 open findings"), "{text}");
        assert!(text.contains("8 high · 8 medium · 1 low"), "{text}");
        // No line that names a severity is cut.
        assert!(
            rows.iter()
                .filter(|row| row.contains("high") || row.contains("low"))
                .all(|row| !row.contains("…")),
            "{text}"
        );
    }

    #[test]
    fn the_crew_state_is_painted_by_the_agent_slot_and_idle_is_dim() {
        let runtime = runtime();
        let (rows, paint) = render_runtime(100, 40, &runtime);
        assert_eq!(
            colour_of(&rows, &paint, "executing"),
            theme().semantic.agent.fg.expect("the agent colour")
        );
        // The orchestrator drives a live run, on the agent slot.
        assert_eq!(
            colour_of(&rows, &paint, DRIVING),
            theme().semantic.agent.fg.expect("the agent colour")
        );
        // With the run over it is idle, and an idle row is dim.
        let mut stopped = runtime;
        stopped.stamp = Stamp {
            runs: false,
            why: None,
        };
        let (rows, paint) = render_runtime(100, 40, &stopped);
        assert_eq!(
            colour_of(&rows, &paint, "idle"),
            theme().text.dim.fg.expect("the dim colour")
        );
    }

    #[test]
    fn the_crew_names_each_role_on_its_own_slot() {
        let runtime = runtime();
        let (rows, paint) = render_runtime(100, 40, &runtime);
        // Each role's crew row is found by a word of its own, and the name is
        // the rightmost one on it: the sidebar draws the same name on the left.
        let roles = [
            ("driving", "orchestrator", theme().roles.orchestrator),
            ("TSK10", "builder", theme().roles.runner),
            ("TSK13 ", "reviewer", theme().roles.reviewer),
        ];
        for (row_word, name, style) in roles {
            let y = rows
                .iter()
                .position(|row| row.contains(row_word))
                .unwrap_or_else(|| panic!("{row_word} is not on screen"));
            let at = rows[y].rfind(name).expect("the role's name is on its row");
            let column = rows[y][..at].chars().count();
            assert_eq!(
                paint[y][column].fg,
                style.fg.expect("a role has a colour"),
                "{name} is not on its role's slot"
            );
        }
    }

    #[test]
    fn the_budget_is_coloured_by_what_is_spent() {
        // Under half spent is ok, up to four fifths is a warning, and past
        // that is an error. Each boundary is the edge of its own colour.
        assert_eq!(budget_slot(0, 45), Slot::SemanticOk);
        assert_eq!(budget_slot(22, 45), Slot::SemanticOk);
        assert_eq!(budget_slot(23, 45), Slot::SemanticWarn);
        assert_eq!(budget_slot(36, 45), Slot::SemanticWarn);
        assert_eq!(budget_slot(37, 45), Slot::SemanticError);
        assert_eq!(budget_slot(0, 0), Slot::SemanticOk);
    }

    #[test]
    fn the_sidebar_is_drawn_on_its_surface_and_the_main_pane_titles_on_the_accent() {
        let runtime = runtime();
        let (rows, paint) = render_runtime(100, 40, &runtime);
        // A word of the sidebar's group rule is on the surface, and the main
        // pane's crew title is on the accent.
        let (y, x) = rows
            .iter()
            .enumerate()
            .find_map(|(y, row)| row.find("AGENTS").map(|at| (y, row[..at].chars().count())))
            .expect("the AGENTS title is on screen");
        assert_eq!(
            paint[y][x].bg,
            theme().chrome.surface.bg.expect("the surface is a colour")
        );
        assert_eq!(
            colour_of(&rows, &paint, "crew"),
            theme()
                .chrome
                .tab_active
                .fg
                .expect("the accent is a colour")
        );
    }

    #[test]
    fn a_narrow_pane_gives_the_crew_entry_more_lines_and_keeps_every_fact() {
        // The entry is one line at 100, two at 60, three at 40; no fact is
        // dropped with the width.
        for width in [100u16, 60, 40] {
            let runtime = runtime();
            let (rows, _) = render_runtime(width, 40, &runtime);
            let text = rows.join("\n");
            for fact in [
                "builder",
                "deepseek-v4.1-flash#high",
                "TSK10",
                "10d",
                "executing",
                "⠋",
            ] {
                assert!(text.contains(fact), "{width}: {fact} is gone: {text}");
            }
        }
    }

    #[test]
    fn a_hold_is_a_length_measured_from_the_frames_one_instant() {
        let runtime = runtime();
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        // Ten days and eight days before the render's instant, on the clock.
        let clock = Icon::Clock.glyph(IconSet::Nerd);
        assert!(text.contains(&format!("{clock} 10d")), "{text}");
        assert!(text.contains(&format!("{clock} 8d")), "{text}");
        // A clock reading is not a length: the row does not drop the date
        // and paint a time of day.
        assert!(!text.contains("since 09:00Z"), "{text}");
        assert!(!text.contains("since 16:00Z"), "{text}");
    }

    #[test]
    fn a_hold_under_a_minute_says_so() {
        for (since, held) in [
            ("2026-11-19T08:59:30Z", "under a minute"),
            ("2026-11-19T08:59:00Z", "1m"),
            ("2026-11-19T06:00:00Z", "3h"),
            ("2026-11-09T09:00:00Z", "10d"),
        ] {
            assert_eq!(held_length(Some(since), RENDER_NOW), held, "{since}");
        }
        // No hold has no length; it is not zero days.
        assert_eq!(held_length(None, RENDER_NOW), "—");
    }

    #[test]
    fn a_record_that_cannot_be_read_names_the_file_and_the_error() {
        let error = ReadError {
            file: "runtime.json".to_string(),
            error: "failed to parse the runtime record: expected value at line 1".to_string(),
        };
        let (rows, paint) = render_with(100, 20, &RuntimeRead::Unreadable(error));
        let text = rows.join("\n");
        assert!(text.contains("cannot be read"), "{text}");
        assert!(text.contains("runtime.json"), "{text}");
        assert!(text.contains("failed to parse"), "{text}");
        // An unreadable record is not the absent one: the pane does not say
        // nothing is running.
        assert!(!text.contains("nothing is running"), "{text}");
        assert_eq!(
            colour_of(&rows, &paint, "failed to parse"),
            theme().semantic.error.fg.expect("the error colour")
        );
    }

    #[test]
    fn a_block_that_does_not_fit_is_announced_and_never_cut_silently() {
        // The pane is shorter than its blocks: the words stay, the blocks
        // that give way are named with what they held.
        for height in 8..=16u16 {
            let runtime = runtime();
            let (rows, _) = render_runtime(60, height, &runtime);
            let text = rows.join("\n");
            if !text.contains("findings") || !text.contains("budget") {
                assert!(text.contains("not shown:"), "{height}: {text}");
                let announcement = rows
                    .iter()
                    .find(|row| row.contains("not shown:") && !row.contains("sidebar"))
                    .unwrap_or_else(|| panic!("{height}: no announcement"));
                assert!(
                    announcement.contains(" (") && announcement.contains(" hidden)"),
                    "{height}: the announcement names no count: {announcement}"
                );
            }
        }
        // The crew's eight lines go with the crew, and the announcement says so:
        // its caption, three agents of two lines each, and the composition.
        let (rows, _) = render_runtime(60, 8, &runtime());
        let text = rows.join("\n");
        assert!(text.contains("crew (8 hidden)"), "{text}");
        // The stamp survives the short pane: whether it runs is the last
        // fact to give way.
        let (rows, _) = render_runtime(60, 8, &runtime());
        assert!(
            rows.join("\n").contains("running since"),
            "{}",
            rows.join("\n")
        );
    }

    #[test]
    fn the_sidebar_carries_the_configuration_and_reads_it() {
        let (rows, _) = render(100, 40);
        let text = rows.join("\n");
        for fact in [
            "AGENTS",
            "builder",
            "harness",
            "claude",
            "claude-haiku-5-5",
            "effort",
            "ROUNDS",
            "5 build-and-fix rounds",
            "ORDER",
            "1 groom · planner",
            "groomed → approved",
            "6 re-review · reviewer",
        ] {
            assert!(text.contains(fact), "{fact} is not on the sidebar: {text}");
        }
        // The groups are read in the documented order.
        let at = |needle: &str| row_of(&rows, needle);
        assert!(at("AGENTS") < at("ROUNDS"), "{text}");
        assert!(at("ROUNDS") < at("ORDER"), "{text}");

        // A redraw draws the same configuration: the keys only change what
        // the cursor points at, and a cursor paints no word.
        let again = render(100, 40).0;
        assert_eq!(rows, again, "a redraw changed the configuration");
    }

    #[test]
    fn a_crew_of_one_starts_the_cursor_on_a_row_it_has() {
        // The orchestrator alone: there is no builder's row to start on, so
        // the cursor starts on the first row, and enter opens its choice.
        let mut config = Config::default();
        config
            .agents
            .retain(|agent| agent.role == Role::Orchestrator);
        let mut app = App::new(
            theme(),
            IconSet::Nerd,
            ConfigRead::of(ConfigState::Config(config)),
            None,
        );
        app.agents_drawn = true;
        assert_eq!(app.cursor, 0);
        assert!(app.can_choose(), "the first row is the orchestrator's");
        app.on_key(press(KeyCode::Enter));
        let choice = app.choice.as_ref().expect("enter opened no choice");
        assert_eq!(choice.title, "orchestrator harness");
    }

    #[test]
    fn the_cursor_moves_over_each_agents_rows_and_enter_opens_that_rows_choice() {
        let mut app = app();
        app.agents_drawn = true;
        // The cursor starts on the builder's harness row.
        assert_eq!(app.cursor, sidebar::cursor_of(1, Field::Harness));
        app.on_key(press(KeyCode::Enter));
        let choice = app.choice.as_ref().expect("enter opened no choice");
        assert_eq!(choice.title, "builder harness");
        assert_eq!(choice.field, Pick::Field(Field::Harness));
        app.choice = None;
        // The rows run harness, model, effort for each agent, then the mux;
        // the cursor stops at the last row and comes back to the first.
        let mux = sidebar::mux_cursor(app.session().expect("a configuration"));
        for _ in 0..5 {
            app.on_key(press(KeyCode::Down));
        }
        assert_eq!(app.cursor, sidebar::cursor_of(2, Field::Effort));
        assert!(
            app.can_choose(),
            "the last agent's row is the reviewer's effort"
        );
        app.on_key(press(KeyCode::Down));
        assert_eq!(app.cursor, mux);
        assert!(app.can_choose(), "the last row is the mux's");
        app.on_key(press(KeyCode::Down));
        assert_eq!(app.cursor, mux);
        for _ in 0..9 {
            app.on_key(press(KeyCode::Char('k')));
        }
        assert_eq!(app.cursor, 0);
        // The other keys do not move it.
        for code in [KeyCode::Char('h'), KeyCode::Char('l'), KeyCode::PageDown] {
            app.on_key(press(code));
            assert_eq!(app.cursor, 0, "{code:?} moved the cursor");
        }
    }

    #[test]
    fn the_cursor_has_nothing_to_stand_on_when_its_group_is_not_drawn() {
        // A pane too short for the agents leaves them out whole: the cursor
        // must not walk rows the pane does not draw, and enter opens nothing.
        let mut app = app();
        app.agents_drawn = false;
        let before = app.cursor;
        app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.cursor, before);
        app.cursor = 2;
        assert!(!app.can_choose(), "the hidden cursor can choose");
    }

    #[test]
    fn a_configuration_that_cannot_be_read_is_named_on_the_sidebar() {
        let error = ReadError {
            file: CONFIG_FILE.to_string(),
            error: Config::from_toml("round_limit = \n")
                .expect_err("a broken configuration")
                .to_string(),
        };
        let (rows, paint) = render_all(
            100,
            40,
            &RuntimeRead::Absent,
            &ConfigRead::of(ConfigState::Unreadable(error)),
        );
        let text = rows.join("\n");
        assert!(text.contains("configuration is unreadable"), "{text}");
        // The sidebar's 29 columns hold the reason first; the file follows it.
        assert!(text.contains("syntax error"), "{text}");
        assert!(!text.contains("no configuration yet"), "{text}");
        assert_eq!(
            colour_of(&rows, &paint, "syntax error"),
            theme().semantic.error.fg.expect("the error colour")
        );
        // The defaults are shown beside the error: what is wrong, and what
        // the tool would use.
        assert!(text.contains(sidebar::USING_DEFAULTS), "{text}");
        assert!(text.contains("5 build-and-fix rounds"), "{text}");
        assert!(text.contains("builder"), "{text}");
    }

    #[test]
    fn the_error_on_screen_is_the_one_the_pipeline_produces() {
        // The row-level wording and the real reader's wording are one: the
        // file is read through the pipeline, and what the sidebar paints is
        // what that reader said.
        let (_scratch, home) = scratch("error-pinned");
        fs::create_dir_all(config::home_at(&home)).expect("the home");
        let path = config::config_path(&home);
        fs::write(&path, "round_limit = \n").expect("a broken configuration");
        let read = config::load_at(&home);
        let expected = Config::read(&path)
            .expect_err("a broken configuration")
            .to_string();
        match &read.state {
            ConfigState::Unreadable(error) => assert_eq!(error.error, expected),
            other => panic!("{other:?}"),
        }
        let mut app = App::new(theme(), IconSet::Nerd, read, Some(home.clone()));
        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Absent);
        // The sidebar's text is 29 columns: its inner width, less the bar's
        // column. The row is the reason first, then the file, cut to that
        // exactly — not a shorter wording a test invented.
        let visible = cut_to(&format!("{expected} · {CONFIG_FILE}"), 29);
        assert!(
            rows.iter().any(|row| row.contains(&visible)),
            "the screen does not carry {visible:?}: {}",
            text_of(&rows)
        );
    }

    #[test]
    fn an_old_json_configuration_is_named_on_the_sidebar() {
        let config = ConfigRead {
            state: ConfigState::Config(Config::default()),
            legacy: Some(LEGACY_CONFIG_FILE.to_string()),
            warnings: Vec::new(),
        };
        let (rows, paint) = render_all(100, 40, &RuntimeRead::Absent, &config);
        let text = rows.join("\n");
        assert!(text.contains(LEGACY_CONFIG_FILE), "{text}");
        assert!(text.contains("not read"), "{text}");
        assert!(text.contains("5 build-and-fix rounds"), "{text}");
        assert_eq!(
            colour_of(&rows, &paint, "not read"),
            theme().text.dim.fg.expect("the dim colour")
        );
    }

    #[test]
    fn the_window_fits_its_width_at_every_size() {
        // A shell that draws past its width is a cut screen: every row is
        // measured by what it holds, at the sizes the sweep and the pins use.
        let runtime = runtime();
        for width in [20u16, 40, 60, 79, 80, 100, 120] {
            for height in [1u16, 2, 3, 4, 5, 8, 12, 20, 40] {
                for runtime in [
                    RuntimeRead::Absent,
                    RuntimeRead::Record(runtime.clone()),
                    RuntimeRead::Unreadable(ReadError {
                        file: "runtime.json".to_string(),
                        error: "failed to parse the runtime record".to_string(),
                    }),
                ] {
                    let (rows, _) = render_with(width, height, &runtime);
                    assert_eq!(rows.len(), usize::from(height), "{width}x{height}");
                    for (y, row) in rows.iter().enumerate() {
                        assert!(
                            row.chars().count() <= usize::from(width),
                            "{width}x{height} row {y}: {row:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_choice_and_the_help_fit_the_window_at_every_size() {
        // A popup that draws past its width is a cut screen, as any part is.
        for width in [20u16, 40, 60, 79, 80, 100, 120] {
            for height in [1u16, 2, 3, 5, 8, 12, 20, 40] {
                let mut window = on_orchestrator(None);
                answer_choice(&mut window, Ok(Catalog::from_lines("p/m0\np/m1\np/m2\n")));
                let (rows, _) = render_app(&mut window, width, height, &RuntimeRead::Absent);
                assert_eq!(rows.len(), usize::from(height), "{width}x{height}");
                for row in &rows {
                    assert!(
                        row.chars().count() <= usize::from(width),
                        "{width}x{height}: {row:?}"
                    );
                }

                let mut window = app();
                window.help = true;
                let (rows, _) = render_app(&mut window, width, height, &RuntimeRead::Absent);
                assert_eq!(rows.len(), usize::from(height), "{width}x{height}");
                for row in &rows {
                    assert!(
                        row.chars().count() <= usize::from(width),
                        "{width}x{height}: {row:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_height_keeps_the_empty_state_or_the_stamp() {
        for height in 1..=12u16 {
            let runtime = runtime();
            let (rows, _) = render_runtime(60, height, &runtime);
            let text = rows.join("\n");
            assert!(
                text.contains("running since") || text.contains("not shown:"),
                "{height}: {text}"
            );
        }
    }

    #[test]
    fn the_screens_doc_names_the_window_the_shell_builds() {
        // The doc is the spec of what is built: every number and every named
        // state it carries is read here, so a changed constant or a renamed
        // state fails the gate instead of drifting from the prose.
        let doc = include_str!("../../../docs/hugo/screens.md");
        let facts = [
            format!("{SIDEBAR_WIDTH} columns"),
            format!("{SIDEBAR_MIN_WIDTH} columns"),
            format!("{MAIN_MIN_WIDTH} columns"),
            SIDEBAR_TITLE.to_string(),
            FLOW_TITLE.to_string(),
            sidebar::EMPTY.to_string(),
            FLOW_EMPTY.to_string(),
            "sidebar not shown: configuration".to_string(),
            "~/.config/coding-crew/".to_string(),
            CONFIG_FILE.to_string(),
            LEGACY_CONFIG_FILE.to_string(),
            "TOML".to_string(),
            "read-only".to_string(),
            "--render --plain".to_string(),
            "100 by 40".to_string(),
            NAME.trim().to_string(),
            sidebar::AGENTS_TITLE.to_string(),
            sidebar::MUX_TITLE.to_string(),
            "harness".to_string(),
            "effort".to_string(),
            sidebar::LIMIT_TITLE.to_string(),
            sidebar::ORDER_TITLE.to_string(),
            sidebar::UNREADABLE.to_string(),
            sidebar::USING_DEFAULTS.to_string(),
            RELOAD_KEY.to_string(),
            CHOOSE_KEY.to_string(),
            CLOSE_KEY.to_string(),
            format!("{START_KEY} start"),
            START_NEEDS_MUX.to_string(),
            QUEUE_EMPTY.to_string(),
            STARTING.to_string(),
            ALREADY_RUNNING.to_string(),
            "orchestrator started in tab".to_string(),
            START_FAILED.to_string(),
            on_path::MISSING.to_string(),
            on_path::SHADOWED.to_string(),
            on_path::TALITA_MISSING.to_string(),
            "builder model".to_string(),
            CATALOG_READING.to_string(),
            CATALOG_UNREADABLE.to_string(),
            format!("{} seconds", crate::catalog::READ_BOUND.as_secs()),
            HELP_TITLE.to_string(),
            "the harness's own list".to_string(),
            pick::TYPE_AN_ID.to_string(),
            NOT_INSTALLED.to_string(),
            NOT_A_MODEL_ID.to_string(),
            "pick a model".to_string(),
            "has no model".to_string(),
            CREW_TITLE.to_string(),
            QUEUE_TITLE.to_string(),
            ROUND_TITLE.to_string(),
            BUDGET_TITLE.to_string(),
            FINDINGS_TITLE.to_string(),
            "the automation's queue".to_string(),
            "one per role".to_string(),
            "the orchestrator reviews".to_string(),
            "the orchestrator builds and reviews".to_string(),
            "the human reviews".to_string(),
            NOT_USED.to_string(),
            ABSENT.to_string(),
            DRIVING.to_string(),
            "more than one agent per role".to_string(),
            "runtime.json".to_string(),
            "ctrl-c".to_string(),
            FLOW_UNREADABLE.to_string(),
            RENDER_NOW.to_string(),
        ];
        for fact in facts {
            assert!(doc.contains(&fact), "the doc does not name {fact:?}");
        }
    }

    #[test]
    fn the_render_mode_uses_the_fixed_instant_in_the_doc() {
        // A pinned screen must not move with the wall clock: the render
        // draws at one fixed instant, and the doc names it.
        assert_eq!(RENDER_NOW, "2026-11-19T09:00:00Z");
        let doc = include_str!("../../../docs/hugo/screens.md");
        assert!(
            doc.contains(RENDER_NOW),
            "the doc does not name the instant"
        );
    }

    #[test]
    fn the_composition_is_the_one_in_the_doc() {
        // The doc's sizes match the code's composition, including the crew
        // it has no rule for.
        let doc = include_str!("../../../docs/hugo/screens.md");
        for (roles, says) in [
            (
                vec![Role::Orchestrator, Role::Builder, Role::Reviewer],
                Composition::OnePerRole,
            ),
            (
                vec![Role::Orchestrator, Role::Builder],
                Composition::OrchestratorReviews,
            ),
            (
                vec![Role::Orchestrator],
                Composition::OrchestratorBuildsAndReviews,
            ),
            (vec![Role::Builder], Composition::HumanReviews),
            (
                vec![
                    Role::Orchestrator,
                    Role::Builder,
                    Role::Builder,
                    Role::Reviewer,
                ],
                Composition::MoreThanOnePerRole,
            ),
        ] {
            assert_eq!(Composition::of_roles(&roles), says);
            assert!(doc.contains(says.says()), "the doc does not say {says:?}");
        }
    }

    /// A window on the project's configuration, with its cursor on the
    /// orchestrator's model row.
    fn on_orchestrator(home: Option<PathBuf>) -> App {
        let mut app = App::new(
            theme(),
            IconSet::Nerd,
            ConfigRead::of(ConfigState::Config(Config::default())),
            home,
        );
        app.agents_drawn = true;
        app.cursor = sidebar::cursor_of(0, Field::Model);
        app
    }

    fn text_of(rows: &[String]) -> String {
        rows.join("\n")
    }

    /// Wait for a catalogue read to answer the way the loop does: by polling
    /// it, never by waiting on it.
    fn wait_for_catalog(window: &mut App) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while window.catalog_pending() {
            assert!(
                std::time::Instant::now() < deadline,
                "the catalogue never answered"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            window.poll_choice();
        }
    }

    /// A scratch tool that answers `answer` only once the test releases it:
    /// it waits for the `release` file beside it.
    fn held_tool(name: &str, answer: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let script = format!(
            "#!/bin/sh\n\
             dir=$(dirname \"$0\")\n\
             while [ ! -e \"$dir/release\" ]; do sleep 0.01; done\n\
             echo {answer}\n"
        );
        crate::catalog::scratch_tool(name, &script)
    }

    /// Let a held tool answer.
    fn release(tool: &std::path::Path) {
        let dir = tool.parent().expect("the scratch folder");
        fs::write(dir.join("release"), "").expect("the release");
    }

    /// A window on the orchestrator's model row, reading its catalogue from `tool`
    /// in place of the harness's own list.
    fn on_orchestrator_with(tool: &std::path::Path) -> App {
        let mut window = App::new(
            theme(),
            IconSet::Nerd,
            ConfigRead::of(ConfigState::Config(Config::default())),
            None,
        );
        window.agents_drawn = true;
        window.cursor = sidebar::cursor_of(0, Field::Model);
        window.catalog_tool = Some(tool.to_path_buf());
        window
    }

    #[test]
    fn enter_opens_the_choice_before_the_catalogue_is_read() {
        // The catalogue is a subprocess: the choice opens at once and the list
        // lands when the tool answers. The window is never held on the tool.
        let (_scratch, tool) = held_tool("app-reading", "p/m0");
        let mut window = on_orchestrator_with(&tool);
        assert_eq!(
            window.on_key(press(KeyCode::Enter)),
            Action::Redraw,
            "opening the choice quit the window"
        );
        assert!(
            window.catalog_pending(),
            "the window waited on the harness tool"
        );
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains(CATALOG_READING),
            "{}",
            text_of(&rows)
        );
        // The keys are still read while the tool runs: quit is one of them.
        assert_eq!(window.on_key(press(KeyCode::Char('q'))), Action::Quit);

        release(&tool);
        wait_for_catalog(&mut window);
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains("p/m0"),
            "the catalogue did not land in the choice: {}",
            text_of(&rows)
        );
    }

    #[test]
    fn a_catalogue_that_cannot_be_read_is_named_in_the_choice() {
        // A tool that fails is an error the choice shows, end to end.
        let (_scratch, tool) = crate::catalog::scratch_tool(
            "app-failing",
            "#!/bin/sh\necho 'no harness here' >&2\nexit 9\n",
        );
        let mut window = on_orchestrator_with(&tool);
        window.on_key(press(KeyCode::Enter));
        wait_for_catalog(&mut window);
        match &window.choice.as_ref().expect("the choice").state {
            ChoiceState::Failed(why) => {
                assert!(why.contains("failed"), "{why}");
                assert!(why.contains("no harness here"), "{why}");
            }
            other => panic!("a failing tool is {other:?}"),
        }
        let (rows, paint) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        let text = text_of(&rows);
        assert!(text.contains(CATALOG_UNREADABLE), "{text}");
        assert_eq!(
            colour_of(&rows, &paint, "failed:"),
            theme().semantic.error.fg.expect("the error colour")
        );
        // Nothing is picked from a catalogue that could not be read: enter opens
        // the id input, and esc goes back to the list and then closes it.
        window.on_key(press(KeyCode::Enter));
        assert!(window.choice.is_some(), "enter closed the failed choice");
        window.on_key(press(KeyCode::Esc));
        window.on_key(press(KeyCode::Esc));
        assert!(window.choice.is_none());
    }

    #[test]
    fn a_reads_reason_leads_its_tool() {
        assert_eq!(
            App::reason_first("/tmp/a/b/a-tool failed: no harness here"),
            "failed: no harness here · a-tool"
        );
        assert_eq!(
            App::reason_first("/tmp/a/b/a-tool failed"),
            "failed · a-tool"
        );
        assert_eq!(
            App::reason_first("/tmp/a/b/a-tool: timed out after 5s"),
            "timed out after 5s · a-tool"
        );
        assert_eq!(
            App::reason_first("opencode is not on PATH"),
            "opencode is not on PATH"
        );
    }

    #[test]
    fn a_long_tool_path_does_not_hide_why_the_catalogue_failed() {
        // The macOS temp path fills the choice's line: the reason leads, so
        // `failed:` and the tool's own words stay on screen.
        let base = tempfile::Builder::new()
            .prefix(&format!("hugo-catalog-long-{}", "x".repeat(80)))
            .tempdir()
            .expect("a scratch folder");
        let tool = crate::catalog::scratch_tool_under(
            base.path(),
            "app-long",
            "#!/bin/sh\necho 'no harness here' >&2\nexit 9\n",
        );
        assert!(tool.to_string_lossy().len() > 100, "the path is not long");
        let mut window = on_orchestrator_with(&tool);
        window.on_key(press(KeyCode::Enter));
        wait_for_catalog(&mut window);
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        let text = text_of(&rows);
        assert!(text.contains(CATALOG_UNREADABLE), "{text}");
        assert!(text.contains("failed:"), "the reason is cut: {text}");
        assert!(
            text.contains("no harness here"),
            "the tool's words are cut: {text}"
        );
    }

    #[test]
    fn a_catalogue_that_lands_after_esc_does_not_reopen_the_choice() {
        let (_scratch, tool) = held_tool("app-late", "p/m0");
        let mut window = on_orchestrator_with(&tool);
        window.on_key(press(KeyCode::Enter));
        assert!(window.catalog_pending());
        window.on_key(press(KeyCode::Esc));
        assert!(window.choice.is_none(), "esc left the choice open");
        assert!(
            !window.catalog_pending(),
            "the read outlived the choice it was opened for"
        );
        // Let the tool finish, so it does not spin on after the test.
        release(&tool);
    }

    #[test]
    fn r_reads_the_configuration_again_and_the_sidebar_shows_it_at_once() {
        let (_scratch, home) = scratch("reload");
        let path = config::config_path(&home);
        let mut app = App::new(
            theme(),
            IconSet::Nerd,
            config::load_at(&home),
            Some(home.clone()),
        );
        assert_eq!(app.session().expect("the configuration").round_limit, 5);
        // A human edits the file while hugo runs.
        let mine = Config {
            round_limit: 2,
            ..Config::default()
        };
        mine.write(&path).expect("the hand-edited file");

        assert_eq!(
            app.on_key(press(KeyCode::Char('r'))),
            Action::Redraw,
            "reload quit the window"
        );
        assert_eq!(app.session().expect("the configuration").round_limit, 2);
        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains("2 build-and-fix rounds"),
            "{}",
            text_of(&rows)
        );
    }

    #[test]
    fn a_reload_that_does_not_parse_is_handled_as_at_startup() {
        // The file is named with its error, left alone, and the defaults are
        // shown beside it — the same state a broken file has at launch.
        let (_scratch, home) = scratch("reload-broken");
        fs::create_dir_all(config::home_at(&home)).expect("the home");
        let path = config::config_path(&home);
        let broken = "round_limit = \n";
        fs::write(&path, broken).expect("a broken file");
        let mut app = App::new(theme(), IconSet::Nerd, sidebar_config(), Some(home.clone()));

        app.on_key(press(KeyCode::Char('r')));
        assert!(
            matches!(app.config.state, ConfigState::Unreadable(_)),
            "{:?}",
            app.config.state
        );
        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Absent);
        let text = text_of(&rows);
        assert!(text.contains("configuration is unreadable"), "{text}");
        assert!(text.contains("syntax error"), "{text}");
        assert!(text.contains("using the defaults:"), "{text}");
        assert!(text.contains("5 build-and-fix rounds"), "{text}");
        assert_eq!(
            fs::read_to_string(&path).expect("the file"),
            broken,
            "the reload wrote over a file it could not read"
        );
    }

    #[test]
    fn a_reload_with_no_configuration_writes_the_defaults() {
        let (_scratch, home) = scratch("reload-absent");
        let mut app = App::new(
            theme(),
            IconSet::Nerd,
            ConfigRead::of(ConfigState::Absent),
            Some(home.clone()),
        );
        let path = config::config_path(&home);
        assert!(!path.exists(), "the test home is not fresh");

        app.on_key(press(KeyCode::Char('r')));
        assert!(path.is_file(), "the reload wrote no defaults");
        assert!(matches!(app.config.state, ConfigState::Config(_)));
        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains("5 build-and-fix rounds"),
            "{}",
            text_of(&rows)
        );
    }

    #[test]
    fn the_choice_lists_the_catalogue_and_starts_on_the_model_in_force() {
        let (_scratch, home) = scratch("choice");
        let mut app = on_orchestrator(Some(home.clone()));
        answer_choice(
            &mut app,
            Ok(Catalog::from_lines(
                "claude-sonnet-5-5\nclaude-opus-5-5\nclaude-haiku-5-5\n",
            )),
        );
        let choice = app.choice.as_ref().expect("the choice");
        assert_eq!(
            choice.catalog.ids(),
            ["claude-sonnet-5-5", "claude-opus-5-5", "claude-haiku-5-5"],
            "the list is not the catalogue's"
        );
        // The orchestrator runs glm-5.3#high: the cursor starts there.
        assert_eq!(choice.cursor, 1);
        let models: Vec<String> = choice
            .catalog
            .ids()
            .iter()
            .map(|id| id.to_string())
            .collect();

        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Absent);
        let text = text_of(&rows);
        assert!(text.contains("orchestrator model"), "{text}");
        for model in models {
            assert!(text.contains(&model), "{model} is not in the list: {text}");
        }
    }

    #[test]
    fn a_pick_is_made_in_the_session_and_the_file_is_not_written() {
        let (_scratch, home) = scratch("pick");
        let mut app = on_orchestrator(Some(home.clone()));
        answer_choice(
            &mut app,
            Ok(Catalog::from_lines(
                "claude-sonnet-5-5\nclaude-opus-5-5\nclaude-haiku-5-5\n",
            )),
        );
        // The cursor starts on glm-5.3; move up to kimi-k3 and pick it.
        app.on_key(press(KeyCode::Char('k')));
        assert_eq!(app.choice.as_ref().expect("the choice").cursor, 0);
        assert_eq!(
            app.on_key(press(KeyCode::Enter)),
            Action::Redraw,
            "a pick quit the window"
        );
        assert!(app.choice.is_none(), "the choice stayed open");
        let saved = app.session().expect("the configuration");
        assert_eq!(
            saved
                .agents
                .iter()
                .find(|agent| agent.role == Role::Orchestrator)
                .map(|agent| agent.model.as_str()),
            Some("claude-sonnet-5-5"),
            "the sidebar does not show the pick"
        );
        // The flow's own agents are untouched.
        assert_eq!(
            saved
                .agents
                .iter()
                .find(|agent| agent.role == Role::Builder)
                .map(|agent| agent.model.as_str()),
            Some("claude-haiku-5-5")
        );
        assert_eq!(
            saved
                .agents
                .iter()
                .find(|agent| agent.role == Role::Reviewer)
                .map(|agent| agent.model.as_str()),
            Some("claude-opus-5-5")
        );

        // The pick lasts the session: the file is not written, and the builder
        // keeps the model the file holds.
        assert!(
            !config::config_path(&home).exists(),
            "the pick wrote the configuration"
        );
        assert_eq!(model_of(&app, "builder"), Some("claude-haiku-5-5"));
        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains("claude-sonnet-5-5"),
            "the sidebar does not draw the pick: {}",
            text_of(&rows)
        );
        assert!(
            text_of(&rows).contains("orchestrator session"),
            "the sidebar does not tag the pick: {}",
            text_of(&rows)
        );
    }

    #[test]
    fn picking_the_model_in_force_keeps_its_variant() {
        // The catalogue lists base ids. The orchestrator runs glm-5.3#high:
        // enter on that model in force must not save it without its variant.
        let (_scratch, home) = scratch("pick-in-force");
        let mut app = on_orchestrator(Some(home.clone()));
        answer_choice(
            &mut app,
            Ok(Catalog::from_lines("claude-opus-5-5\nclaude-sonnet-5-5\n")),
        );
        assert_eq!(app.choice.as_ref().expect("the choice").cursor, 0);
        app.on_key(press(KeyCode::Enter));
        assert_eq!(
            model_of(&app, "orchestrator"),
            Some("claude-opus-5-5"),
            "the pick dropped the variant in force"
        );
        assert!(
            !config::config_path(&home).exists(),
            "the pick wrote the configuration"
        );
    }

    #[test]
    fn enter_picks_nothing_while_the_catalogue_is_read() {
        // The choice opens on a read that has not answered. Enter does nothing
        // then: the read is not abandoned and no model is saved. Once the list
        // is in, enter picks.
        let (_scratch, home) = scratch("choice-enter-reading");
        let (_scratch, tool) = held_tool("app-enter-reading", "p/m0");
        let mut window = on_orchestrator_with(&tool);
        window.home = Some(home.clone());
        window.on_key(press(KeyCode::Enter));
        assert_eq!(
            window.choice.as_ref().expect("the choice").state,
            ChoiceState::Reading
        );
        window.on_key(press(KeyCode::Enter));
        assert_eq!(
            window
                .choice
                .as_ref()
                .expect("enter closed the choice")
                .state,
            ChoiceState::Reading
        );
        assert!(window.catalog_pending(), "enter abandoned the read");
        assert!(
            !window.poll_choice(),
            "the read answered before the test released it"
        );
        assert!(
            !config::config_path(&home).exists(),
            "enter picked while the catalogue was read"
        );
        let footer: String = window
            .footer_lines(100, 1)
            .iter()
            .flat_map(|line| line.spans.iter())
            .map(|span| span.content.as_ref())
            .collect();
        assert!(
            !footer.contains("pick"),
            "the footer offers a dead key: {footer}"
        );
        release(&tool);
        wait_for_catalog(&mut window);
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(text_of(&rows).contains("pick"), "{}", text_of(&rows));
        window.on_key(press(KeyCode::Enter));
        assert!(
            window.choice.is_none(),
            "enter did not pick the listed model"
        );
        assert_eq!(
            model_of(&window, "orchestrator"),
            Some("p/m0"),
            "the pick was not made in the session"
        );
        assert!(
            !config::config_path(&home).exists(),
            "the pick wrote the configuration"
        );
    }

    #[test]
    fn esc_closes_the_choice_and_saves_nothing() {
        let (_scratch, home) = scratch("choice-esc");
        let mut app = on_orchestrator(Some(home.clone()));
        answer_choice(
            &mut app,
            Ok(Catalog::from_lines("claude-sonnet-5-5\nclaude-opus-5-5\n")),
        );
        app.on_key(press(KeyCode::Char('k')));
        app.on_key(press(KeyCode::Esc));
        assert!(app.choice.is_none(), "esc left the choice open");
        assert!(
            !config::config_path(&home).exists(),
            "esc wrote a configuration"
        );
        assert_eq!(
            model_of(&app, "orchestrator"),
            Some("claude-opus-5-5"),
            "esc changed the model in force"
        );
    }

    #[test]
    fn a_choice_with_no_catalogue_says_why_and_picks_nothing() {
        let (_scratch, home) = scratch("choice-error");
        let mut app = on_orchestrator(Some(home.clone()));
        answer_choice(&mut app, Err("opencode models: not found".to_string()));
        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Absent);
        let text = text_of(&rows);
        assert!(text.contains(CATALOG_UNREADABLE), "{text}");
        assert!(text.contains("not found"), "{text}");
        app.on_key(press(KeyCode::Enter));
        assert!(app.choice.is_some(), "enter closed the failed choice");
        assert!(
            !config::config_path(&home).exists(),
            "a pick was saved from an empty catalogue"
        );
        app.on_key(press(KeyCode::Esc));
        app.on_key(press(KeyCode::Esc));
        assert!(app.choice.is_none());

        // A catalogue that lists nothing says so, rather than opening blank.
        let (_scratch, home) = scratch("choice-empty");
        let mut app = on_orchestrator(Some(home.clone()));
        answer_choice(&mut app, Ok(Catalog::default()));
        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Absent);
        assert!(text_of(&rows).contains(NO_MODELS), "{}", text_of(&rows));
    }

    #[test]
    fn the_choice_scrolls_to_keep_its_cursor_on_screen() {
        let (_scratch, home) = scratch("choice-scroll");
        let mut app = on_orchestrator(Some(home.clone()));
        let list: String = (0..40)
            .map(|index| format!("provider/model-{index:02}\n"))
            .collect();
        answer_choice(&mut app, Ok(Catalog::from_lines(&list)));
        app.choice.as_mut().expect("the choice").cursor = 30;
        let (rows, _) = render_app(&mut app, 100, 20, &RuntimeRead::Absent);
        let text = text_of(&rows);
        assert!(
            text.contains("model-30"),
            "the cursor is off screen: {text}"
        );
        assert!(
            !text.contains("model-00"),
            "the list did not scroll: {text}"
        );
        // The footer keeps the choice's keys on screen.
        assert!(
            rows.last().expect("a footer").contains("close"),
            "{}",
            rows.last().expect("a footer")
        );
    }

    #[test]
    fn the_choice_footer_names_its_keys_and_the_help_names_both_scopes() {
        let mut choosing = on_orchestrator(None);
        answer_choice(&mut choosing, Ok(Catalog::from_lines("a/b\nc/d\n")));
        let line: String = choosing
            .footer_lines(100, 1)
            .iter()
            .flat_map(|line| line.spans.iter())
            .map(|span| span.content.as_ref())
            .collect();
        for works in [
            CLOSE_KEY, "close", CHOOSE_KEY, "pick", "q", "quit", "?", "help",
        ] {
            assert!(line.contains(works), "{line}: {works}");
        }
        // The movement keys are the help's, not the footer's.
        assert!(!line.contains("move"), "{line}");
        // A narrow footer gives the second row to the closing keys, and the
        // close and pick chips stay on the first.
        let narrow: String = choosing
            .footer_lines(25, 2)
            .iter()
            .flat_map(|line| line.spans.iter())
            .map(|span| span.content.as_ref())
            .collect();
        assert!(
            narrow.contains("close") && narrow.contains("pick"),
            "{narrow}"
        );
        assert!(!narrow.contains("move"), "{narrow}");

        // The help opens over the choice, and closing it gives the choice
        // back rather than dropping it.
        choosing.on_key(press(KeyCode::Char('?')));
        assert!(choosing.help, "? did not open the help over the choice");
        assert!(choosing.choice.is_some(), "the help closed the choice");
        let (rows, _) = render_app(&mut choosing, 100, 40, &RuntimeRead::Absent);
        let text = text_of(&rows);
        for says in ["close", "pick", "move", "quit"] {
            assert!(
                text.contains(says),
                "{says} is not in the choice's help: {text}"
            );
        }
        assert!(
            !text.contains("reload"),
            "the choice's help names reload: {text}"
        );
        choosing.on_key(press(KeyCode::Char('x')));
        assert!(!choosing.help, "a key left the help open");
        assert!(
            choosing.choice.is_some(),
            "closing the help lost the choice"
        );

        // The help is one key away. In the window it names the sidebar's
        // keys: enter is on the builder's harness row, where it opens a choice.
        let mut window = app();
        window.on_key(press(KeyCode::Char('?')));
        assert!(window.help, "? did not open the help");
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        let text = text_of(&rows);
        assert!(text.contains(HELP_TITLE), "{text}");
        for says in ["reload", "move", "quit", "choose"] {
            assert!(text.contains(says), "{says} is not in the help: {text}");
        }
        let body = rows[..rows.len() - 1].join("\n");
        for dead in ["pick", "close"] {
            assert!(
                !body.contains(dead),
                "{dead} is in the window's help: {text}"
            );
        }
        let footer = rows.last().expect("a footer");
        assert!(footer.contains("close help"), "{footer}");
        // On the orchestrator's model row, enter has a choice to open, and the
        // help names it.
        window.on_key(press(KeyCode::Char('x')));
        window.cursor = sidebar::cursor_of(0, Field::Model);
        window.agents_drawn = true;
        window.on_key(press(KeyCode::Char('?')));
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(text_of(&rows).contains("choose"), "{}", text_of(&rows));
        // Any key closes it; q still quits.
        window.on_key(press(KeyCode::Char('x')));
        assert!(!window.help, "a key left the help open");
        window.on_key(press(KeyCode::Char('?')));
        assert_eq!(window.on_key(press(KeyCode::Char('q'))), Action::Quit);
    }

    #[test]
    fn r_starts_the_session_over_from_the_file() {
        // A pick lasts until the file is read again: reload drops the picks,
        // and the sidebar shows the file's values.
        let (_scratch, home) = scratch("reload-picks");
        let mut app = on_orchestrator(Some(home.clone()));
        answer_choice(
            &mut app,
            Ok(Catalog::from_lines("claude-sonnet-5-5\nclaude-opus-5-5\n")),
        );
        app.on_key(press(KeyCode::Char('k')));
        app.on_key(press(KeyCode::Enter));
        assert_eq!(model_of(&app, "orchestrator"), Some("claude-sonnet-5-5"));

        app.on_key(press(KeyCode::Char('r')));
        assert_eq!(
            model_of(&app, "orchestrator"),
            Some("claude-opus-5-5"),
            "reload kept the session's pick"
        );
        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Absent);
        assert!(!text_of(&rows).contains("session"), "{}", text_of(&rows));
    }

    #[test]
    fn a_crew_no_size_names_opens_unpicked_and_enter_waits_for_a_move() {
        // An orchestrator and a reviewer is no size the selector names: enter
        // on the opening cursor must not park the reviewer. A move picks.
        let (_scratch, home) = scratch("crew-size-odd");
        let mut app = on_orchestrator(Some(home.clone()));
        let mut config = Config::default();
        config.agents.retain(|agent| agent.role != Role::Builder);
        app.config = ConfigRead::of(ConfigState::Config(config.clone()));
        app.session = Some(config);
        app.on_key(press(KeyCode::Char('c')));
        assert!(app.crew_cursor.is_some(), "the selector did not open");
        app.on_key(press(KeyCode::Enter));
        assert!(app.crew_cursor.is_some(), "enter picked a size unasked");
        let roles = |app: &App| -> Vec<Role> {
            app.session()
                .expect("the session")
                .agents
                .iter()
                .map(|agent| agent.role)
                .collect()
        };
        assert_eq!(roles(&app), [Role::Orchestrator, Role::Reviewer]);
        app.on_key(press(KeyCode::Down));
        app.on_key(press(KeyCode::Enter));
        assert!(app.crew_cursor.is_none(), "enter left the selector open");
        assert_eq!(roles(&app), [Role::Orchestrator, Role::Builder]);
    }

    #[test]
    fn an_odd_crew_opens_with_no_size_painted_and_up_on_the_top_row_keeps_it_so() {
        // A crew no size names paints no size, so the screen shows none picked.
        // ↑ on the top row is no move: enter after it still does nothing, and
        // ↓ is the first real move that paints a size.
        let (_scratch, home) = scratch("crew-size-unpainted");
        let mut app = on_orchestrator(Some(home.clone()));
        let mut config = Config::default();
        config.agents.retain(|agent| agent.role != Role::Builder);
        app.config = ConfigRead::of(ConfigState::Config(config.clone()));
        app.session = Some(config);
        app.on_key(press(KeyCode::Char('c')));
        let selected = |app: &mut App, needle: &str| {
            let (rows, paint) = render_app(app, 100, 40, &RuntimeRead::Absent);
            let row = row_of(&rows, needle);
            let column = column_at(&rows, row, needle);
            theme().text.selected_bg.bg == Some(paint[row][column].bg)
        };
        assert!(!selected(&mut app, "single agent"), "a size is painted");
        assert!(
            !selected(&mut app, "one agent per role"),
            "a size is painted"
        );
        let roles = |app: &App| -> Vec<Role> {
            app.session()
                .expect("the session")
                .agents
                .iter()
                .map(|agent| agent.role)
                .collect()
        };
        app.on_key(press(KeyCode::Up));
        app.on_key(press(KeyCode::Enter));
        assert!(app.crew_cursor.is_some(), "enter picked a size after ↑");
        assert_eq!(roles(&app), [Role::Orchestrator, Role::Reviewer]);
        app.on_key(press(KeyCode::Down));
        assert!(selected(&mut app, "orchestrator also reviews"));
        assert!(!selected(&mut app, "single agent"));
    }

    #[test]
    fn the_crew_size_selector_sets_the_session_crew_and_the_file_stays() {
        // c opens the selector on the crew in force; enter on the first size
        // takes the builder and the reviewer off the session's crew, and the
        // file is not written.
        let (_scratch, home) = scratch("crew-size");
        let mut app = on_orchestrator(Some(home.clone()));
        app.on_key(press(KeyCode::Char('c')));
        assert_eq!(
            app.crew_cursor,
            Some(2),
            "the selector is not on the crew in force"
        );
        app.on_key(press(KeyCode::Up));
        app.on_key(press(KeyCode::Up));
        app.on_key(press(KeyCode::Enter));
        assert!(app.crew_cursor.is_none(), "enter left the selector open");
        let roles: Vec<Role> = app
            .session()
            .expect("the session")
            .agents
            .iter()
            .map(|agent| agent.role)
            .collect();
        assert_eq!(roles, [Role::Orchestrator]);
        assert!(
            !config::config_path(&home).exists(),
            "the crew wrote the file"
        );
        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Absent);
        let text = text_of(&rows);
        assert!(text.contains("AGENTS session"), "{text}");
        assert_eq!(text.matches("harness claude").count(), 1, "{text}");
    }

    #[test]
    fn a_crew_size_takes_a_role_back_with_the_values_it_had() {
        // A builder's model picked this session survives leaving the crew and
        // coming back: the crew parks it rather than losing it.
        let (_scratch, home) = scratch("crew-park");
        let mut window = on_builder(&home, Field::Model);
        answer_choice_for(
            &mut window,
            1,
            Ok(Catalog::from_lines("claude-sonnet-5-5\nclaude-haiku-5-5\n")),
        );
        window.on_key(press(KeyCode::Up));
        window.on_key(press(KeyCode::Enter));
        assert_eq!(model_of(&window, "builder"), Some("claude-sonnet-5-5"));

        window.on_key(press(KeyCode::Char('c')));
        window.on_key(press(KeyCode::Up));
        window.on_key(press(KeyCode::Up));
        window.on_key(press(KeyCode::Enter));
        assert_eq!(model_of(&window, "builder"), None, "the builder stayed");
        window.on_key(press(KeyCode::Char('c')));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Enter));
        assert_eq!(model_of(&window, "builder"), Some("claude-sonnet-5-5"));
        assert!(
            !config::config_path(&home).exists(),
            "the crew wrote the file"
        );
    }

    #[test]
    fn a_crew_that_grows_from_the_mux_row_keeps_the_cursor_on_it() {
        // The mux row sits after every agent's rows, so a crew that grows
        // moves it down. The cursor that was on it stays on it: left at its
        // index, it would land on the builder's harness row, and enter would
        // open the builder's choice, not the mux's.
        let mut config = Config::default();
        config
            .agents
            .retain(|agent| agent.role == Role::Orchestrator);
        let mut app = App::new(
            theme(),
            IconSet::Nerd,
            ConfigRead::of(ConfigState::Config(config)),
            None,
        );
        app.agents_drawn = true;
        app.mux_drawn = true;
        app.cursor = sidebar::mux_cursor(app.session().expect("a configuration"));
        app.on_key(press(KeyCode::Char('c')));
        app.on_key(press(KeyCode::Down));
        app.on_key(press(KeyCode::Down));
        app.on_key(press(KeyCode::Enter));
        let roles: Vec<Role> = app
            .session()
            .expect("the session")
            .agents
            .iter()
            .map(|agent| agent.role)
            .collect();
        assert_eq!(
            roles,
            [Role::Orchestrator, Role::Builder, Role::Reviewer],
            "enter did not pick the three-agent crew"
        );
        assert_eq!(
            app.cursor,
            sidebar::mux_cursor(app.session().expect("the session")),
            "the crew change left the cursor off the mux row"
        );
        app.on_key(press(KeyCode::Enter));
        let choice = app.choice.as_ref().expect("enter opened no choice");
        assert_eq!(choice.title, "mux");
    }

    #[test]
    fn the_crew_size_selector_is_drawn_at_40_and_at_100_columns() {
        // The selector is a popup over the window: each size shows its roles
        // as icons, empty circles for the roles it leaves out, and its hint.
        for width in [40u16, 100] {
            let (_scratch, home) = scratch("crew-picker");
            let mut window = on_orchestrator(Some(home.clone()));
            window.on_key(press(KeyCode::Char('c')));
            let (rows, _) = render_app(&mut window, width, 40, &RuntimeRead::Absent);
            let text = text_of(&rows);
            assert!(text.contains("crew size"), "{width}: {text}");
            for hint in [
                "single agent",
                "orchestrator also reviews",
                "one agent per role",
            ] {
                assert!(text.contains(hint), "{width}: {hint} is not drawn: {text}");
            }
            let one = Icon::RoleOrchestrator.glyph(IconSet::Nerd);
            let absent = Icon::RoleAbsent.glyph(IconSet::Nerd);
            assert!(
                text.contains(&format!("{one}{absent}{absent} single agent")),
                "{width}: {text}"
            );
        }
    }

    #[test]
    fn the_session_crew_is_what_s_hands_the_orchestrator_and_its_skill_prints() {
        // The orchestrator's tab carries the session's crew, so its skill
        // prints the crew the session runs, not the file's. The variable is
        // HUGO_CREW, and the tab sets no HUGO_SESSION (ADR 0015).
        let (_scratch, home) = scratch("crew-launch");
        let mut window = on_orchestrator(Some(home.clone()));
        window.queued = vec!["TSK29".to_string()];
        window.root = Some(home.clone());
        window.on_key(press(KeyCode::Char('c')));
        window.on_key(press(KeyCode::Up));
        window.on_key(press(KeyCode::Up));
        window.on_key(press(KeyCode::Enter));
        let request = window.launch_request().expect("a request");
        let value = request
            .env
            .iter()
            .find(|(key, _)| key == "HUGO_CREW")
            .map(|(_, value)| value.clone())
            .expect("the crew travels in HUGO_CREW");
        assert!(
            request.env.iter().all(|(key, _)| key != "HUGO_SESSION"),
            "the tab sets HUGO_SESSION: {:?}",
            request.env
        );
        let crew = config::decode_crew(&value).expect("the crew decodes");
        assert_eq!(crew.agents.len(), 1, "{crew:?}");
    }

    #[test]
    fn s_hands_the_orchestrator_its_talita_identity_with_a_session_it_minted() {
        // The tab carries the orchestrator's identity, so its talita calls
        // need no session of their own: hugo mints it at `s` (Q7).
        let (_scratch, home) = scratch("talita-identity");
        let mut window = on_orchestrator(Some(home.clone()));
        window.queued = vec!["TSK29".to_string()];
        window.root = Some(home.clone());
        let env_of = |window: &App| {
            window
                .launch_request()
                .expect("a request")
                .env
                .into_iter()
                .collect::<std::collections::HashMap<_, _>>()
        };
        let first = env_of(&window);
        assert_eq!(first["TALITA_ACTOR"], "orchestrator");
        assert_eq!(first["TALITA_ROLE"], "orchestrator");
        assert!(
            first["TALITA_SESSION"].starts_with("ses-orchestrator-orchestrator-"),
            "{first:?}"
        );
        // The harness's own session id, minted with the session (ADR 0021).
        assert!(is_uuid_v4(&first["TALITA_NATIVE_SESSION"]), "{first:?}");
        // Each `s` is a start of its own: its session is not the last one's.
        assert_ne!(first["TALITA_SESSION"], env_of(&window)["TALITA_SESSION"]);
    }

    #[test]
    fn the_orchestrators_tab_names_the_model_and_harness_its_talita_events_carry() {
        // The orchestrator's own talita calls name the model and harness it
        // runs on, as the start env its skill prints does for the agents it
        // starts.
        let (_scratch, home) = scratch("talita-model");
        let mut window = on_orchestrator(Some(home.clone()));
        window.queued = vec!["TSK29".to_string()];
        window.root = Some(home.clone());
        let request = window.launch_request().expect("a request");
        let orchestrator = window
            .session()
            .expect("a session")
            .agents
            .iter()
            .find(|agent| agent.role == Role::Orchestrator)
            .expect("an orchestrator")
            .clone();
        let value = |key: &str| {
            request
                .env
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        };
        assert_eq!(value("TALITA_MODEL"), Some(orchestrator.model.clone()));
        assert_eq!(value("TALITA_HARNESS"), Some(orchestrator.harness.clone()));
        let native = value("TALITA_NATIVE_SESSION").expect("a native id");
        assert!(is_uuid_v4(&native), "{native}");
    }

    #[test]
    fn an_opencode_orchestrator_starts_with_its_native_id_in_the_args_and_the_environment() {
        // The id is shaped for the harness: opencode takes it as `--session`
        // under its `ses_` prefix, and the tab carries the same one.
        let (_scratch, home) = scratch("native-opencode");
        let mut window = on_orchestrator(Some(home.clone()));
        window.queued = vec!["TSK29".to_string()];
        window.root = Some(PathBuf::from("/work/project"));
        let mut config = Config::default();
        config.agents[0].harness = "opencode".to_string();
        config.agents[0].model = "opencode-go/glm-5.3".to_string();
        config.agents[0].effort = Some("high".to_string());
        window.session = Some(config);
        let request = window.launch_request().expect("a request");
        let flag = request
            .args
            .iter()
            .position(|arg| arg == "--session")
            .expect("opencode's session flag");
        let native = &request.args[flag + 1];
        let uuid = native
            .strip_prefix("ses_")
            .unwrap_or_else(|| panic!("{native}"));
        assert!(is_uuid_v4(uuid), "{native}");
        let carried = request
            .env
            .iter()
            .find(|(key, _)| key == "TALITA_NATIVE_SESSION")
            .map(|(_, value)| value.clone());
        assert_eq!(carried.as_deref(), Some(native.as_str()));
    }

    #[test]
    fn each_crew_size_sets_the_roles_the_sidebar_draws_and_the_roles_s_starts() {
        // Sizes 1, 2 and 3 take the session's crew to their roles. The sidebar
        // draws those roles' heads and no others, and `s` hands the
        // orchestrator a session with the same roles.
        let cases: [(usize, Vec<Role>); 3] = [
            (1, vec![Role::Orchestrator]),
            (2, vec![Role::Orchestrator, Role::Builder]),
            (3, vec![Role::Orchestrator, Role::Builder, Role::Reviewer]),
        ];
        for (size, roles) in cases {
            let (_scratch, home) = scratch(&format!("crew-table-{size}"));
            let fake = Arc::new(FakeMux::default());
            let mut window = on_orchestrator(Some(home.clone()))
                .with_mux(muxes(|| (false, true), fake_herdr(&fake)));
            window.root = Some(PathBuf::from("/work/project"));
            window.hugo_on_path = || Ok(());
            window.talita_on_path = || Ok(());
            window.present = Some(all_present);

            window.on_key(press(KeyCode::Char('c')));
            for _ in CREW_ORDER {
                window.on_key(press(KeyCode::Up));
            }
            for _ in 1..size {
                window.on_key(press(KeyCode::Down));
            }
            window.on_key(press(KeyCode::Enter));
            let session_roles: Vec<Role> = window
                .session()
                .expect("the session")
                .agents
                .iter()
                .map(|agent| agent.role)
                .collect();
            assert_eq!(session_roles, roles, "size {size}: the session's crew");

            let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
            let text = text_of(&rows);
            for role in CREW_ORDER {
                let head = format!("{} {}", role_icon(role).glyph(IconSet::Nerd), role.as_str());
                assert_eq!(
                    text.contains(&head),
                    roles.contains(&role),
                    "size {size}: {head:?} is drawn wrongly: {text}"
                );
            }

            // Rendering clears the queue when the runtime is absent, so the
            // queue is set after it.
            window.queued = vec!["TSK29".to_string()];
            window.on_key(press(KeyCode::Char('s')));
            wait_for_start(&mut window);
            let tabs = fake.tabs();
            assert_eq!(tabs.len(), 1, "size {size}: the start count");
            let value = tabs[0]
                .env
                .iter()
                .find(|(key, _)| key == config::CREW_ENV)
                .map(|(_, value)| value.clone())
                .expect("the crew travels in the environment");
            assert!(
                tabs[0].env.iter().all(|(key, _)| key != "HUGO_SESSION"),
                "size {size}: the tab sets HUGO_SESSION: {:?}",
                tabs[0].env
            );
            let started = config::decode_crew(&value).expect("the crew decodes");
            let started_roles: Vec<Role> = started.agents.iter().map(|agent| agent.role).collect();
            assert_eq!(started_roles, roles, "size {size}: the roles s starts");
        }
    }

    #[test]
    fn no_pick_writes_a_configuration_that_is_there() {
        // A human's configuration stays byte for byte through every pick: a
        // harness, a model, an effort and the crew size. Each pick is made
        // and checked on the session before the file is compared.
        let (_scratch, home) = scratch("picks-keep-file");
        let path = config::config_path(&home);
        fs::create_dir_all(config::home_at(&home)).expect("the home");
        let mine = Config {
            round_limit: 3,
            ..Config::default()
        };
        mine.write(&path).expect("the human's configuration");
        let before = fs::read_to_string(&path).expect("the file");
        let (_scratch, tool) =
            crate::catalog::scratch_tool("picks-keep-file", "#!/bin/sh\necho p/m0\n");
        let mut window = on_builder(&home, Field::Harness);
        window.config = config::load_at(&home);
        window.session = Some(mine);
        window.present = Some(all_present);
        window.catalog_tool = Some(tool.clone());

        // A harness pick: the builder moves from claude to opencode.
        window.on_key(press(KeyCode::Enter));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Enter));
        wait_for_catalog(&mut window);
        let harness_of_builder = window
            .session()
            .and_then(|config| {
                config
                    .agents
                    .iter()
                    .find(|agent| agent.role == Role::Builder)
            })
            .map(|agent| agent.harness.clone());
        assert_eq!(
            harness_of_builder.as_deref(),
            Some("opencode"),
            "the harness pick did not land"
        );

        // A model pick: the builder runs sonnet. Its list is answered here,
        // as a catalogue read would answer it.
        window.cursor = sidebar::cursor_of(1, Field::Model);
        answer_choice_for(
            &mut window,
            1,
            Ok(Catalog::from_lines("claude-sonnet-5-5\nclaude-haiku-5-5\n")),
        );
        window.on_key(press(KeyCode::Up));
        window.on_key(press(KeyCode::Enter));
        assert_eq!(
            model_of(&window, "builder"),
            Some("claude-sonnet-5-5"),
            "the model pick did not land"
        );

        // An effort pick: the orchestrator runs at medium, one level up. Its
        // levels come from the table, not from the tool that stood in for the
        // model list.
        window.catalog_tool = None;
        window.cursor = sidebar::cursor_of(0, Field::Effort);
        window.on_key(press(KeyCode::Enter));
        wait_for_catalog(&mut window);
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Enter));
        let effort_of_orchestrator = window
            .session()
            .and_then(|config| config.agents.first())
            .and_then(|agent| agent.effort.clone());
        assert_eq!(
            effort_of_orchestrator.as_deref(),
            Some("high"),
            "the effort pick did not land"
        );

        // A crew pick: one size down, to the orchestrator and the builder.
        window.on_key(press(KeyCode::Char('c')));
        window.on_key(press(KeyCode::Up));
        window.on_key(press(KeyCode::Enter));
        assert_eq!(
            window.session().expect("the session").agents.len(),
            2,
            "the crew pick did not land"
        );
        assert_eq!(
            window.session().expect("the session").round_limit,
            3,
            "the session lost the file's round limit"
        );

        assert_eq!(
            fs::read_to_string(&path).expect("the file"),
            before,
            "a pick wrote the configuration"
        );
    }

    #[test]
    fn the_footer_and_help_name_the_crew_size_key_and_its_selector_keys() {
        let mut app = on_orchestrator(None);
        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Absent);
        assert!(text_of(&rows).contains("c crew size"), "{}", text_of(&rows));
        app.on_key(press(KeyCode::Char('c')));
        let footer: String = app
            .footer_lines(100, 1)
            .iter()
            .flat_map(|line| line.spans.iter())
            .map(|span| span.content.as_ref())
            .collect();
        assert!(
            footer.contains("esc") && footer.contains("pick"),
            "{footer}"
        );
        assert!(!footer.contains("reload"), "{footer}");
        let help: String = app
            .help_lines(60)
            .into_iter()
            .flat_map(|(_, line)| line.spans)
            .map(|span| span.content.into_owned())
            .collect();
        assert!(help.contains("move") && help.contains("pick"), "{help}");
    }
    #[test]
    fn enter_opens_a_choice_on_every_agents_rows() {
        // Every agent is configured from hugo: each of its three rows opens
        // the choice of that field.
        let mut app = app();
        app.agents_drawn = true;
        for agent in 0..3 {
            for field in [Field::Harness, Field::Model, Field::Effort] {
                app.cursor = sidebar::cursor_of(agent, field);
                app.on_key(press(KeyCode::Enter));
                let choice = app.choice.take().expect("enter opened no choice");
                assert_eq!(choice.field, Pick::Field(field), "agent {agent}");
                assert_eq!(choice.agent, agent, "agent {agent}");
            }
        }
    }

    /// Wait for a start to answer the way the loop does: by polling it, never
    /// by waiting on it.
    fn wait_for_start(window: &mut App) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while window.start_pending() {
            assert!(
                std::time::Instant::now() < deadline,
                "the start never answered"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            window.poll_start();
        }
    }

    /// Wait for a resumed session's tab the way the loop does: by polling it,
    /// never by waiting on the mux.
    fn wait_for_resume(window: &mut App) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while window.resume_pending() {
            assert!(
                std::time::Instant::now() < deadline,
                "the resume never answered"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            window.poll_resume();
        }
    }

    /// Wait for the crew's catalogues the way the loop does: by polling them,
    /// never by waiting on a tool.
    fn wait_for_levels(window: &mut App) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while window.levels_pending() {
            assert!(
                std::time::Instant::now() < deadline,
                "the crew's catalogues never answered"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            window.poll_levels();
        }
    }

    /// The muxes a test window finds: which ones host hugo, and the backend
    /// the mux module's own rule chooses stood in, so a start can be watched.
    fn muxes(
        hosts: fn() -> (bool, bool),
        stand_in: impl Fn(&'static str) -> Arc<dyn Mux> + Send + Sync + 'static,
    ) -> Muxes {
        Muxes::standing_in(hosts, move |kind, rex, herdr| {
            let name = crate::mux::configured(kind, rex, herdr)?.name();
            Ok(stand_in(name))
        })
    }

    /// The fake as the backend the rule chooses, whatever mux it names.
    fn fake_herdr(
        fake: &Arc<FakeMux>,
    ) -> impl Fn(&'static str) -> Arc<dyn Mux> + Send + Sync + 'static {
        let fake = fake.clone();
        move |_| fake.clone() as Arc<dyn Mux>
    }

    /// A window inside herdr: herdr hosts hugo, the backend is the fake, and
    /// the project is at a root of its own. Every harness is on the machine,
    /// so `s` is refused for the configuration's reasons and not this test
    /// machine's.
    fn in_herdr(fake: &Arc<FakeMux>) -> App {
        let mut window = app().with_mux(muxes(|| (false, true), fake_herdr(fake)));
        window.root = Some(PathBuf::from("/work/project"));
        window.hugo_on_path = || Ok(());
        window.talita_on_path = || Ok(());
        window.present = Some(all_present);
        window
    }

    /// rex's answer to `target.resolve`: the session holds no block by that
    /// name, so the name is free.
    const REX_FREE: &str =
        r#"{"results":[{"query":"orchestrator","status":"not_found","reason":"no block"}]}"#;
    /// rex's answer to `target.resolve`: the name is pinned to the tab's block.
    const REX_PINNED: &str = r#"{"results":[{"query":"orchestrator","status":"resolved","target":{"kind":"block","session_id":"session:1","window_id":"window:3","block_id":"block:9","label":"orchestrator","where":"window 1"}}]}"#;
    /// rex's answer to `program_status`: the pane's program waits at its
    /// prompt, and then reports itself working.
    const REX_IDLE: &str = r#"{"records":[{"state":"idle","updated_at":"2026-12-10T10:00:00Z"}]}"#;
    const REX_WORKING: &str =
        r#"{"records":[{"state":"working","updated_at":"2026-12-10T10:00:00Z"}]}"#;

    #[test]
    fn s_under_rex_starts_through_the_rex_backend() {
        // rex hosts hugo, herdr does not, and the session's kind is auto: the
        // rule picks rex, and the start runs rex's own verbs against the fake.
        // The window rex opens carries HUGO_MUX=rex, so the run's verbs answer
        // from rex for the whole run (ADR 0027 decision 3).
        let (_fake, fake) = fake_rex::folder("app-rex-start");
        fake_rex::answers(
            &fake,
            "window new",
            r#"{"window_id":"window:3","block_ids":["block:9"]}"#,
        );
        // The name is free when the start looks it up, and pinned once the
        // agent is labelled in the tab's block.
        fake_rex::answers_in_turn(&fake, "api call target.resolve", &[REX_FREE, REX_PINNED]);
        fake_rex::answers(&fake, "api call target.resolve", REX_PINNED);
        fake_rex::answers(
            &fake,
            "api call session.set_block_label",
            r#"{"revision":7}"#,
        );
        // The tab's block stands in the tab's window, which the start marks
        // with the agent's name.
        fake_rex::answers(
            &fake,
            "block ls",
            r#"{"blocks":[{"block_id":"block:9","label":"shell","window_id":"window:3"}]}"#,
        );
        fake_rex::answers(
            &fake,
            "api call session.set_window_label",
            r#"{"revision":8}"#,
        );
        fake_rex::answers(&fake, "send", "");
        fake_rex::answers(&fake, "send-key", "");
        fake_rex::answers(&fake, "block call process", r#"{"last_exit":null}"#);
        fake_rex::answers(
            &fake,
            "block call program_resume_records",
            r#"{"records":[]}"#,
        );
        // The orchestrator is idle when the prompt is sent, and working once
        // it has taken it.
        fake_rex::answers_in_turn(&fake, "block call program_status", &[REX_IDLE, REX_WORKING]);
        fake_rex::answers(&fake, "block call program_status", REX_WORKING);

        let program = fake.join("rex").display().to_string();
        let mut window = app().with_mux(muxes(
            || (true, false),
            move |name| match name {
                "rex" => Arc::new(Rex::scripted("block:1", &program)) as Arc<dyn Mux>,
                other => panic!("the rule chose {other}, not rex"),
            },
        ));
        window.root = Some(PathBuf::from("/work/project"));
        window.hugo_on_path = || Ok(());
        window.talita_on_path = || Ok(());
        window.present = Some(all_present);

        render_app(&mut window, 100, 40, &RuntimeRead::Record(runtime()));
        window.on_key(press(KeyCode::Char('s')));
        wait_for_start(&mut window);
        assert_eq!(
            window.note,
            Some(Note::Done(
                "orchestrator started in tab window:3".to_string()
            )),
            "{:?}",
            window.note
        );
        let calls = fake_rex::calls(&fake);
        let opened = calls
            .iter()
            .find(|call| call.starts_with("window new orchestrator"))
            .unwrap_or_else(|| panic!("rex opened no window: {calls:?}"));
        assert!(opened.contains("--env HUGO_MUX=rex"), "{opened}");
    }

    #[test]
    fn s_with_both_muxes_under_auto_names_the_setting() {
        // Both muxes host hugo and the session's kind is auto: the rule cannot
        // pick, so `s` starts nothing, and the notice is the choice's own
        // refusal, naming the setting to set.
        let mut window = app().with_mux(muxes(
            || (true, true),
            |name| panic!("no mux is chosen under auto: {name}"),
        ));
        window.root = Some(PathBuf::from("/work/project"));
        window.hugo_on_path = || Ok(());
        window.talita_on_path = || Ok(());
        render_app(&mut window, 100, 40, &RuntimeRead::Record(runtime()));
        window.on_key(press(KeyCode::Char('s')));
        assert!(!window.start_pending());
        assert_eq!(
            window.note,
            Some(Note::Notice(Unchosen::Both.says())),
            "{:?}",
            window.note
        );
        let Some(Note::Notice(text)) = &window.note else {
            panic!("a notice: {:?}", window.note);
        };
        assert!(text.contains("[mux] kind"), "{text}");
    }

    #[test]
    fn enter_on_the_mux_row_opens_the_three_kinds_and_a_pick_is_the_sessions() {
        // The mux row is the last row the cursor moves over. Its choice lists
        // the kinds a configuration may name, the kind in force under the
        // cursor, and a pick is the session's: the file is not written.
        let mut app = app();
        app.agents_drawn = true;
        app.mux_drawn = true;
        let row = sidebar::mux_cursor(app.session().expect("a configuration"));
        app.cursor = row;
        app.on_key(press(KeyCode::Enter));
        let choice = app.choice.as_ref().expect("enter opened no choice");
        assert_eq!(choice.title, "mux");
        assert_eq!(
            choice
                .entries
                .iter()
                .map(|entry| entry.text.as_str())
                .collect::<Vec<_>>(),
            ["auto", "herdr", "rex"]
        );
        assert_eq!(choice.cursor, 0, "the kind in force is under the cursor");
        app.on_key(press(KeyCode::Down));
        app.on_key(press(KeyCode::Down));
        app.on_key(press(KeyCode::Enter));
        assert!(app.choice.is_none(), "the pick left its choice open");
        assert_eq!(app.session().expect("the session").mux.kind, MuxKind::Rex);
        // The row the cursor is on is drawn with the kind picked, and the
        // group says the session changed it.
        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Absent);
        let text = text_of(&rows);
        assert!(text.contains("MUX"), "{text}");
        assert!(text.contains("mux     rex"), "{text}");
        assert!(
            text.lines()
                .any(|line| line.contains("MUX") && line.contains("session")),
            "the group is not tagged: {text}"
        );
    }

    fn hugo_not_on_path() -> Result<(), String> {
        Err(format!("{}: add /opt/bin to PATH", on_path::MISSING))
    }

    fn talita_not_on_path() -> Result<(), String> {
        Err(on_path::TALITA_MISSING.to_string())
    }

    #[test]
    fn s_refuses_when_hugo_is_not_on_path_and_starts_nothing() {
        // The agents run `hugo --native-id`: with no hugo on PATH the
        // orchestrator could not take its native id, so the key names the
        // folder and stops.
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.hugo_on_path = hugo_not_on_path;
        let runtime = RuntimeRead::Record(runtime());
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(!rows.last().expect("a footer row").contains("start"));
        window.on_key(press(KeyCode::Char('s')));
        assert!(!window.start_pending());
        assert_eq!(
            window.note,
            Some(Note::Failed(format!(
                "{START_FAILED}: {}: add /opt/bin to PATH",
                on_path::MISSING
            )))
        );
        assert!(fake.tabs().is_empty(), "a tab was opened");
    }

    #[test]
    fn s_refuses_when_talita_is_not_on_path_and_starts_nothing() {
        // The agents run `talita --skill <role>`: with no talita on PATH the
        // orchestrator's first command fails, so the key names it and stops.
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.talita_on_path = talita_not_on_path;
        let runtime = RuntimeRead::Record(runtime());
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(!rows.last().expect("a footer row").contains("start"));
        window.on_key(press(KeyCode::Char('s')));
        assert!(!window.start_pending());
        assert_eq!(
            window.note,
            Some(Note::Failed(format!(
                "{START_FAILED}: {}",
                on_path::TALITA_MISSING
            )))
        );
        assert!(fake.tabs().is_empty(), "a tab was opened");
    }

    #[test]
    fn s_refuses_when_another_hugo_comes_first_on_path() {
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.hugo_on_path = || Err(format!("{}: put /opt/bin ahead of it", on_path::SHADOWED));
        let runtime = RuntimeRead::Record(runtime());
        let _ = render_app(&mut window, 100, 40, &runtime);
        window.on_key(press(KeyCode::Char('s')));
        assert!(!window.start_pending());
        let Some(Note::Failed(text)) = &window.note else {
            panic!("a failed start: {:?}", window.note);
        };
        assert!(text.contains(on_path::SHADOWED), "{text}");
        assert!(fake.tabs().is_empty(), "a tab was opened");
    }

    #[test]
    fn s_outside_both_muxes_says_why_and_starts_nothing() {
        // Outside both muxes no mux hosts hugo: the key is a notice that names
        // both, and the footer does not name a key that cannot act.
        let mut window = app();
        window.root = Some(PathBuf::from("/work/project"));
        let runtime = RuntimeRead::Record(runtime());
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(!rows.last().expect("a footer row").contains("start"));
        window.on_key(press(KeyCode::Char('s')));
        assert!(!window.start_pending());
        assert_eq!(window.note, Some(Note::Notice(START_NEEDS_MUX.to_string())));
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(
            text_of(&rows).contains(START_NEEDS_MUX),
            "{}",
            text_of(&rows)
        );
        // The help lists the key all the same: it is the window's key.
        let help: String = window
            .help_lines(60)
            .into_iter()
            .map(|(_, line)| {
                line.spans
                    .iter()
                    .map(|span| span.content.to_string())
                    .collect::<String>()
            })
            .collect();
        assert!(help.contains("start the orchestrator"), "{help}");
    }

    #[test]
    fn s_with_an_empty_queue_starts_nothing() {
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        let mut record = runtime();
        record.queue.clear();
        let runtime = RuntimeRead::Record(record);
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(!rows.last().expect("a footer row").contains("start"));
        window.on_key(press(KeyCode::Char('s')));
        assert!(!window.start_pending());
        assert_eq!(window.note, Some(Note::Notice(QUEUE_EMPTY.to_string())));
        assert!(fake.tabs().is_empty(), "a tab was opened");
    }

    #[test]
    fn s_starts_the_orchestrator_over_the_queue_and_names_the_tab() {
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        let runtime = RuntimeRead::Record(runtime());
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(rows.last().expect("a footer row").contains("start"));
        window.on_key(press(KeyCode::Char('s')));
        assert!(window.start_pending());
        assert_eq!(window.note, Some(Note::Notice(STARTING.to_string())));
        // While the start runs the key starts nothing more, and the footer
        // stops naming it. The key still says the start is running.
        window.note = None;
        window.on_key(press(KeyCode::Char('s')));
        assert_eq!(window.note, Some(Note::Notice(STARTING.to_string())));
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(!rows.last().expect("a footer row").contains("start"));
        wait_for_start(&mut window);
        assert_eq!(
            window.note,
            Some(Note::Done("orchestrator started in tab w1:t3".to_string()))
        );
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(
            text_of(&rows).contains("orchestrator started in tab w1:t3"),
            "{}",
            text_of(&rows)
        );
        let starts = fake.starts();
        let tabs = fake.tabs();
        let prompts = fake.prompts();
        assert_eq!(
            starts.len(),
            1,
            "a second key started a second orchestrator"
        );
        assert_eq!(starts[0].name, "orchestrator");
        assert_eq!(starts[0].kind, "claude");
        let args = &starts[0].args;
        assert_eq!(
            args[..6],
            [
                "--model",
                "claude-opus-5-5",
                "--effort",
                "medium",
                "--permission-mode",
                "auto",
            ]
        );
        // The harness's own session id, minted before the tab opens (ADR 0021).
        assert_eq!(args[6], "--session-id");
        assert!(is_uuid_v4(&args[7]), "{}", args[7]);
        // The environment the start carries is the session's crew, the
        // orchestrator's talita identity, the mux hugo chose (ADR 0027) and
        // hugo's PATH (C-F11), and nothing else.
        assert_eq!(tabs.len(), 1, "{tabs:?}");
        assert_eq!(tabs[0].label, "orchestrator");
        assert!(
            tabs[0].env.iter().all(|(key, _)| key == config::CREW_ENV
                || key == crate::mux::ENV_MUX
                || key == launch::ENV_PATH
                || key.starts_with("TALITA_")),
            "{:?}",
            tabs[0].env
        );
        assert!(
            tabs[0].env.iter().any(|(key, _)| key == "HUGO_CREW"),
            "{:?}",
            tabs[0].env
        );
        assert_eq!(tabs[0].cwd, PathBuf::from("/work/project"));
        assert_eq!(prompts.len(), 1, "{prompts:?}");
        assert!(
            prompts[0].text.contains("Work, in order: TSK29."),
            "{}",
            prompts[0].text
        );
    }

    #[test]
    fn before_a_run_talitas_queue_is_picked_and_started_as_a_record_is() {
        // No run is open: the queue is talita's approved, claimable tasks,
        // marked and started with the same keys.
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        let queue = ["TSK01", "TSK04", "TSK10"]
            .iter()
            .map(|id| queue_item(id, Status::Approved))
            .collect();
        let runtime = RuntimeRead::Record(crate::tasks::queue_record(queue));
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        let footer = rows.last().expect("a footer");
        assert!(footer.contains("tab queue"), "{footer}");
        assert!(footer.contains("s start"), "{footer}");
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Char(' ')));
        window.on_key(press(KeyCode::Char('s')));
        wait_for_start(&mut window);
        let prompts = fake.prompts();
        assert!(
            prompts[0].text.contains("Work, in order: TSK04."),
            "{}",
            prompts[0].text
        );
    }

    #[test]
    fn a_talita_that_cannot_list_leaves_s_off() {
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        let runtime = RuntimeRead::Talita(ReadError {
            file: crate::tasks::LIST_CALL.to_string(),
            error: "talita is not on PATH".to_string(),
        });
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        let text = text_of(&rows);
        assert!(text.contains(FLOW_NO_QUEUE), "{text}");
        assert!(
            text.contains("talita task list: talita is not on PATH"),
            "{text}"
        );
        assert!(!rows.last().expect("a footer").contains("start"), "{text}");
        window.on_key(press(KeyCode::Char('s')));
        assert!(!window.start_pending());
    }

    #[test]
    fn the_footer_names_start_only_when_the_configuration_can_be_read() {
        // A task waits and herdr hosts hugo, but the configuration cannot be
        // read: `s` would fail, so the footer names no start.
        let fake = Arc::new(FakeMux::default());
        let runtime = RuntimeRead::Record(runtime());
        let mut readable = in_herdr(&fake);
        readable.queued = vec!["TSK29".to_string()];
        let (rows, _) = render_app(&mut readable, 100, 40, &runtime);
        assert!(rows.last().expect("a footer row").contains("start"));
        let error = ReadError {
            file: CONFIG_FILE.to_string(),
            error: Config::from_toml("round_limit = \n")
                .expect_err("a broken configuration")
                .to_string(),
        };
        let mut unreadable = App::new(
            theme(),
            IconSet::Nerd,
            ConfigRead::of(ConfigState::Unreadable(error)),
            None,
        )
        .with_mux(muxes(|| (false, true), fake_herdr(&fake)));
        unreadable.root = Some(PathBuf::from("/work/project"));
        unreadable.hugo_on_path = || Ok(());
        unreadable.talita_on_path = || Ok(());
        unreadable.queued = vec!["TSK29".to_string()];
        let (rows, _) = render_app(&mut unreadable, 100, 40, &runtime);
        assert!(!rows.last().expect("a footer row").contains("start"));
    }

    #[test]
    fn a_start_that_fails_is_named_on_the_failure_slot() {
        let fake = Arc::new(FakeMux {
            error: Some("herdr agent start: no pane".to_string()),
            ..Default::default()
        });
        let mut window = in_herdr(&fake);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.on_key(press(KeyCode::Char('s')));
        wait_for_start(&mut window);
        let (rows, paint) = render_app(&mut window, 100, 40, &runtime);
        let text = text_of(&rows);
        assert!(
            text.contains("the orchestrator did not start: herdr agent start: no pane"),
            "{text}"
        );
        assert!(text.contains("tab w1:t3 is open"), "{text}");
        assert_eq!(
            colour_of(&rows, &paint, "did not start"),
            theme().semantic.error.fg.expect("the error colour")
        );
    }

    #[test]
    fn failed_start_shows_the_reason_first() {
        // The orchestrator started but the prompt was not taken, and the mux
        // names it: the note says why first, then the tab, and the prompt to
        // send by hand is on screen whole — not cut at the window's edge.
        let fake = Arc::new(FakeMux {
            prompt_error: Some("the orchestrator is working".to_string()),
            busy: true,
            state: Some(crate::mux::AgentState::Idle),
            named_after_start: true,
            ..Default::default()
        });
        let mut window = in_herdr(&fake);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.on_key(press(KeyCode::Char('s')));
        wait_for_start(&mut window);
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        let first = row_of(&rows, START_FAILED);
        let note = rows[first..]
            .iter()
            .map(|row| row.trim())
            .collect::<Vec<_>>()
            .join(" ");
        let reason = note.find("is working").unwrap_or_else(|| panic!("{note}"));
        let tab = note
            .find("tab w1:t3 is open")
            .unwrap_or_else(|| panic!("{note}"));
        assert!(reason < tab, "the reason does not lead: {note}");
        let sent = fake.prompts()[0].text.clone();
        let by_hand = fake.prompt_by_hand(launch::ORCHESTRATOR, &sent);
        assert!(note.contains(&by_hand), "the prompt is not whole: {note}");
    }

    #[test]
    fn a_start_that_fails_with_a_large_reason_is_bounded() {
        // The mux fails with a command's whole log on stderr: the note names
        // its first line, cut short as a failed read's reason is, so it stays a
        // few hundred characters and a few rows at 40 columns — and the prompt
        // to send by hand is still whole on screen.
        let log = "x".repeat(200_000);
        let fake = Arc::new(FakeMux {
            error: Some(format!("the agent could not start\n{log}")),
            named_after_start: true,
            ..Default::default()
        });
        let mut window = in_herdr(&fake);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 40, 40, &runtime);
        window.on_key(press(KeyCode::Char('s')));
        wait_for_start(&mut window);
        let Some(Note::Failed(note)) = &window.note else {
            panic!("the start did not fail: {:?}", window.note);
        };
        assert!(note.contains("the agent could not start"), "{note}");
        assert!(!note.contains("xxxx"), "the note carried the log");
        assert!(
            note.chars().count() < 800,
            "the note took {} characters",
            note.chars().count()
        );
        let rows = window.note_lines(40);
        assert!(rows.len() < 25, "the note took {} rows", rows.len());
        let text = launch::prompt(&window.launch_request().expect("the request"));
        let by_hand = fake.prompt_by_hand(launch::ORCHESTRATOR, &text);
        assert!(note.contains(&by_hand), "the prompt is not whole: {note}");
    }

    #[test]
    fn missing_harness_is_a_gap() {
        // The crew names opencode, and this machine has no such harness: `s`
        // must refuse before anything is claimed or started.
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.present = Some(|harness| harness.name != "opencode");
        let mut config = Config::default();
        config.agents[1].harness = "opencode".to_string();
        config.agents[1].model = "opencode-go/glm-5.3".to_string();
        window.config = ConfigRead::of(ConfigState::Config(config.clone()));
        window.session = Some(config);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.on_key(press(KeyCode::Char('s')));
        assert!(!window.start_pending(), "s started with no harness");
        assert_eq!(
            window.note,
            Some(Note::Failed(format!(
                "{START_FAILED}: builder's harness is not installed"
            )))
        );
        assert!(fake.tabs().is_empty(), "a tab was opened");
    }

    #[test]
    fn no_level_model_is_not_a_gap() {
        // opencode's list names a model that takes no level. Until its
        // catalogue is read the model is a false effort gap; the crew's read,
        // beside the window, makes it none and `s` starts.
        let (_scratch, tool) = crate::catalog::scratch_tool(
            "no-level",
            "#!/bin/sh\n\
             case \"$1\" in\n\
             models) echo opencode-go/kimi-k3 ;;\n\
             *) echo '{\"data\":[{\"providerID\":\"opencode-go\",\"id\":\"kimi-k3\",\"variants\":[]}]}' ;;\n\
             esac\n",
        );
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.catalog_tool = Some(tool);
        let mut config = Config::default();
        config.agents[1].harness = "opencode".to_string();
        config.agents[1].model = "opencode-go/kimi-k3".to_string();
        config.agents[1].effort = None;
        window.config = ConfigRead::of(ConfigState::Config(config.clone()));
        window.session = Some(config);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.on_key(press(KeyCode::Char('s')));
        assert_eq!(
            window.note,
            Some(Note::Failed(format!(
                "{START_FAILED}: builder has no effort"
            )))
        );
        // The crew's catalogues are read beside the window, at launch and on
        // `r`; the model then reads as one that takes no level.
        window.read_levels();
        assert!(
            window.levels_pending(),
            "the crew's catalogues were not read"
        );
        wait_for_levels(&mut window);
        window.on_key(press(KeyCode::Char('s')));
        assert!(
            window.start_pending(),
            "s refused a model that takes no level"
        );
        wait_for_start(&mut window);
        assert_eq!(
            window.note,
            Some(Note::Done("orchestrator started in tab w1:t3".to_string()))
        );
    }

    #[test]
    fn s_refuses_while_the_crews_catalogs_are_read() {
        // `s` inside the read's window must not decide on levels hugo does
        // not have: `max` is not a level glm-5.3 takes, and the same crew is
        // refused once the read lands. Before the read is answered there is
        // nothing to check against, so `s` says so and starts nothing.
        let (_scratch, tool) = crate::catalog::scratch_tool(
            "levels-pending",
            "#!/bin/sh\n\
             dir=$(dirname \"$0\")\n\
             while [ ! -e \"$dir/release\" ]; do sleep 0.01; done\n\
             case \"$1\" in\n\
             models) echo opencode-go/glm-5.3 ;;\n\
             *) echo '{\"data\":[{\"providerID\":\"opencode-go\",\"id\":\"glm-5.3\",\"variants\":[\"low\",\"high\"]}]}' ;;\n\
             esac\n",
        );
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.catalog_tool = Some(tool.clone());
        let mut config = Config::default();
        config.agents[1].harness = "opencode".to_string();
        config.agents[1].model = "opencode-go/glm-5.3".to_string();
        config.agents[1].effort = Some("max".to_string());
        window.config = ConfigRead::of(ConfigState::Config(config.clone()));
        window.session = Some(config);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.read_levels();
        assert!(window.levels_pending(), "the crew's catalogs were not read");
        window.on_key(press(KeyCode::Char('s')));
        assert!(
            !window.start_pending(),
            "s started on levels it does not have"
        );
        assert_eq!(window.note, Some(Note::Notice(LEVELS_READING.to_string())));
        assert!(fake.tabs().is_empty(), "a tab was opened during the read");
        // The read lands: `max` is an effort the model does not take.
        release(&tool);
        wait_for_levels(&mut window);
        window.on_key(press(KeyCode::Char('s')));
        assert!(!window.start_pending(), "s started on a wrong effort");
        assert_eq!(
            window.note,
            Some(Note::Failed(format!(
                "{START_FAILED}: builder has an effort its model does not take"
            )))
        );
    }

    #[test]
    fn an_opencode_effort_its_model_does_not_take_is_flagged_before_the_start() {
        let (_scratch, tool) = crate::catalog::scratch_tool(
            "opencode-levels-flag",
            "#!/bin/sh\n\
             case \"$1\" in\n\
             models) echo opencode-go/deepseek-v4.1-flash ;;\n\
             api)\n\
             case \"$*\" in\n\
             *\"types=chat\"*) echo '{\"data\":[{\"providerID\":\"opencode-go\",\"id\":\"deepseek-v4.1-flash\",\"variants\":[{\"id\":\"low\"},{\"id\":\"high\"},{\"id\":\"max\"}]}]}' ;;\n\
             *) echo '{\"data\":[]}' ;;\n\
             esac\n\
             ;;\n\
             esac\n",
        );
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.catalog_tool = Some(tool);
        let mut config = Config::default();
        config.agents[1].harness = "opencode".to_string();
        config.agents[1].model = "opencode-go/deepseek-v4.1-flash".to_string();
        config.agents[1].effort = Some("medium".to_string());
        window.config = ConfigRead::of(ConfigState::Config(config.clone()));
        window.session = Some(config);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.read_levels();
        wait_for_levels(&mut window);
        assert_eq!(
            window.gaps(),
            ["builder has an effort its model does not take"]
        );
        window.on_key(press(KeyCode::Char('s')));
        assert!(
            !window.start_pending(),
            "s started on an effort the model does not take"
        );
        assert_eq!(
            window.note,
            Some(Note::Failed(format!(
                "{START_FAILED}: builder has an effort its model does not take"
            )))
        );
    }

    #[test]
    fn an_opencode_model_whose_levels_are_unknown_says_so_only_after_the_read_answers() {
        // While the read is in flight the levels are not known to be unknown:
        // the line waits for the answer, and shows once the catalogue could
        // not answer (here an empty answer, which leaves the levels unknown).
        let (_scratch, tool) = crate::catalog::scratch_tool(
            "opencode-levels-reading",
            "#!/bin/sh\n\
             dir=$(dirname \"$0\")\n\
             while [ ! -e \"$dir/release\" ]; do sleep 0.01; done\n\
             case \"$1\" in\n\
             models) echo opencode-go/deepseek-v4.1-flash ;;\n\
             api) printf '%s' '{\"data\":[]}' ;;\n\
             esac\n",
        );
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.catalog_tool = Some(tool.clone());
        let mut config = Config::default();
        config.agents[1].harness = "opencode".to_string();
        config.agents[1].model = "opencode-go/deepseek-v4.1-flash".to_string();
        config.agents[1].effort = Some("medium".to_string());
        window.config = ConfigRead::of(ConfigState::Config(config.clone()));
        window.session = Some(config);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.read_levels();
        assert!(window.levels_pending(), "the crew's catalogs were not read");
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        let text = text_of(&rows);
        assert!(
            !text.contains("builder: model levels unknown"),
            "the line was drawn while the read was in flight: {text}"
        );
        release(&tool);
        wait_for_levels(&mut window);
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        let text = text_of(&rows);
        assert!(text.contains("builder: model levels unknown"), "{text}");
    }

    #[test]
    fn an_opencode_model_whose_levels_are_unknown_says_so_in_the_sidebar() {
        let (_scratch, tool) = crate::catalog::scratch_tool(
            "opencode-levels-unknown",
            "#!/bin/sh\n\
             case \"$1\" in\n\
             models) echo opencode-go/deepseek-v4.1-flash ;;\n\
             api) printf '%s' '{\"data\":[]}' ;;\n\
             esac\n",
        );
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.catalog_tool = Some(tool);
        let mut config = Config::default();
        config.agents[1].harness = "opencode".to_string();
        config.agents[1].model = "opencode-go/deepseek-v4.1-flash".to_string();
        config.agents[1].effort = Some("medium".to_string());
        window.config = ConfigRead::of(ConfigState::Config(config.clone()));
        window.session = Some(config);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.read_levels();
        wait_for_levels(&mut window);
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        let text = text_of(&rows);
        assert!(text.contains("builder: model levels unknown"), "{text}");
    }

    #[test]
    fn a_failed_catalog_read_is_named_in_the_start_refusal() {
        // The read failed, so the levels are unknown. The refusal names the
        // reason rather than leaving the user with silence or a guess.
        let (_scratch, tool) = crate::catalog::scratch_tool(
            "levels-failed",
            "#!/bin/sh\necho 'the catalog is down' >&2\nexit 1\n",
        );
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.catalog_tool = Some(tool);
        let mut config = Config::default();
        config.agents[1].harness = "opencode".to_string();
        config.agents[1].model = "opencode-go/glm-5.3".to_string();
        config.agents[1].effort = Some("max".to_string());
        window.config = ConfigRead::of(ConfigState::Config(config.clone()));
        window.session = Some(config);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.read_levels();
        wait_for_levels(&mut window);
        window.on_key(press(KeyCode::Char('s')));
        let Some(Note::Failed(note)) = &window.note else {
            panic!("s did not refuse the failed read: {:?}", window.note);
        };
        assert!(
            note.contains("builder's harness catalog cannot be read"),
            "{note}"
        );
        assert!(note.contains("the catalog is down"), "{note}");
        assert!(
            !window.start_pending(),
            "s started with levels it does not have"
        );
        assert!(fake.tabs().is_empty(), "a tab was opened");
    }

    #[test]
    fn s_retries_a_failed_catalog_read_and_names_the_retry() {
        // The read fails once — the harness's tool was busy — and the user is
        // told so. `s` reads it again from where the user already is: no `r`,
        // which would drop the picks and marks of this session, and the
        // refusal still names the reason.
        let (_scratch, tool) = crate::catalog::scratch_tool(
            "levels-failed-then-fine",
            "#!/bin/sh\n\
             dir=$(dirname \"$0\")\n\
             if [ ! -e \"$dir/tried\" ]; then\n\
             : > \"$dir/tried\"\n\
             echo 'the catalog is down' >&2\n\
             exit 1\n\
             fi\n\
             while [ ! -e \"$dir/release\" ]; do sleep 0.01; done\n\
             case \"$1\" in\n\
             models) echo opencode-go/glm-5.3 ;;\n\
             *) echo '{\"data\":[{\"providerID\":\"opencode-go\",\"id\":\"glm-5.3\",\"variants\":[{\"id\":\"low\"},{\"id\":\"high\"}]}]}' ;;\n\
             esac\n",
        );
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.catalog_tool = Some(tool.clone());
        let mut config = Config::default();
        config.agents[1].harness = "opencode".to_string();
        config.agents[1].model = "opencode-go/glm-5.3".to_string();
        config.agents[1].effort = Some("high".to_string());
        window.config = ConfigRead::of(ConfigState::Config(config.clone()));
        window.session = Some(config);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.read_levels();
        wait_for_levels(&mut window);
        window.marked = vec!["TSK07".to_string()];
        window.on_key(press(KeyCode::Char('s')));
        let Some(Note::Failed(note)) = &window.note else {
            panic!("s did not refuse the failed read: {:?}", window.note);
        };
        assert!(
            note.contains("builder's harness catalog cannot be read"),
            "{note}"
        );
        assert!(note.contains("the catalog is down"), "{note}");
        assert!(note.contains(LEVELS_RETRYING), "{note}");
        assert!(!window.start_pending(), "s started on a read that failed");
        assert!(fake.tabs().is_empty(), "a tab was opened");
        assert!(
            window.levels_pending(),
            "s did not read the failed catalog again"
        );
        assert_eq!(window.marked, ["TSK07"], "the retry dropped the marks");
        // The harness answers this time: `s` starts.
        release(&tool);
        wait_for_levels(&mut window);
        window.on_key(press(KeyCode::Char('s')));
        assert!(
            window.start_pending(),
            "s did not start after the catalog answered: {:?} / {:?}",
            window.gaps(),
            window.note
        );
        wait_for_start(&mut window);
        assert!(
            matches!(window.note, Some(Note::Done(_))),
            "the start did not finish: {:?}",
            window.note
        );
    }

    #[test]
    fn footer_offers_retry_after_a_failed_catalogue_read() {
        // The read fails once: `s` reads it again, so the footer offers
        // `s retry` where `s` acts, not a `s start` it refuses. The read
        // answers: the footer offers `s start` again.
        let (_scratch, tool) = crate::catalog::scratch_tool(
            "footer-levels-failed-then-fine",
            "#!/bin/sh\n\
             dir=$(dirname \"$0\")\n\
             if [ ! -e \"$dir/tried\" ]; then\n\
             : > \"$dir/tried\"\n\
             echo 'the catalog is down' >&2\n\
             exit 1\n\
             fi\n\
             while [ ! -e \"$dir/release\" ]; do sleep 0.01; done\n\
             case \"$1\" in\n\
             models) echo opencode-go/glm-5.3 ;;\n\
             *) echo '{\"data\":[{\"providerID\":\"opencode-go\",\"id\":\"glm-5.3\",\"variants\":[{\"id\":\"low\"},{\"id\":\"high\"}]}]}' ;;\n\
             esac\n",
        );
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.catalog_tool = Some(tool.clone());
        let mut config = Config::default();
        config.agents[1].harness = "opencode".to_string();
        config.agents[1].model = "opencode-go/glm-5.3".to_string();
        config.agents[1].effort = Some("high".to_string());
        window.config = ConfigRead::of(ConfigState::Config(config.clone()));
        window.session = Some(config);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.read_levels();
        wait_for_levels(&mut window);
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        let footer = rows.last().expect("a footer");
        assert!(footer.contains("s retry"), "{footer}");
        assert!(!footer.contains("s start"), "{footer}");
        window.on_key(press(KeyCode::Char('s')));
        assert!(
            window.levels_pending(),
            "s did not read the failed catalog again"
        );
        release(&tool);
        wait_for_levels(&mut window);
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        let footer = rows.last().expect("a footer");
        assert!(footer.contains("s start"), "{footer}");
        assert!(!footer.contains("s retry"), "{footer}");
    }

    #[test]
    fn the_footers_label_for_s_agrees_with_what_s_does() {
        // The three states the window reaches: a start is possible, a failed
        // catalogue read is read again, and neither. In each the footer's label
        // for `s` says what `s` does: `start` starts, `retry` reads again and
        // starts nothing, and no label means `s` neither starts nor reads.
        fn footer_label(window: &mut App, runtime: &RuntimeRead) -> Option<&'static str> {
            let (rows, _) = render_app(window, 100, 40, runtime);
            let footer = rows.last().expect("a footer");
            match (footer.contains("s start"), footer.contains("s retry")) {
                (true, false) => Some("start"),
                (false, true) => Some("retry"),
                (false, false) => None,
                (true, true) => panic!("the footer names both: {footer}"),
            }
        }
        fn window_on(fake: &Arc<FakeMux>, tool: &std::path::Path) -> App {
            let mut window = in_herdr(fake);
            window.catalog_tool = Some(tool.to_path_buf());
            let mut config = Config::default();
            config.agents[1].harness = "opencode".to_string();
            config.agents[1].model = "opencode-go/glm-5.3".to_string();
            config.agents[1].effort = Some("high".to_string());
            window.config = ConfigRead::of(ConfigState::Config(config.clone()));
            window.session = Some(config);
            window
        }
        let answers = "#!/bin/sh\n\
             case \"$1\" in\n\
             models) echo opencode-go/glm-5.3 ;;\n\
             *) echo '{\"data\":[{\"providerID\":\"opencode-go\",\"id\":\"glm-5.3\",\"variants\":[{\"id\":\"low\"},{\"id\":\"high\"}]}]}' ;;\n\
             esac\n";
        let fake = Arc::new(FakeMux::default());
        let mut without_queue = runtime();
        without_queue.queue.clear();
        let runtime = RuntimeRead::Record(runtime());

        // Start possible: the footer says `start`, and `s` starts.
        let (_scratch, tool) = crate::catalog::scratch_tool("agrees-start", answers);
        let mut window = window_on(&fake, &tool);
        render_app(&mut window, 100, 40, &runtime);
        window.read_levels();
        wait_for_levels(&mut window);
        assert_eq!(footer_label(&mut window, &runtime), Some("start"));
        window.on_key(press(KeyCode::Char('s')));
        assert!(
            window.start_pending(),
            "s did not start where the footer says start"
        );
        wait_for_start(&mut window);

        // Retry possible: the footer says `retry`, and `s` reads again without
        // starting; the read that answers then leaves `start` in the footer.
        let (_scratch, tool) = crate::catalog::scratch_tool(
            "agrees-retry",
            "#!/bin/sh\n\
             dir=$(dirname \"$0\")\n\
             if [ ! -e \"$dir/tried\" ]; then\n\
             : > \"$dir/tried\"\n\
             echo 'the catalog is down' >&2\n\
             exit 1\n\
             fi\n\
             case \"$1\" in\n\
             models) echo opencode-go/glm-5.3 ;;\n\
             *) echo '{\"data\":[{\"providerID\":\"opencode-go\",\"id\":\"glm-5.3\",\"variants\":[{\"id\":\"low\"},{\"id\":\"high\"}]}]}' ;;\n\
             esac\n",
        );
        let mut window = window_on(&fake, &tool);
        render_app(&mut window, 100, 40, &runtime);
        window.read_levels();
        wait_for_levels(&mut window);
        assert_eq!(footer_label(&mut window, &runtime), Some("retry"));
        window.on_key(press(KeyCode::Char('s')));
        assert!(
            !window.start_pending(),
            "s started where the footer says retry"
        );
        assert!(
            window.levels_pending(),
            "s did not read the failed catalog again"
        );
        wait_for_levels(&mut window);
        assert_eq!(footer_label(&mut window, &runtime), Some("start"));

        // Neither: the queue is empty, so the footer names no key for `s`, and
        // `s` says why it cannot act without starting or reading anything.
        let (_scratch, tool) = crate::catalog::scratch_tool("agrees-neither", answers);
        let mut window = window_on(&fake, &tool);
        let empty = RuntimeRead::Record(without_queue);
        render_app(&mut window, 100, 40, &empty);
        window.read_levels();
        wait_for_levels(&mut window);
        assert_eq!(footer_label(&mut window, &empty), None);
        window.on_key(press(KeyCode::Char('s')));
        assert!(
            !window.start_pending(),
            "s started where the footer names no key"
        );
        assert!(
            !window.levels_pending(),
            "s read where the footer names no key"
        );
        assert!(
            matches!(window.note, Some(Note::Notice(_))),
            "s did not say why it cannot act: {:?}",
            window.note
        );
    }

    #[test]
    fn a_failed_reads_log_is_cut_short_in_the_gap_and_the_note() {
        // A tool that fails with a log on stderr: the gap and the note name
        // its first line, not the log, so no frame wraps it whole.
        let (_scratch, tool) = crate::catalog::scratch_tool(
            "levels-huge-failure",
            "#!/bin/sh\n\
             echo 'the catalog is down' >&2\n\
             head -c 200000 /dev/zero | tr '\\0' x >&2\n\
             exit 1\n",
        );
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.catalog_tool = Some(tool);
        let mut config = Config::default();
        config.agents[1].harness = "opencode".to_string();
        config.agents[1].model = "opencode-go/glm-5.3".to_string();
        config.agents[1].effort = Some("high".to_string());
        window.config = ConfigRead::of(ConfigState::Config(config.clone()));
        window.session = Some(config);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.read_levels();
        wait_for_levels(&mut window);
        let gaps = window.gaps().join(", ");
        assert!(gaps.contains("the catalog is down"), "{gaps}");
        assert!(!gaps.contains("xxxx"), "the gap carried the log: {gaps}");
        window.on_key(press(KeyCode::Char('s')));
        let Some(Note::Failed(note)) = &window.note else {
            panic!("s did not refuse the failed read: {:?}", window.note);
        };
        assert!(!note.contains("xxxx"), "the note carried the log: {note}");
        let rows = window.note_lines(40);
        assert!(rows.len() < 10, "the note took {} rows", rows.len());
    }

    #[test]
    fn quit_waits_for_a_pending_start() {
        // `q` during a start must not leave a named, unprompted orchestrator:
        // the window says it waits, and quits when the start answers.
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.on_key(press(KeyCode::Char('s')));
        assert!(window.start_pending(), "the start did not run");
        assert_eq!(
            window.on_key(press(KeyCode::Char('q'))),
            Action::Redraw,
            "q quit while the start was in flight"
        );
        assert_eq!(window.note, Some(Note::Notice(QUIT_WAITING.to_string())));
        assert!(
            !window.quit_due(),
            "the window quit before the start answered"
        );
        wait_for_start(&mut window);
        assert!(window.quit_due(), "the quit did not follow the start");
        assert_eq!(fake.starts().len(), 1, "a start was left behind");
        assert_eq!(fake.prompts().len(), 1, "a prompt was left behind");
        // With no start in flight, q is the window's at once.
        assert_eq!(window.on_key(press(KeyCode::Char('q'))), Action::Quit);
    }

    /// The mux of a start that names the orchestrator in its tab and does not
    /// take the prompt: the failure carries the reason, the tab and the prompt
    /// to send by hand.
    fn failed_start_mux() -> Arc<FakeMux> {
        Arc::new(FakeMux {
            prompt_error: Some("the orchestrator is working".to_string()),
            busy: true,
            state: Some(crate::mux::AgentState::Idle),
            named_after_start: true,
            ..Default::default()
        })
    }

    #[test]
    fn quit_waits_for_a_failed_start() {
        // `q` during a start that fails must not swallow the failure: the
        // window draws the note, with the prompt by hand, and the quit is the
        // user's own `q`, pressed once it is read.
        let fake = failed_start_mux();
        let mut window = in_herdr(&fake);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.on_key(press(KeyCode::Char('s')));
        assert!(window.start_pending(), "the start did not run");
        assert_eq!(
            window.on_key(press(KeyCode::Char('q'))),
            Action::Redraw,
            "q quit while the start was in flight"
        );
        wait_for_start(&mut window);
        assert!(
            !window.quit_due(),
            "the quit followed a failed start, before its note was read"
        );
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        let first = row_of(&rows, START_FAILED);
        let note = rows[first..]
            .iter()
            .map(|row| row.trim())
            .collect::<Vec<_>>()
            .join(" ");
        let sent = fake.prompts()[0].text.clone();
        let by_hand = fake.prompt_by_hand(launch::ORCHESTRATOR, &sent);
        assert!(note.contains(&by_hand), "the failure was not drawn: {note}");
        // The user's own q, after reading it, quits.
        assert_eq!(window.on_key(press(KeyCode::Char('q'))), Action::Quit);
    }

    #[test]
    fn a_long_note_keeps_its_rows_before_the_panes_least_height() {
        // The review's case: an 18-row note in a 24-row window. The note's
        // rows come before the body's least height, so the note is whole and
        // the panes take what is left.
        let screen = screen(Rect::new(0, 0, 100, 24), 18, 2);
        assert_eq!(
            screen.note.map(|area| area.height),
            Some(18),
            "the note was cut to fit the panes"
        );
        assert_eq!(screen.flow.height, 2, "the panes kept more than the rest");
    }

    #[test]
    fn a_short_window_keeps_the_notes_last_rows() {
        // A note longer than the window keeps its last rows, under a line that
        // says its start is cut: the prompt by hand, the note's tail, is never
        // lost silently.
        let fake = failed_start_mux();
        let mut window = in_herdr(&fake);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 40, 12, &runtime);
        window.on_key(press(KeyCode::Char('s')));
        wait_for_start(&mut window);
        let (rows, _) = render_app(&mut window, 40, 12, &runtime);
        let cut = row_of(&rows, NOTE_CUT);
        let screen = rows
            .iter()
            .map(|row| row.trim())
            .collect::<Vec<_>>()
            .join(" ");
        let sent = fake.prompts()[0].text.clone();
        let by_hand = fake.prompt_by_hand(launch::ORCHESTRATOR, &sent);
        let tail: String = by_hand
            .split_whitespace()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            screen.contains(&tail),
            "the prompt by hand is cut: {screen}\ntail: {tail}"
        );
        assert!(
            !screen.contains("is working"),
            "the note was not cut at all: {screen}"
        );
        assert!(cut > 0, "the cut line is not under the title");
    }

    #[test]
    fn start_tab_gets_hugos_path() {
        // The agents run `hugo --native-id` and `talita --skill <role>`: the
        // tab is opened with the PATH the window checks them on, and both
        // backends open it with the same environment.
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        let runtime = RuntimeRead::Record(runtime());
        render_app(&mut window, 100, 40, &runtime);
        window.on_key(press(KeyCode::Char('s')));
        wait_for_start(&mut window);
        let tabs = fake.tabs();
        assert_eq!(tabs.len(), 1, "{tabs:?}");
        let path = tabs[0]
            .env
            .iter()
            .find(|(key, _)| key == launch::ENV_PATH)
            .map(|(_, value)| value.clone());
        assert_eq!(
            path,
            std::env::var(launch::ENV_PATH).ok(),
            "the tab does not see hugo's PATH"
        );
    }

    #[test]
    fn an_orchestrator_herdr_already_names_is_a_notice_and_no_second_start() {
        let fake = Arc::new(FakeMux {
            named: true,
            ..Default::default()
        });
        let mut window = in_herdr(&fake);
        render_app(&mut window, 100, 40, &RuntimeRead::Record(runtime()));
        window.on_key(press(KeyCode::Char('s')));
        wait_for_start(&mut window);
        assert_eq!(
            window.note,
            Some(Note::Notice(format!("{ALREADY_RUNNING} fake")))
        );
        assert!(fake.tabs().is_empty(), "a tab was opened");
    }

    /// The runtime with three waiting tasks behind the one in flight and the
    /// one done, in queue order: the queue the picks are tested on.
    fn queued_runtime() -> Runtime {
        let mut runtime = runtime();
        runtime.queue = vec![
            queue_item("TSK22", Status::Done),
            queue_item("TSK29", Status::Approved),
            queue_item("TSK07", Status::Approved),
            queue_item("TSK08", Status::Approved),
        ];
        runtime
    }

    /// The window's text, as its rows read at a width and height.
    fn screen_of(window: &mut App, runtime: &Runtime) -> Vec<String> {
        render_app(window, 100, 40, &RuntimeRead::Record(runtime.clone())).0
    }

    #[test]
    fn a_queue_row_reads_its_title_beside_its_id() {
        let mut window = app();
        window.titles = HashMap::from([("TSK29".to_string(), "Show the title".to_string())]);
        let (rows, _) = render_app(&mut window, 120, 40, &RuntimeRead::Record(queued_runtime()));
        assert!(
            rows.iter()
                .any(|row| row.contains("TSK29  Show the title  queued")),
            "{}",
            rows.join("\n")
        );
        assert!(
            rows.iter().any(|row| row.contains("TSK07  queued")),
            "a task with no title keeps its id alone: {}",
            rows.join("\n")
        );
    }

    #[test]
    fn a_long_queue_title_ends_in_an_ellipsis_and_the_id_and_status_stay() {
        for width in [80, 120] {
            let mut window = app();
            let long = "a title that is far longer than any queue row has room for, so it is cut";
            window.titles = HashMap::from([("TSK29".to_string(), long.to_string())]);
            let (rows, _) = render_app(
                &mut window,
                width,
                40,
                &RuntimeRead::Record(queued_runtime()),
            );
            let row = rows
                .iter()
                .find(|row| row.contains("TSK29"))
                .expect("the TSK29 row");
            assert!(row.contains("…  queued"), "{width} columns: {row}");
            assert!(!row.contains("cut"), "{width} columns: {row}");
        }
    }

    #[test]
    fn a_queue_title_is_cut_to_the_room_the_row_leaves() {
        let mut window = app();
        window.titles = HashMap::from([("TSK29".to_string(), "Show the title".to_string())]);
        let text = |cells: Vec<(String, Style)>| -> String {
            cells.iter().map(|(text, _)| text.as_str()).collect()
        };
        let head = || {
            vec![
                ("  ".to_string(), Style::default()),
                ("TSK29".to_string(), Style::default()),
            ]
        };
        let tail = || {
            vec![
                ("  ".to_string(), Style::default()),
                ("queued".to_string(), Style::default()),
            ]
        };
        // Id and word take 13 columns; the gap before a title takes 2 more.
        let titled = |width| window.titled(head(), tail(), "TSK29", Style::default(), width);
        assert_eq!(text(titled(15)), "  TSK29  queued", "no room: no title");
        assert_eq!(text(titled(25)), "  TSK29  Show th…  queued");
        assert_eq!(
            text(window.titled(head(), tail(), "TSK29", Style::default(), 40)),
            "  TSK29  Show the title  queued"
        );
    }

    #[test]
    fn every_block_opens_with_a_dim_caption_that_says_what_it_counts() {
        let runtime = runtime();
        let (rows, paint) = render_runtime(100, 40, &runtime);
        for (title, caption) in [
            ("crew ─", CREW_CAPTION),
            ("queue ─", QUEUE_CAPTION),
            ("round ─", ROUND_CAPTION),
            ("budget ─", BUDGET_CAPTION),
            ("findings ─", FINDINGS_CAPTION),
        ] {
            let title_row = row_of(&rows, title);
            assert_eq!(
                row_of(&rows, caption),
                title_row + 1,
                "{caption} does not open its block: {}",
                rows.join("\n")
            );
            assert_eq!(
                colour_of(&rows, &paint, caption),
                theme().text.dim.fg.expect("the dim colour"),
                "{caption} is not dim"
            );
        }
    }

    #[test]
    fn the_round_is_a_timeline_of_the_task_in_flight() {
        let mut runtime = runtime();
        runtime.queue = vec![queue_item("TSK13", Status::CodeReview)];
        let done = Icon::StatusDone.glyph(IconSet::Nerd);
        let spinner = coding_crew_theme::chrome::spinner_frame(0);
        // At 100 columns the timeline's second round does not share the line
        // with the first: it leads the line under it.
        let (rows, _) = render_runtime(100, 40, &runtime);
        let first = row_of(&rows, "TSK13 · external");
        assert!(
            rows[first].contains(&format!("round 1 {done} build · {done} review 3 findings")),
            "{}",
            rows[first]
        );
        assert!(
            rows[first + 1].contains(&format!("› round 2 {done} build · {spinner} review")),
            "{}",
            rows[first + 1]
        );
        // At 40 columns each round has a line of its own, the head too.
        let (rows, _) = render_runtime(40, 40, &runtime);
        let head = row_of(&rows, "TSK13 · external");
        assert!(rows[head + 1].contains("round 1"), "{}", rows[head + 1]);
        assert!(rows[head + 2].contains("› round 2"), "{}", rows[head + 2]);
    }

    #[test]
    fn round_timeline_builds_until_code_review() {
        // The round in flight draws its build under way, with the spinner,
        // until its task reaches code-review: only then is the build done and
        // the turning thing the review. Every status the queue can hold for
        // the round's task is drawn: the task still to be built, the builder
        // executing the first build, a fix remediating an external round, and
        // the task in code-review, in needs-human and in done. The review is
        // under way or waiting once the build is done. A task the queue
        // holds no row for keeps the built glyph: there is no row to read
        // the build from.
        let done = Icon::StatusDone.glyph(IconSet::Nerd);
        let open = Icon::TaskOpen.glyph(IconSet::Nerd);
        let spinner = coding_crew_theme::chrome::spinner_frame(0);
        let states = [
            (
                "draft",
                vec![queue_item("TSK13", Status::Draft)],
                RoundKind::External,
                2,
                true,
                AgentState::Reviewing,
                format!("› round 2 {spinner} build · {open} review"),
            ),
            (
                "groomed",
                vec![queue_item("TSK13", Status::Groomed)],
                RoundKind::External,
                2,
                true,
                AgentState::Reviewing,
                format!("› round 2 {spinner} build · {open} review"),
            ),
            (
                "approved",
                vec![queue_item("TSK13", Status::Approved)],
                RoundKind::External,
                2,
                true,
                AgentState::Reviewing,
                format!("› round 2 {spinner} build · {open} review"),
            ),
            (
                "executing",
                vec![queue_item("TSK13", Status::Executing)],
                RoundKind::SelfReview,
                0,
                false,
                AgentState::Reviewing,
                format!("round 0 {spinner} build · {open} review"),
            ),
            (
                "remediating",
                vec![queue_item("TSK13", Status::Remediating)],
                RoundKind::External,
                2,
                true,
                AgentState::Reviewing,
                format!("› round 2 {spinner} build · {open} review"),
            ),
            (
                "code-review",
                vec![queue_item("TSK13", Status::CodeReview)],
                RoundKind::External,
                2,
                true,
                AgentState::Reviewing,
                format!("› round 2 {done} build · {spinner} review"),
            ),
            (
                "waiting",
                vec![queue_item("TSK13", Status::CodeReview)],
                RoundKind::External,
                2,
                true,
                AgentState::Idle,
                format!("› round 2 {done} build · {open} review"),
            ),
            (
                "needs-human",
                vec![queue_item("TSK13", Status::NeedsHuman)],
                RoundKind::External,
                2,
                true,
                AgentState::Idle,
                format!("› round 2 {done} build · {open} review"),
            ),
            (
                "done",
                vec![queue_item("TSK13", Status::Done)],
                RoundKind::External,
                2,
                true,
                AgentState::Idle,
                format!("› round 2 {done} build · {open} review"),
            ),
            (
                "no row",
                vec![queue_item("TSK29", Status::Approved)],
                RoundKind::External,
                2,
                true,
                AgentState::Reviewing,
                format!("› round 2 {done} build · {spinner} review"),
            ),
            (
                "no row, waiting",
                vec![queue_item("TSK29", Status::Approved)],
                RoundKind::External,
                2,
                true,
                AgentState::Idle,
                format!("› round 2 {done} build · {open} review"),
            ),
        ];
        for (name, queue, stage, number, earlier, reviewer, round_line) in states {
            let mut runtime = runtime();
            runtime.crew[2].state = reviewer;
            runtime.queue = queue;
            runtime.round = Some(RuntimeRound {
                task: "TSK13".to_string(),
                stage,
                number,
                earlier: if earlier {
                    vec![EarlierRound {
                        number: 1,
                        raised: 3,
                    }]
                } else {
                    Vec::new()
                },
            });
            let (rows, _) = render_runtime(100, 40, &runtime);
            assert!(
                rows.iter().any(|row| row.contains(&round_line)),
                "{name}: the round does not read {round_line:?}: {}",
                rows.join("\n")
            );
        }
    }

    /// A line's text, its spans together.
    fn line_text(line: &Line<'static>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    #[test]
    fn flow_strip_highlights_review_in_code_review() {
        // The task in flight is in review: the strip marks the review step
        // with the reviewer's icon and the spinner, and the rest of the flow
        // is drawn plain. The strip shows no round count: the queue's row
        // keeps it.
        let window = app();
        let mut runtime = runtime();
        runtime.queue = vec![queue_item("TSK13", Status::CodeReview)];
        let strip = line_text(&window.round_lines(&runtime, 64, 0)[0]);
        let spinner = coding_crew_theme::chrome::spinner_frame(0);
        let reviewer = Icon::RoleReviewer.glyph(IconSet::Nerd);
        assert!(
            strip.contains(&format!(
                "build → self-review → {spinner} {reviewer} review →"
            )),
            "{strip}"
        );
        assert!(strip.ends_with("remediate → re-review → done"), "{strip}");
        assert!(!strip.contains("round"), "{strip}");
    }

    #[test]
    fn flow_strip_highlights_build_while_executing() {
        // The task in flight is executing: the strip marks the build step
        // with the builder's icon and the spinner.
        let window = app();
        let mut runtime = runtime();
        runtime.queue = vec![queue_item("TSK13", Status::Executing)];
        let strip = line_text(&window.round_lines(&runtime, 64, 0)[0]);
        let spinner = coding_crew_theme::chrome::spinner_frame(0);
        let builder = Icon::RoleRunner.glyph(IconSet::Nerd);
        assert!(
            strip.contains(&format!("{spinner} {builder} build → self-review →")),
            "{strip}"
        );
    }

    #[test]
    fn flow_strip_unhighlighted_with_no_task() {
        // No task in flight: the flow is drawn as it is, with no icon and no
        // spinner.
        let window = app();
        let mut runtime = runtime();
        runtime.round = None;
        let strip = line_text(&window.round_lines(&runtime, 64, 0)[0]);
        assert_eq!(
            strip,
            "build → self-review → review → remediate → re-review → done"
        );
    }

    /// A configuration whose order names its steps otherwise: the same gates
    /// and the same roles under other names.
    fn named_order_config() -> ConfigRead {
        let config = Config {
            order: vec![
                OrderStep {
                    step: "implement".to_string(),
                    role: Role::Builder,
                    gates: vec![Gate {
                        from: Status::Approved,
                        to: Status::Executing,
                    }],
                },
                OrderStep {
                    step: "self-check".to_string(),
                    role: Role::Builder,
                    gates: vec![Gate {
                        from: Status::Executing,
                        to: Status::CodeReview,
                    }],
                },
                OrderStep {
                    step: "audit".to_string(),
                    role: Role::Reviewer,
                    gates: vec![
                        Gate {
                            from: Status::CodeReview,
                            to: Status::Done,
                        },
                        Gate {
                            from: Status::CodeReview,
                            to: Status::Remediating,
                        },
                        Gate {
                            from: Status::CodeReview,
                            to: Status::NeedsHuman,
                        },
                    ],
                },
                OrderStep {
                    step: "fix".to_string(),
                    role: Role::Builder,
                    gates: vec![Gate {
                        from: Status::Remediating,
                        to: Status::CodeReview,
                    }],
                },
                OrderStep {
                    step: "re-audit".to_string(),
                    role: Role::Reviewer,
                    gates: vec![Gate {
                        from: Status::CodeReview,
                        to: Status::Done,
                    }],
                },
            ],
            ..Config::default()
        };
        ConfigRead::of(ConfigState::Config(config))
    }

    #[test]
    fn flow_strip_marks_a_configured_order_by_its_gates() {
        // An order that names its steps otherwise is marked by its gates: the
        // step that reaches executing is the build, the one whose gates leave
        // code-review is the review, and the one that leaves remediating is
        // the fix.
        let window = App::new(theme(), IconSet::Nerd, named_order_config(), None);
        let spinner = coding_crew_theme::chrome::spinner_frame(0);
        let builder = Icon::RoleRunner.glyph(IconSet::Nerd);
        let reviewer = Icon::RoleReviewer.glyph(IconSet::Nerd);
        let states = [
            (
                Status::Executing,
                format!("{spinner} {builder} implement → self-check →"),
            ),
            (
                Status::CodeReview,
                format!("implement → self-check → {spinner} {reviewer} audit →"),
            ),
            (
                Status::Remediating,
                format!("audit → {spinner} {builder} fix → re-audit →"),
            ),
        ];
        for (status, marked) in states {
            let mut runtime = runtime();
            runtime.queue = vec![queue_item("TSK13", status)];
            let strip = line_text(&window.round_lines(&runtime, 64, 0)[0]);
            assert!(strip.contains(&marked), "{}: {strip}", status.as_str());
        }
    }

    /// A configuration whose order names two of its steps the same: the last
    /// step is named `review` as well as the fourth.
    fn twice_named_config() -> ConfigRead {
        let config = Config {
            order: vec![
                OrderStep {
                    step: "build".to_string(),
                    role: Role::Builder,
                    gates: vec![Gate {
                        from: Status::Approved,
                        to: Status::Executing,
                    }],
                },
                OrderStep {
                    step: "self-review".to_string(),
                    role: Role::Builder,
                    gates: vec![Gate {
                        from: Status::Executing,
                        to: Status::CodeReview,
                    }],
                },
                OrderStep {
                    step: "review".to_string(),
                    role: Role::Reviewer,
                    gates: vec![
                        Gate {
                            from: Status::CodeReview,
                            to: Status::Done,
                        },
                        Gate {
                            from: Status::CodeReview,
                            to: Status::Remediating,
                        },
                    ],
                },
                OrderStep {
                    step: "remediate".to_string(),
                    role: Role::Builder,
                    gates: vec![Gate {
                        from: Status::Remediating,
                        to: Status::CodeReview,
                    }],
                },
                OrderStep {
                    step: "review".to_string(),
                    role: Role::Reviewer,
                    gates: vec![Gate {
                        from: Status::CodeReview,
                        to: Status::Done,
                    }],
                },
            ],
            ..Config::default()
        };
        ConfigRead::of(ConfigState::Config(config))
    }

    #[test]
    fn flow_strip_marks_one_step_of_two_with_the_same_name() {
        // An order that names two of its steps the same marks one of them:
        // the step in flight is marked by its place in the order, not by its
        // name, and the strip keeps every step on the line.
        let window = App::new(theme(), IconSet::Nerd, twice_named_config(), None);
        let mut runtime = runtime();
        runtime.queue = vec![queue_item("TSK13", Status::CodeReview)];
        let strip = line_text(&window.round_lines(&runtime, 60, 0)[0]);
        let spinner = coding_crew_theme::chrome::spinner_frame(0);
        let reviewer = Icon::RoleReviewer.glyph(IconSet::Nerd);
        // One step is in flight: one spinner and one icon.
        assert_eq!(strip.matches(&spinner).count(), 1, "{strip}");
        assert_eq!(strip.matches(&reviewer).count(), 1, "{strip}");
        assert!(
            strip.contains(&format!("{spinner} {reviewer} review →")),
            "{strip}"
        );
        // Every step keeps its place on the line, and the line fits.
        assert_eq!(strip.matches('→').count(), 5, "{strip}");
        assert!(strip.ends_with("remediate → review → done"), "{strip}");
        assert!(text_width(&strip) <= 60, "{strip}");
    }

    /// A configuration whose order has a step before the loop that also
    /// reaches executing: the planner's gate `needs-human → executing`.
    fn groomed_before_loop_config() -> ConfigRead {
        let config = Config {
            order: vec![
                OrderStep {
                    step: "groom".to_string(),
                    role: Role::Planner,
                    gates: vec![
                        Gate {
                            from: Status::Groomed,
                            to: Status::Approved,
                        },
                        Gate {
                            from: Status::NeedsHuman,
                            to: Status::Executing,
                        },
                    ],
                },
                OrderStep {
                    step: "build".to_string(),
                    role: Role::Builder,
                    gates: vec![Gate {
                        from: Status::Approved,
                        to: Status::Executing,
                    }],
                },
                OrderStep {
                    step: "self-review".to_string(),
                    role: Role::Builder,
                    gates: vec![Gate {
                        from: Status::Executing,
                        to: Status::CodeReview,
                    }],
                },
                OrderStep {
                    step: "review".to_string(),
                    role: Role::Reviewer,
                    gates: vec![
                        Gate {
                            from: Status::CodeReview,
                            to: Status::Done,
                        },
                        Gate {
                            from: Status::CodeReview,
                            to: Status::Remediating,
                        },
                    ],
                },
                OrderStep {
                    step: "remediate".to_string(),
                    role: Role::Builder,
                    gates: vec![Gate {
                        from: Status::Remediating,
                        to: Status::CodeReview,
                    }],
                },
                OrderStep {
                    step: "re-review".to_string(),
                    role: Role::Reviewer,
                    gates: vec![Gate {
                        from: Status::CodeReview,
                        to: Status::Done,
                    }],
                },
            ],
            ..Config::default()
        };
        ConfigRead::of(ConfigState::Config(config))
    }

    #[test]
    fn flow_strip_marks_a_step_the_strip_draws() {
        // A step before the loop that reaches executing is not the step in
        // flight: the strip draws from the loop's first step on, and the step
        // it marks is one of those steps.
        let window = App::new(theme(), IconSet::Nerd, groomed_before_loop_config(), None);
        let mut runtime = runtime();
        runtime.queue = vec![queue_item("TSK13", Status::Executing)];
        let strip = line_text(&window.round_lines(&runtime, 72, 0)[0]);
        let spinner = coding_crew_theme::chrome::spinner_frame(0);
        let builder = Icon::RoleRunner.glyph(IconSet::Nerd);
        assert!(
            strip.contains(&format!("{spinner} {builder} build →")),
            "{strip}"
        );
        assert_eq!(strip.matches(&spinner).count(), 1, "{strip}");
        // The grooming is not drawn, and every step that is keeps its place.
        assert!(!strip.contains("groom"), "{strip}");
        assert_eq!(strip.matches('→').count(), 5, "{strip}");
        assert!(strip.ends_with("re-review → done"), "{strip}");
    }

    #[test]
    fn flow_strip_is_not_drawn_where_a_step_would_be_dropped() {
        // A pane too narrow to leave a column for every name draws no strip:
        // the round section opens with the timeline, and no step is dropped.
        let window = app();
        let mut runtime = runtime();
        runtime.queue = vec![queue_item("TSK13", Status::CodeReview)];
        let lines = window.round_lines(&runtime, 22, 0);
        let texts: Vec<String> = lines.iter().map(line_text).collect();
        assert!(!texts.iter().any(|text| text.contains('→')), "{texts:?}");
        // The round section is still there: the timeline's head opens it.
        assert!(texts[0].contains("TSK13"), "{texts:?}");
    }

    #[test]
    fn a_drawn_strip_keeps_every_step() {
        // A strip that is drawn keeps every step: six steps, five arrows, at
        // every width that draws one.
        let window = app();
        let mut runtime = runtime();
        runtime.queue = vec![queue_item("TSK13", Status::CodeReview)];
        for width in 1..=64 {
            for line in window.round_lines(&runtime, width, 0) {
                let text = line_text(&line);
                if text.contains('→') {
                    assert_eq!(text.matches('→').count(), 5, "{width}: {text}");
                    assert!(text_width(&text) <= width, "{width}: {text}");
                }
            }
        }
    }

    #[test]
    fn flow_strip_abbreviates_at_narrow_widths() {
        // The strip keeps every step on one line: the names are cut to the
        // columns the strip has, and the line never wraps.
        let window = app();
        let mut runtime = runtime();
        runtime.queue = vec![queue_item("TSK13", Status::CodeReview)];
        let width = 38;
        let lines = window.round_lines(&runtime, width, 0);
        let strip = line_text(&lines[0]);
        assert!(text_width(&strip) <= width, "{strip}");
        // Every step is still there: six steps, five arrows.
        assert_eq!(strip.matches('→').count(), 5, "{strip}");
        // The names are cut, and the flow does not wrap: the line under it
        // is the timeline's.
        assert!(!strip.contains("self-review"), "{strip}");
        assert!(strip.contains('…'), "{strip}");
        assert!(
            !line_text(&lines[1]).contains('→'),
            "{}",
            line_text(&lines[1])
        );
    }

    #[test]
    fn the_orchestrator_that_reviews_carries_the_review_spinner() {
        // In a crew with no reviewer row the orchestrator reviews: its
        // review is the round's review, so the spinner turns.
        let mut runtime = runtime();
        runtime.crew = vec![
            member(Role::Orchestrator, "m", None, None, AgentState::Reviewing),
            member(Role::Builder, "m", None, None, AgentState::Idle),
        ];
        runtime.queue = vec![queue_item("TSK13", Status::CodeReview)];
        let done = Icon::StatusDone.glyph(IconSet::Nerd);
        let spinner = coding_crew_theme::chrome::spinner_frame(0);
        let (rows, _) = render_runtime(100, 40, &runtime);
        let first = row_of(&rows, "TSK13 · external");
        assert!(
            rows[first + 1].contains(&format!("› round 2 {done} build · {spinner} review")),
            "{}",
            rows[first + 1]
        );
    }

    #[test]
    fn a_review_that_waits_is_drawn_open_and_a_first_round_has_no_arrow() {
        let mut runtime = runtime();
        runtime.crew[2].state = AgentState::Idle;
        runtime.queue = vec![queue_item("TSK13", Status::CodeReview)];
        if let Some(round) = runtime.round.as_mut() {
            round.earlier.clear();
        }
        let open = Icon::TaskOpen.glyph(IconSet::Nerd);
        let (rows, _) = render_runtime(100, 40, &runtime);
        let text = rows.join("\n");
        assert!(
            text.contains(&format!(
                "round 2 {}",
                Icon::StatusDone.glyph(IconSet::Nerd)
            )),
            "{text}"
        );
        assert!(text.contains(&format!("{open} review")), "{text}");
        assert!(
            !text.contains("›"),
            "a first round leads with the arrow: {text}"
        );
    }

    #[test]
    fn tab_moves_the_keys_to_the_queue_and_the_cursor_moves_over_the_waiting_tasks() {
        let mut window = app();
        let runtime = RuntimeRead::Record(queued_runtime());
        let rows = screen_of(&mut window, &queued_runtime());
        assert!(
            rows.iter().any(|row| row.contains("▌  harness")),
            "{rows:?}"
        );
        assert!(rows.last().expect("a footer").contains("tab queue"));
        window.on_key(press(KeyCode::Tab));
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        let text = text_of(&rows);
        // The sidebar's cursor is not drawn while the queue has the keys.
        assert!(!rows.iter().any(|row| row.contains("▌  harness")), "{text}");
        assert!(
            rows[row_of(&rows, "TSK29")].contains("▌[ ] TSK29"),
            "{text}"
        );
        let footer = rows.last().expect("a footer");
        for key in ["space mark", "a mark all", "tab configuration"] {
            assert!(footer.contains(key), "{footer}");
        }
        assert!(!footer.contains("reload"), "{footer}");
        assert!(!footer.contains("choose"), "{footer}");
        // The cursor stops at the last waiting task.
        for _ in 0..5 {
            window.on_key(press(KeyCode::Down));
        }
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(
            rows[row_of(&rows, "TSK08")].contains("▌[ ] TSK08"),
            "{}",
            text_of(&rows)
        );
        // The configuration's keys do nothing while the queue has the keys.
        window.on_key(press(KeyCode::Enter));
        assert!(window.choice.is_none());
        window.on_key(press(KeyCode::Char('c')));
        assert!(window.crew_cursor.is_none());
        // tab gives the keys back.
        window.on_key(press(KeyCode::Tab));
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(
            rows.iter().any(|row| row.contains("▌  harness")),
            "{}",
            text_of(&rows)
        );
    }

    #[test]
    fn space_marks_the_task_under_the_cursor_and_a_marks_or_unmarks_them_all() {
        let mut window = app();
        let runtime = RuntimeRead::Record(queued_runtime());
        screen_of(&mut window, &queued_runtime());
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Char(' ')));
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(
            rows[row_of(&rows, "TSK07")].contains("[x] TSK07"),
            "{}",
            text_of(&rows)
        );
        assert!(
            rows[row_of(&rows, "TSK29")].contains("[ ] TSK29"),
            "{}",
            text_of(&rows)
        );
        // space again unmarks it.
        window.on_key(press(KeyCode::Char(' ')));
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(
            rows[row_of(&rows, "TSK07")].contains("[ ] TSK07"),
            "{}",
            text_of(&rows)
        );
        // a marks every waiting task; a again unmarks them all.
        window.on_key(press(KeyCode::Char('a')));
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        for id in ["TSK29", "TSK07", "TSK08"] {
            assert!(
                rows[row_of(&rows, id)].contains(&format!("[x] {id}")),
                "{}",
                text_of(&rows)
            );
        }
        assert!(
            !text_of(&rows).contains("[x] TSK22"),
            "a done task is not markable"
        );
        window.on_key(press(KeyCode::Char('a')));
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(!text_of(&rows).contains("[x]"), "{}", text_of(&rows));
    }

    #[test]
    fn the_marks_are_the_session_s_and_a_reload_drops_them() {
        let mut window = app();
        screen_of(&mut window, &queued_runtime());
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Char(' ')));
        assert_eq!(window.marked, ["TSK29"]);
        // The configuration reloads with r, and the marks go with the session.
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Char('r')));
        assert!(window.marked.is_empty());
    }

    #[test]
    fn the_queue_footer_names_its_keys_and_the_configuration_names_the_queue_only_with_work() {
        let mut window = app();
        let mut empty = queued_runtime();
        empty.queue.clear();
        let rows = screen_of(&mut window, &empty);
        assert!(!rows.last().expect("a footer").contains("tab queue"));
        window.on_key(press(KeyCode::Tab));
        assert_eq!(
            window.focus,
            Focus::Configuration,
            "a queue with no task takes no focus"
        );

        let rows = screen_of(&mut window, &queued_runtime());
        assert!(rows.last().expect("a footer").contains("tab queue"));
    }

    #[test]
    fn the_queue_tally_counts_the_run_and_the_done_ones() {
        let mut window = app();
        let rows = screen_of(&mut window, &queued_runtime());
        let text = text_of(&rows);
        assert!(text.contains("1 of 4 done"), "{text}");
        // The done task stays a row, with its status.
        let done = rows[row_of(&rows, "TSK22")].clone();
        assert!(done.contains("done"), "{done}");
    }

    /// A window in herdr whose queue is the three waiting tasks of
    /// [`queued_runtime`], with the fake mux standing in for herdr.
    fn picking_window(fake: &Arc<FakeMux>) -> App {
        let mut window = in_herdr(fake);
        screen_of(&mut window, &queued_runtime());
        window
    }

    /// The tasks the fake mux was prompted with, once a start is done. The
    /// work travels in the prompt, as `launch::prompt` writes it: the ids in
    /// order, after `Work, in order: `.
    fn started_tasks(window: &mut App, fake: &FakeMux) -> Vec<String> {
        window.on_key(press(KeyCode::Char('s')));
        wait_for_start(window);
        let prompts = fake.prompts();
        assert_eq!(prompts.len(), 1, "one start was asked: {prompts:?}");
        let text = &prompts[0].text;
        let work = text
            .split_once("Work, in order: ")
            .and_then(|(_, rest)| rest.strip_suffix('.'))
            .unwrap_or_else(|| panic!("no work in the prompt: {text}"));
        work.split(", ").map(str::to_string).collect()
    }

    #[test]
    fn with_no_mark_s_starts_the_whole_queue_in_queue_order() {
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        assert_eq!(
            started_tasks(&mut window, &fake),
            ["TSK29", "TSK07", "TSK08"]
        );
    }

    /// [`queued_runtime`] before a run: no run is live.
    fn stopped_runtime() -> Runtime {
        let mut runtime = queued_runtime();
        runtime.stamp.runs = false;
        runtime
    }

    #[test]
    fn order_minus_on_b_hands_the_marked_c_then_b() {
        // ACCEPT-01: TSK29, TSK07, TSK08 queued; the last two marked; - on
        // TSK07 moves it under TSK08, and s hands TSK08 then TSK07.
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        screen_of(&mut window, &stopped_runtime());
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Char(' ')));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Char(' ')));
        window.on_key(press(KeyCode::Up));
        window.on_key(press(KeyCode::Char('-')));
        assert_eq!(window.queue_cursor, 2, "the cursor follows the task");
        // The rows draw the order, and it holds across frames.
        let rows = screen_of(&mut window, &stopped_runtime());
        assert!(row_of(&rows, "TSK08") < row_of(&rows, "TSK07"));
        assert_eq!(started_tasks(&mut window, &fake), ["TSK08", "TSK07"]);
    }

    #[test]
    fn the_first_move_swaps_the_drawn_rows_whatever_the_offer() {
        // The stack draws TSK29, TSK07, TSK08; talita offers the reverse.
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        window.offer = vec!["TSK08".into(), "TSK07".into(), "TSK29".into()];
        let rows = screen_of(&mut window, &stopped_runtime());
        // Before a move the rows already show the hand-over order.
        assert!(row_of(&rows, "TSK08") < row_of(&rows, "TSK07"));
        assert!(row_of(&rows, "TSK07") < row_of(&rows, "TSK29"));
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Char('+')));
        assert_eq!(window.queued, ["TSK08", "TSK07", "TSK29"]);
        window.on_key(press(KeyCode::Char('-')));
        assert_eq!(window.queued, ["TSK07", "TSK08", "TSK29"]);
        assert_eq!(window.queue_cursor, 1);
        assert_eq!(
            started_tasks(&mut window, &fake),
            ["TSK07", "TSK08", "TSK29"]
        );
    }

    #[test]
    fn the_first_move_keeps_a_stopped_stacks_in_flight_task_first() {
        // The stack lists the in-flight TSK50 last; talita offers it first.
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        window.offer = vec![
            "TSK50".into(),
            "TSK08".into(),
            "TSK07".into(),
            "TSK29".into(),
        ];
        let mut record = stopped_runtime();
        record.queue.push(queue_item("TSK50", Status::Remediating));
        screen_of(&mut window, &record);
        assert_eq!(window.queued, ["TSK50", "TSK08", "TSK07", "TSK29"]);
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Char('-')));
        screen_of(&mut window, &record);
        assert_eq!(
            started_tasks(&mut window, &fake),
            ["TSK50", "TSK07", "TSK08", "TSK29"]
        );
    }

    #[test]
    fn a_late_in_flight_task_goes_ahead_of_the_order_and_a_late_one_last() {
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        screen_of(&mut window, &stopped_runtime());
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Char('-')));
        let mut record = stopped_runtime();
        record.queue.push(queue_item("TSK50", Status::Remediating));
        record.queue.push(queue_item("TSK51", Status::Approved));
        screen_of(&mut window, &record);
        assert_eq!(window.queued, ["TSK50", "TSK29", "TSK08", "TSK07", "TSK51"]);
        assert_eq!(
            started_tasks(&mut window, &fake),
            ["TSK50", "TSK29", "TSK08", "TSK07", "TSK51"]
        );
    }

    #[test]
    fn a_dependency_added_after_the_order_still_runs_first() {
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        screen_of(&mut window, &stopped_runtime());
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Char('-')));
        assert_eq!(window.queued, ["TSK07", "TSK29", "TSK08"]);
        // talita records that TSK29 waits on TSK08.
        window.waits = HashMap::from([("TSK29".to_string(), vec!["TSK08".to_string()])]);
        screen_of(&mut window, &stopped_runtime());
        assert_eq!(
            started_tasks(&mut window, &fake),
            ["TSK07", "TSK08", "TSK29"]
        );
    }

    #[test]
    fn a_reload_drops_the_order() {
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        screen_of(&mut window, &stopped_runtime());
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Char('-')));
        assert_eq!(window.queued, ["TSK07", "TSK29", "TSK08"]);
        window.reload();
        screen_of(&mut window, &stopped_runtime());
        assert_eq!(window.queued, ["TSK29", "TSK07", "TSK08"]);
    }

    #[test]
    fn order_ends_do_not_move_and_a_whole_queue_follows_the_order() {
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        screen_of(&mut window, &stopped_runtime());
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Char('+')));
        assert_eq!(window.queued, ["TSK29", "TSK07", "TSK08"]);
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Char('-')));
        assert_eq!(window.queued, ["TSK29", "TSK07", "TSK08"]);
        window.on_key(press(KeyCode::Char('+')));
        assert_eq!(window.queued, ["TSK29", "TSK08", "TSK07"]);
        assert_eq!(
            started_tasks(&mut window, &fake),
            ["TSK29", "TSK08", "TSK07"]
        );
    }

    #[test]
    fn order_refuses_to_move_a_task_above_one_it_waits_on() {
        let fake = Arc::new(FakeMux::default());
        let mut window = waiting_window(&fake);
        window.runs = false;
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Char('+')));
        assert_eq!(window.queued, ["TSK20", "TSK21"]);
        assert!(matches!(&window.note, Some(Note::Notice(_))));
        // Nor the dependency below the task that waits on it.
        window.on_key(press(KeyCode::Up));
        window.on_key(press(KeyCode::Char('-')));
        assert_eq!(window.queued, ["TSK20", "TSK21"]);
    }

    #[test]
    fn a_live_run_draws_its_stack_after_an_order_was_set() {
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        screen_of(&mut window, &stopped_runtime());
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Char('-')));
        assert_eq!(window.queued, ["TSK07", "TSK29", "TSK08"]);
        // A live record, before the start's answer: the stack's order.
        let rows = screen_of(&mut window, &queued_runtime());
        assert!(row_of(&rows, "TSK29") < row_of(&rows, "TSK07"));
        assert_eq!(window.queued, ["TSK29", "TSK07", "TSK08"]);
        // A successful start clears the order.
        screen_of(&mut window, &stopped_runtime());
        assert_eq!(
            started_tasks(&mut window, &fake),
            ["TSK07", "TSK29", "TSK08"]
        );
        assert!(window.order.is_empty());
    }

    #[test]
    fn order_keys_are_named_only_before_a_run_with_two_queued() {
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        screen_of(&mut window, &stopped_runtime());
        window.on_key(press(KeyCode::Tab));
        let rows = screen_of(&mut window, &stopped_runtime());
        assert!(rows.last().expect("a footer").contains("+ - order"));
        // During a live run: not named, and the keys do nothing.
        let mut live = queued_runtime();
        live.stamp.runs = true;
        let rows = screen_of(&mut window, &live);
        assert!(!rows.last().expect("a footer").contains("order"));
        window.on_key(press(KeyCode::Char('-')));
        assert_eq!(window.queued, ["TSK29", "TSK07", "TSK08"]);
        // One queued task: nothing to order.
        let mut one = stopped_runtime();
        one.queue
            .retain(|item| item.id == "TSK29" || !is_pickable(&stopped_runtime(), item));
        let rows = screen_of(&mut window, &one);
        assert!(!rows.last().expect("a footer").contains("order"));
    }

    #[test]
    fn a_start_hands_the_resumable_in_flight_tasks_ahead_of_the_approved_ones() {
        // The queue hugo builds before a run puts the in-flight work first:
        // `s` hands it over in that same order.
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        let mut record = runtime();
        record.queue = vec![
            queue_item("TSK04", Status::Remediating),
            queue_item("TSK05", Status::CodeReview),
            queue_item("TSK07", Status::Approved),
        ];
        screen_of(&mut window, &record);
        assert_eq!(
            started_tasks(&mut window, &fake),
            ["TSK04", "TSK05", "TSK07"]
        );
    }

    /// A window over a queue before a run: TSK20, and TSK21 waiting on it.
    fn waiting_window(fake: &Arc<FakeMux>) -> App {
        let mut window = in_herdr(fake);
        window.waits = HashMap::from([("TSK21".to_string(), vec!["TSK20".to_string()])]);
        window.offer = vec!["TSK20".to_string(), "TSK21".to_string()];
        let mut record = runtime();
        record.queue = vec![
            queue_item("TSK20", Status::Approved),
            queue_item("TSK21", Status::Approved),
        ];
        let rows = screen_of(&mut window, &record);
        let text = rows.join("\n");
        assert!(
            rows.iter()
                .any(|row| row.contains("TSK21") && row.contains("waits on TSK20")),
            "{text}"
        );
        window
    }

    #[test]
    fn queue_a_waiting_task_is_markable_and_handed_over_after_its_dependency() {
        let fake = Arc::new(FakeMux::default());
        let mut window = waiting_window(&fake);
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Char(' ')));
        assert_eq!(window.marked, ["TSK21"]);
        window.on_key(press(KeyCode::Up));
        window.on_key(press(KeyCode::Char(' ')));
        assert_eq!(started_tasks(&mut window, &fake), ["TSK20", "TSK21"]);

        // Marked alone, its dependency is not handed over: `s` refuses and
        // launches nothing.
        let fake = Arc::new(FakeMux::default());
        let mut window = waiting_window(&fake);
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Char(' ')));
        assert_eq!(window.marked, ["TSK21"]);
        window.on_key(press(KeyCode::Char('s')));
        assert!(window.starting.is_none());
        assert!(fake.tabs().is_empty(), "a tab was opened");
        assert!(
            matches!(&window.note, Some(Note::Notice(text)) if text == "TSK21 waits on TSK20: mark it too"),
            "{:?}",
            window.note
        );
    }

    #[test]
    fn s_resumes_in_flight_work_whatever_its_dependencies_say() {
        let fake = Arc::new(FakeMux::default());
        let mut window = waiting_window(&fake);
        // TSK21 is in flight: its dependency TSK20 is reopened and not handed.
        window.in_flight = vec!["TSK21".to_string()];
        window.marked = vec!["TSK21".to_string()];
        assert_eq!(window.missing_dependency(), None);
        assert_eq!(started_tasks(&mut window, &fake), ["TSK21"]);
    }

    #[test]
    fn marks_drive_what_s_starts_and_keep_the_queue_order() {
        // One marked task: that one.
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Char(' ')));
        assert_eq!(started_tasks(&mut window, &fake), ["TSK07"]);

        // Marked out of order: started in queue order, not mark order.
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Char(' ')));
        window.on_key(press(KeyCode::Up));
        window.on_key(press(KeyCode::Up));
        window.on_key(press(KeyCode::Char(' ')));
        assert_eq!(started_tasks(&mut window, &fake), ["TSK29", "TSK08"]);

        // a marks them all, a again unmarks them: the whole queue again.
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Char('a')));
        window.on_key(press(KeyCode::Char('a')));
        assert_eq!(
            started_tasks(&mut window, &fake),
            ["TSK29", "TSK07", "TSK08"]
        );
    }

    #[test]
    fn a_blocked_agent_is_drawn_on_the_warning_slot_under_its_icon() {
        // The mock has no blocked agent; this fixture holds one, the builder.
        let mut record = runtime();
        record.crew[1].state = AgentState::Blocked;
        let (rows, paint) = render_runtime(100, 40, &record);
        let text = rows.join("\n");
        let glyph = Icon::Blocked.glyph(IconSet::Nerd);
        assert!(text.contains(&format!("{glyph} blocked")), "{text}");
        let builder = rows
            .iter()
            .find(|row| row.contains("deepseek"))
            .expect("the builder");
        assert!(!builder.contains("executing"), "{builder}");
        assert_eq!(
            colour_of(&rows, &paint, "blocked"),
            theme().semantic.warn.fg.expect("the warn colour")
        );
    }

    #[test]
    fn a_blocked_agent_is_drawn_under_the_unicode_icon_too() {
        let mut record = runtime();
        record.crew[1].state = AgentState::Blocked;
        let mut app = App::new(
            theme(),
            IconSet::Unicode,
            ConfigRead::of(ConfigState::Config(Config::default())),
            None,
        );
        let (rows, _) = render_app(&mut app, 100, 40, &RuntimeRead::Record(record));
        let text = rows.join("\n");
        assert!(text.contains("⊘ blocked"), "{text}");
    }

    #[test]
    fn a_waiting_task_the_record_does_not_call_claimable_is_drawn_and_not_picked() {
        // TSK07 waits on work not yet done: it is drawn, dim and unmarked, and
        // the cursor and the marks pass over it.
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        let mut record = runtime();
        record.queue = vec![
            QueueItem {
                extra: Default::default(),
                id: "TSK07".to_string(),
                status: Status::Approved,
                claimable: false,
                overlays: Default::default(),
            },
            queue_item("TSK29", Status::Approved),
        ];
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Record(record.clone()));
        let text = rows.join("\n");
        let row = rows
            .iter()
            .find(|row| row.contains("TSK07"))
            .expect("the row");
        assert!(row.contains("not claimable"), "{text}");
        assert!(!row.contains("[ ]") && !row.contains("[x]"), "{row}");
        window.on_key(press(KeyCode::Tab));
        // The queue's help says what `a` marks: the claimable tasks only.
        window.on_key(press(KeyCode::Char('?')));
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Record(record.clone()));
        let text = text_of(&rows);
        assert!(text.contains("mark every claimable task"), "{text}");
        assert!(!text.contains("every waiting task"), "{text}");
        window.on_key(press(KeyCode::Char('x')));
        assert!(!window.help, "a key left the help open");
        window.on_key(press(KeyCode::Char('a')));
        assert_eq!(started_tasks(&mut window, &fake), ["TSK29"]);
    }

    #[test]
    fn a_queue_with_no_claimable_task_starts_nothing_and_says_why() {
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        let mut record = runtime();
        record.queue = vec![QueueItem {
            extra: Default::default(),
            id: "TSK07".to_string(),
            status: Status::Approved,
            claimable: false,
            overlays: Default::default(),
        }];
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Record(record));
        // The queue shows the waiting task, but the keys cannot reach it.
        assert!(rows.iter().any(|row| row.contains("TSK07")), "{rows:#?}");
        assert!(!rows.last().expect("a footer row").contains("tab queue"));
        window.on_key(press(KeyCode::Char('s')));
        assert!(!window.start_pending());
        assert_eq!(window.note, Some(Note::Notice(NONE_CLAIMABLE.to_string())));
        assert!(fake.tabs().is_empty(), "a tab was opened");
    }

    #[test]
    fn s_works_from_the_queue_and_from_the_configuration_alike() {
        let fake = Arc::new(FakeMux::default());
        let mut window = picking_window(&fake);
        window.on_key(press(KeyCode::Tab));
        assert_eq!(
            started_tasks(&mut window, &fake),
            ["TSK29", "TSK07", "TSK08"]
        );
    }

    /// The harnesses the test machine has: every one.
    fn all_present(_harness: &Harness) -> bool {
        true
    }

    /// The harnesses the test machine has: every one but opencode.
    fn all_but_opencode(harness: &Harness) -> bool {
        harness.name != "opencode"
    }

    /// The entries of the open choice, and whether enter picks each.
    fn entries_of(window: &App) -> Vec<(String, bool)> {
        window
            .choice
            .as_ref()
            .expect("the choice")
            .entries
            .iter()
            .map(|entry| (entry.text.clone(), entry.pickable))
            .collect()
    }

    /// The window on the builder's row of the given field, with a home.
    fn on_builder(home: &Path, field: Field) -> App {
        let mut window = App::new(
            theme(),
            IconSet::Nerd,
            ConfigRead::of(ConfigState::Config(Config::default())),
            Some(home.to_path_buf()),
        );
        window.agents_drawn = true;
        window.cursor = sidebar::cursor_of(1, field);
        window
    }

    #[test]
    fn the_harness_choice_lists_the_table_and_a_missing_harness_cannot_be_picked() {
        let (_scratch, home) = scratch("harness-choice");
        let mut window = on_builder(&home, Field::Harness);
        window.present = Some(all_but_opencode);
        window.on_key(press(KeyCode::Enter));
        assert_eq!(
            entries_of(&window),
            [
                ("claude".to_string(), true),
                ("opencode".to_string(), false),
                ("pi".to_string(), true),
            ]
        );
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains("opencode not installed"),
            "{}",
            text_of(&rows)
        );
        // On the missing harness the cursor is on a row enter does not pick:
        // the footer does not name it, and enter saves nothing.
        window.on_key(press(KeyCode::Down));
        let footer: String = window
            .footer_lines(100, 1)
            .iter()
            .flat_map(|line| line.spans.iter())
            .map(|span| span.content.as_ref())
            .collect();
        assert!(!footer.contains("pick"), "{footer}");
        window.on_key(press(KeyCode::Enter));
        assert!(window.choice.is_some(), "enter closed the choice");
        assert!(
            !config::config_path(&home).exists(),
            "a missing harness was picked"
        );
    }

    #[test]
    fn picking_a_harness_clears_a_model_the_new_harness_does_not_list() {
        // The builder runs claude-haiku-5-5 at high. opencode does not list
        // that model: the switch clears it, keeps high, and says so on the row.
        let (_scratch, home) = scratch("switch-clears");
        let (_scratch, tool) =
            crate::catalog::scratch_tool("switch-clears", "#!/bin/sh\necho p/m0\n");
        let mut window = on_builder(&home, Field::Harness);
        window.present = Some(all_present);
        window.catalog_tool = Some(tool.clone());
        window.on_key(press(KeyCode::Enter));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Enter));
        assert!(window.catalog_pending(), "the switch did not read its list");
        wait_for_catalog(&mut window);
        assert!(window.choice.is_none(), "the switch left its choice open");
        let builder = window
            .session()
            .and_then(|config| {
                config
                    .agents
                    .iter()
                    .find(|agent| agent.role == Role::Builder)
            })
            .expect("the builder");
        assert_eq!(builder.harness, "opencode");
        assert_eq!(builder.model, "");
        // An effort is a level of a model: with the model cleared, it goes too.
        assert_eq!(builder.effort, None);
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains("pick a model"),
            "{}",
            text_of(&rows)
        );
        assert!(
            !config::config_path(&home).exists(),
            "the switch wrote the configuration"
        );
    }

    #[test]
    fn a_harness_switch_keeps_a_model_the_new_harness_lists_and_clears_an_effort_it_does_not_take()
    {
        // The builder runs at xhigh, which claude takes and opencode does not:
        // the switch resets the effort to opencode's default level and keeps
        // the model, which opencode lists.
        let (_scratch, home) = scratch("switch-keeps");
        let (_scratch, tool) = crate::catalog::scratch_tool(
            "switch-keeps",
            "#!/bin/sh\necho claude-haiku-5-5\necho p/m0\n",
        );
        let mut window = on_builder(&home, Field::Harness);
        window.present = Some(all_present);
        window.catalog_tool = Some(tool.clone());
        let file = {
            let mut config = Config::default();
            config.agents[1].effort = Some("xhigh".to_string());
            config
        };
        window.config = ConfigRead::of(ConfigState::Config(file.clone()));
        window.session = Some(file);
        window.on_key(press(KeyCode::Enter));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Enter));
        wait_for_catalog(&mut window);
        let builder = window
            .session()
            .and_then(|config| {
                config
                    .agents
                    .iter()
                    .find(|agent| agent.role == Role::Builder)
            })
            .expect("the builder");
        assert_eq!(builder.harness, "opencode");
        assert_eq!(builder.model, "claude-haiku-5-5");
        // The listing gives the model no levels, so the effort does not carry.
        assert_eq!(builder.effort, None);
    }

    #[test]
    fn a_harness_switch_whose_catalogue_cannot_be_read_saves_nothing() {
        // The switch cannot tell what the model keeps: it is refused, the
        // reason is named in the choice, and the configuration stays.
        let (_scratch, home) = scratch("switch-refused");
        let mut window = on_builder(&home, Field::Harness);
        window.present = Some(all_present);
        window.catalog_tool = Some(PathBuf::from("/nonexistent/coding-crew-tool"));
        window.on_key(press(KeyCode::Enter));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Enter));
        wait_for_catalog(&mut window);
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains(CATALOG_UNREADABLE),
            "{}",
            text_of(&rows)
        );
        assert!(
            window.choice.is_some(),
            "the refused switch closed the choice"
        );
        assert!(
            !config::config_path(&home).exists(),
            "a refused switch was saved"
        );
        assert_eq!(
            window.session().expect("the configuration").agents[1].harness,
            "claude"
        );
    }

    #[test]
    fn the_model_choice_lists_the_catalogue_and_type_an_id_last() {
        let (_scratch, home) = scratch("model-choice-type");
        let mut window = on_builder(&home, Field::Model);
        answer_choice_for(&mut window, 1, Ok(Catalog::from_lines("p/m0\np/m1\n")));
        assert_eq!(
            entries_of(&window),
            [
                ("p/m0".to_string(), true),
                ("p/m1".to_string(), true),
                (pick::TYPE_AN_ID.to_string(), true),
            ]
        );
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains(pick::TYPE_AN_ID),
            "{}",
            text_of(&rows)
        );
    }

    #[test]
    fn opencode_picker_lists_models_with_empty_model_list() {
        // opencode v2.4.3 answers `model.list` with an empty data array. The
        // models still come from `opencode models`, a pick still saves, and
        // the effort picker offers a typed level for levels not known.
        let (_scratch, home) = scratch("opencode-empty-model-list");
        let (_dir, tool) = crate::catalog::scratch_tool(
            "opencode-empty-model-list",
            r#"#!/bin/sh
case "$1" in
models) printf '%s\n' minimax-coding-plan/m3.1-builder opencode-go/glm-5.3 ;;
api) printf '%s' '{"data":[]}' ;;
esac
"#,
        );
        let mut window = on_builder(&home, Field::Model);
        {
            let builder = &mut window.session.as_mut().expect("the session").agents[1];
            builder.harness = "opencode".to_string();
            builder.model = "opencode-go/glm-5.3".to_string();
        }
        window.catalog_tool = Some(tool);
        window.on_key(press(KeyCode::Enter));
        wait_for_catalog(&mut window);
        assert_eq!(
            entries_of(&window),
            [
                ("minimax-coding-plan/m3.1-builder".to_string(), true),
                ("opencode-go/glm-5.3".to_string(), true),
                (pick::TYPE_AN_ID.to_string(), true),
            ]
        );
        // The cursor is on the model in force: the pick saves it, though its
        // levels are not known.
        window.on_key(press(KeyCode::Enter));
        assert_eq!(model_of(&window, "builder"), Some("opencode-go/glm-5.3"));

        window.cursor = sidebar::cursor_of(1, Field::Effort);
        window.on_key(press(KeyCode::Enter));
        wait_for_catalog(&mut window);
        let entries = entries_of(&window);
        assert!(
            entries.iter().any(|(text, _)| text == pick::TYPE_A_LEVEL),
            "{entries:?}"
        );
    }

    #[test]
    fn type_an_id_takes_its_letters_as_text_and_saves_a_shaped_id() {
        // The input takes every key but ctrl-c: a `q` typed into an id is a
        // letter, not the window's quit.
        let (_scratch, home) = scratch("type-an-id");
        let mut window = on_builder(&home, Field::Model);
        answer_choice_for(&mut window, 1, Ok(Catalog::from_lines("p/m0\n")));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Enter));
        assert_eq!(
            window.choice.as_ref().expect("the choice").state,
            ChoiceState::Typing(String::new())
        );
        for letter in "opencode-go/qwen".chars() {
            assert_eq!(
                window.on_key(press(KeyCode::Char(letter))),
                Action::Redraw,
                "{letter:?} quit the window"
            );
        }
        // `?` is a letter too, so help does not open over the input.
        window.on_key(press(KeyCode::Char('?')));
        assert!(!window.help, "? opened the help over the id input");
        window.on_key(press(KeyCode::Backspace));
        assert_eq!(
            window.choice.as_ref().expect("the choice").state,
            ChoiceState::Typing("opencode-go/qwen".to_string())
        );
        window.on_key(press(KeyCode::Enter));
        assert!(window.choice.is_none(), "enter did not pick the typed id");
        assert_eq!(model_of(&window, "builder"), Some("opencode-go/qwen"));
        assert!(
            !config::config_path(&home).exists(),
            "the id was written to the configuration"
        );
    }

    #[test]
    fn an_id_that_is_not_shaped_as_a_model_id_is_not_picked() {
        let (_scratch, home) = scratch("type-an-id-shape");
        let mut window = on_builder(&home, Field::Model);
        answer_choice_for(&mut window, 1, Ok(Catalog::from_lines("p/m0\n")));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Enter));
        for letter in "glm 5.3#high".chars() {
            window.on_key(press(KeyCode::Char(letter)));
        }
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains(NOT_A_MODEL_ID),
            "{}",
            text_of(&rows)
        );
        window.on_key(press(KeyCode::Enter));
        assert!(
            window.choice.is_some(),
            "enter picked an id that is not one"
        );
        assert!(!config::config_path(&home).exists(), "a bad id was saved");
        // Esc goes back to the list, and a second esc closes the choice.
        window.on_key(press(KeyCode::Esc));
        assert_eq!(
            window.choice.as_ref().expect("the list").state,
            ChoiceState::Listed
        );
        window.on_key(press(KeyCode::Esc));
        assert!(window.choice.is_none());
    }

    #[test]
    fn a_model_catalogue_that_cannot_be_read_still_lets_an_id_be_typed() {
        // The reason is named above the list, and `type an id…` is the way past
        // a catalogue that does not work.
        let (_scratch, home) = scratch("model-choice-failed");
        let mut window = on_builder(&home, Field::Model);
        answer_choice_for(&mut window, 1, Err("opencode timed out".to_string()));
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains(CATALOG_UNREADABLE),
            "{}",
            text_of(&rows)
        );
        assert!(
            text_of(&rows).contains(pick::TYPE_AN_ID),
            "{}",
            text_of(&rows)
        );
        window.on_key(press(KeyCode::Enter));
        assert_eq!(
            window.choice.as_ref().expect("the choice").state,
            ChoiceState::Typing(String::new())
        );
        for letter in "opencode-go/glm-5.3".chars() {
            window.on_key(press(KeyCode::Char(letter)));
        }
        window.on_key(press(KeyCode::Enter));
        assert!(window.choice.is_none(), "enter did not pick the typed id");
        assert_eq!(model_of(&window, "builder"), Some("opencode-go/glm-5.3"));
    }

    #[test]
    fn esc_from_the_id_input_goes_back_to_the_failure_it_opened_from() {
        // The reason the catalogue failed stays on the choice when the id
        // input is opened and closed again.
        let (_scratch, home) = scratch("model-choice-esc");
        let mut window = on_builder(&home, Field::Model);
        answer_choice_for(&mut window, 1, Err("opencode timed out".to_string()));
        window.on_key(press(KeyCode::Enter));
        assert!(window.typing(), "enter did not open the id input");
        window.on_key(press(KeyCode::Esc));
        assert_eq!(
            window.choice.as_ref().expect("the choice").state,
            ChoiceState::Failed("opencode timed out".to_string())
        );
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        let text = text_of(&rows);
        assert!(text.contains(CATALOG_UNREADABLE), "{text}");
        assert!(text.contains("opencode timed out"), "{text}");
        assert!(text.contains(pick::TYPE_AN_ID), "{text}");
    }

    #[test]
    fn a_model_pick_clears_an_effort_the_new_model_does_not_take() {
        // The builder runs high. A model that takes high keeps it; one that
        // lists only low and medium, or none, clears it.
        let (_scratch, home) = scratch("model-pick-levels");
        let mut window = on_builder(&home, Field::Model);
        window.on_key(press(KeyCode::Enter));
        let listed = Catalog::from_curated(&[
            coding_crew_core::harness::CuratedModel {
                id: "p/high",
                efforts: &["low", "high"],
            },
            coding_crew_core::harness::CuratedModel {
                id: "p/low",
                efforts: &["low", "medium"],
            },
        ]);
        answer_choice_for(&mut window, 1, Ok(listed.clone()));
        window.on_key(press(KeyCode::Enter));
        let builder = |window: &App| {
            window
                .session()
                .and_then(|config| config.agents.get(1))
                .map(|agent| (agent.model.clone(), agent.effort.clone()))
                .expect("the builder")
        };
        assert_eq!(
            builder(&window),
            ("p/high".to_string(), Some("high".to_string()))
        );

        window.cursor = sidebar::cursor_of(1, Field::Model);
        window.on_key(press(KeyCode::Enter));
        answer_choice_for(&mut window, 1, Ok(listed));
        window.on_key(press(KeyCode::Down));
        window.on_key(press(KeyCode::Enter));
        assert_eq!(builder(&window), ("p/low".to_string(), None));
    }

    #[test]
    fn the_effort_choice_lists_the_model_levels_and_saves_the_one_picked() {
        // The builder runs haiku, which takes three levels, not five.
        let (_scratch, home) = scratch("effort-choice");
        let mut window = on_builder(&home, Field::Effort);
        window.on_key(press(KeyCode::Enter));
        wait_for_catalog(&mut window);
        assert_eq!(
            entries_of(&window),
            [
                ("low".to_string(), true),
                ("medium".to_string(), true),
                ("high".to_string(), true),
            ]
        );
        // The builder runs at high: the cursor starts there.
        assert_eq!(window.choice.as_ref().expect("the choice").cursor, 2);
        window.on_key(press(KeyCode::Char('k')));
        window.on_key(press(KeyCode::Enter));
        assert!(window.choice.is_none());
        assert_eq!(
            window
                .session()
                .and_then(|config| config
                    .agents
                    .iter()
                    .find(|agent| agent.role == Role::Builder))
                .and_then(|agent| agent.effort.as_deref()),
            Some("medium")
        );
        assert!(
            !config::config_path(&home).exists(),
            "the effort was written to the configuration"
        );
    }

    #[test]
    fn every_picker_renders_at_40_and_at_100_columns() {
        // The choice is a popup over the window: at the narrow design width
        // it keeps its title and its entries, and at 100 it keeps them too.
        for width in [40u16, 100] {
            for field in [Field::Harness, Field::Model, Field::Effort] {
                let (_scratch, home) = scratch("picker-width");
                let mut window = on_builder(&home, field);
                window.present = Some(all_present);
                if field == Field::Model {
                    answer_choice_for(&mut window, 1, Ok(Catalog::from_lines("p/m0\n")));
                } else {
                    window.on_key(press(KeyCode::Enter));
                }
                let (rows, _) = render_app(&mut window, width, 40, &RuntimeRead::Absent);
                let text = text_of(&rows);
                assert!(
                    text.contains(&format!("builder {}", field.label())),
                    "{width} {field:?}: {text}"
                );
                for row in &rows {
                    assert!(
                        text_width(row) <= usize::from(width),
                        "{width} {field:?}: {row:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn s_refuses_while_an_agent_has_no_model_and_names_which() {
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        let file = {
            let mut config = Config::default();
            config.agents[1].model.clear();
            config.agents[2].effort = None;
            config
        };
        window.config = ConfigRead::of(ConfigState::Config(file.clone()));
        window.session = Some(file);
        let runtime = RuntimeRead::Record(runtime());
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(
            !rows.last().expect("a footer row").contains("start"),
            "the footer offers a start that cannot act"
        );
        window.on_key(press(KeyCode::Char('s')));
        assert!(!window.start_pending(), "s started with a gap");
        assert_eq!(
            window.note,
            Some(Note::Failed(format!(
                "{START_FAILED}: builder has no model, reviewer has no effort"
            )))
        );
        let (rows, _) = render_app(&mut window, 100, 40, &runtime);
        assert!(
            text_of(&rows).contains("builder has no model"),
            "{}",
            text_of(&rows)
        );
        assert!(fake.tabs().is_empty(), "a tab was opened");
    }

    /// A window on the builder's effort, with the builder on a model the
    /// catalogue does not list and no effort in force.
    fn on_unlisted_builder_effort(home: &Path) -> App {
        let mut config = Config::default();
        config.agents[1].model = "claude-new-9".to_string();
        config.agents[1].effort = None;
        let mut window = on_builder(home, Field::Effort);
        window.config = ConfigRead::of(ConfigState::Config(config.clone()));
        window.session = Some(config);
        window
    }

    #[test]
    fn an_unlisted_model_is_offered_the_harness_levels_none_and_a_typed_level() {
        // The builder's model is not in the catalogue, so its levels are not
        // known: the list is the harness's levels, then `none`, then the input.
        let (_scratch, home) = scratch("effort-unlisted");
        let mut window = on_unlisted_builder_effort(&home);
        window.on_key(press(KeyCode::Enter));
        wait_for_catalog(&mut window);
        assert_eq!(
            entries_of(&window),
            [
                ("low".to_string(), true),
                ("medium".to_string(), true),
                ("high".to_string(), true),
                ("xhigh".to_string(), true),
                ("max".to_string(), true),
                ("none".to_string(), true),
                (pick::TYPE_A_LEVEL.to_string(), true),
            ]
        );
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(
            !text_of(&rows).contains("does not list"),
            "{}",
            text_of(&rows)
        );
    }

    #[test]
    fn none_on_an_unlisted_model_completes_its_effort_and_says_none() {
        let (_scratch, home) = scratch("effort-unlisted-none");
        let mut window = on_unlisted_builder_effort(&home);
        window.on_key(press(KeyCode::Enter));
        wait_for_catalog(&mut window);
        for _ in 0..5 {
            window.on_key(press(KeyCode::Down));
        }
        window.on_key(press(KeyCode::Enter));
        assert!(window.choice.is_none(), "enter did not pick none");
        let builder = window
            .session()
            .and_then(|config| config.agents.get(1))
            .expect("the builder");
        assert_eq!(builder.effort.as_deref(), Some(""));
        // The effort is set, so the flow has no gap on it.
        assert!(
            pick::gaps(
                window.session().expect("the session"),
                &window.levels,
                &|_| true
            )
            .is_empty()
        );
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains("effort  none"),
            "{}",
            text_of(&rows)
        );
    }

    #[test]
    fn type_a_level_takes_a_typed_level_for_an_unlisted_model_and_keeps_its_shape() {
        let (_scratch, home) = scratch("effort-typed-level");
        let mut window = on_unlisted_builder_effort(&home);
        window.on_key(press(KeyCode::Enter));
        wait_for_catalog(&mut window);
        for _ in 0..6 {
            window.on_key(press(KeyCode::Down));
        }
        window.on_key(press(KeyCode::Enter));
        assert_eq!(
            window.choice.as_ref().expect("the choice").state,
            ChoiceState::Typing(String::new())
        );
        for letter in "very high".chars() {
            window.on_key(press(KeyCode::Char(letter)));
        }
        window.on_key(press(KeyCode::Enter));
        assert!(window.choice.is_some(), "a level of two words was taken");
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(text_of(&rows).contains(NOT_A_LEVEL), "{}", text_of(&rows));
        for _ in 0.."very high".len() {
            window.on_key(press(KeyCode::Backspace));
        }
        for letter in "ultra".chars() {
            window.on_key(press(KeyCode::Char(letter)));
        }
        window.on_key(press(KeyCode::Enter));
        assert!(window.choice.is_none(), "enter did not take the level");
        assert_eq!(
            window
                .session()
                .and_then(|config| config.agents.get(1))
                .and_then(|agent| agent.effort.clone()),
            Some("ultra".to_string())
        );
    }

    /// Open the choice of an agent's model as a catalogue read that answered
    /// with `loaded` would open it, for the agent at `agent`.
    fn answer_choice_for(window: &mut App, agent: usize, loaded: Result<Catalog, String>) {
        window.show(agent, Field::Model, Vec::new(), 0, ChoiceState::Reading);
        window.fill_choice(loaded);
    }

    /// A mouse event at a cell.
    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    /// A left click at a cell.
    fn click(window: &mut App, column: u16, row: u16) -> Action {
        window.on_mouse(mouse(MouseEventKind::Down(MouseButton::Left), column, row))
    }

    /// A wheel notch at a cell: down, or up.
    fn wheel(window: &mut App, down: bool, column: u16, row: u16) -> Action {
        let kind = if down {
            MouseEventKind::ScrollDown
        } else {
            MouseEventKind::ScrollUp
        };
        window.on_mouse(mouse(kind, column, row))
    }

    /// The cell where `needle` is drawn, as `(column, row)`.
    fn at(rows: &[String], needle: &str) -> (u16, u16) {
        let row = row_of(rows, needle);
        (column_at(rows, row, needle) as u16, row as u16)
    }

    #[test]
    fn a_click_on_a_sidebar_row_moves_the_cursor_and_a_second_opens_its_choice() {
        let mut window = app();
        let (column, row) = at(
            &render_app(&mut window, 100, 40, &RuntimeRead::Absent).0,
            "  harness",
        );
        let before = window.cursor;
        click(&mut window, column, row);
        assert!(window.choice.is_none(), "one click opened a choice");
        assert_ne!(window.cursor, before, "the click did not move the cursor");
        let picked = window.cursor;
        click(&mut window, column, row);
        assert!(
            window.choice.is_some(),
            "the second click did not open the choice"
        );
        assert_eq!(window.cursor, picked);
    }

    #[test]
    fn the_wheel_over_the_sidebar_moves_its_cursor_three_rows() {
        let mut window = app();
        let rows = render_app(&mut window, 100, 40, &RuntimeRead::Absent).0;
        let (column, row) = at(&rows, "  harness");
        let rows_of_config = sidebar::pick_rows(window.session().expect("a configuration"));
        let before = window.cursor;
        wheel(&mut window, true, column, row);
        assert_eq!(window.cursor, (before + 3).min(rows_of_config - 1));
        // One notch back up is three rows back: the cursor returns to where it
        // started, and a notch past the top stops there.
        wheel(&mut window, false, column, row);
        assert_eq!(window.cursor, before);
        wheel(&mut window, false, column, row);
        wheel(&mut window, false, column, row);
        assert_eq!(window.cursor, 0, "the wheel went up past the top");
    }

    #[test]
    fn no_sidebar_is_clickable_where_the_window_drops_it() {
        // Below the sidebar's width the sidebar is not drawn: the pointer over
        // its place does nothing.
        let mut window = app();
        render_app(&mut window, 40, 40, &RuntimeRead::Absent);
        let before = window.cursor;
        for row in 0..40 {
            click(&mut window, 2, row);
            wheel(&mut window, true, 2, row);
        }
        assert_eq!(window.cursor, before);
        assert!(window.choice.is_none());
    }

    #[test]
    fn a_click_on_a_queue_row_selects_it_and_a_second_marks_it_at_40_and_100() {
        for width in [40u16, 100] {
            let mut window = app();
            let runtime = RuntimeRead::Record(queued_runtime());
            let rows = render_app(&mut window, width, 40, &runtime).0;
            // The waiting tasks are TSK29, TSK07 and TSK08, in queue order.
            let (column, row) = at(&rows, "TSK07");
            click(&mut window, column, row);
            assert_eq!(
                window.focus,
                Focus::Queue,
                "{width}: the click did not take the queue"
            );
            assert_eq!(
                window.queue_cursor, 1,
                "{width}: the wrong task is selected"
            );
            assert!(
                window.marked.is_empty(),
                "{width}: one click marked the task"
            );
            click(&mut window, column, row);
            assert_eq!(
                window.marked,
                vec!["TSK07".to_string()],
                "{width}: the second click"
            );
        }
    }

    #[test]
    fn the_wheel_over_the_queue_moves_its_cursor_and_takes_the_focus() {
        for width in [40u16, 100] {
            let mut window = app();
            let runtime = RuntimeRead::Record(queued_runtime());
            let rows = render_app(&mut window, width, 40, &runtime).0;
            let (column, row) = at(&rows, "TSK29");
            wheel(&mut window, true, column, row);
            assert_eq!(window.focus, Focus::Queue, "{width}");
            assert_eq!(
                window.queue_cursor, 2,
                "{width}: the wheel stops at the last task"
            );
            wheel(&mut window, false, column, row);
            assert_eq!(window.queue_cursor, 0, "{width}: a notch is three rows up");
        }
    }

    #[test]
    fn a_pointer_that_only_moves_changes_nothing_and_asks_no_redraw() {
        // A move, a drag and a release leave the window as it is and answer
        // Idle, so a pointer passing over the window costs no draw.
        let mut window = app();
        let rows = render_app(&mut window, 100, 40, &RuntimeRead::Absent).0;
        let (column, row) = at(&rows, "  harness");
        let (cursor, focus) = (window.cursor, window.focus);
        for kind in [
            MouseEventKind::Moved,
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            assert_eq!(
                window.on_mouse(mouse(kind, column, row)),
                Action::Idle,
                "{kind:?} asked for a redraw"
            );
        }
        assert_eq!(window.cursor, cursor, "a move changed the cursor");
        assert_eq!(window.focus, focus, "a move changed the focus");
        assert!(window.choice.is_none(), "a move opened a choice");
    }

    #[test]
    fn each_queue_pick_is_the_line_its_task_is_drawn_on() {
        // A pick is the line the draw recorded for its task, under the caption:
        // the click answers to what is drawn there. The held task sits ahead of
        // the waiting ones, so a waiting task's place in the queue is not its
        // place among the waiting: a pick that counted the queue would land on
        // another row.
        let window = app();
        let mut runtime = queued_runtime();
        runtime
            .queue
            .insert(1, queue_item("TSK13", Status::Approved));
        assert!(
            runtime.is_held("TSK13"),
            "the fixture no longer holds TSK13"
        );
        let waiting: Vec<String> = runtime.waiting().map(|item| item.id.clone()).collect();
        assert_eq!(waiting, ["TSK29", "TSK07", "TSK08"]);
        let queue = window
            .sections(&runtime, 100, RENDER_NOW, 0)
            .into_iter()
            .find(|section| section.title == QUEUE_TITLE)
            .expect("the queue section");
        assert_eq!(queue.picks.len(), waiting.len());
        for (line, index) in &queue.picks {
            let text: String = queue.lines[*line]
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect();
            assert!(
                text.contains(waiting[*index].as_str()),
                "task {index} is picked on line {line}, drawn as {text:?}"
            );
        }
    }

    #[test]
    fn a_click_lands_on_its_task_past_a_waiting_row_that_is_not_claimable_at_40_and_100() {
        // A waiting task the record does not call claimable is drawn with no
        // pick, so the claimable rows below it sit a line lower than a fixed
        // offset from the count line would put them. Each click answers to the
        // row drawn: the one on TSK07 selects and marks TSK07, not the row a
        // fixed offset would name.
        for width in [40u16, 100] {
            let mut window = app();
            let mut runtime = queued_runtime();
            let mut parked = queue_item("TSK27", Status::Approved);
            parked.claimable = false;
            runtime.queue.insert(2, parked);
            let rows = render_app(&mut window, width, 40, &RuntimeRead::Record(runtime)).0;
            let (column, row) = at(&rows, "TSK07");
            click(&mut window, column, row);
            assert_eq!(
                window.focus,
                Focus::Queue,
                "{width}: the click did not take the queue"
            );
            assert_eq!(
                window.queue_cursor, 1,
                "{width}: the click on TSK07 selected another task"
            );
            click(&mut window, column, row);
            assert_eq!(
                window.marked,
                vec!["TSK07".to_string()],
                "{width}: the second click did not mark TSK07"
            );
        }
    }

    #[test]
    fn a_caption_moves_every_pick_down_by_its_own_lines_not_a_fixed_offset() {
        // The queue's picks sit one count line below the caption. A block with
        // two count lines puts its rows one line lower, so a pick that kept the
        // fixed offset of the queue would land on the second count line.
        let window = app();
        let block = vec![
            Line::from("count one"),
            Line::from("count two"),
            Line::from("TSK21 waiting"),
            Line::from("TSK22 waiting"),
        ];
        let (lines, picks) = window.captioned_picks("caption", (block, vec![(2, 0), (3, 1)]), 100);
        assert_eq!(picks, [(3, 0), (4, 1)]);
        for (line, index) in &picks {
            let text: String = lines[*line]
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect();
            let task = ["TSK21", "TSK22"][*index];
            assert!(
                text.contains(task),
                "task {task} is picked on line {line}, drawn as {text:?}"
            );
        }
    }

    #[test]
    fn a_click_on_a_choice_entry_moves_the_cursor_and_a_second_picks_it_at_40_and_100() {
        let (_scratch, home) = scratch("choice-mouse");
        for width in [40u16, 100] {
            let mut window = on_orchestrator(Some(home.clone()));
            answer_choice(
                &mut window,
                Ok(Catalog::from_lines(
                    "claude-sonnet-5-5\nclaude-opus-5-5\nclaude-haiku-5-5\n",
                )),
            );
            // The choice opens on the model in force, Opus. The first entry is
            // the one a first click moves to: its name is drawn only in the
            // picker, as the sidebar shows the other agents' models.
            let models = ["claude-sonnet-5-5", "claude-opus-5-5", "claude-haiku-5-5"];
            let target = 0;
            assert_ne!(window.choice.as_ref().expect("the choice").cursor, target);
            let rows = render_app(&mut window, width, 40, &RuntimeRead::Absent).0;
            let (column, row) = at(&rows, models[target]);
            click(&mut window, column, row);
            assert_eq!(
                window.choice.as_ref().expect("the choice").cursor,
                target,
                "{width}: the first click did not move"
            );
            assert!(window.choice.is_some(), "{width}: the first click picked");
            click(&mut window, column, row);
            assert!(
                window.choice.is_none(),
                "{width}: the second click did not pick"
            );
            assert_eq!(
                model_of(&window, "orchestrator"),
                Some(models[target]),
                "{width}"
            );
        }
    }

    #[test]
    fn a_click_on_a_crew_size_entry_sets_the_crew_on_a_second_click_at_40_and_100() {
        for width in [40u16, 100] {
            let mut window = app();
            window.on_key(press(KeyCode::Char('c')));
            let rows = render_app(&mut window, width, 40, &RuntimeRead::Absent).0;
            let (column, row) = at(&rows, "single agent");
            click(&mut window, column, row);
            assert_eq!(
                window.crew_cursor,
                Some(0),
                "{width}: the first click did not move"
            );
            click(&mut window, column, row);
            assert_eq!(
                window.crew_cursor, None,
                "{width}: the second click did not pick"
            );
            assert_eq!(
                crew_size_of(window.session().expect("a configuration")),
                Some(1),
                "{width}: the crew is not the single agent"
            );
        }
    }

    #[test]
    fn a_click_outside_the_panes_does_nothing() {
        let mut window = app();
        let runtime = RuntimeRead::Record(queued_runtime());
        render_app(&mut window, 100, 40, &runtime);
        let before = (window.cursor, window.focus, window.choice.is_some());
        // The title row, the rule over the footer, and the footer itself.
        for row in [0u16, 37, 39] {
            click(&mut window, 60, row);
        }
        assert_eq!(
            (window.cursor, window.focus, window.choice.is_some()),
            before
        );
    }

    #[test]
    fn the_help_takes_the_pointer_away() {
        let mut window = app();
        let rows = render_app(&mut window, 100, 40, &RuntimeRead::Absent).0;
        let (column, row) = at(&rows, "  harness");
        window.on_key(press(KeyCode::Char('?')));
        let before = window.cursor;
        click(&mut window, column, row);
        wheel(&mut window, true, column, row);
        assert_eq!(window.cursor, before);
    }

    fn batch_row(id: &str, title: &str, status: &str, done: u64, members: &[&str]) -> BatchRow {
        BatchRow {
            id: id.to_string(),
            title: title.to_string(),
            status: status.to_string(),
            done,
            total: members.len() as u64,
            tasks: members.iter().map(|member| member.to_string()).collect(),
        }
    }

    /// A window before a run with BAT01 (ready), BAT02 (draft) and TSK29,
    /// as talita's queue offers them.
    fn batched() -> (App, RuntimeRead) {
        let mut window = on_orchestrator(None);
        window.batches = HashMap::from([
            (
                "BAT01".to_string(),
                batch_row(
                    "BAT01",
                    "The Batches tab",
                    "ready",
                    0,
                    &["TSK41", "TSK42", "TSK43"],
                ),
            ),
            (
                "BAT02".to_string(),
                batch_row(
                    "BAT02",
                    "The batch queue row",
                    "draft",
                    0,
                    &["TSK44", "TSK45"],
                ),
            ),
        ]);
        let mut draft = queue_item("BAT02", Status::Approved);
        draft.claimable = false;
        let queue = vec![
            queue_item("BAT01", Status::Approved),
            draft,
            queue_item("TSK29", Status::Approved),
        ];
        window.offer = vec![
            "BAT01".to_string(),
            "BAT02".to_string(),
            "TSK29".to_string(),
        ];
        let runtime = RuntimeRead::Record(crate::tasks::queue_record(queue));
        (window, runtime)
    }

    #[test]
    fn a_batch_is_marked_whole_and_a_draft_one_takes_no_mark() {
        let (mut window, runtime) = batched();
        let (rows, _) = render_app(&mut window, 120, 40, &runtime);
        assert!(text_of(&rows).contains("BAT02  The batch queue row  draft · 0 of 2 done"));
        assert!(!text_of(&rows).contains("[ ] BAT02"), "{}", text_of(&rows));
        assert!(
            !text_of(&rows).contains("not claimable"),
            "{}",
            text_of(&rows)
        );
        assert_eq!(window.queued, ["BAT01", "TSK29"]);
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Char(' ')));
        let (rows, _) = render_app(&mut window, 120, 40, &runtime);
        assert!(text_of(&rows).contains("[x] BAT01"), "{}", text_of(&rows));
        assert_eq!(window.starting_tasks(), ["BAT01"]);
        // `a` marks every claimable row; the draft batch is not one.
        window.on_key(press(KeyCode::Char('a')));
        assert_eq!(window.starting_tasks(), ["BAT01", "TSK29"]);
        window.on_key(press(KeyCode::Char('j')));
        window.on_key(press(KeyCode::Char('j')));
        assert_eq!(
            window.queue_cursor, 1,
            "the cursor passes over the draft batch"
        );
    }

    #[test]
    fn plus_and_minus_move_a_batch_whole_and_s_hands_it_in_its_place() {
        let (mut window, runtime) = batched();
        render_app(&mut window, 120, 40, &runtime);
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Char('-')));
        let (rows, _) = render_app(&mut window, 120, 40, &runtime);
        assert_eq!(window.queued, ["TSK29", "BAT01"]);
        assert!(
            row_of(&rows, "TSK29") < row_of(&rows, "BAT01"),
            "{}",
            text_of(&rows)
        );
        assert_eq!(window.starting_tasks(), ["TSK29", "BAT01"]);
        window.on_key(press(KeyCode::Char('+')));
        render_app(&mut window, 120, 40, &runtime);
        assert_eq!(window.starting_tasks(), ["BAT01", "TSK29"]);
    }

    #[test]
    fn a_task_waiting_on_a_member_does_not_move_above_its_batch() {
        let (mut window, runtime) = batched();
        window.waits = HashMap::from([("TSK29".to_string(), vec!["TSK43".to_string()])]);
        render_app(&mut window, 120, 40, &runtime);
        window.on_key(press(KeyCode::Tab));
        window.on_key(press(KeyCode::Char('j')));
        window.on_key(press(KeyCode::Char('+')));
        assert_eq!(window.queued, ["BAT01", "TSK29"]);
    }

    #[test]
    fn s_hands_a_task_waiting_on_a_member_over_after_its_batch() {
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        let (batched, _) = batched();
        window.batches = batched.batches;
        window.offer = vec!["BAT01".to_string(), "TSK29".to_string()];
        window.waits = HashMap::from([("TSK29".to_string(), vec!["TSK43".to_string()])]);
        let mut record = runtime();
        record.queue = vec![
            queue_item("BAT01", Status::Approved),
            queue_item("TSK29", Status::Approved),
        ];
        screen_of(&mut window, &record);
        assert_eq!(window.missing_dependency(), None);
        assert_eq!(started_tasks(&mut window, &fake), ["BAT01", "TSK29"]);
    }

    #[test]
    fn during_a_run_a_batch_is_one_row_naming_the_member_in_flight() {
        let mut runtime = runtime();
        let mut first = queue_item("TSK41", Status::CodeReview);
        first.set_batch(Some("BAT01"));
        let mut second = queue_item("TSK42", Status::Approved);
        second.set_batch(Some("BAT01"));
        runtime.queue = vec![first, second, queue_item("TSK29", Status::Approved)];
        runtime.crew[2] = member(
            Role::Reviewer,
            "opencode-go/glm-5.3#high",
            Some("TSK41"),
            Some("2026-11-10T16:00Z"),
            AgentState::Reviewing,
        );
        let mut window = app();
        window.batches = HashMap::from([(
            "BAT01".to_string(),
            batch_row(
                "BAT01",
                "The Batches tab",
                "running",
                1,
                &["TSK40", "TSK41", "TSK42"],
            ),
        )]);
        let read = RuntimeRead::Record(runtime.clone());
        let (rows, _) = render_app(&mut window, 120, 40, &read);
        let text = text_of(&rows);
        assert!(
            text.contains("BAT01  The Batches tab  running · TSK41 · review · 1 of 3 done"),
            "{text}"
        );
        assert!(
            text.contains("1 of 4 done"),
            "the tally counts the batch from talita: {text}"
        );
        assert!(!text.contains("TSK42"), "a member is no row: {text}");
        assert!(!window.queued.contains(&"TSK42".to_string()));
        // Narrow, the title gives way, then the member's stage.
        let line = window.batch_run_line(&runtime, "BAT01", 39);
        let narrow: String = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert_eq!(narrow.trim_end(), "   BAT01  running · TSK41 · 1 of 3 done");
        // Every member done: the batch reads done.
        for row in &mut runtime.queue {
            row.status = Status::Done;
        }
        window.batches.clear();
        let line = window.batch_run_line(&runtime, "BAT01", 120);
        let done: String = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert!(done.contains("BAT01  done · 2 of 2 done"), "{done}");
    }

    #[test]
    fn a_batch_between_members_of_an_open_run_reads_running() {
        // The first member is done and the next is approved, so talita derives
        // ready; the run is open, so hugo draws the batch running between
        // members too.
        let mut runtime = runtime();
        let mut first = queue_item("TSK41", Status::Done);
        first.set_batch(Some("BAT01"));
        let mut second = queue_item("TSK42", Status::Approved);
        second.set_batch(Some("BAT01"));
        runtime.queue = vec![first, second];
        runtime.stamp.runs = true;
        let mut window = app();
        window.batches = HashMap::from([(
            "BAT01".to_string(),
            batch_row("BAT01", "The Batches tab", "ready", 1, &["TSK41", "TSK42"]),
        )]);
        let read = RuntimeRead::Record(runtime.clone());
        let (rows, _) = render_app(&mut window, 120, 40, &read);
        let text = text_of(&rows);
        assert!(
            text.contains("BAT01  The Batches tab  running · 1 of 2 done"),
            "{text}"
        );
        // A stopped or stale run keeps the member rows and reads queued.
        runtime.stamp.runs = false;
        let read = RuntimeRead::Record(runtime);
        let (rows, _) = render_app(&mut window, 120, 40, &read);
        let text = text_of(&rows);
        assert!(
            text.contains("BAT01  The Batches tab  queued · 1 of 2 done"),
            "{text}"
        );
    }

    #[test]
    fn a_batch_with_no_talita_row_between_members_of_an_open_run_reads_running() {
        // talita's batch list was refused or passed its cap, so hugo holds no
        // row for BAT01; the queue's own members stand in for it.
        let mut runtime = runtime();
        let mut first = queue_item("TSK41", Status::Done);
        first.set_batch(Some("BAT01"));
        let mut second = queue_item("TSK42", Status::Approved);
        second.set_batch(Some("BAT01"));
        runtime.queue = vec![first, second];
        runtime.stamp.runs = true;
        let mut window = app();
        let read = RuntimeRead::Record(runtime.clone());
        let (rows, _) = render_app(&mut window, 120, 40, &read);
        let text = text_of(&rows);
        assert!(text.contains("BAT01  running · 1 of 2 done"), "{text}");
        // A stopped or stale run reads queued without a row too.
        runtime.stamp.runs = false;
        let read = RuntimeRead::Record(runtime.clone());
        let (rows, _) = render_app(&mut window, 120, 40, &read);
        let text = text_of(&rows);
        assert!(text.contains("BAT01  queued · 1 of 2 done"), "{text}");
        // A draft member keeps the batch queued while the run is open.
        runtime.stamp.runs = true;
        runtime.queue[1].status = Status::Groomed;
        let read = RuntimeRead::Record(runtime);
        let (rows, _) = render_app(&mut window, 120, 40, &read);
        let text = text_of(&rows);
        assert!(text.contains("BAT01  queued · 1 of 2 done"), "{text}");
        assert!(!text.contains("BAT01  running"), "{text}");
    }

    #[test]
    fn a_draft_batch_between_members_of_an_open_run_does_not_read_running() {
        // `run start --batch` queues a draft batch's groomed member with the
        // rest; talita derives draft, so the open run does not make it running.
        let mut runtime = runtime();
        let mut first = queue_item("TSK41", Status::Done);
        first.set_batch(Some("BAT02"));
        let mut second = queue_item("TSK42", Status::Groomed);
        second.set_batch(Some("BAT02"));
        runtime.queue = vec![first, second];
        runtime.stamp.runs = true;
        let mut window = app();
        window.batches = HashMap::from([(
            "BAT02".to_string(),
            batch_row("BAT02", "The draft batch", "draft", 1, &["TSK41", "TSK42"]),
        )]);
        let read = RuntimeRead::Record(runtime);
        let (rows, _) = render_app(&mut window, 120, 40, &read);
        let text = text_of(&rows);
        assert!(
            text.contains("BAT02  The draft batch  queued · 1 of 2 done"),
            "{text}"
        );
        assert!(!text.contains("BAT02  The draft batch  running"), "{text}");
    }

    #[test]
    fn a_done_batch_run_over_two_runs_reads_talitas_count() {
        // BAT02 ran over two runs: the record queues its last run's 8 members,
        // all done, and talita lists the batch done at 10 of 10.
        let members: Vec<String> = (1..=10).map(|n| format!("TSK{n:02}")).collect();
        let data = serde_json::json!({"batches": [{
            "id": "BAT02",
            "title": "hugo",
            "status": "done",
            "done": 10,
            "total": 10,
            "tasks": members,
        }]});
        let mut window = app();
        window.batches = tasks::batches_by_id(&data);
        let mut runtime = runtime();
        runtime.queue = (3..=10)
            .map(|n| {
                let mut item = queue_item(&format!("TSK{n:02}"), Status::Done);
                item.set_batch(Some("BAT02"));
                item
            })
            .collect();
        let read = RuntimeRead::Record(runtime);
        let (rows, _) = render_app(&mut window, 120, 40, &read);
        let text = text_of(&rows);
        assert!(text.contains("BAT02  hugo  done · 10 of 10 done"), "{text}");
        assert!(
            !text.contains("8 of 8"),
            "the queue's count is no fallback: {text}"
        );
    }

    /// One agent of the audit's fixtures: a session of a run.
    fn audit_agent(
        role: &str,
        task: &str,
        harness: &str,
        model: &str,
        native: &str,
    ) -> crate::audit::Agent {
        crate::audit::Agent {
            session: format!("ses-{role}-k3f9ds-b-{}-0-abcdefghijkl", task.to_lowercase()),
            role: role.to_string(),
            task: task.to_string(),
            harness: harness.to_string(),
            model: model.to_string(),
            native: native.to_string(),
        }
    }

    /// The two runs the audit's tests read: the newest with one agent per
    /// harness, the older with a reviewer alone.
    fn audit_runs() -> Vec<crate::audit::Run> {
        vec![
            crate::audit::Run {
                tag: "k3f9ds".to_string(),
                first: "2026-12-12T20:29:00Z".to_string(),
                last: "2026-12-12T21:02:00Z".to_string(),
                agents: vec![
                    audit_agent(
                        "orchestrator",
                        "TSK15",
                        "claude",
                        "claude-opus-5-5",
                        "2f0c1111-2222-4333-8444-555566667777",
                    ),
                    audit_agent(
                        "builder",
                        "TSK15",
                        "opencode",
                        "opencode-go/deepseek-v4.1-flash",
                        "ses_alpha",
                    ),
                    audit_agent(
                        "reviewer",
                        "TSK15",
                        "pi",
                        "minimax/MiniMax-M3",
                        "pi-probe-1",
                    ),
                ],
            },
            crate::audit::Run {
                tag: "m92c1e".to_string(),
                first: "2026-12-11T09:00:00Z".to_string(),
                last: "2026-12-11T09:30:00Z".to_string(),
                agents: vec![audit_agent(
                    "reviewer",
                    "TSK09",
                    "claude",
                    "claude-opus-5-5",
                    "m92c1e11-2222-4333-8444-555566667777",
                )],
            },
        ]
    }

    #[test]
    fn the_audit_lists_the_runs_and_the_newest_opens_to_its_agents() {
        let mut window = app();
        window.open_audit();
        window.set_audit_runs(Ok(audit_runs()));
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        let text = text_of(&rows);
        // The main pane is the audit now, in its own box: one block, the
        // sidebar still beside it.
        assert!(text.contains("audit"), "{text}");
        assert!(text.contains("past runs, newest first"), "{text}");
        assert!(
            text.contains("run k3f9ds · 3 agents · 2026-12-12"),
            "{text}"
        );
        // The newest run opens itself: its agents, in the crew's role order,
        // each with its role, task, harness, model and session id.
        assert!(text.contains("orchestrator  TSK15  claude"), "{text}");
        assert!(
            text.contains("claude-opus-5-5 · 2f0c1111-2222-4333-8444-555566667777"),
            "{text}"
        );
        assert!(text.contains("builder  TSK15  opencode"), "{text}");
        assert!(
            text.contains("opencode-go/deepseek-v4.1-flash · ses_alpha"),
            "{text}"
        );
        assert!(text.contains("pi-probe-1"), "{text}");
        // The older run is a row under them.
        assert!(text.contains("run m92c1e · 1 agent · 2026-12-11"), "{text}");
        // The footer names the key that closes the run, and the flow's key.
        assert!(text.contains("enter close"), "{text}");
        assert!(text.contains("h flow"), "{text}");
    }

    #[test]
    fn the_audit_opens_with_h_opens_a_run_with_enter_and_gives_the_flow_back() {
        let mut window = app();
        window.set_audit_runs(Ok(audit_runs()));
        assert!(!window.audit_open(), "the audit opens on a key");
        window.on_key(press(KeyCode::Char('h')));
        assert!(window.audit_open());
        window.set_audit_runs(Ok(audit_runs()));
        // The newest run is open; enter closes it, and enter again opens it.
        assert_eq!(window.audit_rows().len(), 5);
        window.on_key(press(KeyCode::Enter));
        assert_eq!(window.audit_rows().len(), 2);
        window.on_key(press(KeyCode::Char('j')));
        window.on_key(press(KeyCode::Enter));
        assert_eq!(window.audit_rows().len(), 3, "the older run opens");
        // h gives the flow back, and the flow's own empty state draws.
        window.on_key(press(KeyCode::Char('h')));
        assert!(!window.audit_open());
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(text_of(&rows).contains("nothing is running"), "{rows:?}");
    }

    #[test]
    fn the_audits_agents_offer_the_resume_key_and_a_run_row_says_to_pick_one() {
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        window.open_audit();
        window.set_audit_runs(Ok(audit_runs()));
        // The cursor starts on the newest run: there is no session to resume.
        window.on_key(press(KeyCode::Char('o')));
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(text_of(&rows).contains(RESUME_NEEDS_AGENT), "{rows:?}");
        assert!(fake.tabs().is_empty(), "a run row opens no tab");
        // On an agent's row, the footer names the resume key.
        window.on_key(press(KeyCode::Char('j')));
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        let text = text_of(&rows);
        assert!(text.contains("o resume"), "{text}");
        assert!(
            !text.contains("enter close"),
            "a run's key is not an agent's: {text}"
        );
    }

    #[test]
    fn a_pane_too_short_for_the_audit_names_the_rows_it_does_not_show() {
        let mut window = app();
        window.open_audit();
        window.set_audit_runs(Ok(audit_runs()));
        let (rows, _) = render_app(&mut window, 60, 12, &RuntimeRead::Absent);
        let text = text_of(&rows);
        // The window holds one agent's lines; the rest of the list is counted
        // rather than cut without a word.
        assert!(text.contains("past runs, newest first"), "{text}");
        assert!(text.contains("more"), "the cut is announced: {text}");
        for row in &rows {
            assert!(text_width(row) <= 60, "{row:?} is wider than the window");
        }
    }

    #[test]
    fn the_audit_names_an_empty_journal_and_a_refusal_it_cannot_read() {
        let mut window = app();
        window.open_audit();
        window.set_audit_runs(Ok(Vec::new()));
        let (rows, _) = render_app(&mut window, 100, 20, &RuntimeRead::Absent);
        assert!(text_of(&rows).contains(AUDIT_EMPTY), "{rows:?}");

        // A journal talita refuses is not the empty state: it names the call
        // and talita's reason.
        window.set_audit_runs(Err(format!(
            "{}: the project has no journal",
            AUDIT_UNREADABLE
        )));
        let (rows, _) = render_app(&mut window, 100, 20, &RuntimeRead::Absent);
        let text = text_of(&rows);
        assert!(text.contains(AUDIT_UNREADABLE), "{text}");
        assert!(text.contains("the project has no journal"), "{text}");
    }

    /// The task the audit's resume test reads: its map records the builder's
    /// session as opencode's, so the resume command is `-s ses_alpha`.
    fn audit_task() -> &'static str {
        r#"{"ok":true,"data":{"task":{"id":"TSK15","sessions":{
          "ses-builder-k3f9ds-b-tsk15-0-abcdefghijkl":{
            "actor":"k3f9ds-b-tsk15-0","role":"builder","harness":"opencode",
            "model":"opencode-go/deepseek-v4.1-flash","native":"ses_alpha"}
        }}}}"#
    }

    #[test]
    fn o_on_an_agents_row_opens_the_harness_on_the_resume_command() {
        let fake = Arc::new(FakeMux::default());
        let mut window = in_herdr(&fake);
        let (guard, dir) = crate::fake_talita::folder("audit-resume-key");
        crate::fake_talita::answer(&dir, "task-show-TSK15", audit_task());
        window.root = Some(dir.clone());
        window.talita_program = Some(dir.join("talita").display().to_string());
        window.open_audit();
        window.set_audit_runs(Ok(audit_runs()));
        // The newest run's builder is its second agent: the cursor walks from
        // the run to the orchestrator and then to the builder.
        for key in ['j', 'j', 'o'] {
            window.on_key(press(KeyCode::Char(key)));
        }
        wait_for_resume(&mut window);
        // The tab is the audit's own label, and the harness starts on the
        // table's resume command for the id the task records.
        let starts = fake.starts();
        assert_eq!(starts.len(), 1, "{starts:?}");
        assert_eq!(starts[0].name, "resume-k3f9ds-b-tsk15-0");
        assert_eq!(starts[0].kind, "opencode");
        assert_eq!(starts[0].args, ["-s", "ses_alpha"]);
        assert!(
            fake.prompts().is_empty(),
            "a resumed session is not prompted"
        );
        let (rows, _) = render_app(&mut window, 100, 40, &RuntimeRead::Absent);
        assert!(
            text_of(&rows).contains("session opened in tab w1:t3"),
            "{rows:?}"
        );
        drop(guard);
    }

    #[test]
    fn a_refreshed_audit_list_keeps_the_cursor_on_its_row() {
        let mut window = app();
        window.open_audit();
        window.set_audit_runs(Ok(audit_runs()));
        // The newest run is open, so the last row is the older run's.
        for _ in 0..4 {
            window.on_key(press(KeyCode::Char('j')));
        }
        assert_eq!(window.audit_rows().len(), 5);
        window.set_audit_runs(Ok(audit_runs()));
        let cursor = window
            .audit
            .as_ref()
            .map_or(usize::MAX, |audit| audit.cursor);
        assert_eq!(cursor, 4, "a refresh moved the cursor off its row");
    }
}
