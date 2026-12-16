//! The Settings tab: the configuration file, as a file.
//!
//! raul draws `~/.config/coding-crew/config.toml` the way the file reads: its
//! comments dim, its headers strong, one `key = value` per line in the file's
//! own order. Every value is editable. A choice opens a picker with enter, the
//! same list hugo's choices use, and the picker previews each choice as the
//! cursor moves, esc restoring the value it had; a word or a number is typed
//! inline with enter. A change previews at once — the theme, the icons and the
//! Tasks and Backlog orders repaint the window — and is written only by `w`.
//!
//! The file is what is on disk; the panel holds the draft being edited and what
//! the file held when it was last read or saved. The cursor stops on values: a
//! value line is one stop, an inline table's line has one stop for each value
//! on it, and a comment, a header or a blank line is never a row. A file that
//! cannot be used is shown read-only, with the defaults under it.

use std::fs;
use std::path::{Path, PathBuf};

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::announce;
use crate::backlog::{self, Key as BacklogKey, Order as BacklogOrder};
use crate::detail::shared_syntax;
use crate::tasks::{Key, Order};
use crate::view::{self, BAR, Lines, View};
use coding_crew_core::Role;
use coding_crew_core::catalog::{
    Catalog, Levels, TYPE_A_LEVEL, TYPE_AN_ID, effort_word, is_typed_level, keeps_effort,
    stored_effort, switch_harness,
};
use coding_crew_core::config::{
    Agent, Config, ConfigError, ConfigFile, config_path, gates_from_text, gates_text, quote,
};
use coding_crew_core::harness::{self, Harness};
use coding_crew_engine::{TokenClass, toml_tokens};
use coding_crew_theme::chrome;
use coding_crew_theme::icons::ENV as ICONS_ENV;
use coding_crew_theme::picker::{self, Row};
use coding_crew_theme::text::{cut_to, text_width};
use coding_crew_theme::{DocRole, Icon, IconSet, Theme, theme_names, theme_of};

/// The columns the border of the block takes.
const BORDER: usize = 2;
/// The words a role is written with, in the order the picker lists them: the
/// crew's roles first, then the order's planner.
const ROLES: [&str; 4] = ["orchestrator", "builder", "reviewer", "planner"];
/// The words a boolean is written with.
const BOOLEANS: [&str; 2] = ["true", "false"];
/// The values of raul's own table: the ones a file may leave out, when the
/// defaults stand in for them.
const RAUL_VALUES: [Field; 6] = [
    Field::Theme,
    Field::Icons,
    Field::Sort,
    Field::Reverse,
    Field::BacklogSort,
    Field::BacklogReverse,
];
/// The group a file's top-level keys are named by in the announcement.
const TOP: &str = "top";
/// The group the lines of a read-only file are named by.
const LINES: &str = "lines";

/// The defaults in use for raul's table: the flow's defaults, with the Tasks
/// sort in the order raul starts in when the file names none.
fn raul_defaults() -> Config {
    let mut config = Config::default();
    config.raul.tasks.sort = Order::default().key.name().to_string();
    config.raul.backlog.sort = backlog::Order::default().key.name().to_string();
    config
}

/// The values the command line and the environment name. They win over the
/// file, and the tab says so on the line they override.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overrides {
    /// `--theme`, when the flag names a palette or a theme file.
    pub theme: Option<String>,
    /// `--icons`, by its name.
    pub icons: Option<String>,
    /// `CODING_CREW_ICONS`, when it names a set.
    pub env_icons: Option<String>,
}

/// A value of the file the tab edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Round,
    /// An agent's values, by the role its table names.
    AgentHarness(Role),
    AgentModel(Role),
    AgentEffort(Role),
    StepName(usize),
    StepRole(usize),
    StepGates(usize),
    Theme,
    Icons,
    Sort,
    Reverse,
    BacklogSort,
    BacklogReverse,
}

/// How a value is edited, which decides whether it is picked from a list or
/// typed, and how it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// One of a list of words, picked from a list and written as a string.
    Choice,
    /// `true` or `false`, picked from a list.
    Bool,
    /// A whole number, typed inline.
    Number,
    /// A word, typed inline and written as a string.
    Text,
    /// A list of gates, typed inline as TOML.
    Gates,
}

impl Field {
    /// The section the value sits in, and its table's place among an array's.
    fn place(self) -> (&'static str, Option<usize>) {
        match self {
            Field::Round => ("", None),
            Field::AgentHarness(_) | Field::AgentModel(_) | Field::AgentEffort(_) => {
                ("agents", None)
            }
            Field::StepName(index) | Field::StepRole(index) | Field::StepGates(index) => {
                ("order", Some(index))
            }
            Field::Theme | Field::Icons => ("raul", None),
            Field::Sort | Field::Reverse => ("raul.tasks", None),
            Field::BacklogSort | Field::BacklogReverse => ("raul.backlog", None),
        }
    }

    /// The key the file names the value by.
    fn key(self) -> &'static str {
        match self {
            Field::Round => "round_limit",
            Field::StepRole(_) => "role",
            Field::AgentHarness(_) => "harness",
            Field::AgentModel(_) => "model",
            Field::AgentEffort(_) => "effort",
            Field::StepName(_) => "step",
            Field::StepGates(_) => "gates",
            Field::Theme => "theme",
            Field::Icons => "icons",
            Field::Sort | Field::BacklogSort => "sort",
            Field::Reverse | Field::BacklogReverse => "reverse",
        }
    }

    /// The value's id: its TOML path, which the cursor and the window name it
    /// by. `agents.0.model` is the model of the first agent.
    fn id(self) -> String {
        if let Some(role) = self.role() {
            return format!("agents.{}.{}", role.as_str(), self.key());
        }
        let (section, index) = self.place();
        match (section, index) {
            ("", _) => self.key().to_string(),
            (section, Some(index)) => format!("{section}.{index}.{}", self.key()),
            (section, None) => format!("{section}.{}", self.key()),
        }
    }

    /// The role of an agent's value: the table the value sits in.
    fn role(self) -> Option<Role> {
        match self {
            Field::AgentHarness(role) | Field::AgentModel(role) | Field::AgentEffort(role) => {
                Some(role)
            }
            _ => None,
        }
    }

    fn kind(self) -> Kind {
        match self {
            Field::Round => Kind::Number,
            Field::Reverse | Field::BacklogReverse => Kind::Bool,
            Field::Theme
            | Field::Icons
            | Field::Sort
            | Field::BacklogSort
            | Field::AgentHarness(_)
            | Field::AgentEffort(_)
            | Field::StepRole(_) => Kind::Choice,
            Field::AgentModel(_) | Field::StepName(_) => Kind::Text,
            Field::StepGates(_) => Kind::Gates,
        }
    }

    /// The words a choice or a boolean takes, in the order the picker lists
    /// them. A model is the harness's models with `type an id…` last; an effort
    /// is the levels its model takes, or, for a model the catalogue does not
    /// list, the harness's levels, `none` and `type a level…`; when the levels
    /// cannot be read, `type a level…` alone.
    fn options(self, config: &Config, levels: &Levels, themes: &[String]) -> Vec<String> {
        let words = |words: &[&str]| words.iter().map(|word| word.to_string()).collect();
        match self {
            // The presets, then the theme files under the home.
            Field::Theme => themes.to_vec(),
            Field::Icons => IconSet::ALL
                .iter()
                .map(|set| set.name().to_string())
                .collect(),
            Field::Sort => Key::ALL.iter().map(|key| key.name().to_string()).collect(),
            Field::BacklogSort => backlog::Key::ALL
                .iter()
                .map(|key| key.name().to_string())
                .collect(),
            Field::StepRole(_) => words(&ROLES),
            Field::AgentHarness(_) => words(&harness::names()),
            Field::AgentModel(role) => {
                let listed = agent_of(config, role)
                    .and_then(|agent| levels.catalog(&agent.harness))
                    .map(|catalog| catalog.ids().into_iter().map(str::to_string).collect());
                let mut models: Vec<String> = listed.unwrap_or_default();
                models.push(TYPE_AN_ID.to_string());
                models
            }
            Field::AgentEffort(role) => match agent_of(config, role) {
                Some(agent) if agent.model.is_empty() => Vec::new(),
                Some(agent) => match levels.catalog(&agent.harness) {
                    Some(catalog) => match catalog.efforts_of(&agent.model) {
                        Some(levels) => levels.to_vec(),
                        None => catalog.unlisted_choices(),
                    },
                    // The levels are not read: a typed one is all that is offered.
                    None => vec![TYPE_A_LEVEL.to_string()],
                },
                None => Vec::new(),
            },
            Field::Reverse | Field::BacklogReverse => words(&BOOLEANS),
            _ => Vec::new(),
        }
    }

    /// The value as the text it is edited and compared in: a word without its
    /// quotes, a number, `true`, or a list of gates as TOML.
    fn text(self, config: &Config) -> String {
        let step = |index: usize| config.order.get(index);
        match self {
            Field::Round => config.round_limit.to_string(),
            Field::AgentHarness(role) => {
                agent_of(config, role).map_or_else(String::new, |a| a.harness.clone())
            }
            Field::AgentModel(role) => {
                agent_of(config, role).map_or_else(String::new, |a| a.model.clone())
            }
            Field::AgentEffort(role) => agent_of(config, role)
                .and_then(|a| {
                    a.effort
                        .as_deref()
                        .map(|effort| effort_word(effort).to_string())
                })
                .unwrap_or_default(),
            Field::StepName(index) => step(index).map_or_else(String::new, |s| s.step.clone()),
            Field::StepRole(index) => {
                step(index).map_or_else(String::new, |s| s.role.as_str().to_string())
            }
            Field::StepGates(index) => {
                step(index).map_or_else(String::new, |s| gates_text(&s.gates))
            }
            Field::Theme => config.raul.theme.clone(),
            Field::Icons => config.raul.icons.clone(),
            Field::Sort => config.raul.tasks.sort.clone(),
            Field::Reverse => config.raul.tasks.reverse.to_string(),
            Field::BacklogSort => config.raul.backlog.sort.clone(),
            Field::BacklogReverse => config.raul.backlog.reverse.to_string(),
        }
    }

    /// The value as the file writes it, from its text.
    fn literal(self, text: &str) -> String {
        match self.kind() {
            Kind::Choice | Kind::Text => quote(text),
            Kind::Bool | Kind::Number | Kind::Gates => text.to_string(),
        }
    }

    /// Check a text and write it into `config`. The error is the reason the
    /// text is not a value the file can hold, in words. A model's effort is
    /// kept only when the model takes it, as `levels` say.
    fn apply(
        self,
        config: &mut Config,
        text: &str,
        levels: &Levels,
        themes: &[String],
    ) -> Result<(), String> {
        let text = text.trim();
        match self {
            Field::Round => {
                let value: u32 = text
                    .parse()
                    .map_err(|_| "round_limit is a whole number".to_string())?;
                if value == 0 {
                    return Err("round_limit must be at least 1".to_string());
                }
                config.round_limit = value;
            }
            Field::AgentHarness(role) => {
                let name = choice(text, &self.options(config, levels, themes))?;
                if let Some(agent) = agent_mut(config, role) {
                    // A harness whose models are read switches as hugo's does:
                    // the model and the effort stay only where it lists them.
                    match (harness::find(&name), levels.catalog(&name)) {
                        (Some(target), Some(catalog)) => switch_harness(agent, target, catalog),
                        _ => agent.harness = name,
                    }
                }
            }
            Field::AgentModel(role) => {
                let model = model_id(text)?;
                if let Some(agent) = agent_mut(config, role) {
                    let model_levels = levels
                        .catalog(&agent.harness)
                        .and_then(|catalog| catalog.efforts_of(&model))
                        .map(<[String]>::to_vec);
                    if !keeps_effort(agent.effort.as_deref(), model_levels.as_deref()) {
                        agent.effort = None;
                    }
                    agent.model = model;
                }
            }
            Field::AgentEffort(role) => {
                // The levels are the model's, when they have been read. A model
                // the catalogue does not list takes any one word as a level, and
                // `none` on it is no effort at all.
                let listed = agent_of(config, role)
                    .and_then(|agent| levels.of(agent))
                    .is_some();
                let effort = if listed {
                    choice(text, &self.options(config, levels, themes))?
                } else {
                    let level = filled(text, "effort")?;
                    if !is_typed_level(&level) {
                        return Err("a level is one word, with no `#`".to_string());
                    }
                    level
                };
                if let Some(agent) = agent_mut(config, role) {
                    agent.effort = Some(stored_effort(&effort, listed));
                }
            }
            Field::StepName(index) => {
                let name = filled(text, "step")?;
                if let Some(step) = config.order.get_mut(index) {
                    step.step = name;
                }
            }
            Field::StepRole(index) => {
                let name = choice(text, &self.options(config, levels, themes))?;
                if let (Some(step), Some(role)) = (config.order.get_mut(index), role_of(&name)) {
                    step.role = role;
                }
            }
            Field::StepGates(index) => {
                let gates = gates_from_text(text)
                    .map_err(|error| format!("not a list of gates: {error}"))?;
                if let Some(step) = config.order.get_mut(index) {
                    step.gates = gates;
                }
            }
            Field::Theme => {
                config.raul.theme = choice(text, &self.options(config, levels, themes))?
            }
            Field::Icons => {
                config.raul.icons = choice(text, &self.options(config, levels, themes))?
            }
            Field::Sort => {
                config.raul.tasks.sort = choice(text, &self.options(config, levels, themes))?
            }
            Field::Reverse => {
                config.raul.tasks.reverse =
                    choice(text, &self.options(config, levels, themes))? == "true";
            }
            Field::BacklogSort => {
                config.raul.backlog.sort = choice(text, &self.options(config, levels, themes))?
            }
            Field::BacklogReverse => {
                config.raul.backlog.reverse =
                    choice(text, &self.options(config, levels, themes))? == "true";
            }
        }
        Ok(())
    }
}

/// The text, when it is not empty.
fn filled(text: &str, name: &str) -> Result<String, String> {
    if text.is_empty() {
        Err(format!("{name} is empty"))
    } else {
        Ok(text.to_string())
    }
}

/// The option the text names, or the reason it names none.
fn choice(text: &str, options: &[String]) -> Result<String, String> {
    options
        .iter()
        .find(|option| option.as_str() == text)
        .cloned()
        .ok_or_else(|| format!("{text} is not one of {}", options.join(" · ")))
}

/// A model id: one word, as the harness names it. Its effort is the agent's
/// own setting, so a `#` is not part of it. The catalogue is hugo's, so only
/// the shape is checked here.
fn model_id(text: &str) -> Result<String, String> {
    let shaped = !text.is_empty() && !text.chars().any(|c| c.is_whitespace() || c == '#');
    if shaped {
        Ok(text.to_string())
    } else {
        Err("a model is one word; its effort is set beside it".to_string())
    }
}

/// The role a word names.
fn role_of(name: &str) -> Option<Role> {
    Role::parse(name).ok()
}

/// The agent whose table is `role`, when the configuration holds one.
fn agent_of(config: &Config, role: Role) -> Option<&Agent> {
    config.agents.iter().find(|agent| agent.role == role)
}

/// The agent whose table is `role`, to be changed.
fn agent_mut(config: &mut Config, role: Role) -> Option<&mut Agent> {
    config.agents.iter_mut().find(|agent| agent.role == role)
}

/// A value being typed in: its field, and the text typed so far.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Edit {
    field: Field,
    text: String,
}

/// A choice open in the picker: the value it sets, the words it lists, the
/// cursor on one of them, and the draft as it was before the pick opened, which
/// esc restores.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pick {
    field: Field,
    options: Vec<String>,
    cursor: usize,
    before: Config,
}

/// What a question about unsaved changes asks: whether to quit, or to reload
/// the file and drop the draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Quit,
    Reload,
}

/// The Settings tab's state: the file as it reads, the draft being edited, and
/// what the pane says about them.
#[derive(Debug)]
pub struct Panel {
    /// The home folder the file is under, when there is one.
    home: Option<PathBuf>,
    /// The file's path, when there is one.
    path: Option<PathBuf>,
    /// The path as the pane names it: `~/.config/coding-crew/config.toml`.
    label: String,
    /// The file, open for a save. `None` when it cannot be used: the tab is
    /// read-only then.
    file: Option<ConfigFile>,
    /// Why the file cannot be used, in one line. The defaults are in use.
    problem: Option<String>,
    /// The file's lines, as they are on disk.
    text: Vec<String>,
    /// What the file holds, as it was read or last saved.
    saved: Config,
    /// The configuration being edited. The look is previewed from it.
    draft: Config,
    /// The Tasks order the window last took from the draft.
    applied: Order,
    /// The Backlog order the window last took from the draft.
    applied_backlog: BacklogOrder,
    /// The value being typed in, when one is.
    edit: Option<Edit>,
    /// The choice open in the picker, when one is.
    pick: Option<Pick>,
    /// Why the last save was refused, or what the picker said, in a line.
    notice: Option<String>,
    /// Which theme could not be read, in a line. It has a field of its own,
    /// so a refusal keeps the line it wrote.
    theme_notice: Option<String>,
    /// The file changed on disk since it was read: a reload is offered.
    stale: bool,
    /// A question about unsaved changes is open: the footer asks it.
    asking: Option<Ask>,
    /// The values the command line and the environment name.
    overrides: Overrides,
    /// The levels each harness's models take, as the reads so far have said.
    levels: Levels,
    /// The themes on offer: the presets, then the theme files under the home.
    themes: Vec<String>,
    /// How a harness's models are read. The window reads them with the
    /// catalogue's bounded read; a test stands its own in.
    reader: fn(&Harness) -> Result<Catalog, String>,
}

impl Panel {
    /// The panel of the file under `home`. The defaults are written first when
    /// the file is absent, as hugo writes them. With no home there is no file:
    /// the defaults are shown, read-only.
    pub fn open(home: Option<&Path>, overrides: Overrides) -> Self {
        let defaults = raul_defaults();
        let mut panel = Panel {
            home: home.map(Path::to_path_buf),
            path: None,
            label: "config.toml".to_string(),
            file: None,
            problem: None,
            text: Vec::new(),
            saved: defaults.clone(),
            draft: defaults,
            applied: Order::default(),
            applied_backlog: BacklogOrder::default(),
            edit: None,
            pick: None,
            notice: None,
            theme_notice: None,
            stale: false,
            asking: None,
            overrides,
            levels: Levels::new(),
            themes: theme_names(home),
            reader: Catalog::read,
        };
        let Some(home) = home else {
            panel.problem =
                Some("no home folder holds config.toml: the defaults are in use".to_string());
            return panel;
        };
        let path = config_path(home);
        panel.label = label(home, &path);
        match crate::config::open_file(home, &path) {
            Ok(file) => {
                panel.saved = file.config().clone();
                panel.draft = panel.saved.clone();
                // A file that names no sort opens in the default order, so
                // the draft holds that default until a key is picked.
                if !file.assigns("raul.tasks", "sort") {
                    let sort = Order::default().key.name().to_string();
                    panel.saved.raul.tasks.sort = sort.clone();
                    panel.draft.raul.tasks.sort = sort;
                }
                panel.file = Some(file);
            }
            Err(problem) => panel.problem = Some(problem),
        }
        panel.text = read_lines(&path);
        panel.path = Some(path);
        panel.applied = panel.order();
        panel.applied_backlog = panel.backlog_order();
        panel
    }

    /// The pane's title: the path, and the state of the file.
    pub fn title(&self) -> String {
        let state = if self.read_only() {
            " · read-only"
        } else if self.unsaved() {
            " · ● modified"
        } else {
            ""
        };
        format!("{}{state}", self.label)
    }

    /// Whether the draft differs from what the file holds.
    pub fn unsaved(&self) -> bool {
        self.draft != self.saved
    }

    /// Whether the file cannot be used, so nothing is written.
    pub fn read_only(&self) -> bool {
        self.file.is_none()
    }

    /// Whether a value is being typed in.
    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }

    /// Whether a choice is open in the picker.
    pub fn picking(&self) -> bool {
        self.pick.is_some()
    }

    /// The index of the choice the picker's cursor is on, when one is open.
    pub fn pick_cursor(&self) -> Option<usize> {
        self.pick.as_ref().map(|pick| pick.cursor)
    }

    /// The text being typed in, for a key to add to or erase from.
    pub fn typing(&mut self) -> Option<&mut String> {
        self.edit.as_mut().map(|edit| &mut edit.text)
    }

    /// Whether a question about unsaved changes is waiting for an answer.
    pub fn asking(&self) -> bool {
        self.asking.is_some()
    }

    /// The question waiting for an answer, when one is.
    pub fn asked(&self) -> Option<Ask> {
        self.asking
    }

    /// Ask before dropping the unsaved changes: the footer offers to save, then
    /// to drop them by quitting or reloading, or to stay.
    pub fn ask(&mut self, ask: Ask) {
        self.asking = Some(ask);
    }

    /// Stay, after a question about unsaved changes.
    pub fn stay(&mut self) {
        self.asking = None;
    }

    /// The line the last refused save or change says, when there is one.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// The line the theme that could not be read says, when there is one.
    ///
    /// It is a line of its own: the refusal a save wrote keeps the line it
    /// wrote, and the theme's own line says what the theme is.
    pub fn theme_notice(&self) -> Option<&str> {
        self.theme_notice.as_deref()
    }

    /// Whether the file changed on disk since it was read.
    pub fn stale(&self) -> bool {
        self.stale
    }

    /// The theme the window paints with: the flag's, then the draft's.
    ///
    /// A theme that cannot be read is named on the pane's own line, and the
    /// window keeps the theme it last painted: `None` says so. The line is
    /// the theme's own: a refusal a save wrote keeps the line it wrote.
    pub fn theme(&mut self) -> Option<Theme> {
        let name = self
            .overrides
            .theme
            .clone()
            .unwrap_or_else(|| self.draft.raul.theme.clone());
        match theme_of(self.home.as_deref(), &name) {
            Ok(theme) => {
                self.theme_notice = None;
                Some(theme)
            }
            Err(error) => {
                self.theme_notice = Some(error.line());
                None
            }
        }
    }

    /// The icon set the window draws: the flag's, the environment's, then the
    /// draft's.
    pub fn icons(&self) -> IconSet {
        self.overrides
            .icons
            .iter()
            .chain(self.overrides.env_icons.iter())
            .find_map(|name| IconSet::from_name(name))
            .or_else(|| IconSet::from_name(&self.draft.raul.icons))
            .unwrap_or(IconSet::Nerd)
    }

    /// The Tasks order the draft holds. A file that names no sort holds the
    /// default order, as `config::resolve` reads it, until a key is picked. A
    /// key the file names that raul cannot use is the default too.
    fn order(&self) -> Order {
        Order {
            key: Key::from_name(&self.draft.raul.tasks.sort).unwrap_or_default(),
            reverse: self.draft.raul.tasks.reverse,
        }
    }

    /// The Tasks order the draft holds, when it is not the one the window last
    /// took. The window takes it, and the draft is then the window's.
    pub fn order_changed(&mut self) -> Option<Order> {
        let order = self.order();
        (order != self.applied).then(|| {
            self.applied = order;
            order
        })
    }

    /// The Backlog order the draft holds. A key the file names that raul
    /// cannot use is the default too.
    fn backlog_order(&self) -> BacklogOrder {
        BacklogOrder {
            key: BacklogKey::from_name(&self.draft.raul.backlog.sort).unwrap_or_default(),
            reverse: self.draft.raul.backlog.reverse,
        }
    }

    /// The Backlog order the draft holds, when it is not the one the window
    /// last took.
    pub fn backlog_order_changed(&mut self) -> Option<BacklogOrder> {
        let order = self.backlog_order();
        (order != self.applied_backlog).then(|| {
            self.applied_backlog = order;
            order
        })
    }

    /// The cursor's ids, in the order the pane shows them: one per value, and
    /// one per value in an inline table's line. A read-only file's ids are its
    /// lines.
    pub fn ids(&self) -> Vec<String> {
        self.parts()
            .iter()
            .flat_map(|part| part.stops.iter().cloned())
            .collect()
    }

    /// Start the value at `id`. A choice opens the picker, with the cursor on
    /// the choice in force; a model opens the picker too, and its last entry
    /// types an id. A word or a number is typed in. Nothing starts for a value
    /// that is none of these.
    pub fn begin(&mut self, id: &str) {
        let Some(field) = self.field_at(id) else {
            return;
        };
        if matches!(field, Field::AgentModel(_))
            || matches!(field.kind(), Kind::Choice | Kind::Bool)
        {
            self.open_pick(field);
            return;
        }
        self.edit = Some(Edit {
            field,
            text: field.text(&self.draft),
        });
    }

    /// Open the picker on a field's choices. The models and levels it lists
    /// are read first, when they are not known yet; a read that fails says why
    /// and leaves `type an id…` or `type a level…` as the only entry.
    fn open_pick(&mut self, field: Field) {
        // The themes on offer are read again: a theme file the human has
        // written since the window opened is in the list.
        self.themes = theme_names(self.home.as_deref());
        let mut read_error = None;
        match field {
            Field::AgentModel(role) | Field::AgentEffort(role) => {
                let harness = agent_of(&self.draft, role).map(|agent| agent.harness.clone());
                if let Some(harness) = harness
                    && let Err(error) = self.load(&harness)
                {
                    read_error = Some(error);
                }
            }
            _ => {}
        }
        if let Some(error) = &read_error {
            self.notice = Some(format!("the model catalog cannot be read: {error}"));
        }
        let options = field.options(&self.draft, &self.levels, &self.themes);
        if options.is_empty() {
            self.notice = Some(match field {
                Field::AgentEffort(role) => match agent_of(&self.draft, role) {
                    Some(agent) if agent.model.is_empty() => "pick a model first".to_string(),
                    Some(agent) => format!("{} takes no effort level", agent.model),
                    None => "no effort to pick".to_string(),
                },
                _ => "nothing to pick".to_string(),
            });
            return;
        }
        let current = field.text(&self.draft);
        let cursor = options
            .iter()
            .position(|option| *option == current)
            .unwrap_or(0);
        self.pick = Some(Pick {
            field,
            options,
            cursor,
            before: self.draft.clone(),
        });
    }

    /// Read a harness's models, unless they are known: the levels of its models
    /// are then known for the rest of the session.
    fn load(&mut self, name: &str) -> Result<(), String> {
        if self.levels.catalog(name).is_some() {
            return Ok(());
        }
        let target = harness::find(name).ok_or_else(|| format!("{name} is not a harness"))?;
        let catalog = (self.reader)(target)?;
        self.levels.insert(name, catalog);
        Ok(())
    }

    /// Move the pick's cursor by `step`, clamped to its list, and preview the
    /// choice under it in the draft.
    pub fn step_pick(&mut self, step: isize) {
        let Some(pick) = self.pick.as_mut() else {
            return;
        };
        let last = pick.options.len().saturating_sub(1) as isize;
        pick.cursor = (pick.cursor as isize + step).clamp(0, last) as usize;
        let option = &pick.options[pick.cursor];
        // `type an id…` and `type a level…` are not values: they preview nothing.
        if option == TYPE_AN_ID || option == TYPE_A_LEVEL {
            return;
        }
        let mut draft = pick.before.clone();
        if pick
            .field
            .apply(&mut draft, option, &self.levels, &self.themes)
            .is_ok()
        {
            self.draft = draft;
        }
        self.notice = None;
    }

    /// Keep the choice under the pick's cursor, and close the pick. A pick that
    /// opened on a value outside its list has no preview yet, so the cursor's
    /// choice is applied here, as `step_pick` would apply it.
    pub fn keep_pick(&mut self) {
        let Some(pick) = self.pick.take() else {
            return;
        };
        let option = pick.options[pick.cursor].clone();
        if option == TYPE_AN_ID || option == TYPE_A_LEVEL {
            // The model is typed in, from the model in force; a level is typed
            // in from nothing.
            self.draft = pick.before.clone();
            let text = if option == TYPE_A_LEVEL {
                String::new()
            } else {
                pick.field.text(&self.draft)
            };
            self.edit = Some(Edit {
                field: pick.field,
                text,
            });
            return;
        }
        if let Field::AgentHarness(_) = pick.field
            && let Err(error) = self.load(&option)
        {
            self.draft = pick.before;
            self.notice = Some(format!("the model catalog cannot be read: {error}"));
            return;
        }
        let mut draft = pick.before.clone();
        if pick
            .field
            .apply(&mut draft, &option, &self.levels, &self.themes)
            .is_ok()
        {
            self.draft = draft;
        }
    }

    /// Drop the pick: the draft is what it was before the pick opened, and so
    /// is the order the window last took from it — a previewed order is not one
    /// the drop hands back.
    pub fn drop_pick(&mut self) {
        if let Some(pick) = self.pick.take() {
            self.draft = pick.before;
            self.applied = self.order();
            self.applied_backlog = self.backlog_order();
        }
    }

    /// Keep the value being typed in, when the file can hold it. A value it
    /// cannot hold stays open, with its reason on its line.
    pub fn keep(&mut self) {
        let Some(edit) = self.edit.as_ref() else {
            return;
        };
        let mut draft = self.draft.clone();
        if edit
            .field
            .apply(&mut draft, &edit.text, &self.levels, &self.themes)
            .is_ok()
        {
            self.draft = draft;
            self.edit = None;
        }
    }

    /// Drop the value being typed in: the draft keeps what it held.
    pub fn drop_edit(&mut self) {
        self.edit = None;
    }

    /// Drop the unsaved changes: the draft is what the file holds.
    pub fn undo(&mut self) {
        self.draft = self.saved.clone();
        self.edit = None;
        self.notice = None;
        self.asking = None;
    }

    /// Write the draft into the file. Returns whether it was written.
    ///
    /// A save is refused when a value is not one the file can hold, when there
    /// is no file, and when the file changed on disk since it was read.
    pub fn save(&mut self) -> bool {
        if let Some(reason) = self.first_reason() {
            self.notice = Some(format!("not saved: {reason}"));
            return false;
        }
        // A file that names no sort holds raul's default order. It does not
        // name `sort` until a key is picked: the default stands in for core's
        // key default, and picking that key back needs the key written first.
        let unnamed = self
            .file
            .as_ref()
            .is_some_and(|file| !file.assigns("raul.tasks", "sort"));
        let mut config = self.draft.clone();
        let core_default = Config::default().raul.tasks.sort;
        let raul_default = Order::default().key.name().to_string();
        let mut first = None;
        if unnamed {
            if config.raul.tasks.sort == raul_default {
                config.raul.tasks.sort = core_default.clone();
            } else if config.raul.tasks.sort == core_default {
                let mut bridge = self.saved.clone();
                bridge.raul.tasks.sort = raul_default;
                first = Some(bridge);
            }
        }
        let Some(file) = self.file.as_mut() else {
            self.notice = Some("not saved: the file cannot be read".to_string());
            return false;
        };
        let written = match first {
            Some(bridge) => file.save(&bridge).and_then(|()| file.save(&config)),
            None => file.save(&config),
        };
        match written {
            Ok(()) => {
                self.saved = self.draft.clone();
                self.notice = None;
                self.stale = false;
                self.edit = None;
                if let Some(path) = &self.path {
                    self.text = read_lines(path);
                }
                true
            }
            Err(ConfigError::Changed { .. }) => {
                self.notice = Some("the file changed on disk".to_string());
                self.stale = true;
                false
            }
            Err(error) => {
                self.notice = Some(format!("not saved: {error}"));
                false
            }
        }
    }

    /// Read the file again. The draft and the unsaved changes become the file's.
    pub fn reload(&mut self) {
        let applied = self.applied;
        let applied_backlog = self.applied_backlog;
        *self = Panel::open(self.home.as_deref(), self.overrides.clone());
        self.applied = applied;
        self.applied_backlog = applied_backlog;
    }

    /// Why a text is not a value the file can hold, when it is not.
    fn reason(&self, field: Field, text: &str) -> Option<String> {
        field
            .apply(&mut self.draft.clone(), text, &self.levels, &self.themes)
            .err()
    }

    /// Whether a value is one the save checks. A value the draft holds as the
    /// file does is not checked: the file holds it already, so a row the file
    /// leaves out does not refuse a save that changes another row. An effort
    /// that is none is no reason either: a model may take no level, and a pick
    /// of one clears the effort it had. The pane draws a reason for the values
    /// this says are checked; the text of an open edit is drawn with its reason
    /// whatever this says, since `keep()` refuses it on its own.
    fn checks(&self, field: Field, text: &str) -> bool {
        let unchanged = text == field.text(&self.saved);
        let no_effort = matches!(field, Field::AgentEffort(_)) && text.is_empty();
        !(unchanged || no_effort)
    }

    /// The first changed value of the draft the file cannot hold, and why.
    fn first_reason(&self) -> Option<String> {
        self.parts().iter().find_map(|part| match &part.shape {
            Shape::Value { field, .. } => self.field_reason(*field),
            Shape::Inline { entries, .. } => entries
                .iter()
                .find_map(|entry| self.field_reason(entry.field)),
            Shape::Text(..) | Shape::Toml(_) => None,
        })
    }

    /// Why a field's value in the draft cannot be held, when it changed.
    fn field_reason(&self, field: Field) -> Option<String> {
        let text = field.text(&self.draft);
        if !self.checks(field, &text) {
            return None;
        }
        self.reason(field, &text)
    }

    /// The value at a cursor id.
    fn field_at(&self, id: &str) -> Option<Field> {
        self.parts().iter().find_map(|part| {
            if !part.stops.iter().any(|stop| stop == id) {
                return None;
            }
            match &part.shape {
                Shape::Value { field, .. } => Some(*field),
                Shape::Inline { entries, .. } => entries
                    .iter()
                    .find(|entry| entry.field.id() == id)
                    .map(|entry| entry.field),
                Shape::Text(..) | Shape::Toml(_) => None,
            }
        })
    }

    /// The lines of the pane, as the file has them, or as the read-only view
    /// has them.
    fn parts(&self) -> Vec<Part> {
        match &self.problem {
            Some(problem) => self.read_only_parts(problem),
            None => self.file_parts(),
        }
    }

    /// The read-only view: the problem, the file as it is, and the defaults in
    /// use. Every line is a cursor stop, so the window scrolls them.
    fn read_only_parts(&self, problem: &str) -> Vec<Part> {
        let mut shapes = vec![Shape::Text(problem.to_string(), Paint::Error)];
        if self.path.is_some() {
            shapes.push(Shape::Text(
                "the file, as it is:".to_string(),
                Paint::Strong,
            ));
            shapes.extend(self.text.iter().map(|line| Shape::Toml(line.clone())));
            shapes.push(Shape::Text(String::new(), Paint::Dim));
        }
        shapes.push(Shape::Text(
            "the defaults in use:".to_string(),
            Paint::Strong,
        ));
        let defaults = raul_defaults().to_toml();
        shapes.extend(
            defaults
                .lines()
                .map(|line| Shape::Text(line.to_string(), Paint::Dim)),
        );
        shapes
            .into_iter()
            .enumerate()
            .map(|(index, shape)| Part {
                shape,
                stops: vec![format!("line:{index}")],
                section: LINES.to_string(),
            })
            .collect()
    }

    /// The file's lines. A line that assigns a value the tab edits is a value
    /// and a cursor stop, and an inline table's line is a stop for each value
    /// on it; every other line is text. The values the file leaves out follow
    /// the lines: see `absent_parts`.
    fn file_parts(&self) -> Vec<Part> {
        // The warnings come first, above the file's own lines: each names what
        // the file says that the flow does not run as written.
        let mut parts: Vec<Part> = self
            .warnings()
            .into_iter()
            .map(|warning| Part {
                shape: Shape::Text(warning, Paint::Warn),
                stops: Vec::new(),
                section: TOP.to_string(),
            })
            .collect();
        let mut place = Place::default();
        let mut agents = 0;
        let mut steps = 0;
        let crew = array_roles(&self.text);
        let in_string = string_continuations(&self.text);
        for (raw, continued) in self.text.iter().zip(in_string) {
            let trimmed = raw.trim();
            let shape = if continued {
                Shape::Toml(raw.clone())
            } else if trimmed.starts_with('[') {
                place = header(trimmed, &mut agents, &mut steps, &crew);
                Shape::Toml(raw.clone())
            } else if let Some(entries) = inline_table(trimmed, &place) {
                Shape::Inline {
                    line: trimmed.to_string(),
                    entries,
                }
            } else if let Some((field, key, value)) = assignment(trimmed, &place) {
                let (value, comment) = split_comment(value.trim_start());
                Shape::Value {
                    field,
                    key: key.to_string(),
                    value: value.to_string(),
                    comment: comment.map(str::to_string),
                }
            } else {
                Shape::Toml(raw.clone())
            };
            let stops = shape.stops();
            let section = if place.name.is_empty() {
                TOP.to_string()
            } else if place.name.starts_with("agents.") {
                // An agent's table is one group: the agents, whatever their roles.
                "agents".to_string()
            } else {
                place.name.clone()
            };
            parts.push(Part {
                shape,
                stops,
                section,
            });
        }
        // A missing harness or effort is a row all the same: an empty one, after
        // the table's last value, so it can be set and saved. The lines are
        // parts one for one, after the warnings.
        let offset = parts.len() - self.text.len();
        for block in agent_blocks(&self.text).iter().rev() {
            let at = offset + block.last + 1;
            let missing = [
                Field::AgentHarness(block.role),
                Field::AgentEffort(block.role),
            ]
            .into_iter()
            .filter(|field| !block.fields.contains(field));
            for (rows, field) in missing.enumerate() {
                let current = field.text(&self.saved);
                parts.insert(
                    at + rows,
                    Part {
                        shape: Shape::Value {
                            field,
                            key: field.key().to_string(),
                            value: if current.is_empty() {
                                String::new()
                            } else {
                                field.literal(&current)
                            },
                            comment: None,
                        },
                        stops: vec![field.id()],
                        section: "agents".to_string(),
                    },
                );
            }
        }
        parts.extend(self.absent_parts());
        parts
    }

    /// The warnings the file carries, as the configuration names them.
    fn warnings(&self) -> Vec<String> {
        self.file
            .as_ref()
            .map(ConfigFile::warnings)
            .unwrap_or_default()
    }

    /// The `[raul]` values the file leaves out, drawn after its lines as the
    /// defaults in use. Each is a cursor stop: a change to one is saved into
    /// the file, which adds the key.
    fn absent_parts(&self) -> Vec<Part> {
        let absent: Vec<Field> = RAUL_VALUES
            .into_iter()
            .filter(|field| self.absent(*field))
            .collect();
        if absent.is_empty() {
            return Vec::new();
        }
        let defaults = raul_defaults();
        let mut parts = vec![
            Part {
                shape: Shape::Text(String::new(), Paint::Dim),
                stops: Vec::new(),
                section: TOP.to_string(),
            },
            Part {
                shape: Shape::Text(
                    "# not in the file: the defaults in use".to_string(),
                    Paint::Dim,
                ),
                stops: Vec::new(),
                section: TOP.to_string(),
            },
        ];
        let mut section = "";
        for field in absent {
            let (name, _) = field.place();
            if name != section {
                section = name;
                parts.push(Part {
                    shape: Shape::Text(format!("[{name}]"), Paint::Dim),
                    stops: Vec::new(),
                    section: name.to_string(),
                });
            }
            parts.push(Part {
                shape: Shape::Value {
                    field,
                    key: field.key().to_string(),
                    value: field.literal(&field.text(&defaults)),
                    comment: None,
                },
                stops: vec![field.id()],
                section: name.to_string(),
            });
        }
        parts
    }

    /// Whether the file leaves one of raul's values out: it assigns the key in
    /// no form. Only those values have defaults drawn in place of a line.
    fn absent(&self, field: Field) -> bool {
        if let Field::AgentHarness(role) | Field::AgentEffort(role) = field {
            return self.file.is_some()
                && agent_blocks(&self.text)
                    .iter()
                    .any(|block| block.role == role && !block.fields.contains(&field));
        }
        let (section, _) = field.place();
        RAUL_VALUES.contains(&field)
            && self
                .file
                .as_ref()
                .is_some_and(|file| !file.assigns(section, field.key()))
    }

    /// The blocks the pane draws: each cursor stop with the lines above it that
    /// belong to it, its own line, and the reason it is not kept. An inline
    /// table's line is one block whose stops are the values on it.
    fn blocks(
        &self,
        width: usize,
        theme: &Theme,
        icons: IconSet,
        selected: Option<&str>,
    ) -> Vec<Block> {
        let mut blocks: Vec<Block> = Vec::new();
        let mut pending: Vec<Line<'static>> = Vec::new();
        for part in self.parts() {
            let mine = part
                .stops
                .iter()
                .any(|stop| Some(stop.as_str()) == selected);
            let (line, reasons, columns) = self.paint(&part, width, theme, selected);
            let inline = matches!(&part.shape, Shape::Inline { .. });
            let main = if !part.stops.is_empty() {
                if inline {
                    // The cursor highlights the value, not the whole line: the
                    // bar marks the line, and `inline_line` tinted the value.
                    if mine {
                        let mut spans = vec![view::bar(true, icons, theme)];
                        spans.extend(line.spans);
                        Line::from(spans)
                    } else {
                        indented(line)
                    }
                } else {
                    view::barred(line, width, mine, icons, theme)
                }
            } else {
                indented(line)
            };
            let mut lines = vec![main];
            let mut reason_stops = Vec::with_capacity(reasons.len());
            for (stop, reason) in reasons {
                lines.push(indented(reason));
                reason_stops.push(stop);
            }
            if !part.stops.is_empty() {
                let mut all = std::mem::take(&mut pending);
                let own = all.len()..all.len() + lines.len();
                all.extend(lines);
                blocks.push(Block {
                    lines: all,
                    stops: part.stops,
                    columns,
                    section: part.section,
                    own,
                    reason_stops,
                });
            } else {
                pending.extend(lines);
            }
        }
        // Lines after the last value belong to it: the pane has no row for them.
        if !pending.is_empty() {
            match blocks.last_mut() {
                Some(last) => last.lines.extend(pending),
                None => blocks.push(Block {
                    lines: pending,
                    stops: Vec::new(),
                    columns: Vec::new(),
                    section: String::new(),
                    own: 0..0,
                    reason_stops: Vec::new(),
                }),
            }
        }
        blocks
    }

    /// One line of the pane, and the reason lines under it when there are any.
    fn paint(
        &self,
        part: &Part,
        width: usize,
        theme: &Theme,
        selected: Option<&str>,
    ) -> (
        Line<'static>,
        Vec<(usize, Line<'static>)>,
        Vec<std::ops::Range<usize>>,
    ) {
        let room = width.saturating_sub(BAR);
        match &part.shape {
            Shape::Text(text, paint) => (
                Line::from(Span::styled(cut_to(text, room), paint_of(*paint, theme))),
                Vec::new(),
                Vec::new(),
            ),
            Shape::Toml(text) => (
                Line::from(cut_spans(grammar_spans(text, theme), room)),
                Vec::new(),
                Vec::new(),
            ),
            Shape::Value {
                field,
                key,
                value,
                comment,
            } => {
                let (line, reason) =
                    self.value_line(*field, key, value, comment.as_deref(), room, theme);
                (
                    line,
                    reason.into_iter().map(|line| (0, line)).collect(),
                    Vec::new(),
                )
            }
            Shape::Inline { line, entries } => {
                self.inline_line(line, entries, selected, room, theme)
            }
        }
    }

    /// An inline table's line: the line as the file writes it, with each
    /// editable value a stop of its own. The cursor's value keeps its colour
    /// on the selection tint, and the rest of the line is not tinted. A
    /// reason line is drawn under it for a value the file cannot hold, with
    /// the offset of the stop it names.
    fn inline_line(
        &self,
        line: &str,
        entries: &[InlineEntry],
        selected: Option<&str>,
        room: usize,
        theme: &Theme,
    ) -> (
        Line<'static>,
        Vec<(usize, Line<'static>)>,
        Vec<std::ops::Range<usize>>,
    ) {
        let mut display = String::new();
        let mut last = 0;
        let mut slots: Vec<Slot> = Vec::with_capacity(entries.len());
        let mut edit_slot: Option<(std::ops::Range<usize>, Vec<Span<'static>>)> = None;
        for entry in entries {
            display.push_str(line.get(last..entry.range.start).unwrap_or_default());
            let start = display.len();
            let mut replacement = String::new();
            let mut edit_spans: Option<Vec<Span<'static>>> = None;
            let mut dim = false;
            if let Some(edit) = self.edit.as_ref().filter(|edit| edit.field == entry.field) {
                let quoted = entry.field.kind() == Kind::Text;
                let open = if quoted {
                    format!("\"{}", edit.text)
                } else {
                    edit.text.clone()
                };
                let mut spans = value_spans(entry.field.key(), &open, theme);
                for span in &spans {
                    replacement.push_str(&span.content);
                }
                replacement.push(' ');
                spans.push(Span::styled(
                    " ",
                    Style::default().add_modifier(Modifier::REVERSED),
                ));
                if quoted {
                    let style = theme.document_style(DocRole::SyntaxString);
                    replacement.push('"');
                    spans.push(Span::styled("\"", style));
                }
                edit_spans = Some(spans);
            } else {
                let current = entry.field.text(&self.draft);
                if current.is_empty() && self.takes_no_effort(entry.field) {
                    replacement.push('—');
                    dim = true;
                } else if entry.field.text(&self.saved) == current {
                    replacement.push_str(line.get(entry.range.clone()).unwrap_or_default());
                } else {
                    replacement.push_str(&self.written(entry.field, &current));
                }
            }
            display.push_str(&replacement);
            let end = display.len();
            if let Some(spans) = edit_spans {
                edit_slot = Some((start..end, spans));
            }
            slots.push(Slot {
                field: entry.field,
                range: start..end,
                dim,
            });
            last = entry.range.end;
        }
        display.push_str(line.get(last..).unwrap_or_default());

        let mut pieces: Vec<Piece> = Vec::new();
        let mut at = 0;
        for (text, class) in toml_tokens(&display, shared_syntax()) {
            let end = at + text.len();
            pieces.push(Piece {
                start: at,
                end,
                span: Span::styled(text, theme.document_style(token_role(class))),
            });
            at = end;
        }
        if at < display.len() {
            let rest = display[at..].to_string();
            let end = at + rest.len();
            pieces.push(Piece {
                start: at,
                end,
                span: Span::styled(rest, theme.document_style(DocRole::Text)),
            });
        }
        let mut bounds: Vec<usize> = Vec::new();
        for slot in &slots {
            bounds.push(slot.range.start);
            bounds.push(slot.range.end);
        }
        bounds.sort_unstable();
        bounds.dedup();
        pieces = split_pieces(pieces, &bounds);
        if let Some((range, spans)) = edit_slot {
            pieces.retain(|piece| piece.end <= range.start || piece.start >= range.end);
            let mut at = range.start;
            for span in spans {
                let end = at + span.content.len();
                pieces.push(Piece {
                    start: at,
                    end,
                    span,
                });
                at = end;
            }
            pieces.sort_by_key(|piece| piece.start);
        }
        for slot in &slots {
            if slot.dim {
                for piece in pieces
                    .iter_mut()
                    .filter(|piece| piece.start >= slot.range.start && piece.end <= slot.range.end)
                {
                    piece.span.style = theme.text.dim;
                }
            }
        }
        if let Some(id) = selected
            && let Some(slot) = slots.iter().find(|slot| slot.field.id() == id)
        {
            for piece in pieces
                .iter_mut()
                .filter(|piece| piece.start >= slot.range.start && piece.end <= slot.range.end)
            {
                piece.span.style = piece.span.style.patch(theme.text.selected_bg);
            }
        }
        let spans: Vec<Span<'static>> = pieces.into_iter().map(|piece| piece.span).collect();
        let mut tails: Vec<Vec<Span<'static>>> = Vec::new();
        for entry in entries {
            let current = entry.field.text(&self.draft);
            if let Some(note) = self.overridden(entry.field, &current) {
                tails.push(vec![Span::styled(format!("  {note}"), theme.text.dim)]);
            }
        }
        let line = fit(spans, tails, room);
        // Each value's columns in the drawn line: the bar takes the first
        // column, and the value's bytes are measured on what the line shows.
        // A value the line cut away answers to no column.
        let limit = BAR + room;
        let columns: Vec<std::ops::Range<usize>> = slots
            .iter()
            .map(|slot| {
                let start = (BAR + text_width(display.get(..slot.range.start).unwrap_or_default()))
                    .min(limit);
                let end = (BAR + text_width(display.get(..slot.range.end).unwrap_or_default()))
                    .min(limit)
                    .max(start);
                start..end
            })
            .collect();
        let mut reasons = Vec::new();
        for (stop, entry) in entries.iter().enumerate() {
            let (checked, typing) =
                match self.edit.as_ref().filter(|edit| edit.field == entry.field) {
                    Some(edit) => (edit.text.clone(), true),
                    None => (entry.field.text(&self.draft), false),
                };
            if (typing || self.checks(entry.field, &checked))
                && let Some(reason) = self.reason(entry.field, &checked)
            {
                reasons.push((
                    stop,
                    Line::from(Span::styled(
                        cut_to(&format!("  {reason}"), room),
                        theme.semantic.error,
                    )),
                ));
            }
        }
        (line, reasons, columns)
    }

    /// A value's line: `key = value`, then its comment, and the note of the flag
    /// that overrides it. A value the file leaves out is dim, with the note that
    /// it is a default. The reason line is the value's text, when the file
    /// cannot hold a value the save checks or the text of an open edit, and
    /// keeps the error colour.
    fn value_line(
        &self,
        field: Field,
        written_key: &str,
        shown: &str,
        comment: Option<&str>,
        room: usize,
        theme: &Theme,
    ) -> (Line<'static>, Option<Line<'static>>) {
        let dim = theme.text.dim;
        let current = field.text(&self.draft);
        let typing = self.edit.as_ref().filter(|edit| edit.field == field);
        let absent = self.absent(field);
        let key = if absent {
            dim
        } else {
            theme.document_style(DocRole::SyntaxTag)
        };
        let equals = if absent {
            dim
        } else {
            theme.document_style(DocRole::Text)
        };
        let mut spans = vec![
            Span::styled(written_key.to_string(), key),
            Span::styled(" = ", equals),
        ];
        let checked = match typing {
            Some(edit) => {
                let quoted = field.kind() == Kind::Text;
                let open = if quoted {
                    format!("\"{}", edit.text)
                } else {
                    edit.text.clone()
                };
                spans.extend(value_spans(written_key, &open, theme));
                spans.push(Span::styled(
                    " ",
                    Style::default().add_modifier(Modifier::REVERSED),
                ));
                if quoted {
                    let style = theme.document_style(DocRole::SyntaxString);
                    spans.push(Span::styled("\"", style));
                }
                edit.text.clone()
            }
            None => {
                // A value the user has not changed is drawn as the file wrote
                // it; a changed one is drawn as it would be written. An effort
                // on a model that takes none is `—`, as hugo draws it.
                let none = current.is_empty() && self.takes_no_effort(field);
                let written = if none {
                    "—".to_string()
                } else if field.text(&self.saved) == current {
                    shown.to_string()
                } else {
                    self.written(field, &current)
                };
                if absent || none {
                    spans.push(Span::styled(written, dim));
                } else {
                    spans.extend(value_spans(written_key, &written, theme));
                }
                current.clone()
            }
        };
        let mut tails: Vec<Vec<Span<'static>>> = Vec::new();
        if let Some(comment) = comment {
            let style = theme.document_style(DocRole::SyntaxComment);
            tails.push(vec![Span::styled(format!("  {comment}"), style)]);
        }
        if absent {
            let note = if current == field.text(&raul_defaults()) {
                "(default, not in the file)"
            } else {
                "(not in the file yet)"
            };
            tails.push(vec![Span::styled(format!("  {note}"), dim)]);
        }
        if let Some(note) = self.overridden(field, &current) {
            tails.push(vec![Span::styled(format!("  {note}"), dim)]);
        }
        let line = fit(spans, tails, room);
        // An edit is drawn with its reason whatever `checks` says: the save
        // never sees the text being typed, `keep()` is the gate that refuses
        // it, and the reason line is the only account of a refused keep.
        let reason = if typing.is_some() || self.checks(field, &checked) {
            self.reason(field, &checked).map(|reason| {
                Line::from(Span::styled(
                    cut_to(&format!("  {reason}"), room),
                    theme.semantic.error,
                ))
            })
        } else {
            None
        };
        (line, reason)
    }

    /// The text a changed value is written as. An effort is written as it is
    /// stored: `none` on a model the catalogue does not list is an empty one.
    fn written(&self, field: Field, current: &str) -> String {
        match field {
            Field::AgentEffort(role) => {
                let listed = agent_of(&self.draft, role)
                    .is_some_and(|agent| self.levels.of(agent).is_some());
                field.literal(&stored_effort(current, listed))
            }
            _ => field.literal(current),
        }
    }

    /// Whether a field is an agent's effort on a model that takes no level, so
    /// the effort needs none.
    fn takes_no_effort(&self, field: Field) -> bool {
        match field {
            Field::AgentEffort(role) => {
                agent_of(&self.draft, role).is_some_and(|agent| self.levels.takes_none(agent))
            }
            _ => false,
        }
    }

    /// The flag or the environment that overrides a value on its line, when
    /// one does: it names the flag, and the value the file holds is not used.
    fn overridden(&self, field: Field, current: &str) -> Option<String> {
        match field {
            Field::Theme => self
                .overrides
                .theme
                .as_ref()
                .filter(|name| name.as_str() != current)
                .map(|name| format!("(overridden by --theme {name})")),
            Field::Icons => match (&self.overrides.icons, &self.overrides.env_icons) {
                (Some(flag), _) => {
                    (flag != current).then(|| format!("(overridden by --icons {flag})"))
                }
                (None, Some(env)) => {
                    (env != current).then(|| format!("(overridden by {ICONS_ENV}={env})"))
                }
                (None, None) => None,
            },
            _ => None,
        }
    }
}

/// One line of the file, as the pane reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    shape: Shape,
    /// The cursor's ids on the line, in the order the line has them: one for a
    /// value line, each value for an inline table's line, none for text.
    stops: Vec<String>,
    /// The group the announcement names the line by, when it is hidden.
    section: String,
}

/// What a line of the file is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Shape {
    /// A line of text, painted as given.
    Text(String, Paint),
    /// A line of the file that is not a value the tab edits: a header, a
    /// comment, or a line the tab does not read. Painted on its syntax roles.
    Toml(String),
    /// A value the tab edits: its field, the value as the file writes it, and
    /// the comment the line ends with.
    Value {
        field: Field,
        /// The key as the line writes it: `tasks.sort` when dotted.
        key: String,
        value: String,
        comment: Option<String>,
    },
    /// An inline table the tab edits: the line as written, and the editable
    /// values on it in order.
    Inline {
        line: String,
        entries: Vec<InlineEntry>,
    },
}

impl Shape {
    /// The cursor stops on the line, in order.
    fn stops(&self) -> Vec<String> {
        match self {
            Shape::Value { field, .. } => vec![field.id()],
            Shape::Inline { entries, .. } => entries.iter().map(|entry| entry.field.id()).collect(),
            Shape::Text(..) | Shape::Toml(_) => Vec::new(),
        }
    }
}

/// An editable value on an inline table's line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct InlineEntry {
    field: Field,
    /// The byte range of the value literal in the line.
    range: std::ops::Range<usize>,
}

/// A value on an inline table's line, in the displayed line's bytes.
struct Slot {
    field: Field,
    range: std::ops::Range<usize>,
    /// The value is none (an effort on a model that takes none), drawn dim.
    dim: bool,
}

/// A painted piece of the displayed line and its byte range in it.
struct Piece {
    start: usize,
    end: usize,
    span: Span<'static>,
}

/// Split painted pieces at every boundary in `bounds`, so a range can be
/// restyled or replaced on its own.
fn split_pieces(mut pieces: Vec<Piece>, bounds: &[usize]) -> Vec<Piece> {
    for &at in bounds {
        let mut next = Vec::with_capacity(pieces.len());
        for piece in pieces {
            if piece.start < at && at < piece.end {
                let cut = at - piece.start;
                let (head, tail) = piece.span.content.split_at(cut);
                let head = Span::styled(head.to_string(), piece.span.style);
                let tail = Span::styled(tail.to_string(), piece.span.style);
                next.push(Piece {
                    start: piece.start,
                    end: at,
                    span: head,
                });
                next.push(Piece {
                    start: at,
                    end: piece.end,
                    span: tail,
                });
            } else {
                next.push(piece);
            }
        }
        pieces = next;
    }
    pieces
}

/// How a line of text is painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Paint {
    Dim,
    Strong,
    Error,
    /// A warning: the file reads, and the flow does not run it as written.
    Warn,
}

/// The section a line sits in: a table's name, and its place among an array's
/// tables.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Place {
    name: String,
    index: Option<usize>,
}

/// A cursor stop, or the stops of an inline table's line, and the lines drawn
/// for it.
#[derive(Debug, Clone)]
struct Block {
    lines: Vec<Line<'static>>,
    /// The cursor stops on the block's own line, in order.
    stops: Vec<String>,
    /// The columns each of the line's stops covers, in the order of `stops`:
    /// empty for a value line, whose whole line is its one stop.
    columns: Vec<std::ops::Range<usize>>,
    section: String,
    /// The lines the block's stops own: its value line and the reasons under
    /// it. The lines above and below are headings and comments, and a click on
    /// them answers to no row.
    own: std::ops::Range<usize>,
    /// The stop each reason line answers to, as an offset from the block's
    /// first stop: an inline table's reason line names the value it is drawn
    /// under, and a value line's reason is its own stop.
    reason_stops: Vec<usize>,
}

impl Block {
    /// The block's lines from `from` on, each with the row it answers to: the
    /// value line answers to its stop (by column for an inline line), each
    /// reason line to the stop it names, and the lines above and below to none.
    fn drawn(&self, from: usize, stop: usize) -> Lines {
        let mut drawn = Lines::default();
        for (index, line) in self.lines.iter().enumerate().skip(from) {
            if index == self.own.start && !self.columns.is_empty() {
                let hits = self
                    .columns
                    .iter()
                    .enumerate()
                    .map(|(offset, columns)| view::Hit {
                        columns: columns.clone(),
                        row: stop + offset,
                    })
                    .collect();
                drawn.push_slotted(line.clone(), hits);
                continue;
            }
            let owner = if index == self.own.start {
                Some(stop)
            } else if self.own.contains(&index) {
                self.reason_stops
                    .get(index - self.own.start - 1)
                    .map(|offset| stop + offset)
            } else {
                None
            };
            drawn.push(line.clone(), owner);
        }
        drawn
    }
}

/// The lines a window draws, the stops it shows, whether it may stop there
/// (every hidden row is said, or none is hidden), and whether it said them.
struct Window {
    lines: Lines,
    shown: Vec<usize>,
    whole: bool,
    announced: bool,
}

/// The path as the pane names it: from the home folder, with `~` for it.
fn label(home: &Path, path: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// The lines of a file, or none when it cannot be read.
fn read_lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .map(|text| text.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

/// Which lines of a file begin inside a multi-line string: such a line is the
/// string's text, never a header, an assignment or an inline table.
fn string_continuations(lines: &[String]) -> Vec<bool> {
    let mut quote = None;
    let mut inside = Vec::with_capacity(lines.len());
    for line in lines {
        inside.push(quote.is_some());
        scan_strings(line, &mut quote);
    }
    inside
}

/// Advance over one line, tracking whether a multi-line basic (`"""`) or
/// literal (`'''`) string is open. Comments and one-line strings are read, so a
/// delimiter inside them opens nothing.
fn scan_strings(line: &str, open: &mut Option<u8>) {
    let bytes = line.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if let Some(quote) = *open {
            if quote == b'"' && bytes[at] == b'\\' {
                at += 2;
                continue;
            }
            if bytes[at] == quote {
                let run = bytes[at..]
                    .iter()
                    .take_while(|&&byte| byte == quote)
                    .count();
                at += run;
                if run >= 3 {
                    *open = None;
                }
                continue;
            }
            at += 1;
            continue;
        }
        match bytes[at] {
            b'#' => break,
            quote @ (b'"' | b'\'') => {
                if bytes[at..].starts_with(&[quote, quote, quote]) {
                    *open = Some(quote);
                    at += 3;
                    continue;
                }
                at += 1;
                while at < bytes.len() {
                    let byte = bytes[at];
                    if quote == b'"' && byte == b'\\' {
                        at += 2;
                    } else if byte == quote {
                        at += 1;
                        break;
                    } else {
                        at += 1;
                    }
                }
            }
            _ => at += 1,
        }
    }
}

/// The roles of an old file's `[[agents]]` entries, in the order they are
/// written: each entry's `role` line. An
/// entry with no role line, or a role that is not an agent's, has none.
fn array_roles(lines: &[String]) -> Vec<Option<Role>> {
    let mut roles = Vec::new();
    let mut inside = false;
    let in_string = string_continuations(lines);
    for (raw, continued) in lines.iter().zip(in_string) {
        if continued {
            continue;
        }
        let trimmed = raw.trim();
        if trimmed.starts_with('[') {
            inside = trimmed.starts_with("[[agents]]");
            if inside {
                roles.push(None);
            }
            continue;
        }
        if inside
            && let Some(last) = roles.last_mut()
            && let Some((key, value)) = trimmed.split_once('=')
            && key.trim() == "role"
        {
            let word = split_comment(value.trim_start())
                .0
                .trim()
                .trim_matches(['"', '\'']);
            *last = role_of(word).filter(|role| *role != Role::Planner);
        }
    }
    roles
}

/// An agent's table in the file: its role, the line its last value sits on
/// (its header when it holds none), and the values it assigns.
struct AgentBlock {
    role: Role,
    last: usize,
    fields: Vec<Field>,
}

/// The agents' tables the file holds, in the order it holds them.
fn agent_blocks(lines: &[String]) -> Vec<AgentBlock> {
    let crew = array_roles(lines);
    let mut place = Place::default();
    let (mut agents, mut steps) = (0, 0);
    let mut blocks: Vec<AgentBlock> = Vec::new();
    let mut open = false;
    let in_string = string_continuations(lines);
    for (index, (raw, continued)) in lines.iter().zip(in_string).enumerate() {
        if continued {
            continue;
        }
        let trimmed = raw.trim();
        if trimmed.starts_with('[') {
            place = header(trimmed, &mut agents, &mut steps, &crew);
            open = false;
            if let Some(role) = place
                .name
                .strip_prefix("agents.")
                .and_then(role_of)
                .filter(|role| *role != Role::Planner)
            {
                blocks.push(AgentBlock {
                    role,
                    last: index,
                    fields: Vec::new(),
                });
                open = true;
            }
            continue;
        }
        if let Some((field, _, _)) = assignment(trimmed, &place)
            && open
            && let Some(block) = blocks.last_mut()
        {
            block.last = index;
            block.fields.push(field);
        }
    }
    blocks
}

/// The place a `[section]` or `[[array]]` header opens. An agent's table is
/// named by its role, as `agents.builder`; an entry of an old array is named
/// by the role its `role` line gives it.
fn header(trimmed: &str, agents: &mut usize, steps: &mut usize, crew: &[Option<Role>]) -> Place {
    let array = trimmed.starts_with("[[");
    let name = trimmed
        .trim_start_matches('[')
        .split(']')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    let index = match (array, name.as_str()) {
        (true, "agents") => {
            *agents += 1;
            Some(*agents - 1)
        }
        (true, "order") => {
            *steps += 1;
            Some(*steps - 1)
        }
        _ => None,
    };
    let name = match (array, name.as_str(), index) {
        (true, "agents", Some(index)) => match crew.get(index).copied().flatten() {
            Some(role) => format!("agents.{}", role.as_str()),
            None => name,
        },
        _ => name,
    };
    Place { name, index }
}

/// The value a line assigns, when it assigns one the tab edits, with the key
/// as written and the text after the `=`. A dotted key joins its prefix to the
/// section's name, so `tasks.sort` under `[raul]` is `raul.tasks`'s `sort`.
fn assignment<'a>(trimmed: &'a str, place: &Place) -> Option<(Field, &'a str, &'a str)> {
    if trimmed.starts_with('#') || trimmed.starts_with('[') {
        return None;
    }
    let (key, value) = trimmed.split_once('=')?;
    let written = key.trim();
    if !bare_key(written) {
        return None;
    }
    let (prefix, leaf) = match written.rsplit_once('.') {
        Some((prefix, leaf)) => (Some(prefix.trim()), leaf.trim()),
        None => (None, written),
    };
    let table = match (place.name.as_str(), prefix) {
        ("", Some(prefix)) => prefix.to_string(),
        (section, Some(prefix)) => format!("{section}.{prefix}"),
        (section, None) => section.to_string(),
    };
    let field = field_of(&table, leaf, place.index)?;
    Some((field, written, value))
}

/// Whether a written key is bare and dotted, as the tab reads it: a quoted key
/// such as `"tasks.sort"` is one literal key, not a dotted one.
fn bare_key(written: &str) -> bool {
    !written.is_empty()
        && written.split('.').all(|part| {
            let part = part.trim();
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
}

/// The field a table's key names, when the tab edits it. A table is dotted, as
/// `raul.tasks`; the root is the empty name. `index` is the place among an
/// array's tables, for a step's values.
fn field_of(table: &str, leaf: &str, index: Option<usize>) -> Option<Field> {
    let agent = table
        .strip_prefix("agents.")
        .and_then(role_of)
        .filter(|role| *role != Role::Planner);
    match (table, leaf) {
        ("", "round_limit") => Some(Field::Round),
        ("raul", "theme") => Some(Field::Theme),
        ("raul", "icons") => Some(Field::Icons),
        ("raul.tasks", "sort") => Some(Field::Sort),
        ("raul.tasks", "reverse") => Some(Field::Reverse),
        ("raul.backlog", "sort") => Some(Field::BacklogSort),
        ("raul.backlog", "reverse") => Some(Field::BacklogReverse),
        (_, "harness") if agent.is_some() => Some(Field::AgentHarness(agent?)),
        (_, "model") if agent.is_some() => Some(Field::AgentModel(agent?)),
        (_, "effort") if agent.is_some() => Some(Field::AgentEffort(agent?)),
        ("order", "step") => Some(Field::StepName(index?)),
        ("order", "role") => Some(Field::StepRole(index?)),
        ("order", "gates") => Some(Field::StepGates(index?)),
        _ => None,
    }
}

/// Join a table's name and a key's path with dots.
fn join_path(base: &str, rest: &str) -> String {
    if base.is_empty() {
        rest.to_string()
    } else if rest.is_empty() {
        base.to_string()
    } else {
        format!("{base}.{rest}")
    }
}

/// The editable values of an inline table a line assigns, when it holds any:
/// `tasks = { sort = "id", reverse = false }` under `[raul]` has the two values
/// of `raul.tasks`. A line whose value is not an inline table, or that names
/// none of the tab's values, is not one.
fn inline_table(line: &str, place: &Place) -> Option<Vec<InlineEntry>> {
    if line.starts_with('#') || line.starts_with('[') {
        return None;
    }
    let (key, _) = line.split_once('=')?;
    let written = key.trim();
    if !bare_key(written) {
        return None;
    }
    let base = join_path(&place.name, written);
    let mut parser = InlineParser {
        line,
        pos: line.find('=')? + 1,
    };
    parser.skip_ws();
    if parser.peek() != Some(b'{') {
        return None;
    }
    let mut entries = Vec::new();
    parser.table(&base, place.index, &mut entries)?;
    parser.skip_ws();
    if parser.pos < line.len() && !line[parser.pos..].starts_with('#') {
        return None;
    }
    if entries.is_empty() {
        return None;
    }
    entries.sort_by_key(|entry| entry.range.start);
    Some(entries)
}

/// Reads an inline table's entries, remembering the range of each value the
/// tab edits. It reads the TOML shapes the file can hold: bare and quoted
/// keys, dotted paths, strings, bare values, arrays and nested inline tables.
struct InlineParser<'a> {
    line: &'a str,
    pos: usize,
}

impl InlineParser<'_> {
    fn peek(&self) -> Option<u8> {
        self.line.as_bytes().get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn table(
        &mut self,
        base: &str,
        index: Option<usize>,
        entries: &mut Vec<InlineEntry>,
    ) -> Option<()> {
        if !self.eat(b'{') {
            return None;
        }
        self.skip_ws();
        if self.eat(b'}') {
            return Some(());
        }
        loop {
            self.skip_ws();
            let path = self.key_path()?;
            self.skip_ws();
            if !self.eat(b'=') {
                return None;
            }
            self.skip_ws();
            let start = self.pos;
            let (leaf, prefix) = path.split_last()?;
            if self.peek() == Some(b'{') {
                let nested = join_path(base, &path.join("."));
                self.table(&nested, index, entries)?;
            } else {
                self.value()?;
                let end = self.pos;
                let table = if prefix.is_empty() {
                    base.to_string()
                } else {
                    join_path(base, &prefix.join("."))
                };
                if let Some(field) = field_of(&table, leaf, index) {
                    entries.push(InlineEntry {
                        field,
                        range: start..end,
                    });
                }
            }
            self.skip_ws();
            if self.eat(b',') {
                self.skip_ws();
                if self.eat(b'}') {
                    return Some(());
                }
                continue;
            }
            if self.eat(b'}') {
                return Some(());
            }
            return None;
        }
    }

    fn key_path(&mut self) -> Option<Vec<String>> {
        let mut parts = Vec::new();
        loop {
            self.skip_ws();
            parts.push(self.key_segment()?);
            self.skip_ws();
            if self.eat(b'.') {
                continue;
            }
            return Some(parts);
        }
    }

    fn key_segment(&mut self) -> Option<String> {
        match self.peek()? {
            b'"' | b'\'' => self.string_key(),
            byte if is_bare_key_byte(byte) => {
                let start = self.pos;
                while self.peek().is_some_and(is_bare_key_byte) {
                    self.pos += 1;
                }
                Some(self.line[start..self.pos].to_string())
            }
            _ => None,
        }
    }

    fn string_key(&mut self) -> Option<String> {
        let start = self.pos;
        self.string_scan()?;
        let raw = &self.line[start..self.pos];
        if raw.len() >= 6 && (raw.starts_with("\"\"\"") || raw.starts_with("'''")) {
            Some(raw[3..raw.len() - 3].to_string())
        } else if raw.len() >= 2 {
            Some(raw[1..raw.len() - 1].to_string())
        } else {
            None
        }
    }

    fn value(&mut self) -> Option<()> {
        match self.peek()? {
            b'[' | b'{' => self.skip_container(),
            b'"' | b'\'' => self.string_scan(),
            _ => {
                let start = self.pos;
                while let Some(byte) = self.peek() {
                    if matches!(byte, b',' | b'}' | b']' | b' ' | b'\t' | b'#') {
                        break;
                    }
                    self.pos += 1;
                }
                (self.pos > start).then_some(())
            }
        }
    }

    fn skip_container(&mut self) -> Option<()> {
        let mut stack: Vec<u8> = Vec::new();
        loop {
            match self.peek()? {
                b'"' | b'\'' => self.string_scan()?,
                b'[' => {
                    stack.push(b']');
                    self.pos += 1;
                }
                b'{' => {
                    stack.push(b'}');
                    self.pos += 1;
                }
                b']' | b'}' => {
                    let close = self.peek()?;
                    if stack.pop()? != close {
                        return None;
                    }
                    self.pos += 1;
                    if stack.is_empty() {
                        return Some(());
                    }
                }
                _ => self.pos += 1,
            }
        }
    }

    fn string_scan(&mut self) -> Option<()> {
        let quote = self.peek()?;
        let delim = if quote == b'"' { "\"\"\"" } else { "'''" };
        if self.line[self.pos..].starts_with(delim) {
            self.pos += 3;
            while self.pos < self.line.len() {
                if quote == b'"' && self.peek() == Some(b'\\') {
                    self.pos += 1;
                    if self.pos < self.line.len() {
                        self.pos += self.char_len_at();
                    }
                    continue;
                }
                if self.line[self.pos..].starts_with(delim) {
                    self.pos += 3;
                    return Some(());
                }
                self.pos += self.char_len_at();
            }
            return None;
        }
        self.pos += 1;
        while let Some(byte) = self.peek() {
            if quote == b'"' && byte == b'\\' {
                self.pos += 1;
                if self.pos < self.line.len() {
                    self.pos += self.char_len_at();
                }
                continue;
            }
            if byte == quote {
                self.pos += 1;
                return Some(());
            }
            if byte == b'\n' || byte == b'\r' {
                return None;
            }
            self.pos += self.char_len_at();
        }
        None
    }

    fn char_len_at(&self) -> usize {
        self.line[self.pos..]
            .chars()
            .next()
            .map_or(1, char::len_utf8)
    }
}

/// Whether a byte can be part of a bare TOML key.
fn is_bare_key_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

/// A value's text and the comment after it, split at the first `#` that is
/// outside a string.
fn split_comment(value: &str) -> (&str, Option<&str>) {
    let mut quote = None;
    let mut escaped = false;
    for (index, character) in value.char_indices() {
        match (quote, character) {
            (Some('"'), '\\') if !escaped => {
                escaped = true;
                continue;
            }
            (Some(open), close) if open == close && !escaped => quote = None,
            (None, '"' | '\'') => quote = Some(character),
            (None, '#') => return (value[..index].trim_end(), Some(&value[index..])),
            _ => {}
        }
        escaped = false;
    }
    (value.trim_end(), None)
}

/// The paint of a line of text.
fn paint_of(paint: Paint, theme: &Theme) -> Style {
    match paint {
        Paint::Dim => theme.text.dim,
        Paint::Strong => theme.text.strong,
        Paint::Error => theme.semantic.error,
        Paint::Warn => theme.semantic.warn,
    }
}

/// A line made of its spans and the tails that fit beside them, in the order
/// given. A line too wide for the room is cut, and its tails are dropped.
fn fit(
    mut spans: Vec<Span<'static>>,
    tails: Vec<Vec<Span<'static>>>,
    room: usize,
) -> Line<'static> {
    let width = |spans: &[Span<'static>]| -> usize {
        spans.iter().map(|span| text_width(&span.content)).sum()
    };
    if width(&spans) > room {
        return Line::from(cut_spans(spans, room));
    }
    for tail in tails {
        if width(&spans) + width(&tail) <= room {
            spans.extend(tail);
        }
    }
    Line::from(spans)
}

/// The spans cut to `room` columns, each keeping its own style. A cut is marked
/// with `…`, as `cut_to` marks one.
///
/// The cut is on the graphemes ratatui draws, against the columns they take: a
/// control character takes none and is dropped, and a multi-byte grapheme is
/// never split.
fn cut_spans(spans: Vec<Span<'static>>, room: usize) -> Vec<Span<'static>> {
    let plain: String = spans.iter().map(|span| span.content.as_ref()).collect();
    if text_width(&plain) <= room {
        return spans;
    }
    if room == 0 {
        return Vec::new();
    }
    // The `…` takes the last column; the rest is the budget of the head.
    let budget = room - 1;
    let mut used = 0;
    let mut last = spans.first().map_or(Style::default(), |span| span.style);
    let mut out = Vec::new();
    let mut whole = true;
    for span in spans {
        let mut head = String::new();
        for grapheme in Span::raw(span.content.to_string()).styled_graphemes(Style::default()) {
            let columns = text_width(grapheme.symbol);
            if used + columns > budget {
                whole = false;
                break;
            }
            used += columns;
            head.push_str(grapheme.symbol);
        }
        last = span.style;
        if !head.is_empty() {
            out.push(Span::styled(head, span.style));
        }
        if !whole {
            break;
        }
    }
    if whole {
        return out;
    }
    out.push(Span::styled("…", last));
    out
}

/// A line of the file on its syntax roles, as the engine's TOML grammar
/// classes its tokens: a key takes the tag role, a `[table]` the type role, a
/// value its string, number or boolean role, and a `#` comment the comment
/// role. The document's own TOML code blocks paint the same way.
fn grammar_spans(line: &str, theme: &Theme) -> Vec<Span<'static>> {
    toml_tokens(line, shared_syntax())
        .into_iter()
        .map(|(text, class)| Span::styled(text, theme.document_style(token_role(class))))
        .collect()
}

/// The value of `key = value` on the grammar's roles. The grammar reads the
/// value in the line it sits in, so the key and the ` = ` are parsed with it
/// and left out. The key is ASCII, as every field's is.
fn value_spans(key: &str, value: &str, theme: &Theme) -> Vec<Span<'static>> {
    let skip = key.len() + " = ".len();
    let mut spans = Vec::new();
    let mut at = 0;
    for (text, class) in toml_tokens(&format!("{key} = {value}"), shared_syntax()) {
        let start = at;
        at += text.len();
        if at <= skip {
            continue;
        }
        let text = if start < skip {
            text[skip - start..].to_string()
        } else {
            text
        };
        spans.push(Span::styled(text, theme.document_style(token_role(class))));
    }
    spans
}

/// The document role a TOML token takes. An invalid token takes the caution
/// role, as the code blocks' invalid tokens do.
fn token_role(class: TokenClass) -> DocRole {
    match class {
        TokenClass::Plain => DocRole::Text,
        TokenClass::Comment => DocRole::SyntaxComment,
        TokenClass::String => DocRole::SyntaxString,
        TokenClass::Number => DocRole::SyntaxNumber,
        TokenClass::Tag => DocRole::SyntaxTag,
        TokenClass::Type => DocRole::SyntaxType,
        TokenClass::Invalid => DocRole::AlertCaution,
    }
}

/// A line with the selection bar's column left empty.
fn indented(line: Line<'static>) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    spans.extend(line.spans);
    Line::from(spans)
}

/// The lines of the blocks from the stop `first` that fit in `capacity`, and
/// the stops they show. A block taller than the pane shows its last lines, so
/// its own line stays on screen.
fn layout(blocks: &[Block], first: usize, capacity: usize) -> (Lines, Vec<usize>) {
    let mut start = 0;
    let mut start_stop = 0;
    let mut seen = 0;
    let mut found = false;
    for (index, block) in blocks.iter().enumerate() {
        let count = block.stops.len();
        if count == 0 {
            continue;
        }
        if first < seen + count {
            start = index;
            start_stop = seen;
            found = true;
            break;
        }
        seen += count;
    }
    if !found {
        start = 0;
        start_stop = 0;
    }
    let mut lines = Lines::default();
    let mut shown = Vec::new();
    let mut stop = start_stop;
    for block in &blocks[start..] {
        // A block with stops is the rows they name: its value line and the
        // reason lines under it answer to those stops, and the lines above and
        // below it to none. A block without a stop is a heading, and belongs to
        // none.
        let count = block.stops.len();
        if lines.len() + block.lines.len() > capacity {
            if lines.is_empty() && count > 0 && capacity > 0 {
                let skip = block.lines.len() - capacity;
                lines.append(block.drawn(skip, stop));
                shown.extend(stop..stop + count);
            }
            break;
        }
        lines.append(block.drawn(0, stop));
        if count > 0 {
            shown.extend(stop..stop + count);
            stop += count;
        }
    }
    (lines, shown)
}

/// The groups of the stops a window does not show, each named by its section
/// with the count of its stops that are out of view.
fn hidden_groups(blocks: &[Block], shown: &[usize], theme: &Theme) -> Vec<announce::Group> {
    let mut groups: Vec<announce::Group> = Vec::new();
    let mut stop = 0;
    for block in blocks {
        for _ in 0..block.stops.len() {
            if !shown.contains(&stop) {
                match groups.iter_mut().find(|group| group.label == block.section) {
                    Some(group) => group.count += 1,
                    None => groups.push(announce::Group {
                        label: block.section.clone(),
                        style: theme.text.strong,
                        count: 1,
                        dropped: false,
                    }),
                }
            }
            stop += 1;
        }
    }
    groups
}

/// The window over the blocks, from the stop `first`, in `height` lines. When
/// stops are hidden, the window keeps a line for the announcement and says
/// what it hides.
fn window(blocks: &[Block], first: usize, height: usize, width: usize, theme: &Theme) -> Window {
    let stops: usize = blocks.iter().map(|block| block.stops.len()).sum();
    let (lines, shown) = layout(blocks, first, height);
    if stops == shown.len() || height < 2 {
        return Window {
            whole: stops == shown.len(),
            lines,
            shown,
            announced: false,
        };
    }
    let (mut lines, shown) = layout(blocks, first, height - 1);
    let room = height.saturating_sub(lines.len());
    let groups = hidden_groups(blocks, &shown, theme);
    let (said, cut) = announce::lines(&groups, width.saturating_sub(BAR), room, theme);
    let announced = !said.is_empty();
    lines.extend(said.into_iter().map(indented).collect(), None);
    Window {
        lines,
        shown,
        whole: !cut,
        announced,
    }
}

/// Draw the tab: the file's lines through the window the keys move. Returns the
/// count of hidden rows the pane does not say, for the footer to carry.
pub fn render_view(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
    view: &mut View,
    panel: &Panel,
) -> Option<usize> {
    let block = chrome::pane(&panel.title(), Icon::TabSettings, icons, false, theme);
    let width = usize::from(area.width).saturating_sub(BORDER);
    let height = usize::from(area.height).saturating_sub(BORDER);
    let blocks = panel.blocks(width, theme, icons, selected);
    let ids: Vec<String> = blocks
        .iter()
        .flat_map(|block| block.stops.iter().cloned())
        .collect();
    let (rows, announced) = view.draw(&ids, selected, |first| {
        let window = window(&blocks, first, height, width, theme);
        (window.lines, window.announced, window.shown, window.whole)
    });
    frame.render_widget(Paragraph::new(rows).block(block), area);
    let hidden = ids.len().saturating_sub(view.page());
    (hidden > 0 && !announced).then_some(hidden)
}

/// Draw the pick open over the window, when one is: the choices it lists, with
/// the cursor on the one the draft holds.
pub fn render_pick(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    icons: IconSet,
    panel: &Panel,
) -> picker::Picked {
    let Some(pick) = panel.pick.as_ref() else {
        return picker::Picked::default();
    };
    let rows: Vec<Row> = pick
        .options
        .iter()
        .map(|option| Row {
            text: option.clone(),
            style: theme.text.normal,
        })
        .collect();
    picker::draw(
        frame,
        picker::popup(area, rows.len()),
        &pick.field.id(),
        Icon::TabSettings,
        icons,
        theme,
        &[],
        &rows,
        Some(pick.cursor),
    )
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::{Buffer, Cell};
    use ratatui::style::Color;

    use super::*;
    use coding_crew_core::config::home_at;
    use coding_crew_core::harness::CuratedModel;
    use coding_crew_theme::{DocSide, Preset};

    /// The defaults, with a comment past a value and a long comment on top: every
    /// token kind the tab paints.
    fn tokens() -> String {
        let defaults = Config::default().to_toml().replacen(
            "round_limit = 5",
            "round_limit = 5  # the rounds",
            1,
        );
        format!(
            "# a comment\n# a long comment that the pane cannot hold at forty columns\n{defaults}"
        )
    }

    fn theme() -> Theme {
        Theme::preset(Preset::Dark)
    }

    /// A scratch home folder for one test, removed when the guard drops.
    fn scratch(name: &str) -> (tempfile::TempDir, PathBuf) {
        let scratch = tempfile::Builder::new()
            .prefix(&format!("raul-settings-{name}-"))
            .tempdir()
            .expect("a scratch home");
        let home = scratch.path().to_path_buf();
        (scratch, home)
    }

    /// The preset the panel paints with, when it paints with one.
    fn preset_of(panel: &mut Panel) -> Option<Preset> {
        panel.theme().and_then(|theme| theme.preset)
    }

    /// A panel over a fresh file of the defaults.
    /// The levels a harness's listing gives in these tests: the builder's model,
    /// and two more, one of which takes no level.
    fn listing(_harness: &Harness) -> Result<Catalog, String> {
        Ok(Catalog::from_curated(&[
            CuratedModel {
                id: "claude-haiku-5-5",
                efforts: &["low", "medium", "high"],
            },
            CuratedModel {
                id: "opencode-go/glm-5.3",
                efforts: &["low", "medium", "high"],
            },
            CuratedModel {
                id: "opencode-go/kimi-k3",
                efforts: &[],
            },
        ]))
    }

    /// Open the builder's model picker and pick `type an id…`, which opens the
    /// typed input on the model in force.
    fn type_a_model(panel: &mut Panel) {
        panel.begin("agents.builder.model");
        panel.step_pick(99);
        panel.keep_pick();
    }

    /// A panel over a fresh file of the defaults, with its config path. The
    /// guard keeps the scratch home until the test ends.
    fn panel(name: &str) -> (Panel, PathBuf, tempfile::TempDir) {
        let (scratch, home) = scratch(name);
        let panel = Panel::open(Some(&home), Overrides::default());
        (panel, config_path(&home), scratch)
    }

    /// A whole configuration whose round limit is seven: someone else's edit.
    fn seven() -> String {
        Config {
            round_limit: 7,
            ..Config::default()
        }
        .to_toml()
    }

    /// A whole configuration whose round limit is nine: someone else's edit.
    fn nine() -> String {
        Config {
            round_limit: 9,
            ..Config::default()
        }
        .to_toml()
    }

    /// The lines of the pane at a size, with the cursor on `selected`.
    fn draw(panel: &Panel, width: u16, height: u16, selected: Option<&str>) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        let mut view = View::default();
        let theme = theme();
        terminal
            .draw(|frame| {
                render_view(
                    frame,
                    frame.area(),
                    &theme,
                    IconSet::Nerd,
                    selected,
                    &mut view,
                    panel,
                );
            })
            .expect("drawing the settings tab");
        let buffer = terminal.backend().buffer();
        let area = *buffer.area();
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buffer.cell((x, y)).map_or(" ", |cell| cell.symbol()))
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    /// Pick the choice `step` places from the one in force: enter, the cursor,
    /// then enter.
    fn choose(panel: &mut Panel, id: &str, step: isize) {
        panel.begin(id);
        panel.step_pick(step);
        panel.keep_pick();
    }

    /// The screen the open pick draws, as rows.
    fn draw_pick(panel: &Panel, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        let theme = theme();
        terminal
            .draw(|frame| {
                render_pick(frame, frame.area(), &theme, IconSet::Nerd, panel);
            })
            .expect("drawing the pick");
        let buffer = terminal.backend().buffer();
        let area = *buffer.area();
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buffer.cell((x, y)).map_or(" ", |cell| cell.symbol()))
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    /// The text of the rows inside the border.
    fn inner(rows: &[String]) -> String {
        rows.iter()
            .skip(1)
            .take(rows.len().saturating_sub(2))
            .cloned()
            .collect::<Vec<String>>()
            .join("\n")
    }

    /// The row that holds a text.
    fn row_with<'a>(rows: &'a [String], needle: &str) -> &'a str {
        rows.iter()
            .find(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("no row holds {needle}: {}", rows.join("\n")))
    }

    /// A panel over a file written as `text`.
    fn panel_with(name: &str, text: &str) -> (Panel, tempfile::TempDir) {
        let (scratch, home) = scratch(name);
        fs::create_dir_all(home_at(&home)).expect("the config folder");
        fs::write(config_path(&home), text).expect("the config file");
        (Panel::open(Some(&home), Overrides::default()), scratch)
    }

    /// The buffer the tab draws at a size, with the cursor on `selected`.
    fn buffer_of(
        panel: &Panel,
        theme: &Theme,
        width: u16,
        height: u16,
        selected: Option<&str>,
    ) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        let mut view = View::default();
        terminal
            .draw(|frame| {
                render_view(
                    frame,
                    frame.area(),
                    theme,
                    IconSet::Nerd,
                    selected,
                    &mut view,
                    panel,
                );
            })
            .expect("drawing the settings tab");
        terminal.backend().buffer().clone()
    }

    /// The cell that starts the first `token` on the row that holds `line`.
    fn cell_on<'a>(buffer: &'a Buffer, line: &str, token: &str) -> &'a Cell {
        let area = *buffer.area();
        for y in 0..area.height {
            let row: String = (0..area.width)
                .map(|x| buffer.cell((x, y)).map_or(" ", |cell| cell.symbol()))
                .collect();
            if row.contains(line) {
                let at = row
                    .find(token)
                    .unwrap_or_else(|| panic!("no {token} on the row of {line}"));
                let column = row[..at].chars().count() as u16;
                return buffer.cell((column, y)).expect("a cell");
            }
        }
        panic!("no row holds {line}");
    }

    #[test]
    fn the_file_is_drawn_as_its_own_lines() {
        let (panel, _, _scratch) = panel("lines");
        let rows = draw(&panel, 100, 200, None);
        let text = inner(&rows);
        assert!(
            text.contains("# coding-crew's flow configuration."),
            "{text}"
        );
        assert!(text.contains("[raul.tasks]"), "{text}");
        assert!(text.contains("round_limit = 5"), "{text}");
        assert!(text.contains("theme = \"dark\""), "{text}");
        assert!(
            text.contains("sort = \"status\"  (default, not in the file)"),
            "{text}"
        );
        assert!(!text.contains("sort = \"id\""), "{text}");
        assert!(text.contains("reverse = false"), "{text}");
        // The title names the path, and the file is not modified.
        let title = rows[0].as_str();
        assert!(
            title.contains("~/.config/coding-crew/config.toml"),
            "{title}"
        );
        assert!(!title.contains("modified"), "{title}");
    }

    #[test]
    fn a_warning_is_a_line_on_the_warning_slot_above_the_file() {
        // An odd table is named, and the file still reads and draws below it.
        let text = format!(
            "{}\n[agents.unused]\nharness = \"claude\"\nmodel = \"claude-haiku-5-5\"\n",
            Config::default().to_toml()
        );
        let (panel, _scratch) = panel_with("warned", &text);
        let rows = draw(&panel, 100, 200, None);
        let first = inner(&rows);
        let at = first
            .find("[agents.unused] is not read")
            .expect("the warning");
        assert!(
            at < first.find("round_limit = 5").expect("the file"),
            "{first}"
        );
        // The warning is on the warning slot, not the failure slot.
        let theme = theme();
        let buffer = buffer_of(&panel, &theme, 100, 200, None);
        let cell = cell_on(&buffer, "[agents.unused] is not read", "[agents.unused]");
        assert_eq!(cell.fg, theme.semantic.warn.fg.expect("the warn colour"));
    }

    #[test]
    fn a_crew_the_flow_does_not_run_is_named_in_settings() {
        let mut config = Config::default();
        config.agents.retain(|agent| agent.role != Role::Builder);
        let (panel, _scratch) = panel_with("crew", &config.to_toml());
        let rows = draw(&panel, 100, 200, None);
        assert!(
            inner(&rows).contains("the crew is orchestrator and reviewer"),
            "{}",
            rows.join("\n")
        );
    }

    #[test]
    fn a_clean_file_draws_no_warning() {
        let (panel, _, _scratch) = panel("clean");
        assert!(panel.warnings().is_empty());
    }

    #[test]
    fn each_token_kind_takes_its_syntax_role() {
        let theme = theme();
        let palette = theme.document();
        let paint = |role| palette.paint(role, DocSide::One);
        let (panel, _scratch) = panel_with("tokens", &tokens());
        let buffer = buffer_of(&panel, &theme, 100, 200, None);
        let fg = |line: &str, token: &str| cell_on(&buffer, line, token).fg;
        assert_eq!(
            fg("[raul]", "raul"),
            paint(DocRole::SyntaxType),
            "a table name"
        );
        assert_eq!(
            fg("round_limit = ", "round_limit"),
            paint(DocRole::SyntaxTag),
            "a key"
        );
        assert_eq!(fg("round_limit = ", " = "), paint(DocRole::Text), "the =");
        assert_eq!(
            fg("round_limit = ", "5"),
            paint(DocRole::SyntaxNumber),
            "a number"
        );
        assert_eq!(
            fg("theme = ", "\"dark\""),
            paint(DocRole::SyntaxString),
            "a string"
        );
        assert_eq!(
            fg("reverse = ", "false"),
            paint(DocRole::SyntaxNumber),
            "a boolean"
        );
        assert_eq!(
            fg("# a comment", "# a comment"),
            paint(DocRole::SyntaxComment),
            "a comment"
        );
        assert_eq!(
            fg("round_limit = ", "# the rounds"),
            paint(DocRole::SyntaxComment),
            "a comment after a value"
        );
    }

    #[test]
    fn a_line_the_file_does_not_read_takes_the_toml_grammar() {
        // A value of the wrong type makes the file unreadable, so every line
        // is shown as the file has it, and each line is painted by the grammar.
        let theme = theme();
        let palette = theme.document();
        let paint = |role| palette.paint(role, DocSide::One);
        let (panel, _scratch) =
            panel_with("grammar", "[raul]\nround_limit = \"five\"  # the rounds\n");
        let buffer = buffer_of(&panel, &theme, 100, 200, None);
        let fg = |line: &str, token: &str| cell_on(&buffer, line, token).fg;
        assert_eq!(fg("[raul]", "raul"), paint(DocRole::SyntaxType), "a table");
        assert_eq!(
            fg("round_limit = ", "round_limit"),
            paint(DocRole::SyntaxTag),
            "a key"
        );
        assert_eq!(
            fg("round_limit = ", "\"five\""),
            paint(DocRole::SyntaxString),
            "a string"
        );
        assert_eq!(
            fg("round_limit = ", "# the rounds"),
            paint(DocRole::SyntaxComment),
            "a comment"
        );
    }

    #[test]
    fn the_terminal_preset_tells_the_tokens_apart_by_attribute() {
        let theme = Theme::preset(Preset::Terminal);
        let (panel, _scratch) = panel_with("terminal", &tokens());
        let buffer = buffer_of(&panel, &theme, 100, 200, None);
        let cell = |line: &str, token: &str| cell_on(&buffer, line, token);
        assert!(
            cell("[raul]", "raul")
                .modifier
                .contains(Modifier::ITALIC | Modifier::UNDERLINED),
            "a table name"
        );
        assert_eq!(
            cell("round_limit = ", "round_limit").modifier,
            Modifier::DIM | Modifier::ITALIC,
            "a key"
        );
        assert!(
            cell("theme = ", "\"dark\"")
                .modifier
                .contains(Modifier::UNDERLINED),
            "a string"
        );
        assert!(
            cell("round_limit = ", "5")
                .modifier
                .contains(Modifier::ITALIC),
            "a number"
        );
        assert!(
            cell("reverse = ", "false")
                .modifier
                .contains(Modifier::ITALIC),
            "a boolean"
        );
        assert!(
            cell("# a comment", "# a comment")
                .modifier
                .contains(Modifier::DIM),
            "a comment"
        );
        assert_eq!(
            cell("theme = ", "\"dark\"").fg,
            Color::Reset,
            "the terminal's own colour"
        );
    }

    #[test]
    fn the_selected_line_keeps_its_bar_and_its_tint_over_the_colours() {
        let theme = theme();
        let palette = theme.document();
        let (panel, _scratch) = panel_with("selected", &tokens());
        let buffer = buffer_of(&panel, &theme, 100, 200, Some("round_limit"));
        let tint = theme.text.selected_bg.bg.expect("a tint");
        assert_eq!(
            cell_on(&buffer, "round_limit = ", "▌").symbol(),
            "▌",
            "the bar"
        );
        for token in ["round_limit", "5"] {
            let cell = cell_on(&buffer, "round_limit = ", token);
            assert_eq!(cell.bg, tint, "the tint under {token}");
        }
        assert_eq!(
            cell_on(&buffer, "round_limit = ", "5").fg,
            palette.paint(DocRole::SyntaxNumber, DocSide::One),
            "the number keeps its colour on the tint"
        );
    }

    #[test]
    fn a_value_with_an_error_keeps_the_error_colour() {
        let theme = theme();
        let (mut panel, _, _scratch) = panel("error-colour");
        type_a_model(&mut panel);
        panel.typing().expect("the text").replace_range(.., "");
        let buffer = buffer_of(&panel, &theme, 100, 200, Some("agents.builder.model"));
        assert_eq!(
            cell_on(&buffer, "a model is one word", "a model").fg,
            theme.semantic.error.fg.expect("the error colour"),
        );
    }

    #[test]
    fn the_colours_hold_at_40_and_100_columns() {
        let theme = theme();
        let palette = theme.document();
        let paint = |role| palette.paint(role, DocSide::One);
        let (panel, _scratch) = panel_with("widths", &tokens());
        for width in [40, 100] {
            let buffer = buffer_of(&panel, &theme, width, 200, None);
            assert_eq!(
                cell_on(&buffer, "round_limit = ", "round_limit").fg,
                paint(DocRole::SyntaxTag),
                "a key at {width} columns"
            );
            assert_eq!(
                cell_on(&buffer, "theme = ", "\"dark\"").fg,
                paint(DocRole::SyntaxString),
                "a string at {width} columns"
            );
        }
        // A comment too wide for forty columns is cut, and stays a comment.
        let buffer = buffer_of(&panel, &theme, 40, 200, None);
        let long = "# a long comment";
        assert_eq!(
            cell_on(&buffer, long, "#").fg,
            paint(DocRole::SyntaxComment),
            "a cut comment"
        );
        assert_eq!(
            cell_on(&buffer, long, "…").fg,
            paint(DocRole::SyntaxComment)
        );
    }

    #[test]
    fn only_the_value_lines_are_cursor_stops() {
        let (panel, _, _scratch) = panel("stops");
        let ids = panel.ids();
        assert_eq!(
            ids,
            [
                "round_limit",
                "agents.orchestrator.harness",
                "agents.orchestrator.model",
                "agents.orchestrator.effort",
                "agents.builder.harness",
                "agents.builder.model",
                "agents.builder.effort",
                "agents.reviewer.harness",
                "agents.reviewer.model",
                "agents.reviewer.effort",
                "order.0.step",
                "order.0.role",
                "order.0.gates",
                "order.1.step",
                "order.1.role",
                "order.1.gates",
                "order.2.step",
                "order.2.role",
                "order.2.gates",
                "order.3.step",
                "order.3.role",
                "order.3.gates",
                "order.4.step",
                "order.4.role",
                "order.4.gates",
                "order.5.step",
                "order.5.role",
                "order.5.gates",
                "raul.theme",
                "raul.icons",
                "raul.tasks.reverse",
                "raul.backlog.reverse",
                "raul.tasks.sort",
                "raul.backlog.sort",
            ]
        );
    }

    /// A file whose `[raul.tasks]` is written as an inline table.
    fn inline_tasks(name: &str) -> (Panel, tempfile::TempDir) {
        let base = Config::default()
            .to_toml()
            .replace("[raul.tasks]\nsort = \"id\"\nreverse = false\n", "");
        let form = "tasks = { sort = \"id\", reverse = false }\n";
        let text = base.replace("icons = \"nerd\"\n", &format!("icons = \"nerd\"\n{form}"));
        panel_with(name, &text)
    }

    #[test]
    fn an_inline_table_value_is_a_stop() {
        // An inline table puts several values on one line: each is a stop of
        // its own, drawn as the file writes it, and a save keeps it inline.
        let (mut panel, _scratch) = inline_tasks("inline-stops");
        assert!(!panel.read_only(), "the file cannot be read");
        let ids = panel.ids();
        for id in ["raul.tasks.sort", "raul.tasks.reverse"] {
            assert!(
                ids.iter().any(|stop| stop == id),
                "{id} is not a stop: {ids:?}"
            );
        }
        assert!(
            ids.iter().position(|id| id == "raul.tasks.sort")
                < ids.iter().position(|id| id == "raul.tasks.reverse"),
            "the stops are not in the line's order: {ids:?}"
        );
        let rows = draw(&panel, 100, 200, None);
        let shown = inner(&rows);
        assert!(
            shown.contains("tasks = { sort = \"id\", reverse = false }"),
            "{shown}"
        );
        // Both are set in the file, so neither is a default drawn in its place.
        assert!(
            !shown
                .lines()
                .any(|line| line.contains("tasks = { sort = \"id\"") && line.contains("(default")),
            "{shown}"
        );

        // A change edits the value in place, and the save keeps the inline form.
        choose(&mut panel, "raul.tasks.sort", 1);
        assert!(panel.unsaved(), "the pick did not change the sort");
        let rows = draw(&panel, 100, 200, Some("raul.tasks.sort"));
        assert!(
            inner(&rows).contains("tasks = { sort = \"created\", reverse = false }"),
            "{}",
            rows.join("\n")
        );
        choose(&mut panel, "raul.tasks.reverse", -1);
        assert!(panel.unsaved(), "the pick did not change reverse");
        assert!(panel.save(), "{:?}", panel.notice());
        let path = panel.path.clone().expect("the file path");
        let saved = fs::read_to_string(&path).expect("the saved file");
        assert!(
            saved.contains("tasks = { sort = \"created\", reverse = true }"),
            "{saved}"
        );
        assert!(!saved.contains("[raul.tasks]"), "{saved}");
        let config = Config::from_toml(&saved).expect("the saved file reads");
        assert_eq!(config.raul.tasks.sort, "created");
        assert!(config.raul.tasks.reverse);
        let rows = draw(&panel, 100, 200, None);
        assert!(
            inner(&rows).contains("tasks = { sort = \"created\", reverse = true }"),
            "{}",
            rows.join("\n")
        );
    }

    #[test]
    fn an_inline_table_text_value_is_typed_in_place() {
        let text = "round_limit = 5\norder = []\nagents = { orchestrator = { harness = \"claude\", model = \"claude-opus-5-5\", effort = \"medium\" }, builder = { harness = \"claude\", model = \"claude-haiku-5-5\", effort = \"high\" } }\n";
        let (mut panel, _scratch) = panel_with("inline-text", text);
        assert!(!panel.read_only(), "the file cannot be read");
        assert!(
            panel.ids().iter().any(|id| id == "agents.builder.model"),
            "{:?}",
            panel.ids()
        );
        panel.begin("agents.builder.model");
        panel.step_pick(99);
        panel.keep_pick();
        assert!(panel.editing(), "type an id… did not open the input");
        panel
            .typing()
            .expect("the text")
            .replace_range(.., "new-model");
        let rows = draw(&panel, 300, 40, Some("agents.builder.model"));
        assert!(
            row_with(&rows, "agents = {").contains("model = \"new-model \""),
            "{}",
            rows.join("\n")
        );
        panel.keep();
        assert!(!panel.editing());
        assert_eq!(panel.draft.agents[1].model, "new-model");
        assert!(panel.save(), "{:?}", panel.notice());
        let path = panel.path.clone().expect("the file path");
        let saved = fs::read_to_string(&path).expect("the saved file");
        assert!(saved.contains("model = \"new-model\""), "{saved}");
        assert!(saved.contains("agents = {"), "{saved}");
        assert!(!saved.contains("[agents"), "{saved}");
        let config = Config::from_toml(&saved).expect("the saved file reads");
        assert_eq!(config.agents[1].model, "new-model");
    }

    #[test]
    fn an_inline_table_stop_highlights_only_its_value() {
        let theme = theme();
        let (panel, _scratch) = inline_tasks("inline-highlight");
        let tint = theme.text.selected_bg.bg.expect("a tint");
        let line = "tasks = { sort = \"id\", reverse = false }";
        let buffer = buffer_of(&panel, &theme, 100, 200, Some("raul.tasks.reverse"));
        assert_eq!(cell_on(&buffer, line, "false").bg, tint, "the value");
        for token in ["\"id\"", "reverse", "tasks"] {
            assert_ne!(
                cell_on(&buffer, line, token).bg,
                tint,
                "{token} was highlighted with the cursor"
            );
        }
        let buffer = buffer_of(&panel, &theme, 100, 200, Some("raul.tasks.sort"));
        assert_eq!(cell_on(&buffer, line, "\"id\"").bg, tint, "the other value");
        for token in ["false", "sort", "tasks"] {
            assert_ne!(
                cell_on(&buffer, line, token).bg,
                tint,
                "{token} was highlighted with the cursor"
            );
        }
    }

    #[test]
    fn an_inline_table_line_answers_a_click_on_each_value() {
        let (panel, _scratch) = inline_tasks("inline-hits");
        let theme = theme();
        let mut terminal = Terminal::new(TestBackend::new(100, 200)).expect("a test terminal");
        let mut view = View::default();
        terminal
            .draw(|frame| {
                render_view(
                    frame,
                    frame.area(),
                    &theme,
                    IconSet::Nerd,
                    None,
                    &mut view,
                    &panel,
                );
            })
            .expect("drawing the settings tab");
        let buffer = terminal.backend().buffer();
        let area = *buffer.area();
        let row_text = |y: u16| -> String {
            (0..area.width)
                .map(|x| buffer.cell((x, y)).map_or(" ", |cell| cell.symbol()))
                .collect()
        };
        let row = (0..area.height)
            .find(|y| row_text(*y).contains("tasks = { sort = \"id\", reverse = false }"))
            .expect("the inline table is drawn");
        // The border takes the first row, and the hit columns are from the
        // line's left edge, where the bar takes the first column.
        let hits = view.hits_at(usize::from(row - 1));
        let ids: Vec<&str> = hits.iter().map(|(_, id)| id.as_str()).collect();
        assert_eq!(ids, ["raul.tasks.sort", "raul.tasks.reverse"]);
        let text = row_text(row);
        for (columns, id) in hits {
            let value = if id == "raul.tasks.sort" {
                "\"id\""
            } else {
                "false"
            };
            let at = text.find(value).expect("the value is drawn");
            let start = text[..at].chars().count() - 1;
            assert_eq!(
                *columns,
                start..start + value.chars().count(),
                "{id} covers another range: {hits:?}"
            );
        }
    }

    #[test]
    fn a_reason_line_under_an_inline_table_answers_to_the_value_it_names() {
        // A reason line drawn under an inline table's line belongs to the
        // value it names, not to the line's first stop: a click on it selects
        // that value, so a second click edits that value and not another.
        let text = "round_limit = 5\norder = []\nagents = { orchestrator = { harness = \"claude\", model = \"claude-opus-5-5\", effort = \"medium\" }, builder = { harness = \"claude\", model = \"claude-haiku-5-5\", effort = \"high\" } }\n";
        let (mut panel, _scratch) = panel_with("inline-reason", text);
        assert!(!panel.read_only(), "the file cannot be read");
        type_a_model(&mut panel);
        panel
            .typing()
            .expect("the model input")
            .replace_range(.., "a#b");
        let theme = theme();
        let mut terminal = Terminal::new(TestBackend::new(100, 200)).expect("a test terminal");
        let mut view = View::default();
        terminal
            .draw(|frame| {
                render_view(
                    frame,
                    frame.area(),
                    &theme,
                    IconSet::Nerd,
                    Some("agents.builder.model"),
                    &mut view,
                    &panel,
                );
            })
            .expect("drawing the settings tab");
        let buffer = terminal.backend().buffer();
        let area = *buffer.area();
        let row_text = |y: u16| -> String {
            (0..area.width)
                .map(|x| buffer.cell((x, y)).map_or(" ", |cell| cell.symbol()))
                .collect()
        };
        let row = (0..area.height)
            .find(|y| row_text(*y).contains("agents = {"))
            .expect("the inline table is drawn");
        assert!(
            row_text(row + 1).contains("a model is one word"),
            "{}",
            row_text(row + 1)
        );
        // The border takes the first terminal row, so the reason is view line
        // `row` when the inline line is terminal row `row`.
        let reason_line = usize::from(row);
        assert_eq!(
            view.row_at(reason_line),
            Some("agents.builder.model"),
            "a click on the reason line answers to another value"
        );
        assert!(
            view.hits_at(reason_line).is_empty(),
            "the reason line answers by column: {:?}",
            view.hits_at(reason_line)
        );
    }

    #[test]
    fn a_multi_line_string_hides_its_lines_from_the_pane() {
        // A line inside a multi-line string is the string's text, not a header,
        // an assignment or an inline table: it offers no stops, and a save
        // writes no table the file never had.
        let base = Config::default()
            .to_toml()
            .replace("[raul.tasks]\nsort = \"id\"\nreverse = false\n", "");
        let string = "note = \"\"\"\n\
tasks = { sort = \"id\", reverse = true }\n\
theme = \"nord\"\n\
tasks.sort = \"id\"\n\
[agents.builder]\n\
model = \"fake-model\"\n\
\"\"\"\n";
        let text = base.replace("icons = \"nerd\"\n", &format!("icons = \"nerd\"\n{string}"));
        let (mut panel, _scratch) = panel_with("multiline-stops", &text);
        assert!(!panel.read_only(), "the file cannot be read");
        let ids = panel.ids();
        for id in [
            "raul.theme",
            "raul.tasks.sort",
            "raul.tasks.reverse",
            "agents.builder.model",
        ] {
            assert_eq!(
                ids.iter().filter(|stop| stop.as_str() == id).count(),
                1,
                "{id} has a stop from the string: {ids:?}"
            );
        }
        let parts = panel.parts();
        assert!(
            !parts
                .iter()
                .any(|part| matches!(part.shape, Shape::Inline { .. })),
            "a line of the string was read as an inline table"
        );
        let inside = "tasks = { sort = \"id\", reverse = true }";
        let part = parts
            .iter()
            .find(|part| matches!(&part.shape, Shape::Toml(line) if line.as_str() == inside))
            .expect("the string's line is drawn as text");
        assert!(part.stops.is_empty(), "{:?}", part.stops);
        // Nothing changed: a save keeps the string and writes no [raul.tasks].
        assert!(panel.save(), "{:?}", panel.notice());
        let path = panel.path.clone().expect("the file path");
        let saved = fs::read_to_string(&path).expect("the saved file");
        assert!(!saved.contains("[raul.tasks]"), "{saved}");
        let config = Config::from_toml(&saved).expect("the saved file reads");
        assert_eq!(config.raul.tasks.sort, "id");
        assert!(!config.raul.tasks.reverse);
        assert_eq!(config.agents[1].model, Config::default().agents[1].model);
    }

    #[test]
    fn a_multi_line_literal_and_escaped_quotes_hide_only_their_own_lines() {
        let base = Config::default()
            .to_toml()
            .replace("[raul.tasks]\nsort = \"id\"\nreverse = false\n", "");
        let comment = "# a \"\"\" in a comment opens nothing\n\
label = \"escaped \\\"\\\"\\\" quotes\"\n";
        let literal = "note = '''\n\
tasks = { sort = \"created\", reverse = true }\n\
'''\n";
        let text = base.replace("[raul]\n", &format!("[raul]\n{comment}{literal}"));
        let (panel, _scratch) = panel_with("multiline-literal", &text);
        assert!(!panel.read_only(), "the file cannot be read");
        let ids = panel.ids();
        for id in ["raul.tasks.sort", "raul.tasks.reverse", "raul.theme"] {
            assert_eq!(
                ids.iter().filter(|stop| stop.as_str() == id).count(),
                1,
                "{id} is not read once: {ids:?}"
            );
        }
    }

    #[test]
    fn a_dotted_value_is_a_stop() {
        // A dotted key under `[raul]` is a value the tab edits: `tasks.sort` is
        // `raul.tasks`'s `sort`, drawn as the file writes it, and a save keeps
        // the dotted form.
        let base = Config::default()
            .to_toml()
            .replace("[raul.tasks]\nsort = \"id\"\nreverse = false\n", "");
        let dotted = "tasks.sort = \"id\"\ntasks.reverse = false\n";
        let text = base.replace("icons = \"nerd\"\n", &format!("icons = \"nerd\"\n{dotted}"));
        let (mut panel, _scratch) = panel_with("dotted-stops", &text);
        assert!(!panel.read_only(), "the file cannot be read");
        let ids = panel.ids();
        for id in ["raul.tasks.sort", "raul.tasks.reverse"] {
            assert!(
                ids.iter().any(|stop| stop == id),
                "{id} is not a stop: {ids:?}"
            );
        }
        let rows = draw(&panel, 100, 200, None);
        let shown = inner(&rows);
        for line in ["tasks.sort = \"id\"", "tasks.reverse = false"] {
            assert!(shown.contains(line), "{line} is missing: {shown}");
        }
        assert!(
            !shown
                .lines()
                .any(|line| line.contains("tasks.sort = \"id\"") && line.contains("(default")),
            "{shown}"
        );
        // A change saves in place, keeping the dotted form.
        choose(&mut panel, "raul.tasks.sort", 1);
        assert!(panel.unsaved(), "the pick did not change the sort");
        assert!(panel.save(), "{:?}", panel.notice());
        let path = panel.path.clone().expect("the file path");
        let saved = fs::read_to_string(&path).expect("the saved file");
        assert!(saved.contains("tasks.sort = \"created\""), "{saved}");
        assert!(saved.contains("tasks.reverse = false"), "{saved}");
        assert!(!saved.contains("[raul.tasks]"), "{saved}");
        let config = Config::from_toml(&saved).expect("the saved file reads");
        assert_eq!(config.raul.tasks.sort, "created");
        assert!(!config.raul.tasks.reverse);
        let rows = draw(&panel, 100, 200, None);
        assert!(
            inner(&rows).contains("tasks.sort = \"created\""),
            "{}",
            rows.join("\n")
        );
    }

    #[test]
    fn a_quoted_key_with_a_dot_is_not_a_dotted_key() {
        // `"tasks.sort"` is one literal key, not the dotted `tasks.sort`.
        let base = Config::default()
            .to_toml()
            .replace("[raul.tasks]\nsort = \"id\"\nreverse = false\n", "");
        let text = base.replace(
            "icons = \"nerd\"\n",
            "icons = \"nerd\"\n\"tasks.sort\" = \"id\"\n",
        );
        let (panel, _scratch) = panel_with("quoted-dot", &text);
        assert!(!panel.read_only(), "the file cannot be read");
        let ids = panel.ids();
        // Only the default row the file leaves out is a stop; the quoted line
        // is text.
        assert_eq!(
            ids.iter()
                .filter(|stop| stop.as_str() == "raul.tasks.sort")
                .count(),
            1,
            "{ids:?}"
        );
        let rows = draw(&panel, 100, 200, None);
        assert!(
            inner(&rows).contains("\"tasks.sort\" = \"id\""),
            "{}",
            rows.join("\n")
        );
    }

    #[test]
    fn the_cursor_bar_marks_the_value_it_is_on() {
        let (panel, _, _scratch) = panel("bar");
        let rows = draw(&panel, 100, 60, Some("round_limit"));
        let bar = Icon::CursorBar.glyph(IconSet::Nerd);
        let marked: Vec<&String> = rows.iter().filter(|row| row.contains(bar)).collect();
        assert_eq!(marked.len(), 1, "{}", rows.join("\n"));
        assert!(marked[0].contains("round_limit = 5"), "{}", marked[0]);
    }

    #[test]
    fn a_choice_opens_a_picker_over_its_choices() {
        let (mut panel, _, _scratch) = panel("picker-open");
        panel.begin("raul.theme");
        assert!(panel.picking(), "enter did not open the picker");
        assert!(!panel.editing(), "a choice was typed inline");
        let rows = draw_pick(&panel, 100, 40);
        let text = rows.join("\n");
        assert!(text.contains("raul.theme"), "{text}");
        for preset in [
            "dark",
            "nord",
            "catppuccin",
            "dracula",
            "light",
            "latte",
            "alucard",
            "terminal",
        ] {
            assert!(
                rows.iter().any(|row| row.contains(preset)),
                "{preset}: {text}"
            );
        }
        // The cursor is on the choice in force, and the picker is the pane.
        assert_eq!(panel.pick.as_ref().map(|pick| pick.cursor), Some(0));
        panel.keep_pick();
        assert!(!panel.picking());
    }

    #[test]
    fn the_theme_picker_lists_the_theme_files_beside_the_presets() {
        let (_scratch, home) = scratch("theme-files");
        // A theme file under the home, beside the presets.
        let dir = coding_crew_theme::themes_dir(&home);
        fs::create_dir_all(&dir).expect("the themes folder");
        fs::write(dir.join("mine.toml"), "[colors]\n").expect("the theme file");
        let mut panel = Panel::open(Some(&home), Overrides::default());
        panel.begin("raul.theme");
        let options = panel.pick.as_ref().expect("the pick").options.clone();
        assert!(
            options.contains(&"nord".to_string()),
            "the presets are in the list: {options:?}"
        );
        assert_eq!(
            options.last().map(String::as_str),
            Some("mine"),
            "the theme file is in the list: {options:?}"
        );
    }

    #[test]
    fn a_refusal_keeps_its_line_when_the_theme_cannot_be_read() {
        let (mut panel, _, _scratch) = panel("theme-refusal");
        // A theme file under the home that cannot be read, written after the
        // pane read the themes on offer.
        let home = panel.home.clone().expect("the home");
        let dir = coding_crew_theme::themes_dir(&home);
        fs::create_dir_all(&dir).expect("the themes folder");
        fs::write(dir.join("broken.toml"), "[colors]\n").expect("the theme file");
        // The draft names it: the pane does not offer it, so the save is
        // refused and the refusal is on the pane's line.
        panel.draft.raul.theme = "broken".to_string();
        assert!(!panel.save(), "the save was not refused");
        let refusal = panel.notice().expect("the refusal").to_string();
        assert!(refusal.starts_with("not saved:"), "{refusal}");
        // The theme that cannot be read is named on a line of its own.
        assert!(panel.theme().is_none(), "the theme was painted");
        let theme = panel.theme_notice().expect("the theme's line").to_string();
        assert!(theme.contains("broken.toml"), "{theme}");
        // The refusal keeps the line it wrote.
        assert_eq!(panel.notice(), Some(refusal.as_str()));
    }

    #[test]
    fn a_pick_previews_each_choice_and_keep_keeps_it() {
        let (mut panel, path, _scratch) = panel("picker-preview");
        panel.begin("raul.theme");
        panel.step_pick(1);
        assert_eq!(
            preset_of(&mut panel),
            Some(Preset::Nord),
            "the cursor did not preview"
        );
        assert!(panel.unsaved());
        panel.keep_pick();
        assert_eq!(
            preset_of(&mut panel),
            Some(Preset::Nord),
            "keep dropped the choice"
        );
        // Nothing is written until save.
        assert!(
            fs::read_to_string(&path)
                .expect("the file")
                .contains("theme = \"dark\""),
            "a pick was written before save"
        );
        assert!(panel.title().contains("● modified"), "{}", panel.title());
    }

    #[test]
    fn a_pick_stops_at_either_end_of_its_list() {
        let (mut panel, _, _scratch) = panel("picker-ends");
        panel.begin("raul.theme");
        panel.step_pick(-1);
        assert_eq!(
            preset_of(&mut panel),
            Some(Preset::Dark),
            "the top moved past its end"
        );
        panel.step_pick(99);
        assert_eq!(
            preset_of(&mut panel),
            Some(Preset::Terminal),
            "the list ran past its end"
        );
        panel.step_pick(-99);
        assert_eq!(preset_of(&mut panel), Some(Preset::Dark));
        panel.keep_pick();
    }

    #[test]
    fn esc_restores_the_choice_the_pick_opened_on() {
        let (mut panel, _, _scratch) = panel("picker-restore");
        panel.begin("raul.theme");
        panel.step_pick(2);
        assert_eq!(preset_of(&mut panel), Some(Preset::Catppuccin));
        panel.drop_pick();
        assert!(!panel.picking());
        assert_eq!(
            preset_of(&mut panel),
            Some(Preset::Dark),
            "esc kept the preview"
        );
        assert!(!panel.unsaved(), "esc left a change in the draft");
    }

    #[test]
    fn esc_keeps_a_change_made_before_the_pick_opened() {
        let (mut panel, _, _scratch) = panel("picker-before");
        panel.begin("raul.tasks.reverse");
        panel.step_pick(-1);
        panel.keep_pick();
        panel.begin("raul.theme");
        panel.step_pick(1);
        panel.drop_pick();
        assert!(
            panel.unsaved(),
            "esc dropped a change the pick did not make"
        );
        assert!(panel.draft.raul.tasks.reverse);
    }

    #[test]
    fn a_pick_starts_on_the_value_in_force() {
        let (mut panel, _, _scratch) = panel("picker-cursor");
        panel.begin("raul.tasks.reverse");
        assert_eq!(
            panel.pick.as_ref().map(|pick| pick.cursor),
            Some(1),
            "false"
        );
        let rows = draw_pick(&panel, 100, 40);
        let text = rows.join("\n");
        assert!(text.contains("true") && text.contains("false"), "{text}");
        panel.drop_pick();
    }

    #[test]
    fn a_number_or_a_word_is_typed_not_picked() {
        let (mut panel, _, _scratch) = panel("not-choice");
        panel.begin("round_limit");
        assert!(panel.editing());
        assert!(!panel.picking());
        panel.drop_edit();
        // A model is picked from its harness's list, and `type an id…` types it.
        panel.begin("agents.builder.model");
        assert!(panel.picking());
        assert!(!panel.editing());
        panel.drop_pick();
        assert!(!panel.unsaved());
    }

    #[test]
    fn a_word_is_typed_inline_and_kept_or_dropped() {
        let (mut panel, _, _scratch) = panel("typed");
        type_a_model(&mut panel);
        assert!(panel.editing());
        panel.typing().expect("the text").push_str("-x");
        let rows = draw(&panel, 100, 60, Some("agents.builder.model"));
        assert!(row_with(&rows, "claude-haiku-5-5-x").contains("-x"));
        panel.keep();
        assert!(!panel.editing());
        assert_eq!(panel.draft.agents[1].model, "claude-haiku-5-5-x");

        assert!(
            !panel.ids().iter().any(|id| id.ends_with(".name")),
            "an agent's name is its table's, not a value"
        );
    }

    #[test]
    fn a_harness_is_picked_from_the_table_and_its_efforts_follow_it() {
        let (mut panel, _, _scratch) = panel("harness");
        panel.reader = listing;
        // The builder runs haiku at high: opencode is next in the table, and
        // lists haiku at low, medium and high, so the model and effort stay.
        panel.begin("agents.builder.harness");
        panel.step_pick(1);
        panel.keep_pick();
        assert_eq!(panel.draft.agents[1].harness, "opencode");
        assert_eq!(panel.draft.agents[1].model, "claude-haiku-5-5");
        assert_eq!(panel.draft.agents[1].effort.as_deref(), Some("high"));
        // The effort is picked from opencode's levels; the cursor starts on high.
        panel.begin("agents.builder.effort");
        let rows = draw_pick(&panel, 100, 40);
        assert!(
            rows.iter().any(|row| row.contains("medium")),
            "{}",
            rows.join("\n")
        );
        panel.step_pick(-1);
        panel.keep_pick();
        assert_eq!(panel.draft.agents[1].effort.as_deref(), Some("medium"));
        // The harness list ends at the last harness and does not wrap.
        panel.begin("agents.builder.harness");
        panel.step_pick(9);
        panel.keep_pick();
        assert_eq!(panel.draft.agents[1].harness, "pi");
    }

    #[test]
    fn enter_on_a_pick_opened_on_an_unset_effort_sets_the_first_level() {
        let (mut panel, _, _scratch) = panel("unset-effort");
        // No effort in force: the pick opens on the harness's first level, and
        // enter keeps that level rather than the old, unset value.
        panel.draft.agents[1].effort = None;
        panel.begin("agents.builder.effort");
        panel.keep_pick();
        assert_eq!(panel.draft.agents[1].effort.as_deref(), Some("low"));
        assert!(!panel.picking());
    }

    #[test]
    fn the_effort_list_is_the_levels_of_the_model_in_force() {
        let (mut panel, _, _scratch) = panel("levels-list");
        // haiku takes three levels, so the list has no xhigh or max.
        panel.begin("agents.builder.effort");
        assert!(panel.picking());
        assert_eq!(
            panel.pick.as_ref().map(|pick| pick.options.clone()),
            Some(vec![
                "low".to_string(),
                "medium".to_string(),
                "high".to_string()
            ])
        );
        panel.drop_pick();
        // A model that takes no level has no list: the pane says why.
        panel.draft.agents[1].model = "opencode-go/kimi-k3".to_string();
        panel.draft.agents[1].harness = "opencode".to_string();
        panel.reader = listing;
        panel.begin("agents.builder.effort");
        assert!(!panel.picking());
        assert_eq!(
            panel.notice(),
            Some("opencode-go/kimi-k3 takes no effort level")
        );
    }

    /// A catalogue that cannot be read: its tool is not there.
    fn unreadable(_harness: &Harness) -> Result<Catalog, String> {
        Err("opencode api --standalone model.list: not found".to_string())
    }

    /// The effort list of a model the catalogue does not list: the harness's
    /// levels, then `none`, then `type a level…`.
    fn unlisted_effort(name: &str) -> (Panel, PathBuf, tempfile::TempDir) {
        let (mut panel, path, scratch) = panel(name);
        panel.reader = listing;
        panel.draft.agents[1].harness = "opencode".to_string();
        panel.draft.agents[1].model = "opencode-go/new-model".to_string();
        panel.draft.agents[1].effort = None;
        panel.begin("agents.builder.effort");
        (panel, path, scratch)
    }

    #[test]
    fn an_effort_of_a_model_the_list_does_not_name_is_picked_from_the_harness_levels() {
        let (panel, _, _scratch) = unlisted_effort("effort-unlisted");
        assert!(panel.picking());
        assert_eq!(
            panel.pick.as_ref().map(|pick| pick.options.clone()),
            Some(vec![
                "low".to_string(),
                "medium".to_string(),
                "high".to_string(),
                "none".to_string(),
                TYPE_A_LEVEL.to_string(),
            ])
        );
    }

    #[test]
    fn none_on_a_model_the_list_does_not_name_saves_an_empty_effort() {
        let (mut panel, path, _scratch) = unlisted_effort("effort-none");
        panel.step_pick(3);
        panel.keep_pick();
        assert_eq!(panel.draft.agents[1].effort.as_deref(), Some(""));
        assert!(panel.save(), "{:?}", panel.notice());
        let text = fs::read_to_string(&path).expect("the file");
        assert!(text.contains("effort = \"\""), "{text}");
    }

    #[test]
    fn type_a_level_takes_one_word_for_a_model_the_list_does_not_name() {
        let (mut panel, _, _scratch) = unlisted_effort("effort-typed");
        // `type a level…` opens the inline input, and previews nothing.
        panel.step_pick(4);
        panel.keep_pick();
        assert!(panel.editing());
        panel.typing().expect("the text").push_str("a b");
        panel.keep();
        assert!(panel.editing(), "a level of two words was kept");
        assert_eq!(panel.draft.agents[1].effort, None);
        panel.typing().expect("the text").replace_range(.., "ultra");
        panel.keep();
        assert!(!panel.editing());
        assert_eq!(panel.draft.agents[1].effort.as_deref(), Some("ultra"));
    }

    #[test]
    fn an_effort_whose_list_cannot_be_read_says_why_and_offers_a_typed_level() {
        // The read's error is the notice, and the picker still lists the one
        // way to an effort: `type a level…`, as a model's read offers `type an id…`.
        let (mut panel, _, _scratch) = panel("effort-unreadable");
        panel.reader = unreadable;
        panel.draft.agents[1].harness = "opencode".to_string();
        panel.draft.agents[1].model = "opencode-go/glm-5.3".to_string();
        panel.begin("agents.builder.effort");
        assert!(panel.picking());
        assert_eq!(
            panel.pick.as_ref().map(|pick| pick.options.clone()),
            Some(vec![TYPE_A_LEVEL.to_string()])
        );
        assert_eq!(
            panel.notice(),
            Some(
                "the model catalog cannot be read: opencode api --standalone model.list: not found"
            )
        );
    }

    #[test]
    fn a_typed_level_is_kept_when_the_effort_list_cannot_be_read() {
        let (mut panel, path, _scratch) = panel("effort-unreadable-typed");
        panel.reader = unreadable;
        panel.draft.agents[1].harness = "opencode".to_string();
        panel.draft.agents[1].model = "opencode-go/glm-5.3".to_string();
        panel.begin("agents.builder.effort");
        panel.step_pick(1);
        panel.keep_pick();
        assert!(panel.editing(), "type a level… did not open the input");
        panel.typing().expect("the text").push_str("ultra");
        panel.keep();
        assert!(!panel.editing());
        assert_eq!(panel.draft.agents[1].effort.as_deref(), Some("ultra"));
        assert!(panel.save(), "{:?}", panel.notice());
        let text = fs::read_to_string(&path).expect("the file");
        assert!(text.contains("effort = \"ultra\""), "{text}");
    }

    #[test]
    fn a_model_whose_list_cannot_be_read_offers_a_typed_id() {
        let (mut panel, _, _scratch) = panel("model-unreadable");
        panel.reader = unreadable;
        panel.draft.agents[1].harness = "opencode".to_string();
        panel.begin("agents.builder.model");
        assert_eq!(
            panel.pick.as_ref().map(|pick| pick.options.clone()),
            Some(vec![TYPE_AN_ID.to_string()])
        );
        assert!(
            panel
                .notice()
                .is_some_and(|notice| notice.starts_with("the model catalog cannot be read"))
        );
    }

    #[test]
    fn an_effort_on_a_model_that_takes_none_is_a_dash() {
        let (mut panel, _, _scratch) = panel("effort-dash");
        panel.reader = listing;
        panel.draft.agents[1].harness = "opencode".to_string();
        panel.draft.agents[1].model = "opencode-go/kimi-k3".to_string();
        panel.draft.agents[1].effort = None;
        panel.load("opencode").expect("the listing");
        let rows = draw(&panel, 100, 60, None);
        assert!(
            row_with(&rows, "effort = —").contains('—'),
            "{}",
            rows.join("\n")
        );
    }

    /// A file whose builder names a model and no harness or effort.
    const NO_HARNESS: &str = "round_limit = 5\norder = []\n\n[agents.orchestrator]\nharness = \"claude\"\nmodel = \"claude-opus-5-5\"\neffort = \"medium\"\n\n[agents.builder]\nmodel = \"claude-haiku-5-5\"\n";

    #[test]
    fn a_missing_harness_and_effort_show_as_empty_rows_that_can_be_set() {
        // The file reads, so the tab is not read-only; the two values it leaves
        // out are rows, empty and cursor stops, after the builder's model.
        let (panel, _scratch) = panel_with("no-harness-rows", NO_HARNESS);
        assert!(!panel.read_only(), "a file with no harness is read-only");
        let ids = panel.ids();
        assert!(
            ids.contains(&"agents.builder.harness".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"agents.builder.effort".to_string()),
            "{ids:?}"
        );
        let rows = draw(&panel, 100, 200, None);
        // The builder's table is the last one: its rows are the last of each.
        let harness = rows
            .iter()
            .rfind(|row| row.contains("harness = "))
            .expect("a harness row");
        assert!(harness.contains("harness =  "), "{harness}");
        assert!(harness.contains("(not in the file yet)"), "{harness}");
        let effort = rows
            .iter()
            .rfind(|row| row.contains("effort = "))
            .expect("an effort row");
        assert!(effort.contains("effort =  "), "{effort}");
        let model = rows
            .iter()
            .rposition(|row| row.contains("model = \"claude-haiku"))
            .expect("the model");
        let harness_at = rows
            .iter()
            .rposition(|row| row.contains("harness = "))
            .expect("the row");
        assert_eq!(
            harness_at,
            model + 1,
            "the harness row is after the model: {rows:?}"
        );
    }

    #[test]
    fn a_missing_harness_and_effort_are_set_and_saved_through_the_writer() {
        let (mut panel, _scratch) = panel_with("no-harness-save", NO_HARNESS);
        panel.reader = listing;
        choose(&mut panel, "agents.builder.harness", 0);
        assert!(panel.unsaved(), "the pick did not change the harness");
        choose(&mut panel, "agents.builder.effort", 0);
        assert!(
            panel.save(),
            "the save was refused: {:?} {:?}",
            panel.notice(),
            panel.first_reason()
        );
        assert!(!panel.unsaved());
        let saved = fs::read_to_string(panel.path.clone().expect("the file")).expect("the file");
        let table = saved
            .split("[agents.builder]")
            .nth(1)
            .and_then(|rest| rest.split("\n\n").next())
            .expect("the builder's table");
        assert!(table.contains("harness = \"claude\""), "{saved}");
        assert!(table.contains("effort = \""), "{saved}");
        let config = Config::from_toml(&saved).expect("the saved file reads");
        let builder = config
            .agents
            .iter()
            .find(|agent| agent.role == Role::Builder)
            .expect("the builder");
        assert_eq!(builder.harness, "claude");
        assert!(builder.effort.is_some(), "the effort is not saved");
    }

    #[test]
    fn absent_effort_file_saves() {
        // The builder's table names a model and no harness or effort: the rows
        // the file leaves out are not a reason to refuse a save of another row.
        let (mut absent, _scratch) = panel_with("absent-effort", NO_HARNESS);
        choose(&mut absent, "raul.theme", 1);
        assert!(absent.unsaved(), "the pick did not change the theme");
        assert!(
            absent.save(),
            "the save was refused: {:?} {:?}",
            absent.notice(),
            absent.first_reason()
        );
        let saved = fs::read_to_string(absent.path.clone().expect("the file")).expect("the file");
        assert!(saved.contains("theme = \"nord\""), "{saved}");
        assert!(
            saved.contains("model = \"claude-haiku-5-5\""),
            "the file's own model was lost: {saved}"
        );

        // An effort a model pick cleared is none, which is no reason either:
        // kimi takes no level, so the effort the draft had is gone.
        let (mut cleared, _, _scratch) = panel("absent-effort-cleared");
        cleared.reader = listing;
        cleared.draft.agents[1].harness = "opencode".to_string();
        cleared.draft.agents[1].model = "opencode-go/glm-5.3".to_string();
        cleared.draft.agents[1].effort = Some("high".to_string());
        cleared.begin("agents.builder.model");
        cleared.step_pick(1);
        cleared.keep_pick();
        assert_eq!(cleared.draft.agents[1].effort, None);
        assert!(
            cleared.save(),
            "the save was refused: {:?} {:?}",
            cleared.notice(),
            cleared.first_reason()
        );
    }

    #[test]
    fn the_pane_draws_a_reason_only_for_a_value_the_save_checks() {
        // The builder's table names a model and no harness or effort, and the
        // theme changed: the save takes the file, so the rows the file leaves
        // out draw no reason.
        let (mut absent, _scratch) = panel_with("reason-absent", NO_HARNESS);
        choose(&mut absent, "raul.theme", 1);
        let rows = draw(&absent, 100, 200, None);
        assert!(
            rows.iter()
                .all(|row| !row.contains("is not one of") && !row.contains("is empty")),
            "a row the save takes drew a reason: {rows:?}"
        );
        assert!(
            absent.save(),
            "the save was refused: {:?} {:?}",
            absent.notice(),
            absent.first_reason()
        );

        // An effort a model pick cleared is none, which is no reason either.
        let (mut cleared, _, _scratch) = panel("reason-cleared");
        cleared.reader = listing;
        cleared.draft.agents[1].harness = "opencode".to_string();
        cleared.draft.agents[1].model = "opencode-go/glm-5.3".to_string();
        cleared.draft.agents[1].effort = Some("high".to_string());
        cleared.begin("agents.builder.model");
        cleared.step_pick(1);
        cleared.keep_pick();
        assert_eq!(cleared.draft.agents[1].effort, None);
        let rows = draw(&cleared, 100, 200, None);
        assert!(
            rows.iter().any(|row| row.contains("effort = —")),
            "the effort is not drawn as none: {rows:?}"
        );
        assert!(
            rows.iter().all(|row| !row.contains("is not one of")),
            "an effort that is none drew a reason: {rows:?}"
        );

        // A value the file cannot hold still draws its reason.
        let (mut refused, _, _scratch) = panel("reason-refused");
        refused.reader = listing;
        refused.draft.agents[1].harness = "opencode".to_string();
        refused.begin("agents.builder.model");
        refused.keep_pick();
        refused.draft.agents[1].effort = Some("xhigh".to_string());
        let rows = draw(&refused, 100, 200, None);
        assert!(
            rows.iter().any(|row| row.contains("xhigh is not one of")),
            "a value the save refuses drew no reason: {rows:?}"
        );
    }

    #[test]
    fn an_open_edit_draws_its_reason_whatever_the_save_checks() {
        // `type a level…` on a model the catalogue does not list opens an edit
        // on nothing. The save never sees the text being typed, so `keep()` is
        // the gate that refuses it, and the reason line is the pane's only
        // account of the refusal: `keep()` sets no notice.
        let (mut panel, _, _scratch) = unlisted_effort("reason-typed");
        panel.step_pick(4);
        panel.keep_pick();
        assert!(panel.editing(), "type a level… did not open the input");
        assert_eq!(panel.typing().as_deref().map(String::as_str), Some(""));
        panel.keep();
        assert!(panel.editing(), "an empty level was kept");
        assert_eq!(panel.notice(), None, "keep() sets a notice");
        let rows = draw(&panel, 100, 200, Some("agents.builder.effort"));
        assert!(
            rows.iter().any(|row| row.contains("effort is empty")),
            "a refused keep drew no reason: {rows:?}"
        );

        // A level the file can hold draws none, and the edit closes.
        panel.typing().expect("the text").replace_range(.., "ultra");
        let rows = draw(&panel, 100, 200, Some("agents.builder.effort"));
        assert!(
            rows.iter()
                .all(|row| !row.contains("is empty") && !row.contains("is not one of")),
            "a level the file can hold drew a reason: {rows:?}"
        );
        panel.keep();
        assert!(!panel.editing());
    }

    #[test]
    fn a_model_pick_clears_an_effort_the_new_model_does_not_take() {
        let (mut panel, _, _scratch) = panel("model-levels");
        panel.reader = listing;
        panel.draft.agents[1].harness = "opencode".to_string();
        panel.draft.agents[1].model = "opencode-go/glm-5.3".to_string();
        panel.draft.agents[1].effort = Some("high".to_string());
        // glm takes high: a pick of kimi, which takes none, clears it.
        panel.begin("agents.builder.model");
        panel.step_pick(1);
        panel.keep_pick();
        assert_eq!(panel.draft.agents[1].model, "opencode-go/kimi-k3");
        assert_eq!(panel.draft.agents[1].effort, None);
    }

    #[test]
    fn an_effort_the_model_does_not_take_is_refused_on_save() {
        let (mut panel, path, _scratch) = panel("refused-effort");
        panel.reader = listing;
        // The listing holds haiku at three levels: a draft that names xhigh
        // for it is one the file cannot hold.
        panel.draft.agents[1].harness = "opencode".to_string();
        panel.begin("agents.builder.model");
        panel.keep_pick();
        assert_eq!(panel.draft.agents[1].model, "claude-haiku-5-5");
        panel.draft.agents[1].effort = Some("xhigh".to_string());
        assert!(
            !panel.save(),
            "an effort the harness does not take was saved"
        );
        assert!(
            panel
                .notice()
                .is_some_and(|notice| notice.contains("xhigh"))
        );
        assert!(
            fs::read_to_string(&path)
                .expect("the file")
                .contains("effort = \"high\""),
            "the file changed"
        );
    }

    #[test]
    fn a_choice_is_not_typed_inline() {
        let (mut panel, _, _scratch) = panel("no-type");
        panel.begin("raul.icons");
        assert!(!panel.editing());
        assert!(panel.picking());
        panel.drop_pick();
    }

    #[test]
    fn round_limit_must_be_a_whole_number_of_at_least_one() {
        let (mut panel, _, _scratch) = panel("round");
        panel.begin("round_limit");
        panel.typing().expect("the text").replace_range(.., "0");
        let rows = draw(&panel, 100, 60, Some("round_limit"));
        assert!(
            rows.iter()
                .any(|row| row.contains("round_limit must be at least 1")),
            "{}",
            rows.join("\n")
        );
        panel.keep();
        assert!(panel.editing(), "a value the file cannot hold was kept");
        assert_eq!(panel.draft.round_limit, 5);

        panel.typing().expect("the text").replace_range(.., "x");
        panel.keep();
        assert!(panel.editing());
        assert!(
            draw(&panel, 100, 60, Some("round_limit"))
                .iter()
                .any(|row| row.contains("round_limit is a whole number"))
        );

        panel.typing().expect("the text").replace_range(.., "12");
        panel.keep();
        assert!(!panel.editing());
        assert_eq!(panel.draft.round_limit, 12);
    }

    #[test]
    fn a_model_is_one_word_and_its_effort_is_set_beside_it() {
        assert!(model_id("claude-haiku-5-5").is_ok());
        assert!(model_id("opencode-go/glm-5.3").is_ok());
        for bad in ["", "a b", "glm#high"] {
            assert_eq!(
                model_id(bad),
                Err("a model is one word; its effort is set beside it".to_string()),
                "{bad}"
            );
        }
        let (mut panel, _, _scratch) = panel("model");
        type_a_model(&mut panel);
        panel.typing().expect("the text").replace_range(.., "a b");
        panel.keep();
        assert!(panel.editing());
        assert_eq!(panel.draft.agents[1].model, "claude-haiku-5-5");
    }

    #[test]
    fn a_reason_is_drawn_under_the_value_it_names() {
        let (mut panel, _, _scratch) = panel("reason");
        type_a_model(&mut panel);
        panel.typing().expect("the text").replace_range(.., "");
        let rows = draw(&panel, 100, 60, Some("agents.builder.model"));
        let at = rows
            .iter()
            .position(|row| row.contains("▌model"))
            .expect("the value");
        assert!(
            rows[at + 1].contains("a model is one word"),
            "{}",
            rows.join("\n")
        );
    }

    #[test]
    fn a_gate_list_is_typed_as_toml_and_checked() {
        let (mut panel, _, _scratch) = panel("gates");
        panel.begin("order.0.gates");
        panel
            .typing()
            .expect("the text")
            .replace_range(.., "[{ from = \"nowhere\", to = \"done\" }]");
        panel.keep();
        assert!(panel.editing(), "an unknown status was kept");
        panel.typing().expect("the text").replace_range(.., "[]");
        panel.keep();
        assert!(!panel.editing());
        assert!(panel.draft.order[0].gates.is_empty());
    }

    #[test]
    fn a_flag_that_overrides_a_value_says_so_on_its_line() {
        let (_scratch, home) = scratch("override");
        let overrides = Overrides {
            theme: Some("nord".to_string()),
            icons: None,
            env_icons: Some("unicode".to_string()),
        };
        let mut panel = Panel::open(Some(&home), overrides);
        let rows = draw(&panel, 100, 200, None);
        assert!(
            row_with(&rows, "theme = \"dark\"").contains("(overridden by --theme nord)"),
            "{}",
            rows.join("\n")
        );
        assert!(
            row_with(&rows, "icons = \"nerd\"")
                .contains("(overridden by CODING_CREW_ICONS=unicode)"),
        );
        // The window paints with the flag, not the file.
        assert_eq!(preset_of(&mut panel), Some(Preset::Nord));
        assert_eq!(panel.icons(), IconSet::Unicode);
    }

    #[test]
    fn a_flag_equal_to_the_file_overrides_nothing() {
        let (_scratch, home) = scratch("agree");
        let overrides = Overrides {
            theme: Some("dark".to_string()),
            ..Overrides::default()
        };
        let panel = Panel::open(Some(&home), overrides);
        let rows = draw(&panel, 100, 60, None);
        assert!(!inner(&rows).contains("overridden"), "{}", rows.join("\n"));
    }

    #[test]
    fn the_preview_follows_the_draft_and_the_flag_wins_in_it() {
        let (mut panel, _scratch) = panel_with("preview", &Config::default().to_toml());
        choose(&mut panel, "raul.icons", 1);
        assert_eq!(panel.icons(), IconSet::Unicode);
        choose(&mut panel, "raul.theme", 1);
        assert_eq!(preset_of(&mut panel), Some(Preset::Nord));
        choose(&mut panel, "raul.tasks.sort", 1);
        assert_eq!(
            panel.order_changed(),
            Some(Order {
                key: Key::Created,
                reverse: false
            })
        );
        assert_eq!(panel.order_changed(), None, "the order is taken once");
    }

    #[test]
    fn a_file_that_names_no_sort_keeps_the_default_order_when_another_value_changes() {
        // The file names `[raul.tasks] reverse` and no sort: the window opens
        // in the default order, and changing the reverse does not move it to
        // the key a file that leaves the key out loads with.
        let text = Config::default()
            .to_toml()
            .replace("[raul.tasks]\nsort = \"id\"\n", "[raul.tasks]\n");
        let (mut unnamed, _scratch) = panel_with("no-sort", &text);
        assert_eq!(unnamed.order_changed(), None, "the draft names no sort");
        choose(&mut unnamed, "raul.tasks.reverse", -1);
        assert_eq!(
            unnamed.order_changed(),
            Some(Order {
                key: Order::default().key,
                reverse: true
            }),
            "the reverse took the order to a key the file does not name"
        );
        assert!(unnamed.save(), "{:?}", unnamed.notice());
        let saved = fs::read_to_string(unnamed.path.clone().expect("the path")).expect("the file");
        assert!(
            saved.contains("reverse = true"),
            "the reverse was not saved: {saved}"
        );
        assert!(
            !saved.contains("sort ="),
            "saving another value added a sort the file did not name: {saved}"
        );
        // A file that names the sort keeps its own key.
        let (mut named, _scratch) = panel_with("named-sort", &Config::default().to_toml());
        choose(&mut named, "raul.tasks.reverse", -1);
        assert_eq!(
            named.order_changed(),
            Some(Order {
                key: Key::Id,
                reverse: true
            })
        );
    }

    #[test]
    fn a_file_that_names_no_sort_shows_and_picks_the_status_default() {
        // The default sort is status when the file names none: the absent row
        // names it, the picker opens on it, and picking another key previews
        // and saves that key; picking the core default back writes it out.
        let text = Config::default()
            .to_toml()
            .replace("[raul.tasks]\nsort = \"id\"\n", "[raul.tasks]\n");
        let (mut panel, _scratch) = panel_with("no-sort-shown", &text);
        let rows = draw(&panel, 100, 200, None);
        let shown = inner(&rows);
        assert!(
            shown.contains("sort = \"status\"  (default, not in the file)"),
            "{shown}"
        );
        assert!(!shown.contains("sort = \"id\""), "{shown}");
        panel.begin("raul.tasks.sort");
        assert_eq!(
            panel.pick_cursor(),
            Key::ALL.iter().position(|key| *key == Order::default().key),
            "the picker did not open on the order in force"
        );
        panel.drop_pick();
        assert!(!panel.unsaved(), "the default is an unsaved change");

        choose(&mut panel, "raul.tasks.sort", -3);
        assert_eq!(
            panel.order_changed(),
            Some(Order {
                key: Key::Id,
                reverse: false
            })
        );
        assert!(panel.unsaved(), "picking the id is not a change");
        assert!(panel.save(), "{:?}", panel.notice());
        let saved = fs::read_to_string(panel.path.clone().expect("the path")).expect("the file");
        assert!(saved.contains("sort = \"id\""), "{saved}");
        let config = Config::from_toml(&saved).expect("the saved file reads");
        assert_eq!(config.raul.tasks.sort, "id");
        assert!(!panel.unsaved());
        let rows = draw(&panel, 100, 200, None);
        let shown = inner(&rows);
        assert!(
            shown.contains("[raul.tasks]") && shown.contains("sort = \"id\""),
            "{shown}"
        );
        assert!(
            !shown
                .lines()
                .any(|line| line.contains("sort = \"id\"") && line.contains("(default")),
            "{shown}"
        );
    }

    #[test]
    fn save_writes_the_change_and_keeps_the_file() {
        let (_scratch, home) = scratch("save");
        let path = config_path(&home);
        let mut panel = Panel::open(Some(&home), Overrides::default());
        let before = fs::read_to_string(&path).expect("the file").replace(
            "# raul's own settings: theme is dark",
            "# raul's own settings, kept: theme is dark",
        );
        fs::write(&path, &before).expect("the edited file");
        panel.reload();
        choose(&mut panel, "raul.theme", 1);
        assert!(panel.save());
        assert!(!panel.unsaved());
        let after = fs::read_to_string(&path).expect("the file");
        assert!(after.contains("theme = \"nord\""), "{after}");
        assert!(
            after.contains("# raul's own settings, kept"),
            "the comment is lost: {after}"
        );
        assert!(panel.title().ends_with("config.toml"), "{}", panel.title());
    }

    #[test]
    fn a_save_refused_for_a_changed_file_is_named_and_offers_a_reload() {
        let (mut panel, path, _scratch) = panel("stale");
        choose(&mut panel, "raul.theme", 1);
        fs::write(&path, nine()).expect("someone else's edit");
        assert!(!panel.save());
        assert!(panel.stale());
        assert_eq!(panel.notice(), Some("the file changed on disk"));
        assert_eq!(
            fs::read_to_string(&path).expect("the file"),
            nine(),
            "a refused save wrote over the file"
        );
        // The reload takes the file, and the draft is the file's.
        panel.reload();
        assert!(!panel.stale());
        assert!(!panel.unsaved());
        assert_eq!(panel.draft.round_limit, 9);
    }

    #[test]
    fn undo_drops_the_unsaved_changes() {
        let (mut panel, _, _scratch) = panel("undo");
        choose(&mut panel, "raul.theme", 1);
        assert!(panel.unsaved());
        panel.undo();
        assert!(!panel.unsaved());
        assert_eq!(preset_of(&mut panel), Some(Preset::Dark));
    }

    #[test]
    fn reload_takes_the_file_and_drops_the_draft() {
        let (mut panel, path, _scratch) = panel("reload");
        fs::write(&path, seven()).expect("someone else's edit");
        choose(&mut panel, "raul.theme", 1);
        panel.reload();
        assert!(!panel.unsaved());
        assert_eq!(panel.draft.round_limit, 7);
        assert!(!panel.read_only(), "a reloaded file is read");
    }

    #[test]
    fn quit_asks_when_there_are_unsaved_changes() {
        let (mut panel, _, _scratch) = panel("asks");
        assert!(!panel.asking());
        choose(&mut panel, "raul.theme", 1);
        panel.ask(Ask::Quit);
        assert!(panel.asking());
        assert_eq!(panel.asked(), Some(Ask::Quit));
        panel.stay();
        assert!(!panel.asking());
    }

    #[test]
    fn an_unreadable_file_is_named_read_only_with_the_defaults_beside_it() {
        let (_scratch, home) = scratch("broken");
        fs::create_dir_all(home_at(&home)).expect("the home");
        let broken = "round_limit = \n";
        fs::write(config_path(&home), broken).expect("a broken file");
        let mut panel = Panel::open(Some(&home), Overrides::default());
        assert!(panel.read_only());
        assert!(panel.title().contains("read-only"), "{}", panel.title());
        let rows = draw(&panel, 100, 60, None);
        let text = inner(&rows);
        assert!(text.contains("syntax error"), "{text}");
        assert!(
            text.contains("round_limit = "),
            "the file is not shown: {text}"
        );
        assert!(text.contains("the defaults in use:"), "{text}");
        assert!(
            text.contains("round_limit = 5"),
            "the defaults are not beside it: {text}"
        );
        // Nothing is changed, and nothing is written.
        choose(&mut panel, "raul.theme", 1);
        assert!(!panel.unsaved());
        assert!(!panel.save());
        assert_eq!(
            fs::read_to_string(config_path(&home)).expect("the file"),
            broken,
            "the broken file was written over"
        );
        // A read-only pane's lines are the cursor's stops, so it scrolls.
        assert!(panel.ids().iter().all(|id| id.starts_with("line:")));
    }

    #[test]
    fn a_long_path_does_not_hide_why_the_file_is_read_only() {
        // The macOS temp path fills the pane's line: the reason leads, so the
        // error stays on screen and the path follows it.
        let (_scratch, home) = scratch(&format!("long-{}", "x".repeat(80)));
        fs::create_dir_all(home_at(&home)).expect("the home");
        fs::write(config_path(&home), "round_limit = \n").expect("a broken file");
        assert!(
            config_path(&home).to_string_lossy().len() > 100,
            "the path is not long"
        );
        let panel = Panel::open(Some(&home), Overrides::default());
        assert!(panel.read_only());
        let rows = draw(&panel, 100, 60, None);
        let text = inner(&rows);
        assert!(text.contains("syntax error"), "the reason is cut: {text}");
    }

    #[test]
    fn a_pane_with_no_home_shows_the_defaults_read_only() {
        let panel = Panel::open(None, Overrides::default());
        assert!(panel.read_only());
        let rows = draw(&panel, 100, 60, None);
        assert!(
            inner(&rows).contains("no home folder"),
            "{}",
            rows.join("\n")
        );
    }

    /// A panel over a file written before the `[raul]` table existed: the
    /// defaults' text up to its raul part.
    fn before_raul(name: &str) -> (Panel, PathBuf, tempfile::TempDir) {
        let (scratch, home) = scratch(name);
        let text = Config::default().to_toml();
        let old = &text[..text.find("# raul's own settings").expect("the table")];
        fs::create_dir_all(home_at(&home)).expect("the folder");
        fs::write(config_path(&home), old).expect("an old file");
        let panel = Panel::open(Some(&home), Overrides::default());
        (panel, config_path(&home), scratch)
    }

    #[test]
    fn a_file_without_raul_offers_the_defaults_it_leaves_out() {
        let (panel, _, _scratch) = before_raul("no-raul");
        let rows = draw(&panel, 100, 200, None);
        let text = inner(&rows);
        for line in [
            "[raul]",
            "theme = \"dark\"  (default, not in the file)",
            "icons = \"nerd\"  (default, not in the file)",
            "[raul.tasks]",
            "sort = \"status\"  (default, not in the file)",
            "reverse = false  (default, not in the file)",
        ] {
            assert!(text.contains(line), "{line} is missing: {text}");
        }
        let ids = panel.ids();
        for id in [
            "raul.theme",
            "raul.icons",
            "raul.tasks.sort",
            "raul.tasks.reverse",
        ] {
            assert!(ids.iter().any(|stop| stop == id), "{id} is not a stop");
        }
    }

    #[test]
    fn a_change_to_a_default_the_file_leaves_out_adds_its_key_on_save() {
        let (mut panel, path, _scratch) = before_raul("no-raul-save");
        let old = fs::read_to_string(&path).expect("the file");
        choose(&mut panel, "raul.theme", 1);
        assert!(panel.unsaved(), "the default cannot be changed");
        assert!(panel.save());
        let saved = fs::read_to_string(&path).expect("the file");
        assert!(
            saved.starts_with(&old),
            "the file's own lines changed: {saved}"
        );
        assert!(saved.contains("theme = \"nord\""), "{saved}");
        assert_eq!(
            Config::from_toml(&saved)
                .expect("the saved file")
                .raul
                .theme,
            "nord"
        );
        // The key the file now holds is a line of its own, not a default.
        let rows = draw(&panel, 100, 200, None);
        assert!(
            !inner(&rows).contains("theme = \"nord\"  (default"),
            "{}",
            rows.join("\n")
        );
    }

    #[test]
    fn every_line_fits_the_pane_at_every_size() {
        let (panel, _, _scratch) = panel("fits");
        for width in 10..=50u16 {
            for height in [3u16, 5, 8, 12, 30] {
                let rows = draw(&panel, width, height, Some("raul.tasks.reverse"));
                for row in &rows {
                    assert!(
                        text_width(row) <= usize::from(width),
                        "{width}x{height}: {row:?} is wider than the pane"
                    );
                }
            }
        }
    }

    #[test]
    fn settings_cut_never_panics_on_multibyte() {
        // A tab takes no column, so a cut by bytes lands inside a character.
        let line = "\t# configuração: ação é não … — fim";
        let (panel, _scratch) = panel_with("multibyte", &format!("# a comment\n{line}\n"));
        // The same line in a file that cannot be read: the read-only view cuts
        // its lines the same way.
        let (broken, _broken_scratch) = panel_with(
            "multibyte-broken",
            &format!("round_limit = \n# a comment\n{line}\n"),
        );
        assert!(broken.read_only(), "the file reads");
        for panel in [&panel, &broken] {
            for width in 10..=100u16 {
                let rows = draw(panel, width, 200, None);
                for row in &rows {
                    assert!(
                        text_width(row) <= usize::from(width),
                        "{width}: {row:?} is wider than the pane"
                    );
                }
            }
        }
    }

    #[test]
    fn a_short_pane_says_what_it_hides_by_section() {
        let (panel, _, _scratch) = panel("hidden");
        let rows = draw(&panel, 100, 12, Some("order.3.role"));
        let text = inner(&rows);
        assert!(text.contains("not shown:"), "{text}");
        assert!(text.contains("hidden"), "{text}");
        assert!(text.contains("order"), "{text}");
        // The cursor's line is drawn: the pane scrolled to it.
        assert!(text.contains("role = \"reviewer\""), "{text}");
        assert!(!text.contains("round_limit = 5"), "{text}");
    }

    #[test]
    fn the_pinned_render_at_40_and_100_columns() {
        let (panel, _, _scratch) = panel("pinned");
        let narrow = inner(&draw(&panel, 40, 200, Some("round_limit")));
        assert!(narrow.contains("round_limit = 5"), "{narrow}");
        assert!(narrow.contains("theme = \"dark\""), "{narrow}");
        let wide = inner(&draw(&panel, 100, 200, Some("round_limit")));
        assert!(
            wide.contains("# The build-and-fix cycles a task gets."),
            "{wide}"
        );
        assert!(wide.contains("round_limit = 5"), "{wide}");
    }
    #[test]
    fn the_backlog_sort_rows_preview_and_save() {
        // The Backlog's sort and reverse are rows of the Settings tab, read
        // like the Tasks rows: the default state is an absent row, a pick
        // previews the Backlog order, and a save writes the key.
        let (mut panel, path, _scratch) = panel("backlog-sort-rows");
        let ids = panel.ids();
        for id in ["raul.backlog.sort", "raul.backlog.reverse"] {
            assert!(
                ids.iter().any(|stop| stop == id),
                "{id} is not a stop: {ids:?}"
            );
        }
        assert_eq!(panel.backlog_order(), BacklogOrder::default());
        let rows = draw(&panel, 100, 300, None);
        let shown = inner(&rows);
        assert!(
            shown.contains("sort = \"state\"  (default, not in the file)"),
            "{shown}"
        );
        assert!(shown.contains("reverse = false"), "{shown}");
        panel.begin("raul.backlog.sort");
        assert_eq!(
            panel.pick_cursor(),
            Some(
                backlog::Key::ALL
                    .iter()
                    .position(|key| *key == BacklogKey::State)
                    .expect("state in the keys")
            ),
            "the picker did not open on the order in force"
        );
        panel.drop_pick();
        assert!(!panel.unsaved(), "the default is an unsaved change");

        choose(&mut panel, "raul.backlog.sort", -2);
        let picked = BacklogOrder {
            key: BacklogKey::Updated,
            reverse: false,
        };
        assert_eq!(panel.backlog_order(), picked);
        assert_eq!(panel.backlog_order_changed(), Some(picked));
        assert!(panel.unsaved(), "picking a key did not change the draft");
        choose(&mut panel, "raul.backlog.reverse", -1);
        assert!(panel.backlog_order().reverse);
        assert!(panel.save(), "{:?}", panel.notice());
        let saved = fs::read_to_string(&path).expect("the file");
        assert!(saved.contains("[raul.backlog]"), "{saved}");
        assert!(saved.contains("sort = \"updated\""), "{saved}");
        assert!(saved.contains("reverse = true"), "{saved}");
        let config = Config::from_toml(&saved).expect("the saved file reads");
        assert_eq!(config.raul.backlog.sort, "updated");
        assert!(config.raul.backlog.reverse);
        assert!(!panel.unsaved());
    }

    #[test]
    fn a_backlog_sort_written_dotted_or_inline_is_a_stop() {
        // The two TOML forms the Tasks rows take work for the Backlog rows too.
        let base = Config::default().to_toml();
        let head = &base[..base
            .find("# The order the Tasks tab opens in")
            .expect("the tables")];
        for (form, text) in [
            (
                "dotted",
                format!(
                    "{head}tasks.sort = \"id\"\ntasks.reverse = false\nbacklog.sort = \"kind\"\nbacklog.reverse = true\n"
                ),
            ),
            (
                "inline",
                format!(
                    "{head}tasks = {{ sort = \"id\", reverse = false }}\nbacklog = {{ sort = \"kind\", reverse = true }}\n"
                ),
            ),
        ] {
            let (mut panel, _scratch) = panel_with(&format!("backlog-{form}"), &text);
            let ids = panel.ids();
            for id in ["raul.backlog.sort", "raul.backlog.reverse"] {
                assert!(
                    ids.iter().any(|stop| stop == id),
                    "{form}: {id} is not a stop: {ids:?}"
                );
            }
            assert_eq!(
                panel.backlog_order(),
                BacklogOrder {
                    key: BacklogKey::Kind,
                    reverse: true,
                },
                "{form}"
            );
            choose(&mut panel, "raul.backlog.sort", -1);
            assert_eq!(panel.backlog_order().key, BacklogKey::Updated, "{form}");
            assert!(panel.save(), "{form}: {:?}", panel.notice());
            let saved =
                fs::read_to_string(panel.path.clone().expect("the path")).expect("the file");
            assert!(saved.contains("kind"), "{form}: {saved}");
            assert!(saved.contains("updated"), "{form}: {saved}");
            assert_eq!(
                Config::from_toml(&saved)
                    .expect("the saved file reads")
                    .raul
                    .backlog
                    .sort,
                "updated",
                "{form}"
            );
        }
    }
}
