//! The window: the tab bar, the content pane and the footer.

use std::path::PathBuf;

use crossterm::event::{KeyEvent, KeyEventKind, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Margin, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Wrap};

use crate::acts::{self, Acts, Said};
use crate::backlog;
use crate::backlog::Order as BacklogOrder;
use crate::batches;
use crate::data::Work;
use crate::detail::{self, Detail};
use crate::filter::{BacklogFilter, Filter};
use crate::fold::{self, Folds, Unsaid};
use crate::keys::{self, Act, Scope};
use crate::needs;
use crate::overview;
use crate::path;
use crate::settings::{self, Ask};
use crate::tabs::Tab;
use crate::tasks::{self, Order};
use crate::view::View;
use coding_crew_theme::chrome;
use coding_crew_theme::picker::Picked;
use coding_crew_theme::text::{tail_to, text_width};
use coding_crew_theme::{Icon, IconSet, Theme, block_title_style};

/// The rows one notch of the wheel moves.
const WHEEL_ROWS: isize = 3;

/// What a key asks the window to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Quit,
    Redraw,
    /// Nothing changed: the loop reads the next event without a draw.
    Idle,
}

/// The regions the last frame drew, where the pointer can reach them. The draw
/// stores them and a mouse event is answered from them, so a click lands on what
/// is on screen and nothing is recomputed.
#[derive(Debug, Default)]
struct Hits {
    /// The tab bar's labels, each with the tab it switches to. Empty when the
    /// bar shows only the active tab.
    tabs: Vec<(Rect, Tab)>,
    /// The content pane, its border included.
    body: Rect,
    /// The lines of a list tab, each with the id of the row it draws.
    rows: Vec<(Rect, String)>,
    /// The Settings picker, when one is open.
    pick: Picked,
    /// The title line's needs-you pill, when it is drawn: a click on it opens
    /// the Needs you tab.
    needs: Option<Rect>,
}

/// The state of the window.
pub struct App {
    /// The work folder raul reads.
    pub root: PathBuf,
    /// The path the title names: the folder as the command line gave it, when
    /// one was, or `root` when the folder was discovered from the current
    /// directory.
    pub shown: PathBuf,
    /// The active tab.
    pub tab: Tab,
    /// The row selected on the active tab, when the tab has rows.
    pub selection: Option<String>,
    /// The window over the active tab's rows.
    pub view: View,
    /// The open detail pane, when one is open.
    pub detail: Option<Detail>,
    /// The help overlay is open.
    pub help: bool,
    /// The help overlay's scroll, measured at each draw.
    help_scroll: HelpScroll,
    /// The colours of the window.
    pub theme: Theme,
    /// The icon set in force.
    pub icons: IconSet,
    /// The order the Tasks tab keeps its rows in. It lives for the session.
    pub order: Order,
    /// The order the Backlog tab keeps its rows in. It lives for the session.
    pub backlog_order: BacklogOrder,
    /// The order the session kept when the open pick first previewed another:
    /// esc puts it back, as the pick restores the draft it opened on.
    pick_order: Option<Order>,
    /// The Backlog order the session kept when the open pick first previewed
    /// another.
    pick_backlog_order: Option<BacklogOrder>,
    /// The filter text the Tasks tab narrows its rows by. It lives for the
    /// session.
    pub filter: String,
    /// The filter text the Backlog tab narrows its rows by. It lives for the
    /// session.
    pub backlog_filter: String,
    /// The filter line is open: the keys type into it.
    pub typing: bool,
    /// The fold of each tab's closed work: the key that shows it and the
    /// header that opens it are one state a tab. It lives for the session.
    pub folds: Folds,
    /// A line the window shows under the rule, until the session ends: the
    /// configuration problem raul started past.
    pub notice: Option<String>,
    /// The configuration file, as the Settings tab shows and edits it.
    pub settings: settings::Panel,
    /// The Batches tab's acts: talita, the line typed, the call running.
    pub acts: Acts,
    /// The regions the last frame drew, that a mouse event is answered from.
    hits: Hits,
}

impl App {
    /// A window with a theme of its own.
    pub fn new(root: PathBuf, theme: Theme, icons: IconSet) -> Self {
        Self {
            shown: root.clone(),
            root,
            tab: Tab::Overview,
            selection: None,
            view: View::default(),
            detail: None,
            help: false,
            help_scroll: HelpScroll::default(),
            theme,
            icons,
            order: Order::default(),
            backlog_order: BacklogOrder::default(),
            pick_order: None,
            pick_backlog_order: None,
            filter: String::new(),
            backlog_filter: String::new(),
            typing: false,
            folds: Folds::default(),
            notice: None,
            settings: settings::Panel::open(None, settings::Overrides::default()),
            // The window loop looks talita up on PATH; a window made here
            // has no talita, so its acts are off until one is given.
            acts: Acts::with(None, acts::actor()),
            hits: Hits::default(),
        }
    }

    /// Handle a key. Returns what the window does next.
    ///
    /// Every key is looked up in the key table: a key the table does not list
    /// does nothing, and the gate checks that every row does its act.
    ///
    /// `now` is the frame's instant: the one the screen on display was drawn
    /// with. The rows a key moves through are the rows that were painted, so
    /// a clock read between the draw and the key cannot reorder the list.
    pub fn on_key(&mut self, key: KeyEvent, work: &Work, now: &str) -> Action {
        if key.kind != KeyEventKind::Press {
            return Action::Redraw;
        }
        if let Some(asked) = self.settings.asked() {
            // The question about unsaved changes waits for an answer: the keys
            // that answer it are the only ones that do something. `ctrl-c`
            // quits at once, whichever question it is.
            return match keys::binding(Scope::Asking, &key).map(|binding| binding.act) {
                Some(Act::Exit) => Action::Quit,
                Some(Act::Quit) if asked == Ask::Quit => Action::Quit,
                Some(Act::Reload) if asked == Ask::Reload => {
                    self.settings.reload();
                    self.apply_look();
                    Action::Redraw
                }
                Some(Act::Save) => {
                    if self.settings.save() {
                        match asked {
                            Ask::Quit => Action::Quit,
                            Ask::Reload => {
                                self.settings.reload();
                                self.apply_look();
                                Action::Redraw
                            }
                        }
                    } else {
                        // The refusal is said in the Settings footer, so the
                        // window goes there: asked from another tab, the
                        // save would fail with no reason on screen.
                        self.settings.stay();
                        self.detail = None;
                        if self.tab != Tab::Settings {
                            self.go_to(Tab::Settings);
                        }
                        Action::Redraw
                    }
                }
                Some(Act::Stay) => {
                    self.settings.stay();
                    Action::Redraw
                }
                _ => Action::Redraw,
            };
        }
        if let Some(task) = self.acts.confirm.take() {
            // The approval waits for its answer: `y` approves, and any other
            // key stays. `ctrl-c` still quits.
            return match keys::binding(Scope::Confirming, &key).map(|binding| binding.act) {
                Some(Act::Exit) => Action::Quit,
                Some(Act::Confirm) => {
                    self.acts.start(&self.project(), acts::approve(&task));
                    Action::Redraw
                }
                _ => Action::Redraw,
            };
        }
        if self.help {
            // The help is a dismissal: any key closes it, over the window or
            // over the detail pane. A help taller than the window scrolls with
            // its movement keys instead. The key that returns from the pane
            // closes the help and stays in the pane, and the keys that quit
            // still leave raul.
            if self.help_scroll.scrolls() {
                let scope = if self.detail.is_some() {
                    Scope::Detail
                } else {
                    Scope::Rows
                };
                let scrolled = match keys::binding(scope, &key).map(|binding| binding.act) {
                    Some(Act::Move(rows)) => {
                        self.help_scroll.move_rows(rows);
                        true
                    }
                    Some(Act::Page(pages)) => {
                        self.help_scroll.move_pages(pages);
                        true
                    }
                    Some(Act::Top) => {
                        self.help_scroll.jump(false);
                        true
                    }
                    Some(Act::Bottom) => {
                        self.help_scroll.jump(true);
                        true
                    }
                    _ => false,
                };
                if scrolled {
                    return Action::Redraw;
                }
            }
            self.help = false;
            self.help_scroll.reset();
            let overlay = keys::leaves_overlay(&key);
            return match keys::binding(Scope::Window, &key).map(|binding| binding.act) {
                Some(Act::Quit) if !overlay => self.quit(),
                Some(Act::Exit) => Action::Quit,
                _ => Action::Redraw,
            };
        }
        if let Some(detail) = self.detail.as_mut() {
            // The pane is modal: the keys its footer names are the only
            // ones that do something, and every other key is left alone.
            return match keys::binding(Scope::Detail, &key).map(|binding| binding.act) {
                Some(Act::Quit) => self.quit(),
                Some(Act::Exit) => Action::Quit,
                Some(Act::Back) => {
                    self.close_detail();
                    Action::Redraw
                }
                Some(Act::Help) => {
                    self.help = true;
                    Action::Redraw
                }
                Some(Act::Move(rows)) => {
                    detail.scroll_rows(rows);
                    Action::Redraw
                }
                Some(Act::Page(pages)) => {
                    detail.scroll_pages(pages);
                    Action::Redraw
                }
                Some(Act::Top) => {
                    detail.scroll_to_top();
                    Action::Redraw
                }
                Some(Act::Bottom) => {
                    detail.scroll_to_bottom();
                    Action::Redraw
                }
                _ => Action::Redraw,
            };
        }
        if self.typing {
            // The filter line takes the keys as its text: no other key of the
            // window answers while it is open. Tasks and Backlog each type
            // into their own filter.
            return match keys::binding(Scope::Filter, &key).map(|binding| binding.act) {
                Some(Act::Exit) => Action::Quit,
                Some(Act::KeepFilter) => {
                    self.typing = false;
                    Action::Redraw
                }
                Some(Act::ClearFilter) => {
                    self.typing = false;
                    if let Some(text) = self.filter_text_mut() {
                        text.clear();
                    }
                    Action::Redraw
                }
                Some(Act::EraseFilter) => {
                    if let Some(text) = self.filter_text_mut() {
                        erase_grapheme(text);
                    }
                    Action::Redraw
                }
                Some(Act::TypeFilter) => {
                    if let Some(letter) = keys::typed(&key)
                        && let Some(text) = self.filter_text_mut()
                    {
                        text.push(letter);
                    }
                    Action::Redraw
                }
                _ => Action::Redraw,
            };
        }
        if let Some((ask, text)) = self.acts.input.as_mut() {
            // The line above the footer takes the keys as its text, as a
            // Settings value does: enter runs the call, esc drops it.
            return match keys::binding(Scope::Value, &key).map(|binding| binding.act) {
                Some(Act::Exit) => Action::Quit,
                Some(Act::Keep) => {
                    let call = ask.call(text);
                    self.acts.input = None;
                    self.acts.start(&self.project(), call);
                    Action::Redraw
                }
                Some(Act::Drop) => {
                    self.acts.input = None;
                    Action::Redraw
                }
                Some(Act::EraseValue) => {
                    erase_grapheme(text);
                    Action::Redraw
                }
                Some(Act::TypeValue) => {
                    if let Some(letter) = keys::typed(&key) {
                        text.push(letter);
                    }
                    Action::Redraw
                }
                _ => Action::Redraw,
            };
        }
        if self.settings.picking() {
            // A pick takes the keys that move over its choices and keep or drop
            // it: the window's keys wait until it closes.
            return match keys::binding(Scope::Picking, &key).map(|binding| binding.act) {
                Some(Act::Exit) => Action::Quit,
                Some(Act::StepPick(step)) => {
                    self.settings.step_pick(step);
                    self.apply_look();
                    Action::Redraw
                }
                Some(Act::KeepPick) => {
                    self.settings.keep_pick();
                    self.pick_order = None;
                    self.pick_backlog_order = None;
                    Action::Redraw
                }
                Some(Act::DropPick) => {
                    self.settings.drop_pick();
                    self.apply_look();
                    // The previews took the file's order; the session keeps its own.
                    if let Some(order) = self.pick_order.take() {
                        self.order = order;
                    }
                    if let Some(order) = self.pick_backlog_order.take() {
                        self.backlog_order = order;
                    }
                    Action::Redraw
                }
                _ => Action::Redraw,
            };
        }
        if self.settings.editing() {
            // A value of the Settings tab takes the keys as its text, as the
            // filter line does.
            return match keys::binding(Scope::Value, &key).map(|binding| binding.act) {
                Some(Act::Exit) => Action::Quit,
                Some(Act::Keep) => {
                    self.settings.keep();
                    self.apply_look();
                    Action::Redraw
                }
                Some(Act::Drop) => {
                    self.settings.drop_edit();
                    Action::Redraw
                }
                Some(Act::EraseValue) => {
                    if let Some(text) = self.settings.typing() {
                        erase_grapheme(text);
                    }
                    Action::Redraw
                }
                Some(Act::TypeValue) => {
                    if let (Some(letter), Some(text)) = (keys::typed(&key), self.settings.typing())
                    {
                        text.push(letter);
                    }
                    Action::Redraw
                }
                _ => Action::Redraw,
            };
        }
        // The row keys are for the tabs that are lists; the window keys work
        // everywhere. The Settings tab is a list too, though enter opens
        // nothing there: enter edits, and the keys that change a choice
        // answer before the window's tab keys do.
        // The Tasks and Backlog tabs' order and filter keys are their own
        // scopes: no other tab answers them, so the footer and the help name
        // them there alone. With a filter in force, esc clears it before it
        // quits the window.
        let clearing = (matches!(self.tab, Tab::Tasks | Tab::Backlog) && self.filter_in_force())
            .then(|| match self.tab {
                Tab::Tasks => keys::binding(Scope::Tasks, &key),
                Tab::Backlog => keys::binding(Scope::Backlog, &key),
                _ => None,
            })
            .flatten()
            .filter(|binding| binding.act == Act::ClearFilter);
        let act = clearing
            .or_else(|| {
                (self.tab == Tab::Settings)
                    .then(|| keys::binding(Scope::Settings, &key))
                    .flatten()
            })
            .or_else(|| keys::binding(Scope::Window, &key))
            .or_else(|| {
                self.tab
                    .lists()
                    .then(|| keys::binding(Scope::Rows, &key))
                    .flatten()
            })
            .or_else(|| {
                (self.tab == Tab::Tasks)
                    .then(|| keys::binding(Scope::Tasks, &key))
                    .flatten()
            })
            .or_else(|| {
                (self.tab == Tab::Backlog)
                    .then(|| keys::binding(Scope::Backlog, &key))
                    .flatten()
            })
            .or_else(|| {
                (self.tab == Tab::Batches)
                    .then(|| keys::binding(Scope::Batches, &key))
                    .flatten()
            })
            .map(|binding| binding.act);
        match act {
            Some(Act::Quit) => self.quit(),
            Some(Act::Exit) => Action::Quit,
            Some(Act::Help) => {
                self.help = true;
                Action::Redraw
            }
            Some(Act::NextTab) => self.go_to(self.tab.next()),
            Some(Act::PreviousTab) => self.go_to(self.tab.previous()),
            Some(Act::JumpTab) => match keys::digit(&key) {
                Some(digit) if (1..=Tab::ALL.len()).contains(&digit) => {
                    self.go_to(Tab::from_index(digit - 1))
                }
                _ => Action::Redraw,
            },
            Some(Act::Move(rows)) => self.move_selection(work, rows, now),
            Some(Act::Page(pages)) => {
                let page = self.view.page().max(1) as isize;
                self.move_selection(work, pages * page, now)
            }
            Some(Act::Top) => self.move_to(work, 0, now),
            Some(Act::Bottom) => self.move_to(work, usize::MAX, now),
            Some(Act::Open) => {
                // Enter opens the row that is selected, or the tab's first
                // row: the pane opens from every tab whose rows are tasks,
                // and nowhere else. On the header of a group the fold can
                // fold, it opens or folds the group instead.
                if self.fold_header(work, now) {
                    self.folds.toggle(self.tab);
                } else if let Some(id) = self.open_target(work, now) {
                    // A Batches member's row names its batch too: esc returns
                    // to that row, not to the task's id.
                    self.selection = self.cursor(work, now);
                    self.detail = Some(Detail::opened(id, self.tab, self.selection.clone()));
                }
                Action::Redraw
            }
            Some(Act::NextSort) => {
                // The cursor stays on its row: the window follows it to the
                // row's new place.
                if self.tab == Tab::Backlog {
                    self.backlog_order = self.backlog_order.cycled();
                } else {
                    self.order = self.order.cycled();
                }
                Action::Redraw
            }
            Some(Act::ReverseSort) => {
                if self.tab == Tab::Backlog {
                    self.backlog_order = self.backlog_order.reversed();
                } else {
                    self.order = self.order.reversed();
                }
                Action::Redraw
            }
            Some(Act::ToggleFold) => {
                // The key and a folded header are one state: showing the
                // closed rows opens the folded groups, and folding them hides
                // the rows. A row the fold takes away is not the cursor: it
                // falls to the first row the tab still shows. A filter that
                // names a closed state shows those rows itself, overriding
                // the fold: the key does not move a fold the pane does not
                // show, so the state shown stays the state the tab keeps.
                if !self.fold_overridden() {
                    self.folds.toggle(self.tab);
                }
                Action::Redraw
            }
            Some(Act::Filter) => {
                self.typing = true;
                Action::Redraw
            }
            Some(Act::ClearFilter) => {
                if let Some(text) = self.filter_text_mut() {
                    text.clear();
                }
                Action::Redraw
            }
            Some(Act::Begin) => {
                if let Some(id) = self.cursor(work, now) {
                    self.settings.begin(&id);
                }
                Action::Redraw
            }
            Some(Act::Save) => {
                self.settings.save();
                self.apply_look();
                Action::Redraw
            }
            Some(Act::Undo) => {
                self.settings.undo();
                self.apply_look();
                Action::Redraw
            }
            Some(Act::Reload) => {
                // Unsaved changes are asked about first, as quit asks.
                if self.settings.unsaved() {
                    self.settings.ask(Ask::Reload);
                } else {
                    self.settings.reload();
                    self.apply_look();
                }
                Action::Redraw
            }
            Some(Act::LookAgain) => {
                self.acts.look();
                Action::Redraw
            }
            Some(
                act @ (Act::NewBatch
                | Act::Retitle
                | Act::AddTasks
                | Act::RemoveTask
                | Act::MoveDown
                | Act::MoveUp
                | Act::Approve),
            ) => {
                self.batch_act(act, work, now);
                Action::Redraw
            }
            // The keys of a pick, a value being typed and the question answer
            // are in their own scopes, and the filter's keys answer in theirs.
            Some(
                Act::KeepFilter
                | Act::EraseFilter
                | Act::TypeFilter
                | Act::Back
                | Act::StepPick(_)
                | Act::KeepPick
                | Act::DropPick
                | Act::Keep
                | Act::Drop
                | Act::EraseValue
                | Act::TypeValue
                | Act::Stay
                | Act::Confirm,
            )
            | None => Action::Redraw,
        }
    }

    /// The project talita is called on: the work folder's grandparent. The
    /// root is made absolute first: a relative `coding-crew/work` has `""`
    /// for a grandparent.
    fn project(&self) -> PathBuf {
        let root = std::path::absolute(&self.root).unwrap_or_else(|_| self.root.clone());
        root.parent()
            .and_then(std::path::Path::parent)
            .map_or_else(|| root.clone(), std::path::Path::to_path_buf)
    }

    /// Take the answer of a talita call that is back. Returns whether one
    /// arrived: the window reads the folder again and redraws.
    pub fn settle(&mut self) -> bool {
        self.acts.settle()
    }

    /// Whether a talita call is running: the loop wakes to take its answer.
    pub fn waiting(&self) -> bool {
        self.acts.running().is_some()
    }

    /// The Batches acts that work on the cursor's row, in the footer's
    /// order. None while talita is missing or a call runs.
    fn batch_acts(&self, work: &Work, now: &str) -> Vec<Act> {
        if self.tab != Tab::Batches || !self.acts.ready() {
            return Vec::new();
        }
        let mut found = vec![Act::NewBatch];
        let Some(row) = self
            .cursor(work, now)
            .and_then(|row| batches::cursor_of(work, now, &row))
        else {
            return found;
        };
        if !row.writable {
            return found;
        }
        match row.member {
            None => found.extend([Act::Retitle, Act::AddTasks]),
            Some((position, status)) => {
                found.extend([Act::AddTasks, Act::RemoveTask]);
                if position + 1 < row.members.len() {
                    found.push(Act::MoveDown);
                }
                if position > 0 {
                    found.push(Act::MoveUp);
                }
                if status == Some(coding_crew_core::Status::Groomed) {
                    found.push(Act::Approve);
                }
            }
        }
        found
    }

    /// Do a Batches act on the cursor's row, when it works there: open the
    /// line it is typed on, ask the approval, or start its call.
    fn batch_act(&mut self, act: Act, work: &Work, now: &str) {
        if !self.batch_acts(work, now).contains(&act) {
            return;
        }
        self.acts.said = None;
        if act == Act::NewBatch {
            self.acts.input = Some((acts::Ask::Create, String::new()));
            return;
        }
        let Some(row) = self
            .cursor(work, now)
            .and_then(|row| batches::cursor_of(work, now, &row))
        else {
            return;
        };
        let task = row.task().map(str::to_string);
        let batch = row.batch.clone();
        match (act, task) {
            (Act::Retitle, _) => {
                let title = work
                    .batches
                    .iter()
                    .find(|b| b.id == batch)
                    .map(|b| b.title.clone())
                    .unwrap_or_default();
                self.acts.input = Some((acts::Ask::Retitle(batch), title));
            }
            (Act::AddTasks, after) => {
                self.acts.input = Some((acts::Ask::Add { batch, after }, String::new()));
            }
            (Act::RemoveTask, Some(task)) => {
                self.acts
                    .start(&self.project(), acts::remove(&batch, &task));
            }
            (Act::MoveDown | Act::MoveUp, Some(task)) => {
                let (position, _) = row.member.expect("a member's row");
                let after = if act == Act::MoveDown {
                    Some(row.members[position + 1].as_str())
                } else {
                    position.checked_sub(2).map(|at| row.members[at].as_str())
                };
                self.acts
                    .start(&self.project(), acts::move_after(&batch, &task, after));
            }
            (Act::Approve, Some(task)) => self.acts.confirm = Some(task),
            _ => {}
        }
    }

    /// Handle a mouse event. The wheel scrolls what is under the pointer by
    /// `WHEEL_ROWS` a notch: the detail pane, the Settings picker, or the rows of
    /// a list tab. A left click picks a tab, a row, or an entry of the picker;
    /// a second click on the row the cursor is on answers as `enter` does. A
    /// click anywhere else does nothing.
    ///
    /// The regions are the ones the last frame drew, so the pointer acts on what
    /// is on screen. While the help, a question, a typed filter or a typed value
    /// takes the keys, the pointer waits for them. A move or a drag, and a
    /// button's release, change nothing: they answer `Idle`, so a pointer
    /// passing over the window costs no redraw.
    pub fn on_mouse(&mut self, mouse: MouseEvent, work: &Work, now: &str) -> Action {
        if self.help {
            // The help takes the wheel when it scrolls, and nothing else: a
            // help that fits has no wheel, and a click waits for the keys.
            return match mouse.kind {
                MouseEventKind::ScrollDown if self.help_scroll.scrolls() => {
                    self.help_scroll.move_rows(WHEEL_ROWS);
                    Action::Redraw
                }
                MouseEventKind::ScrollUp if self.help_scroll.scrolls() => {
                    self.help_scroll.move_rows(-WHEEL_ROWS);
                    Action::Redraw
                }
                _ => Action::Idle,
            };
        }
        if self.typing || self.settings.asking() || self.settings.editing() {
            return Action::Idle;
        }
        let at = Position::new(mouse.column, mouse.row);
        let step = match mouse.kind {
            MouseEventKind::ScrollDown => WHEEL_ROWS,
            MouseEventKind::ScrollUp => -WHEEL_ROWS,
            MouseEventKind::Down(MouseButton::Left) => return self.click(at, work, now),
            _ => return Action::Idle,
        };
        if let Some(detail) = self.detail.as_mut() {
            // The pane covers the window: the wheel scrolls it wherever it is.
            detail.scroll_rows(step);
        } else if self.settings.picking() {
            if self.hits.pick.area.contains(at) {
                self.settings.step_pick(step);
                self.apply_look();
            }
        } else if self.hits.body.contains(at) && self.tab.lists() {
            self.move_selection(work, step, now);
        }
        Action::Redraw
    }

    /// Answer a left click at `at` from the regions the last frame drew.
    fn click(&mut self, at: Position, work: &Work, now: &str) -> Action {
        if self.detail.is_some() {
            return Action::Redraw;
        }
        if self.settings.picking() {
            let entry = self
                .hits
                .pick
                .entries
                .iter()
                .find(|(rect, _)| rect.contains(at))
                .map(|(_, index)| *index);
            let (Some(index), Some(cursor)) = (entry, self.settings.pick_cursor()) else {
                return Action::Redraw;
            };
            // The first click moves the picker to the entry, which previews it;
            // a click on the entry the picker is on keeps it, as `enter` does.
            if index == cursor {
                self.settings.keep_pick();
                self.pick_order = None;
                self.pick_backlog_order = None;
            } else {
                self.settings.step_pick(index as isize - cursor as isize);
                self.apply_look();
            }
            return Action::Redraw;
        }
        if self.hits.needs.is_some_and(|rect| rect.contains(at)) {
            return if self.tab == Tab::NeedsYou {
                Action::Redraw
            } else {
                self.go_to(Tab::NeedsYou)
            };
        }
        if let Some(tab) = self
            .hits
            .tabs
            .iter()
            .find(|(rect, _)| rect.contains(at))
            .map(|(_, tab)| *tab)
        {
            return if tab == self.tab {
                Action::Redraw
            } else {
                self.go_to(tab)
            };
        }
        let row = self
            .hits
            .rows
            .iter()
            .find(|(rect, _)| rect.contains(at))
            .map(|(_, id)| id.clone());
        let Some(id) = row else {
            return Action::Redraw;
        };
        if self.cursor(work, now).as_deref() == Some(id.as_str()) {
            return self.on_key(keys::enter(), work, now);
        }
        self.selection = Some(id);
        Action::Redraw
    }

    /// Quit, unless there are unsaved changes: then the footer asks first, and
    /// the next key answers.
    fn quit(&mut self) -> Action {
        if self.settings.unsaved() {
            self.settings.ask(Ask::Quit);
            Action::Redraw
        } else {
            Action::Quit
        }
    }

    /// Repaint the window from the Settings draft: the theme and the icons at
    /// once, and the Tasks and Backlog orders when the draft's changed.
    fn apply_look(&mut self) {
        // A theme that cannot be read keeps the one the window last painted,
        // and the pane names it.
        if let Some(theme) = self.settings.theme() {
            self.theme = theme;
        }
        self.icons = self.settings.icons();
        if self.settings.picking() {
            // The first preview of an open pick takes the order the session
            // kept until then: esc restores it.
            self.pick_order.get_or_insert(self.order);
            self.pick_backlog_order.get_or_insert(self.backlog_order);
        }
        if let Some(order) = self.settings.order_changed() {
            self.order = order;
        }
        if let Some(order) = self.settings.backlog_order_changed() {
            self.backlog_order = order;
        }
    }

    /// The rows the cursor moves through on the tab, when it has rows. The
    /// Settings tab's rows are the value lines of the file.
    fn ids(&self, work: &Work, now: &str) -> Option<Vec<String>> {
        match self.tab {
            Tab::Settings => Some(self.settings.ids()),
            tab => rows_at(
                work,
                tab,
                now,
                self.order,
                self.backlog_order,
                &self.filter,
                &self.backlog_filter,
                &self.folds,
            ),
        }
    }

    /// The filter text of the tab in force: Tasks and Backlog each keep
    /// their own. Other tabs have none.
    fn filter_text(&self) -> &str {
        match self.tab {
            Tab::Tasks => &self.filter,
            Tab::Backlog => &self.backlog_filter,
            _ => "",
        }
    }

    /// The filter text of the tab in force, to edit.
    fn filter_text_mut(&mut self) -> Option<&mut String> {
        match self.tab {
            Tab::Tasks => Some(&mut self.filter),
            Tab::Backlog => Some(&mut self.backlog_filter),
            _ => None,
        }
    }

    /// Whether a filter narrows the active tab's rows: its text reads as
    /// words or tokens. Blank text is no filter, and only Tasks and Backlog
    /// have a filter.
    fn filter_in_force(&self) -> bool {
        match self.tab {
            Tab::Tasks => !Filter::parse(&self.filter).is_empty(),
            Tab::Backlog => !BacklogFilter::parse(&self.backlog_filter).is_empty(),
            _ => false,
        }
    }

    /// Whether a filter overrides the active tab's fold: a Backlog filter
    /// that names a closed state shows those rows whether the fold is open
    /// or folded. The fold key has nothing to toggle while one is in force.
    fn fold_overridden(&self) -> bool {
        self.tab == Tab::Backlog && BacklogFilter::parse(&self.backlog_filter).names_closed_state()
    }

    /// Switch to a tab. The selection starts over: the first row of the
    /// tab is the one enter opens.
    fn go_to(&mut self, tab: Tab) -> Action {
        self.tab = tab;
        self.selection = None;
        self.view.reset();
        Action::Redraw
    }

    /// The record enter opens: the selected row, or the tab's first row.
    ///
    /// Only the tabs whose rows are tasks open one; the Settings tab lists
    /// facts and reads.
    fn open_target(&self, work: &Work, now: &str) -> Option<String> {
        if !self.tab.opens() {
            return None;
        }
        let cursor = self.cursor(work, now)?;
        // A header of a group the fold can fold opens nothing: enter opens
        // the group. The row's id carries the fold's marker; no record does.
        if fold::is_header(&cursor) {
            return None;
        }
        match self.tab {
            // A member opens its task; a batch row, a task the folder lacks,
            // and the closed batches' header open nothing.
            Tab::Batches => batches::task_of(&cursor)
                .filter(|id| work.task(id).is_some())
                .map(str::to_string),
            _ => Some(cursor),
        }
    }

    /// Whether the cursor is on the header of a group the fold can fold: enter
    /// opens or folds the group there, and opens no record.
    fn fold_header(&self, work: &Work, now: &str) -> bool {
        let Some(cursor) = self.cursor(work, now) else {
            return false;
        };
        matches!(self.tab, Tab::Tasks | Tab::Backlog | Tab::Batches) && fold::is_header(&cursor)
    }

    /// How many closed rows the tab's fold has to show: what the fold key
    /// does something to.
    fn closed_count(&self, work: &Work, now: &str) -> usize {
        match self.tab {
            Tab::Tasks => tasks::closed_count(work, &self.filter, now),
            Tab::Backlog => backlog::closed_count(work, &self.backlog_filter),
            Tab::Batches => batches::closed_count(work, now),
            _ => 0,
        }
    }

    /// The row the cursor is on: the selection, or the tab's first row when
    /// nothing is selected yet.
    fn cursor(&self, work: &Work, now: &str) -> Option<String> {
        let ids = self.ids(work, now)?;
        let selected = self.selection.clone().filter(|id| ids.contains(id));
        selected.or_else(|| ids.into_iter().next())
    }

    /// Move the cursor one row, clamped to the tab's rows. A tab without
    /// rows has nowhere to move.
    fn move_selection(&mut self, work: &Work, step: isize, now: &str) -> Action {
        let Some(ids) = self.ids(work, now) else {
            return Action::Redraw;
        };
        if ids.is_empty() {
            return Action::Redraw;
        }
        let current = self
            .cursor(work, now)
            .and_then(|id| ids.iter().position(|other| *other == id))
            .unwrap_or(0);
        let next = (current as isize + step).clamp(0, ids.len() as isize - 1) as usize;
        self.selection = Some(ids[next].clone());
        Action::Redraw
    }

    /// Move the cursor to a row, clamped to the tab's rows. The first and
    /// the last row are the ends the `g` and `G` keys reach.
    fn move_to(&mut self, work: &Work, index: usize, now: &str) -> Action {
        let Some(ids) = self.ids(work, now) else {
            return Action::Redraw;
        };
        let Some(id) = ids.get(index.min(ids.len().saturating_sub(1))) else {
            return Action::Redraw;
        };
        self.selection = Some(id.clone());
        Action::Redraw
    }

    /// Close the detail pane and return to the tab, and the selection, it
    /// came from.
    fn close_detail(&mut self) {
        if let Some(detail) = self.detail.take() {
            self.tab = detail.tab;
            self.selection = detail.selection;
        }
    }

    /// Draw the window.
    ///
    /// `now` is read once per frame by the caller and passed through: the
    /// cursor's row order, the rows that are painted and the footer's
    /// question all answer from one instant.
    pub fn draw(&mut self, frame: &mut Frame, work: &Work, now: &str) {
        self.hits = Hits::default();
        self.view.forget_lines();
        let area = frame.area();
        // The notice row is there only while a notice is: a window without one
        // keeps the layout it always had. The footer is a rule and one line,
        // or two when the keys do not fit on one. The body takes what the
        // rest leaves, so a short window keeps its footer before its rows.
        let note = self.note(area.width, work, now);
        let footer_rows = self
            .footer(area.width, 2, work, now, Unsaid::default())
            .len();
        let rows = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(u16::from(self.notice.is_some())),
            Constraint::Min(0),
            // The note is one line, or two when the pane has two things to
            // say: the refusal and the theme.
            Constraint::Length(
                note.as_ref()
                    .map_or(0, |lines| u16::try_from(lines.len()).unwrap_or(2)),
            ),
            Constraint::Length(1),
            Constraint::Length(u16::try_from(footer_rows).unwrap_or(2)),
        ])
        .split(area);
        let (tabs, rule, labels) = self.tab_bar(rows[1].width, work, now);
        self.hits.tabs = labels
            .into_iter()
            .map(|(start, columns, tab)| {
                let rect = Rect {
                    x: rows[1].x + start,
                    y: rows[1].y,
                    width: columns,
                    height: 1,
                };
                (rect, tab)
            })
            .collect();

        let title = self.title_line(rows[0].width, work, now);
        // The pill is the last of the five spans the line has when it fits.
        if let [_, _, _, _, pill] = title.spans.as_slice() {
            let width = pill.width() as u16;
            self.hits.needs = Some(Rect {
                x: rows[0].x + (title.width() as u16).saturating_sub(width),
                y: rows[0].y,
                width,
                height: 1,
            });
        }
        frame.render_widget(title, rows[0]);
        frame.render_widget(tabs, rows[1]);
        frame.render_widget(rule, rows[2]);
        if let Some(notice) = &self.notice {
            let line = Span::styled(notice.clone(), self.theme.semantic.warn);
            frame.render_widget(Line::from(line), rows[3]);
        }
        let body = rows[4];
        self.hits.body = body;
        // The row the cursor is on is the row enter opens: the highlight
        // and the key agree, including before the first move.
        let selected = self.cursor(work, now);
        let selected = selected.as_deref();
        let unsaid = match self.tab {
            Tab::Overview => {
                overview::render(frame, body, work, &self.theme, self.icons, now);
                Unsaid::default()
            }
            Tab::NeedsYou => Unsaid::rows(needs::render_view(
                frame,
                body,
                work,
                &self.theme,
                self.icons,
                selected,
                &mut self.view,
                now,
            )),
            Tab::Path => Unsaid::rows(path::render_view(
                frame,
                body,
                work,
                &self.theme,
                self.icons,
                selected,
                &mut self.view,
                now,
            )),
            Tab::Tasks => tasks::render_view(
                frame,
                body,
                work,
                &self.theme,
                self.icons,
                selected,
                &mut self.view,
                self.order,
                &self.filter,
                now,
                self.folds.of(Tab::Tasks),
            ),
            Tab::Backlog => backlog::render_view(
                frame,
                body,
                work,
                &self.theme,
                self.icons,
                selected,
                &mut self.view,
                self.backlog_order,
                &self.backlog_filter,
                self.folds.of(Tab::Backlog),
            ),
            Tab::Batches => batches::render_view(
                frame,
                body,
                work,
                &self.theme,
                self.icons,
                selected,
                &mut self.view,
                now,
                self.acts.talita.is_some(),
                self.folds.of(Tab::Batches),
            ),
            Tab::Settings => Unsaid::rows(settings::render_view(
                frame,
                body,
                &self.theme,
                self.icons,
                selected,
                &mut self.view,
                &self.settings,
            )),
        };
        if self.tab.lists() {
            // The lines the pane drew are the rows a click answers to: a line
            // one row covers whole, or an inline table's line the column ranges
            // its values cover.
            let inner = body.inner(Margin::new(1, 1));
            let mut rows = Vec::new();
            for line in 0..usize::from(inner.height) {
                let y = inner.y + u16::try_from(line).unwrap_or(0);
                let hits = self.view.hits_at(line);
                if !hits.is_empty() {
                    for (columns, id) in hits {
                        let start = columns.start.min(usize::from(inner.width));
                        let end = columns.end.min(usize::from(inner.width));
                        if end <= start {
                            continue;
                        }
                        let rect = Rect {
                            x: inner.x + u16::try_from(start).unwrap_or(0),
                            y,
                            width: u16::try_from(end - start).unwrap_or(0),
                            height: 1,
                        };
                        rows.push((rect, id.clone()));
                    }
                } else if let Some(id) = self.view.row_at(line) {
                    let rect = Rect {
                        x: inner.x,
                        y,
                        width: inner.width,
                        height: 1,
                    };
                    rows.push((rect, id.to_string()));
                }
            }
            self.hits.rows = rows;
        }
        if let Some(detail) = self.detail.as_mut() {
            // The pane covers the whole window: its own footer is the one
            // on display, and the help overlay, when it is open, is drawn
            // over the pane. The pane takes the mutable detail: the draw
            // clamps its scroll to the document and measures the page the
            // next keys move by.
            detail::render(
                frame,
                area,
                work,
                detail,
                self.icons,
                &self.theme,
                self.help,
            );
            if self.help {
                let lines = detail_help_lines(&self.theme);
                render_help(frame, area, &self.theme, lines, &mut self.help_scroll);
            }
            // A question about unsaved changes is asked over the pane's footer.
            if self.settings.asking() {
                self.draw_footer(frame, &rows, work, now, Unsaid::default());
            }
            return;
        }
        if let Some(lines) = note {
            // Each line of the note takes a row of its own: the pane says two
            // things when it has two, and the second is not cut away.
            for (index, line) in lines.iter().enumerate() {
                let row = Rect {
                    x: rows[5].x,
                    y: rows[5].y + u16::try_from(index).unwrap_or(0),
                    width: rows[5].width,
                    height: 1,
                };
                frame.render_widget(line.clone(), row);
            }
        }
        self.draw_footer(frame, &rows, work, now, unsaid);

        if self.settings.picking() {
            self.hits.pick =
                settings::render_pick(frame, area, &self.theme, self.icons, &self.settings);
        }
        if self.help {
            let has_rows = self.ids(work, now).is_some_and(|ids| !ids.is_empty());
            let opens = self.tab.opens();
            let sort = matches!(self.tab, Tab::Tasks | Tab::Backlog);
            let filters = matches!(self.tab, Tab::Tasks | Tab::Backlog);
            let settings = self.tab == Tab::Settings;
            let batch = (self.tab == Tab::Batches).then_some(self.acts.talita.is_some());
            let lines = help_lines(
                &self.theme,
                has_rows,
                opens,
                sort,
                filters,
                settings,
                batch,
                self.closed_count(work, now) > 0,
            );
            render_help(frame, area, &self.theme, lines, &mut self.help_scroll);
        }
    }

    /// Draw the footer's rule, then the footer, which are the last two areas
    /// of the layout.
    fn draw_footer(
        &self,
        frame: &mut Frame,
        rows: &[Rect],
        work: &Work,
        now: &str,
        unsaid: Unsaid,
    ) {
        let footer = rows[rows.len() - 1];
        let rule = chrome::rule(footer.width, &self.theme);
        frame.render_widget(Line::from(rule), rows[rows.len() - 2]);
        let lines = self.footer(footer.width, footer.height, work, now, unsaid);
        frame.render_widget(Paragraph::new(lines), footer);
    }

    /// The title line: the app's icon and name, a dim `·`, and the folder it
    /// reads. The right edge holds the status pill: how many tasks need a
    /// human, or that none do.
    ///
    /// A terminal too narrow for the whole folder drops the pill first; too
    /// narrow for the name, the folder takes the line. A part of the line is
    /// never cut in half.
    fn title_line(&self, width: u16, work: &Work, now: &str) -> Line<'static> {
        let name = format!(" {} raul", Icon::AppRaul.glyph(self.icons));
        let separator = " · ";
        let head = text_width(&name) + text_width(separator);
        let folder = self.theme.text.dim;
        let whole = head + text_width(&self.shown.display().to_string());
        if let Some(pill) = self.pill(work, now) {
            let room = usize::from(width).checked_sub(whole + pill.width());
            if let Some(gap) = room.filter(|gap| *gap >= 1) {
                return Line::from(vec![
                    Span::styled(name, self.theme.chrome.title),
                    Span::styled(separator, self.theme.text.dim),
                    Span::styled(self.path_tail(usize::MAX), folder),
                    Span::raw(" ".repeat(gap)),
                    pill,
                ]);
            }
        }
        if usize::from(width) < head {
            // The name does not fit: the folder it reads takes the line.
            let path = self.path_tail(usize::from(width));
            return Line::from(Span::styled(path, folder));
        }
        let path = self.path_tail(usize::from(width) - head);
        Line::from(vec![
            Span::styled(name, self.theme.chrome.title),
            Span::styled(separator, self.theme.text.dim),
            Span::styled(path, folder),
        ])
    }

    /// The header's status pill: the tasks that need a human, in the count
    /// the Needs you tab carries, or that nothing does. None when the work
    /// folder is missing: there is no count to show.
    fn pill(&self, work: &Work, now: &str) -> Option<Span<'static>> {
        if work.missing.is_some() {
            return None;
        }
        let count = self.badge(Tab::NeedsYou, work, now)?;
        let verb = if count == 1 { "needs" } else { "need" };
        Some(if count == 0 {
            chrome::pill("nothing needs you", self.theme.semantic.ok)
        } else {
            chrome::pill(&format!("{count} {verb} you"), self.theme.semantic.warn)
        })
    }

    /// The path, in the columns it has: the tail, which names the folder,
    /// is what is kept. The cut is on grapheme boundaries, and the columns
    /// are display columns, so a wide character takes two.
    fn path_tail(&self, columns: usize) -> String {
        let path = self.shown.display().to_string();
        if text_width(&path) <= columns {
            return path;
        }
        if columns == 0 {
            return String::new();
        }
        let span = Span::raw(path.as_str());
        let graphemes: Vec<&str> = span
            .styled_graphemes(Style::default())
            .map(|grapheme| grapheme.symbol)
            .collect();
        let mut used = 0;
        let mut kept: Vec<&str> = Vec::new();
        for grapheme in graphemes.iter().rev() {
            let width = text_width(grapheme);
            if used + width > columns - 1 {
                break;
            }
            used += width;
            kept.push(grapheme);
        }
        format!("…{}", kept.iter().rev().copied().collect::<String>())
    }

    /// The tab bar, and the rule under it.
    ///
    /// Each tab is its icon and its name; the two tabs whose count matters
    /// carry it as a badge. The active tab's label is underlined: the rule
    /// is `─`, broken by a `▔` under that label.
    ///
    /// A terminal too narrow for the seven tabs gets the active tab alone.
    /// The parts are dropped whole: no label is ever cut in half.
    /// The tab bar and the rule under it, and the columns each tab's label takes
    /// on the bar, as `(start, columns, tab)`. A bar too narrow for the seven tabs
    /// shows the active one alone and takes no clicks.
    fn tab_bar(
        &self,
        width: u16,
        work: &Work,
        now: &str,
    ) -> (Line<'static>, Line<'static>, Vec<(u16, u16, Tab)>) {
        let cells: Vec<Vec<Span<'static>>> = Tab::ALL
            .iter()
            .map(|tab| self.tab_cell(*tab, work, now))
            .collect();
        let full: usize = cells
            .iter()
            .map(|cell| cell.iter().map(Span::width).sum::<usize>())
            .sum::<usize>()
            + Tab::ALL.len()
            - 1;
        if full <= width as usize {
            let mut spans = Vec::new();
            let mut start = 0;
            let mut underline = None;
            let mut labels = Vec::new();
            for (index, (tab, cell)) in Tab::ALL.iter().zip(cells).enumerate() {
                if index > 0 {
                    spans.push(Span::raw(" "));
                    start += 1;
                }
                let columns: usize = cell.iter().map(Span::width).sum();
                if *tab == self.tab {
                    underline = Some((start, columns));
                }
                labels.push((start as u16, columns as u16, *tab));
                start += columns;
                spans.extend(cell);
            }
            return (Line::from(spans), self.rule(width, underline), labels);
        }
        // Too narrow for the seven tabs: the active tab, marked. The parts
        // are dropped whole, from the least to the most useful.
        let name = format!(
            "{} {}",
            tab_icon(self.tab).glyph(self.icons),
            self.tab.label()
        );
        let left = Icon::TabMarkerLeft.glyph(self.icons);
        let right = Icon::TabMarkerRight.glyph(self.icons);
        let parts = [
            (
                format!(" {left} {name} {right} "),
                self.tab_style(self.tab),
                true,
            ),
            (format!(" {name} "), self.tab_style(self.tab), true),
            (
                format!("{}/{}", self.tab.index() + 1, Tab::ALL.len()),
                self.theme.chrome.tab_index,
                false,
            ),
        ];
        for (part, style, underlined) in parts {
            let columns = text_width(&part);
            if columns <= usize::from(width) {
                let underline = underlined.then_some((0, columns));
                return (
                    Line::from(Span::styled(part, style)),
                    self.rule(width, underline),
                    Vec::new(),
                );
            }
        }
        (
            Line::from(Span::raw("")),
            self.rule(width, None),
            Vec::new(),
        )
    }

    /// One tab in the bar: its icon and name, and its badge when it has one.
    fn tab_cell(&self, tab: Tab, work: &Work, now: &str) -> Vec<Span<'static>> {
        let style = self.tab_style(tab);
        let name = format!("{} {}", tab_icon(tab).glyph(self.icons), tab.label());
        let mut spans = vec![Span::styled(format!(" {name}"), style)];
        if let Some(count) = self.badge(tab, work, now) {
            spans.push(Span::styled(" ", style));
            spans.push(chrome::badge(count, &self.theme));
        }
        spans.push(Span::styled(" ", style));
        spans
    }

    /// The count a tab carries as its badge.
    ///
    /// The count is the one the tab's rows are drawn from, so the badge and
    /// the rows cannot disagree — except in the Backlog, whose rows keep the
    /// items that are settled: its badge counts what is still to shape.
    fn badge(&self, tab: Tab, work: &Work, now: &str) -> Option<usize> {
        match tab {
            Tab::NeedsYou => rows_at(
                work,
                tab,
                now,
                self.order,
                self.backlog_order,
                &self.filter,
                &self.backlog_filter,
                &self.folds,
            )
            .map(|ids| ids.len()),
            Tab::Backlog => Some(backlog_open(work)),
            Tab::Overview | Tab::Path | Tab::Tasks | Tab::Batches | Tab::Settings => None,
        }
    }

    /// The rule under the tab bar: `─` in the border slot, with the columns
    /// of the active label drawn as `▔` in its slot.
    fn rule(&self, width: u16, underline: Option<(usize, usize)>) -> Line<'static> {
        let width = usize::from(width);
        let (start, columns) = underline.unwrap_or((width, 0));
        let start = start.min(width);
        let columns = columns.min(width - start);
        Line::from(vec![
            Span::styled("─".repeat(start), self.theme.chrome.border),
            Span::styled(
                Icon::TabUnderline.glyph(self.icons).repeat(columns),
                self.theme.chrome.tab_active,
            ),
            Span::styled(
                "─".repeat(width - start - columns),
                self.theme.chrome.border,
            ),
        ])
    }

    /// The style of a tab in the bar.
    fn tab_style(&self, tab: Tab) -> Style {
        if tab == self.tab {
            self.theme.chrome.tab_active
        } else {
            self.theme.chrome.tab_inactive
        }
    }

    /// The footer's chips: the lead, the keys that do something on this
    /// screen, and the closing keys, `? help · q quit`, which answer wherever
    /// `?` opens the help. Navigation keys are not here: the help names them.
    ///
    /// The counts a pane could not say are the lead: they are the last chips
    /// a narrow footer gives way. The content pane says nothing about them:
    /// the same fact is never painted twice.
    fn footer_chips(&self, work: &Work, now: &str, unsaid: Unsaid) -> (Chips, Chips, Chips) {
        let chip = |key: &str, action: &str| chrome::key_chip(key, action, &self.theme);
        if let Some(asked) = self.settings.asked() {
            // The question is waiting for an answer: the footer is the question.
            let drop = match asked {
                Ask::Quit => chip("q", "quit"),
                Ask::Reload => chip("r", "reload"),
            };
            let actions = vec![chip("w", "save"), drop, chip("esc", "stay")];
            return (Vec::new(), actions, Vec::new());
        }
        if self.typing {
            // The filter line takes the keys as its text: no closing key works.
            return (
                Vec::new(),
                vec![chip("enter", "keep"), chip("esc", "clear")],
                Vec::new(),
            );
        }
        if self.settings.picking() {
            // The pick previews each choice: esc puts back the one in force.
            let actions = vec![
                chip("↑↓", "move"),
                chip("enter", "keep"),
                chip("esc", "restore"),
            ];
            return (Vec::new(), actions, Vec::new());
        }
        if self.settings.editing() {
            return (
                Vec::new(),
                vec![chip("enter", "keep"), chip("esc", "drop")],
                Vec::new(),
            );
        }
        if let Some(task) = &self.acts.confirm {
            // The approval is the footer: it freezes the task.
            let question = vec![Span::styled(
                format!("approve {task}? it freezes intent, scope and criteria"),
                self.theme.text.normal,
            )];
            let actions = vec![question, chip("y", "approve"), chip("esc", "stay")];
            return (Vec::new(), actions, Vec::new());
        }
        if self.acts.input.is_some() {
            return (
                Vec::new(),
                vec![chip("enter", "run"), chip("esc", "drop")],
                Vec::new(),
            );
        }
        let closing = vec![chip("?", "help"), chip("q", "quit")];
        if self.help {
            return (Vec::new(), vec![chip("esc", "close help")], closing);
        }
        // The counts the pane could not say lead: the hidden rows first, then
        // the closed rows the fold hides.
        let lead: Chips = unsaid
            .rows
            .map(|hidden| hidden_chip(hidden, &self.theme))
            .into_iter()
            .chain(unsaid.closed.map(|closed| closed_chip(closed, &self.theme)))
            .collect();
        let mut actions = Vec::new();
        if self.tab == Tab::Settings {
            // Enter edits a value or opens a choice's list: both are named in
            // the help, and the footer names what changes the file. A file
            // that changed on disk under the draft is reloaded first.
            let reload = chip("r", "reload");
            if self.settings.stale() {
                actions.push(reload.clone());
            }
            if !self.settings.read_only() {
                actions.push(chip("w", "save"));
                actions.push(chip("u", "undo"));
            }
            if !self.settings.stale() {
                actions.push(reload);
            }
            return (lead, actions, closing);
        }
        let has_rows = rows_at(
            work,
            self.tab,
            now,
            self.order,
            self.backlog_order,
            &self.filter,
            &self.backlog_filter,
            &self.folds,
        )
        .is_some_and(|ids| !ids.is_empty());
        // Enter is named only where it opens: the Settings tab is a list
        // whose rows are facts, and the tab reads. On the header of a group
        // the fold can fold, enter opens or folds the group.
        if self.fold_header(work, now) {
            let says = if self.folds.of(self.tab).is_open() {
                "fold"
            } else {
                "unfold"
            };
            actions.push(chip("enter", says));
        } else if has_rows && self.open_target(work, now).is_some() {
            actions.push(chip("enter", "open"));
        }
        if matches!(self.tab, Tab::Tasks | Tab::Backlog) && has_rows {
            actions.push(chip("o/O", "sort"));
        }
        if matches!(self.tab, Tab::Tasks | Tab::Backlog) {
            actions.push(chip("/", "filter"));
        }
        if self.closed_count(work, now) > 0 {
            // The fold key, named only where there is closed work to show or
            // to fold.
            let says = if self.folds.of(self.tab).is_open() {
                "fold closed"
            } else {
                "show closed"
            };
            actions.push(chip("f", says));
        }
        let found = self.batch_acts(work, now);
        for (act, key, says) in [
            (Act::NewBatch, "n", "new"),
            (Act::Retitle, "t", "title"),
            (Act::AddTasks, "a", "add"),
            (Act::RemoveTask, "x", "remove"),
        ] {
            if found.contains(&act) {
                actions.push(chip(key, says));
            }
        }
        if found.contains(&Act::MoveDown) || found.contains(&Act::MoveUp) {
            actions.push(chip("+ -", "order"));
        }
        if found.contains(&Act::Approve) {
            actions.push(chip("A", "approve"));
        }
        (lead, actions, closing)
    }

    /// The footer at `width`, in `rows` rows: see `chrome::footer`.
    fn footer(
        &self,
        width: u16,
        rows: u16,
        work: &Work,
        now: &str,
        unsaid: Unsaid,
    ) -> Vec<Line<'static>> {
        let (lead, actions, closing) = self.footer_chips(work, now, unsaid);
        let lead = lead_that_fits(lead, usize::from(width));
        chrome::footer_led(&lead, &actions, &closing, width, rows, &self.theme)
    }

    /// The note above the footer's rule: the filter line while it is typed
    /// or in force, or the Settings tab's refusal or save. None when there
    /// is nothing to say.
    ///
    /// The Settings tab says two things when it has two: the refusal a save
    /// wrote, and the theme that could not be read. They are two lines, and
    /// the refusal comes first: it is what the human is acting on.
    fn note(&self, width: u16, work: &Work, now: &str) -> Option<Vec<Line<'static>>> {
        if self.settings.asking() || self.settings.editing() {
            return None;
        }
        if self.tab == Tab::Batches
            && let Some(line) = self.batch_note()
        {
            return Some(vec![line]);
        }
        if self.typing || self.filter_in_force() {
            let spans = self
                .filter_parts(work, now, usize::from(width))
                .into_iter()
                .flat_map(|(_, spans, _)| spans)
                .collect::<Vec<_>>();
            return Some(vec![Line::from(spans)]);
        }
        if self.tab != Tab::Settings {
            return None;
        }
        let mut lines = Vec::new();
        if let Some(notice) = self.settings.notice() {
            lines.push(Line::from(Span::styled(
                notice.to_string(),
                self.theme.semantic.warn,
            )));
        }
        if let Some(theme) = self.settings.theme_notice() {
            lines.push(Line::from(Span::styled(
                theme.to_string(),
                self.theme.semantic.error,
            )));
        }
        (!lines.is_empty()).then_some(lines)
    }

    /// The Batches tab's note: the line being typed, the call running, what
    /// the last call said, or that talita is missing.
    fn batch_note(&self) -> Option<Line<'static>> {
        let theme = &self.theme;
        if let Some((ask, text)) = &self.acts.input {
            return Some(Line::from(vec![
                Span::styled(ask.prompt(), theme.text.dim),
                Span::styled(text.clone(), theme.text.strong),
                Span::styled(" ", Style::default().add_modifier(Modifier::REVERSED)),
            ]));
        }
        if let Some(words) = self.acts.running() {
            return Some(Line::from(Span::styled(
                format!("{words}…"),
                theme.text.dim,
            )));
        }
        if let Some(said) = &self.acts.said {
            return Some(match said {
                Said::Done(text) => Line::from(Span::styled(text.clone(), theme.semantic.ok)),
                Said::Refused { message, remedy } => {
                    let text = match remedy {
                        Some(remedy) => format!("{message} → {remedy}"),
                        None => message.clone(),
                    };
                    Line::from(Span::styled(text, theme.semantic.error))
                }
            });
        }
        self.acts
            .talita
            .is_none()
            .then(|| Line::from(Span::styled(acts::MISSING, theme.text.dim)))
    }

    /// The footer's parts for the filter: the line, with a cursor while it is
    /// open; the count a filter in force leaves; and the token it cannot
    /// read. Empty when no filter is open or in force.
    ///
    /// The parts take `room` columns between them. The token comes first, then
    /// the count if it fits beside it; the line takes what is left, cut from
    /// the left so its tail and its cursor stay in view.
    fn filter_parts(
        &self,
        work: &Work,
        now: &str,
        room: usize,
    ) -> Vec<(usize, Vec<Span<'static>>, bool)> {
        let open = self.typing;
        let in_force = self.filter_in_force();
        if !open && !in_force {
            return Vec::new();
        }
        let theme = &self.theme;
        let text = self.filter_text();
        let count = if in_force {
            let (total, shown) = if self.tab == Tab::Backlog {
                (backlog::total(work), backlog::matching(work, text))
            } else {
                (work.tasks.len(), tasks::matching(work, text, now))
            };
            vec![
                Span::raw("  "),
                Span::styled(format!("{shown} of {total}"), theme.text.strong),
                Span::styled(
                    format!(" · {} filtered out", total - shown),
                    theme.chrome.footer,
                ),
            ]
        } else {
            Vec::new()
        };
        let error = if self.tab == Tab::Backlog {
            BacklogFilter::parse(text)
                .unknown()
                .map(|error| error.to_string())
        } else {
            Filter::parse(text).unknown().map(|error| error.to_string())
        };
        let error = match error {
            Some(error) => vec![Span::raw("  "), Span::styled(error, theme.semantic.error)],
            None => Vec::new(),
        };
        // The line's own columns: "/ " and, while open, the cursor.
        let cursor = usize::from(open);
        let fixed = 2 + cursor + columns(&error);
        // The error names the token that matches nothing, so the count gives
        // way to it when both do not fit beside the line.
        let count = if error.is_empty() || fixed + columns(&count) <= room {
            count
        } else {
            Vec::new()
        };
        let text_room = room.saturating_sub(fixed + columns(&count));
        let mut line = vec![
            Span::styled("/ ", theme.text.dim),
            Span::styled(tail_to(text, text_room), theme.text.strong),
        ];
        if open {
            line.push(Span::styled(
                " ",
                Style::default().add_modifier(Modifier::REVERSED),
            ));
        }
        let mut parts = vec![(1, line, true)];
        if !count.is_empty() {
            parts.push((1, count, true));
        }
        if !error.is_empty() {
            parts.push((1, error, true));
        }
        parts
    }
}

/// The icon of a tab.
fn tab_icon(tab: Tab) -> Icon {
    match tab {
        Tab::Overview => Icon::TabOverview,
        Tab::NeedsYou => Icon::TabNeeds,
        Tab::Path => Icon::TabPath,
        Tab::Tasks => Icon::TabTasks,
        Tab::Backlog => Icon::TabBacklog,
        Tab::Batches => Icon::TabBatches,
        Tab::Settings => Icon::TabSettings,
    }
}

/// Delete the last grapheme of the text: what a backspace takes off the line.
fn erase_grapheme(text: &mut String) {
    let length = Span::raw(text.clone())
        .styled_graphemes(Style::default())
        .last()
        .map(|grapheme| grapheme.symbol.len());
    if let Some(length) = length {
        text.truncate(text.len() - length);
    }
}

/// The chips a footer draws: each its spans.
type Chips = Vec<Vec<Span<'static>>>;

/// The chip of a pane's hidden count: the number in `text.strong`, then the
/// word in `text.dim`.
fn hidden_chip(hidden: usize, theme: &Theme) -> Vec<Span<'static>> {
    vec![
        Span::styled(hidden.to_string(), theme.text.strong),
        Span::styled(" hidden", theme.text.dim),
    ]
}

/// The chip of the closed rows a fold hides: the number in `text.strong`,
/// then the words in `text.dim`.
fn closed_chip(closed: usize, theme: &Theme) -> Vec<Span<'static>> {
    vec![
        Span::styled(closed.to_string(), theme.text.strong),
        Span::styled(" closed hidden".to_string(), theme.text.dim),
    ]
}

/// The lead chips a footer of `width` columns holds: all of them, or the
/// first alone. A lead is never painted wider than the footer, and the
/// hidden-rows count is the first chip: the closed count gives way to it.
fn lead_that_fits(lead: Chips, width: usize) -> Chips {
    let taken = |chips: &Chips| {
        let spans: Vec<Span> = chips.iter().flatten().cloned().collect();
        columns(&spans) + " · ".len() * chips.len().saturating_sub(1)
    };
    if taken(&lead) <= width {
        lead
    } else {
        lead.into_iter().take(1).collect()
    }
}

/// The columns the spans take in the footer.
fn columns(spans: &[Span]) -> usize {
    spans.iter().map(|span| text_width(&span.content)).sum()
}

/// The rows a tab holds, when it holds rows the cursor moves through.
///
/// The rows a tab holds, when it holds rows the cursor moves through. The
/// Overview is a summary, not a list: it has no rows.
#[cfg(test)]
fn rows_of(
    work: &Work,
    tab: Tab,
    now: &str,
    order: Order,
    filter: &str,
    folds: &Folds,
) -> Option<Vec<String>> {
    rows_at(
        work,
        tab,
        now,
        order,
        BacklogOrder::default(),
        filter,
        "",
        folds,
    )
}

/// The rows a tab holds, with the Backlog's order and filter named too.
#[allow(clippy::too_many_arguments)]
fn rows_at(
    work: &Work,
    tab: Tab,
    now: &str,
    order: Order,
    backlog_order: BacklogOrder,
    filter: &str,
    backlog_filter: &str,
    folds: &Folds,
) -> Option<Vec<String>> {
    match tab {
        Tab::NeedsYou => Some(needs::row_ids(work, now)),
        Tab::Path => Some(path::row_ids(work, now)),
        Tab::Tasks => Some(tasks::row_ids(
            work,
            order,
            filter,
            now,
            folds.of(Tab::Tasks),
        )),
        Tab::Backlog => Some(backlog::row_ids_for(
            work,
            backlog_order,
            backlog_filter,
            folds.of(Tab::Backlog),
        )),
        Tab::Batches => Some(batches::row_ids(work, now, folds.of(Tab::Batches))),
        // The Settings rows are the file's value lines: see `App::ids`.
        Tab::Settings | Tab::Overview => None,
    }
}

/// What the Backlog's badge counts: the items still open, and the drafts.
///
/// The tab's rows keep every item, the settled ones included, so a promoted
/// or dismissed item stays readable. It is no longer work to shape, so the
/// badge does not count it.
fn backlog_open(work: &Work) -> usize {
    let open = work
        .items
        .iter()
        .filter(|item| item.status == coding_crew_core::ItemStatus::Open)
        .count();
    let drafts = work
        .tasks
        .iter()
        .filter(|task| task.status == coding_crew_core::Status::Draft)
        .count();
    open + drafts
}

/// The width of the help popup: three fifths of the window.
fn help_width(area: Rect) -> u16 {
    area.width.saturating_mul(3) / 5
}

/// The rows the help's lines take in the popup's inner width.
fn help_height(lines: &[Line<'_>], area: Rect) -> usize {
    let inner = usize::from(help_width(area)).saturating_sub(2);
    if inner == 0 {
        return 0;
    }
    lines.iter().map(|line| help_rows(line, inner)).sum()
}

/// Where the help popup sits: three fifths of the window wide, as tall as its
/// `rows` and the window allow, centred.
fn help_popup(area: Rect, rows: usize) -> Rect {
    let width = help_width(area);
    // The border takes one row at the top and one at the bottom.
    let height = u16::try_from(rows.saturating_add(2))
        .unwrap_or(u16::MAX)
        .min(area.height);
    Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    }
}

/// The help overlay's scroll. A draw measures how far the help can scroll and
/// how many lines a page key moves; the keys move the first line shown within
/// that. The help scrolls only when `last` is above zero.
#[derive(Debug, Clone, Default)]
pub struct HelpScroll {
    /// The first line the popup shows.
    first: usize,
    /// The furthest first line: zero when the help fits the popup.
    last: usize,
    /// The lines a page key moves by: the popup's inner height.
    page: usize,
}

impl HelpScroll {
    /// Whether the help is taller than the popup, so its keys scroll it.
    fn scrolls(&self) -> bool {
        self.last > 0
    }

    /// Move the first line shown by `rows`, down on a positive count, within
    /// the help.
    fn move_rows(&mut self, rows: isize) {
        self.first = (self.first as isize)
            .saturating_add(rows)
            .clamp(0, self.last as isize) as usize;
    }

    /// Move by pages, down on a positive count.
    fn move_pages(&mut self, pages: isize) {
        self.move_rows(pages.saturating_mul(self.page.max(1) as isize));
    }

    /// Jump to the top or the bottom of the help.
    fn jump(&mut self, bottom: bool) {
        self.first = if bottom { self.last } else { 0 };
    }

    /// Back to the top, for the next time the help opens.
    fn reset(&mut self) {
        self.first = 0;
    }
}

/// The help lines of the window. Every line is kept: a help taller than the
/// window scrolls rather than dropping any.
#[allow(clippy::too_many_arguments)]
fn help_lines(
    theme: &Theme,
    has_rows: bool,
    opens: bool,
    sort: bool,
    filters: bool,
    settings: bool,
    batches: Option<bool>,
    folds: bool,
) -> Vec<Line<'static>> {
    let line = |key: &str, says: &str| help_line(key, says, theme);
    let mut lines = vec![line("1-7", "jump to a tab")];
    lines.push(line("← →", "switch tab"));
    lines.push(line("h l", "switch tab"));
    if settings {
        lines.push(line("enter", "edit or pick"));
        lines.push(line("w", "save"));
        lines.push(line("u", "undo"));
        lines.push(line("r", "reload"));
    }
    lines.push(line("tab", "next tab"));
    lines.push(line("shift-tab", "previous tab"));
    if has_rows {
        // The movement keys work on a tab with rows: the help names the
        // same keys as the footer, and never one that does nothing.
        lines.push(line("↑↓ j/k", "move"));
        lines.push(line("pgup/pgdn", "page"));
        lines.push(line("g/G", "top/bottom"));
        if opens {
            lines.push(line("enter", "open"));
        }
    }
    if sort {
        lines.push(line("o O", "sort"));
    }
    if filters {
        lines.push(line("/", "filter"));
        lines.push(line("enter", "keep the filter"));
        lines.push(line("esc", "clear the filter"));
    }
    if folds {
        // The fold key, on the tabs that have closed work to show or to fold.
        lines.push(line("f", "show or fold closed work"));
    }
    match batches {
        // The acts, each where the cursor's row takes it; without talita,
        // the key that looks for it again.
        Some(true) => {
            lines.push(line("n", "new batch"));
            lines.push(line("t", "retitle the batch"));
            lines.push(line("a", "add tasks"));
            lines.push(line("x", "remove the member"));
            lines.push(line("+ -", "move the member down or up"));
            lines.push(line("A", "approve the groomed member"));
        }
        Some(false) => lines.push(line("r", "look for talita again")),
        None => {}
    }
    lines.push(line("q", "quit"));
    lines.push(line("?", "this help"));
    lines
}

/// The help lines of the detail pane: every key the pane answers. The footer
/// names `esc` and `? help · q quit`; the scroll keys are named here alone.
fn detail_help_lines(theme: &Theme) -> Vec<Line<'static>> {
    let line = |key: &str, says: &str| help_line(key, says, theme);
    vec![
        line("esc", "close"),
        line("↑↓ j/k", "scroll"),
        line("pgup/pgdn", "page"),
        line("g/G", "top/bottom"),
        line("q", "quit"),
        line("?", "this help"),
    ]
}

/// One help line: the key in `chrome.key`, then what it does.
fn help_line(key: &str, says: &str, theme: &Theme) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!(" {key} "), theme.chrome.key),
        Span::styled(format!(" {says}"), theme.text.normal),
    ])
}

/// The rows a help line takes in an `inner`-column popup.
///
/// The height is the one ratatui draws: the paragraph that will be shown is
/// the one that is measured. A column count is only the minimum: word breaks
/// add rows, so counting columns undercounts and the drop loop could stop
/// with a line still below the popup's last row.
fn help_rows(line: &Line<'_>, inner: usize) -> usize {
    if inner == 0 {
        return usize::MAX;
    }
    let width = u16::try_from(inner).unwrap_or(u16::MAX);
    Paragraph::new(line.clone())
        .wrap(Wrap { trim: true })
        .line_count(width)
        .max(1)
}

/// The help overlay, of the lines the window or the detail pane names. The
/// popup is as tall as its lines, or as the window is; a taller help scrolls,
/// and the draw measures how far, for the keys.
fn render_help(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    lines: Vec<Line<'static>>,
    scroll: &mut HelpScroll,
) {
    let rows = help_height(&lines, area);
    let popup = help_popup(area, rows);
    // The border takes one row at the top and one at the bottom.
    let room = usize::from(popup.height).saturating_sub(2);
    scroll.last = rows.saturating_sub(room);
    scroll.page = room;
    scroll.first = scroll.first.min(scroll.last);
    let first = u16::try_from(scroll.first).unwrap_or(u16::MAX);
    let mut block = Block::bordered()
        .border_type(BorderType::Rounded)
        .title(Line::from(vec![
            Span::styled("─", theme.chrome.border_focus),
            Span::styled(" keys ", block_title_style(theme)),
        ]))
        .border_style(theme.chrome.border_focus);
    if scroll.scrolls() {
        // The rows shown out of the rows the help has: where the window is.
        let last = (scroll.first + room).min(rows);
        block = block.title_bottom(
            Line::from(Span::styled(
                format!(" {}–{} of {rows} ", scroll.first + 1, last),
                theme.text.dim,
            ))
            .right_aligned(),
        );
    }
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: true })
            .scroll((first, 0))
            .block(block),
        popup,
    );
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    // The colour type is named here to read the paint back: no colour is
    // written outside the theme.
    use crossterm::event::{KeyCode, KeyModifiers};
    use ratatui::style::{Color, Modifier};

    use super::*;
    use crate::data::Work;
    use coding_crew_theme::{Icon, IconSet, Preset};

    /// The tests' clock: one instant for the rows and the draw that shows
    /// them. Every fixture entered its status before it.
    const NOW: &str = "2026-11-19T08:00:00Z";

    fn now() -> &'static str {
        NOW
    }

    fn mock_work() -> Work {
        Work::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mock-data/coding-crew/work"))
    }

    /// A window on the mock data, with the default theme.
    fn app() -> App {
        App::new(
            PathBuf::from("/tmp/coding-crew/work"),
            Theme::preset(Preset::Dark),
            IconSet::Nerd,
        )
    }

    /// The window as it is drawn: a theme, a tab, and the help overlay.
    fn window(theme: &Theme, tab: Tab, help: bool) -> App {
        let mut app = App::new(
            PathBuf::from("/tmp/coding-crew/work"),
            *theme,
            IconSet::Nerd,
        );
        app.tab = tab;
        app.help = help;
        app
    }

    /// The paint of one cell: its colours and its attributes.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    struct Paint {
        fg: Color,
        bg: Color,
        modifier: Modifier,
    }

    /// Draw the window and return what it shows: the rows, and the paint
    /// of every cell.
    fn render(app: &mut App, width: u16, height: u16) -> (Vec<String>, Vec<Vec<Paint>>) {
        let work = mock_work();
        render_work(app, &work, width, height, now())
    }

    /// Draw the window over `work` at a given instant.
    fn render_work(
        app: &mut App,
        work: &Work,
        width: u16,
        height: u16,
        now: &str,
    ) -> (Vec<String>, Vec<Vec<Paint>>) {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        terminal
            .draw(|frame| app.draw(frame, work, now))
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
                                modifier: cell.modifier,
                            })
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .collect();
        (rows, paint)
    }

    /// Draw the window with a theme and return the rows it shows.
    fn draw_with(theme: &Theme, width: u16, height: u16) -> Vec<String> {
        let mut app = window(theme, Tab::Overview, false);
        render(&mut app, width, height).0
    }

    /// Draw the window and return the rows it shows.
    fn draw(width: u16, height: u16) -> Vec<String> {
        draw_with(&Theme::preset(Preset::Dark), width, height)
    }
    #[test]
    fn a_narrow_title_drops_whole_parts() {
        let app = app();
        for width in 0..=24 {
            let title = app.title_line(width, &mock_work(), now());
            let text = title
                .spans
                .iter()
                .map(|span| span.content.to_string())
                .collect::<String>();
            assert!(title.width() <= width as usize, "{width}: {text}");
            // The name is whole, or the folder is: a cut of the name never
            // stands alone. Any line that holds the icon must hold all of it.
            let icon = Icon::AppRaul.glyph(IconSet::Nerd);
            if text.contains(icon) {
                assert!(text.contains(&format!(" {icon} raul")), "{width}: {text}");
            }
        }
    }

    #[test]
    fn the_title_names_raul_and_its_pill_sits_on_the_right_edge() {
        let app = app();
        let title = app.title_line(100, &mock_work(), now());
        let text = title
            .spans
            .iter()
            .map(|span| span.content.to_string())
            .collect::<String>();
        assert!(
            text.starts_with(&format!(
                " {} raul · /tmp/coding-crew/work",
                Icon::AppRaul.glyph(IconSet::Nerd)
            )),
            "{text}"
        );
        assert!(text.ends_with(" 9 need you "), "{text}");
        assert_eq!(title.width(), 100, "{text}");
    }

    #[test]
    fn the_title_drops_the_pill_before_the_folder_is_cut() {
        let app = app();
        let work = mock_work();
        let text = |width: u16| -> String {
            app.title_line(width, &work, now())
                .spans
                .iter()
                .map(|span| span.content.to_string())
                .collect()
        };
        // The name, the separator and the folder take 31 columns, the pill
        // 12, and a column between them: at 43 the pill goes, and the folder
        // keeps its tail.
        let whole = text(44);
        assert!(whole.contains("9 need you"), "{whole}");
        let narrow = text(43);
        assert!(!narrow.contains("need you"), "{narrow}");
        assert!(narrow.ends_with("/tmp/coding-crew/work"), "{narrow}");
    }

    #[test]
    fn a_title_agrees_the_pill_with_one_task() {
        let app = app();
        let mut task = coding_crew_core::Task::new("TSK01", "the one task");
        task.status = coding_crew_core::Status::Groomed;
        let work = Work {
            root: PathBuf::new(),
            tasks: vec![task],
            items: Vec::new(),
            batches: Vec::new(),
            errors: Vec::new(),
            activity: None,
            missing: None,
        };
        let title = app.title_line(100, &work, now());
        let text: String = title
            .spans
            .iter()
            .map(|span| span.content.to_string())
            .collect();
        assert!(text.ends_with(" 1 needs you "), "{text}");
    }

    #[test]
    fn a_title_with_nothing_to_need_a_human_says_so() {
        let app = app();
        let title = app.title_line(100, &Work::default(), now());
        let text: String = title
            .spans
            .iter()
            .map(|span| span.content.to_string())
            .collect();
        assert!(text.ends_with(" nothing needs you "), "{text}");
    }

    #[test]
    fn a_title_fits_and_keeps_the_folder_in_columns() {
        // Each of the four wide characters takes two columns: the path is 28
        // characters but 32 columns, so a count of characters lets the whole
        // path through at a width of 41, four columns past the edge.
        let app = App::new(
            PathBuf::from("/home/用户/项目/coding-crew/work"),
            Theme::preset(Preset::Dark),
            IconSet::Nerd,
        );
        for width in 0..=60u16 {
            let title = app.title_line(width, &mock_work(), now());
            let text = title
                .spans
                .iter()
                .map(|span| span.content.to_string())
                .collect::<String>();
            assert!(title.width() <= usize::from(width), "{width}: {text:?}");
            // Once the folder's name fits in the columns it has, the tail is
            // kept whole: the name and its separator take 10 columns, and the
            // folder's name with its ellipsis 17.
            if usize::from(width) >= 10 + 17 {
                assert!(text.contains("coding-crew/work"), "{width}: {text:?}");
            }
        }
    }

    #[test]
    fn a_narrow_tab_bar_drops_whole_parts() {
        let app = app();
        for width in 0..=24 {
            let (bar, _, _) = app.tab_bar(width, &mock_work(), now());
            let text = bar
                .spans
                .iter()
                .map(|span| span.content.to_string())
                .collect::<String>();
            assert!(text.chars().count() <= width as usize, "{width}: {text}");
            // The active tab alone, the index alone, or nothing: no part
            // of the line is cut in half.
            let glyph = Icon::TabOverview.glyph(IconSet::Nerd);
            let left = Icon::TabMarkerLeft.glyph(IconSet::Nerd);
            let right = Icon::TabMarkerRight.glyph(IconSet::Nerd);
            assert!(
                [
                    format!(" {left} {glyph} Overview {right} "),
                    format!(" {glyph} Overview "),
                    "1/7".to_string(),
                    String::new(),
                ]
                .contains(&text),
                "{width}: {text}"
            );
        }
    }

    #[test]
    fn a_narrow_window_does_not_cut_a_label() {
        let rows = draw(40, 12);
        let text = rows.join("\n");
        assert!(text.contains("Overview"), "{text}");
        assert!(!text.contains("Settings"), "{text}");
        assert!(text.contains("quit"), "{text}");
        assert!(text.contains("help"), "{text}");
    }

    #[test]
    fn a_notice_is_drawn_under_the_rule_and_the_footer_stays_last() {
        // The notice takes a row between the rule and the content. A window
        // without one keeps its rows, and the footer is the last row either way.
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Overview, false);
        let plain = render(&mut app, 100, 20).0;
        app.notice = Some("config.toml [raul] theme: unknown theme light".to_string());
        let noticed = render(&mut app, 100, 20).0;
        assert!(noticed[3].contains("unknown theme light"), "{noticed:?}");
        assert_eq!(noticed.len(), plain.len());
        assert_eq!(noticed.last(), plain.last());
    }

    #[test]
    fn a_long_home_does_not_hide_why_the_configuration_cannot_be_used() {
        // The notice row under the tabs cuts at the window's width: the reason
        // leads, so the error stays on screen and the path follows it.
        let scratch = tempfile::Builder::new()
            .prefix(&format!("raul-notice-long-{}-", "x".repeat(80)))
            .tempdir()
            .expect("a scratch home");
        let home = scratch.path();
        std::fs::create_dir_all(coding_crew_core::config::home_at(home)).expect("the home");
        std::fs::write(
            coding_crew_core::config::config_path(home),
            "round_limit = \n",
        )
        .expect("a broken file");
        let mut app = app();
        app.notice = crate::config::load(Some(home)).problem;
        let rows = render(&mut app, 100, 20).0;
        assert!(rows[3].contains("syntax error"), "{rows:?}");
    }

    #[test]
    fn a_narrow_footer_does_not_cut_a_key() {
        let rows = draw(24, 8);
        let footer = rows.last().expect("a footer row").trim_end().to_string();
        // Every key shown is whole: nothing is cut in the middle of a word.
        assert!(
            footer.contains("? help") && footer.contains("q quit"),
            "{footer}"
        );
        let lines = app().footer(24, 2, &mock_work(), now(), Unsaid::default());
        assert!(lines.iter().all(|line| line.width() <= 24), "{lines:?}");
    }

    #[test]
    fn a_wide_window_shows_every_tab() {
        let rows = draw(100, 20);
        let text = rows.join("\n");
        for tab in Tab::ALL {
            assert!(text.contains(tab.label()), "{tab:?} is missing");
        }
    }

    #[test]
    fn the_tab_bar_shows_seven_tabs_in_key_order() {
        // The seven tabs, in the order the keys 1 to 7 reach them: the bar
        // is the visible face of Tab::ALL. Each carries its icon, and the two
        // whose counts matter carry a count.
        let work = mock_work();
        let needs = rows_of(
            &work,
            Tab::NeedsYou,
            now(),
            Order::default(),
            "",
            &Folds::default(),
        )
        .map_or(0, |ids| ids.len());
        // The Backlog's badge is not its row count: it counts what is still
        // to shape — the open items and the drafts.
        let backlog = work
            .items
            .iter()
            .filter(|item| item.status == coding_crew_core::ItemStatus::Open)
            .count()
            + work
                .tasks
                .iter()
                .filter(|task| task.status == coding_crew_core::Status::Draft)
                .count();
        let glyph = |icon: Icon| icon.glyph(IconSet::Nerd);
        let rows = draw(100, 20);
        let bar = rows.get(1).expect("the tab bar").trim_end();
        let expected = [
            format!(" {} Overview ", glyph(Icon::TabOverview)),
            format!(" {} Needs you {needs} ", glyph(Icon::TabNeeds)),
            format!(" {} Path ", glyph(Icon::TabPath)),
            format!(" {} Tasks ", glyph(Icon::TabTasks)),
            format!(" {} Backlog {backlog} ", glyph(Icon::TabBacklog)),
            format!(" {} Batches ", glyph(Icon::TabBatches)),
            format!(" {} Settings ", glyph(Icon::TabSettings)),
        ]
        .join(" ");
        // A bar that drops, adds or reorders a tab disagrees with a window
        // that has seven.
        assert_eq!(
            bar,
            expected.trim_end(),
            "the tab bar disagrees with the tabs"
        );
        // The dropped tab is not back.
        assert!(!bar.contains("Autopilot"), "{bar}");
        // Too narrow for the bar, the index counts to seven.
        let (narrow, _, _) = app().tab_bar(8, &work, now());
        let text = narrow
            .spans
            .iter()
            .map(|span| span.content.to_string())
            .collect::<String>();
        assert_eq!(text, "1/7", "the narrow tab bar counts another window");
    }

    #[test]
    fn backlog_badge_counts_open_items() {
        // The tab's rows keep every item, the settled ones included; the
        // badge counts what is still to shape. Two open items and a draft
        // task make three: a promoted item, a dismissed item and a task that
        // is no draft are not counted.
        let idea = coding_crew_core::Item::new("ITM01", "an open idea");
        let mut bug = coding_crew_core::Item::new("ITM02", "an open bug");
        bug.kind = coding_crew_core::ItemKind::Bug;
        let mut promoted = coding_crew_core::Item::new("ITM03", "a promoted item");
        promoted.status = coding_crew_core::ItemStatus::Promoted;
        let mut dismissed = coding_crew_core::Item::new("ITM04", "a dismissed item");
        dismissed.status = coding_crew_core::ItemStatus::Dismissed;
        let mut draft = coding_crew_core::Task::new("TSK01", "a draft task");
        draft.status = coding_crew_core::Status::Draft;
        let mut groomed = coding_crew_core::Task::new("TSK02", "a groomed task");
        groomed.status = coding_crew_core::Status::Groomed;
        let work = Work {
            root: PathBuf::new(),
            tasks: vec![draft, groomed],
            items: vec![idea, bug, promoted, dismissed],
            batches: Vec::new(),
            errors: Vec::new(),
            activity: None,
            missing: None,
        };
        // The rows of the tab are unchanged: every item and the draft.
        assert_eq!(backlog::row_ids(&work).len(), 5);
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Overview, false);
        let rows = render_work(&mut app, &work, 100, 20, now()).0;
        let bar = rows.get(1).expect("the tab bar");
        assert!(bar.contains("Backlog 3"), "{bar}");
        assert!(!bar.contains("Backlog 5"), "{bar}");
    }

    #[test]
    fn the_rule_under_the_tabs_is_broken_under_the_active_tab() {
        // The `▔` sits under the active label, and the rest of the rule is
        // `─`: the rule is one row, the full width of the window.
        let theme = Theme::preset(Preset::Dark);
        let rows = render(&mut window(&theme, Tab::Path, false), 100, 20).0;
        let label = format!(" {} Path ", Icon::TabPath.glyph(IconSet::Nerd));
        let start = rows[1].find(&label).expect("the active label");
        let start = rows[1][..start].chars().count();
        let len = label.chars().count();
        let expected = format!(
            "{}{}{}",
            "─".repeat(start),
            Icon::TabUnderline.glyph(IconSet::Nerd).repeat(len),
            "─".repeat(100 - start - len)
        );
        assert_eq!(rows[2], expected);
    }

    #[test]
    fn the_keys_one_to_seven_reach_the_seven_tabs_and_eight_does_not() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        for (offset, tab) in Tab::ALL.iter().enumerate() {
            let mut app = window(&theme, Tab::Overview, false);
            let digit = char::from(b'1' + offset as u8);
            app.on_key(key(KeyCode::Char(digit)), &work, now());
            assert_eq!(app.tab, *tab, "the key {digit} did not reach {tab:?}");
        }
        // 8 names no tab: the window stays where it is.
        let mut app = window(&theme, Tab::Path, false);
        app.on_key(key(KeyCode::Char('8')), &work, now());
        assert_eq!(app.tab, Tab::Path, "8 moved the window");
    }

    #[test]
    fn the_footer_names_no_dead_tab_key() {
        // The footer and the help name the keys that work: 1-7, never a
        // numbering that a tab is not reached by.
        let theme = Theme::preset(Preset::Dark);
        for tab in Tab::ALL {
            for help in [false, true] {
                let rows = render(&mut window(&theme, tab, help), 100, 20).0;
                let text = rows.join("\n");
                if help {
                    assert!(text.contains("1-7"), "{tab:?}: the help omits 1-7: {text}");
                }
                assert!(
                    !text.contains("1-8"),
                    "{tab:?} help={help}: the footer names a dead key: {text}"
                );
                assert!(
                    !text.contains("Autopilot"),
                    "{tab:?} help={help}: a dropped tab is named: {text}"
                );
            }
        }
    }

    #[test]
    fn the_backlog_tab_is_built() {
        let rows = render(
            &mut window(&Theme::preset(Preset::Dark), Tab::Backlog, false),
            100,
            40,
        )
        .0;
        let text = rows.join("\n");
        let work = mock_work();
        let open = work
            .items
            .iter()
            .filter(|item| item.status == coding_crew_core::ItemStatus::Open)
            .count();
        let drafts = work
            .tasks
            .iter()
            .filter(|task| task.status == coding_crew_core::Status::Draft)
            .count();
        let promoted = work
            .items
            .iter()
            .filter(|item| item.status == coding_crew_core::ItemStatus::Promoted)
            .count();
        let dismissed = work
            .items
            .iter()
            .filter(|item| item.status == coding_crew_core::ItemStatus::Dismissed)
            .count();
        assert!(text.contains("backlog · sorted by state ↓"), "{text}");
        assert!(text.contains(&format!("OPEN  {open}")), "{text}");
        assert!(text.contains(&format!("DRAFT  {drafts}")), "{text}");
        assert!(text.contains(&format!("▸ PROMOTED  {promoted}")), "{text}");
        assert!(
            text.contains(&format!("▸ DISMISSED  {dismissed}")),
            "{text}"
        );
        assert!(!text.contains("not built yet"), "{text}");
    }

    #[test]
    fn the_settings_tab_shows_the_file_as_its_lines() {
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (_scratch, panel) = settings_panel("shows");
        app.settings = panel;
        let rows = render(&mut app, 100, 200).0;
        let text = rows.join("\n");
        for line in ["[raul.tasks]", "round_limit = 5", "# raul's own settings"] {
            assert!(text.contains(line), "{line} is missing: {text}");
        }
        assert!(text.contains("~/.config/coding-crew/config.toml"), "{text}");
        assert!(!text.contains("nothing to set yet"), "{text}");
    }

    #[test]
    fn enter_edits_a_value_on_the_settings_tab_and_opens_no_record() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (_scratch, panel) = settings_panel("enter");
        app.settings = panel;
        app.selection = Some("round_limit".to_string());
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(app.settings.editing(), "enter did not start the edit");
        assert!(app.detail.is_none(), "enter opened a record on Settings");
        app.on_key(key(KeyCode::Esc), &work, now());
        assert!(!app.settings.editing(), "esc did not drop the edit");
        // The rows still move: the tab scrolls like the other lists.
        app.on_key(key(KeyCode::Down), &work, now());
        assert_ne!(app.selection.as_deref(), Some("round_limit"));
    }

    #[test]
    fn the_settings_footer_names_the_keys_that_change_the_file() {
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (_scratch, panel) = settings_panel("footer");
        app.settings = panel;
        let footer = render(&mut app, 160, 20)
            .0
            .last()
            .expect("a footer row")
            .trim_end()
            .to_string();
        for works in ["quit", "save", "undo", "reload", "help"] {
            assert!(footer.contains(works), "{footer}: {works} is missing");
        }
        // The arrows change a choice here, so they do not switch tabs; the
        // help names what a choice and the rows take.
        assert!(!footer.contains("switch tab"), "{footer}");
        app.help = true;
        let help = render(&mut app, 160, 40).0.join("\n");
        for works in ["pick", "edit", "move", "page", "top/bottom", "1-7"] {
            assert!(
                help.contains(works),
                "{works} is missing from the help: {help}"
            );
        }
        // A file that cannot be used offers no change: the reload is left.
        let mut read_only = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let footer = render(&mut read_only, 160, 20)
            .0
            .last()
            .expect("a footer row")
            .trim_end()
            .to_string();
        assert!(!footer.contains("save"), "{footer}");
        assert!(footer.contains("reload"), "{footer}");
    }

    #[test]
    fn a_choice_repaints_the_whole_window_and_the_tasks_order() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (_scratch, panel) = settings_panel("repaint");
        app.settings = panel;
        app.selection = Some("raul.theme".to_string());
        pick_next(&mut app, &work);
        assert_eq!(app.theme.preset, Some(Preset::Nord));
        // The rule under the tab bar is the new theme's border.
        let (_, paint) = render(&mut app, 100, 20);
        assert_eq!(
            paint[2][0].fg,
            Theme::preset(Preset::Nord)
                .chrome
                .border
                .fg
                .expect("the border colour"),
            "the window kept the old theme"
        );
        app.selection = Some("raul.tasks.sort".to_string());
        pick_next(&mut app, &work);
        assert_eq!(
            app.order,
            Order {
                key: crate::tasks::Key::Priority,
                reverse: false
            },
            "the Tasks order did not follow the draft"
        );
    }

    /// The footer of a window at 120 columns, as text.
    fn footer_of(app: &mut App) -> String {
        render(app, 120, 20)
            .0
            .last()
            .expect("a footer row")
            .trim_end()
            .to_string()
    }

    /// The row above the footer's rule: where the filter line and the notice
    /// are drawn, so the footer itself names only keys.
    fn note_row(rows: &[String]) -> String {
        let rule = rows
            .iter()
            .rposition(|row| {
                let row = row.trim();
                !row.is_empty() && row.chars().all(|c| c == '─')
            })
            .expect("the footer's rule");
        rows[rule - 1].trim_end().to_string()
    }

    /// The note of the window at 120 columns, as text.
    fn note_of(app: &mut App) -> String {
        note_row(&render(app, 120, 20).0)
    }

    #[test]
    fn quitting_with_unsaved_changes_asks_in_the_footer_and_stay_keeps_them() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (_scratch, panel) = settings_panel("asks");
        app.settings = panel;
        app.selection = Some("raul.theme".to_string());
        pick_next(&mut app, &work);
        // q does not quit: the footer asks, and the question is the footer.
        assert_eq!(
            app.on_key(key(KeyCode::Char('q')), &work, now()),
            Action::Redraw
        );
        let footer = footer_of(&mut app);
        for word in ["save", "quit", "stay"] {
            assert!(footer.contains(word), "{footer}: {word} is missing");
        }
        // esc stays, and the change is kept.
        assert_eq!(app.on_key(key(KeyCode::Esc), &work, now()), Action::Redraw);
        assert!(!app.settings.asking());
        assert!(app.settings.unsaved(), "stay dropped the change");
        // ctrl-c quits at once, whatever is unsaved.
        let mut control = key(KeyCode::Char('c'));
        control.modifiers = crossterm::event::KeyModifiers::CONTROL;
        assert_eq!(app.on_key(control, &work, now()), Action::Quit);
    }

    #[test]
    fn quit_then_q_quits_without_saving_and_quit_then_w_saves_first() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (home, panel) = settings_panel("leave");
        app.settings = panel;
        app.selection = Some("raul.theme".to_string());
        pick_next(&mut app, &work);
        app.on_key(key(KeyCode::Char('q')), &work, now());
        assert_eq!(
            app.on_key(key(KeyCode::Char('q')), &work, now()),
            Action::Quit,
            "q did not quit without saving"
        );
        let path = coding_crew_core::config::config_path(home.path());
        assert!(
            std::fs::read_to_string(&path)
                .expect("the file")
                .contains("theme = \"dark\""),
            "q wrote the change"
        );
        // Quit again, and w saves the change and quits.
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (save_home, panel) = settings_panel("leave-save");
        app.settings = panel;
        app.selection = Some("raul.theme".to_string());
        pick_next(&mut app, &work);
        app.on_key(key(KeyCode::Char('q')), &work, now());
        assert_eq!(
            app.on_key(key(KeyCode::Char('w')), &work, now()),
            Action::Quit
        );
        let path = coding_crew_core::config::config_path(save_home.path());
        assert!(
            std::fs::read_to_string(&path)
                .expect("the file")
                .contains("theme = \"nord\""),
            "w did not save before quitting"
        );
    }

    #[test]
    fn the_settings_tab_says_why_a_save_was_refused_and_which_theme_cannot_be_read() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (home, panel) = settings_panel("theme-notice");
        // A theme file under the home that cannot be read.
        let dir = coding_crew_theme::themes_dir(home.path());
        std::fs::create_dir_all(&dir).expect("the themes folder");
        std::fs::write(dir.join("broken.toml"), "[colors]\n").expect("the theme file");
        app.settings = panel;
        // The draft names the theme file: the picker offers it, after the
        // presets.
        app.settings.begin("raul.theme");
        assert!(app.settings.picking(), "the picker did not open");
        app.settings.step_pick(8);
        app.settings.keep_pick();
        // Someone else writes the file: the save is refused.
        let path = coding_crew_core::config::config_path(home.path());
        std::fs::write(
            &path,
            coding_crew_core::config::Config::default()
                .to_toml()
                .replace("round_limit = 5", "round_limit = 6"),
        )
        .expect("someone else's edit");
        app.on_key(key(KeyCode::Char('w')), &work, now());
        let rows = render(&mut app, 100, 20).0;
        let refusal = rows
            .iter()
            .position(|row| row.contains("the file changed on disk"))
            .expect("the refusal is not on a line");
        let theme = rows
            .iter()
            .position(|row| row.contains("the theme has no value for"))
            .expect("the theme is not on a line");
        // The two notices are two lines: the refusal keeps the line it wrote.
        assert_ne!(refusal, theme, "the two notices share a line: {rows:?}");
    }

    #[test]
    fn a_refused_save_says_why_in_the_footer_and_offers_the_reload() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (home, panel) = settings_panel("refused");
        app.settings = panel;
        app.selection = Some("raul.theme".to_string());
        pick_next(&mut app, &work);
        let path = coding_crew_core::config::config_path(home.path());
        std::fs::write(
            &path,
            coding_crew_core::config::Config::default()
                .to_toml()
                .replace("round_limit = 5", "round_limit = 6"),
        )
        .expect("someone else's edit");
        app.on_key(key(KeyCode::Char('w')), &work, now());
        let note = note_of(&mut app);
        assert!(note.contains("the file changed on disk"), "{note}");
        assert!(
            footer_of(&mut app).contains("r reload"),
            "{}",
            footer_of(&mut app)
        );
        // r asks before it drops the unsaved draft, and the question's r takes
        // the file; the notice goes with the refusal.
        app.on_key(key(KeyCode::Char('r')), &work, now());
        assert!(app.settings.asking(), "r did not ask about the draft");
        app.on_key(key(KeyCode::Char('r')), &work, now());
        assert!(!app.settings.unsaved());
        assert!(!note_of(&mut app).contains("the file changed on disk"));
    }

    #[test]
    fn r_asks_before_it_drops_unsaved_edits_and_ctrl_c_quits_at_once() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (_scratch, panel) = settings_panel("reload-asks");
        app.settings = panel;
        app.selection = Some("raul.theme".to_string());
        pick_next(&mut app, &work);
        assert!(app.settings.unsaved());
        app.on_key(key(KeyCode::Char('r')), &work, now());
        assert_eq!(app.settings.asked(), Some(Ask::Reload));
        assert!(app.settings.unsaved(), "r dropped the edits without asking");
        let footer = footer_of(&mut app);
        for chip in ["w save", "r reload", "esc stay"] {
            assert!(footer.contains(chip), "{chip} is missing: {footer}");
        }
        // q is not an answer to this question: it waits.
        assert_eq!(
            app.on_key(key(KeyCode::Char('q')), &work, now()),
            Action::Redraw
        );
        assert!(app.settings.asking() && app.settings.unsaved());
        // esc keeps the edits.
        app.on_key(key(KeyCode::Esc), &work, now());
        assert!(!app.settings.asking(), "esc did not stay");
        assert!(app.settings.unsaved(), "esc dropped the edits");
        // r asks again, and its answer drops the edits and reads the file.
        app.on_key(key(KeyCode::Char('r')), &work, now());
        app.on_key(key(KeyCode::Char('r')), &work, now());
        assert!(!app.settings.asking());
        assert!(!app.settings.unsaved(), "the answer did not reload");
        // ctrl-c quits at once, asked or not.
        pick_next(&mut app, &work);
        app.on_key(key(KeyCode::Char('r')), &work, now());
        let mut control = key(KeyCode::Char('c'));
        control.modifiers = crossterm::event::KeyModifiers::CONTROL;
        assert_eq!(app.on_key(control, &work, now()), Action::Quit);
    }

    #[test]
    fn a_click_on_a_settings_heading_or_comment_selects_and_edits_nothing() {
        // The headings and comments of the file are lines, not values: a click
        // on one answers to no row, however often it is clicked (D11).
        let work = mock_work();
        for width in [40u16, 100] {
            // The window starts at the top of the file, so both lines are drawn
            // with no value selected: the selection is what a click may change.
            for needle in [
                "[agents.orchestrator]",
                "# coding-crew's flow configuration.",
            ] {
                let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
                let (_scratch, panel) = settings_panel("inert-lines");
                app.settings = panel;
                let rows = render_work(&mut app, &work, width, 40, now()).0;
                let (row, column) =
                    cell_of(&rows, needle).unwrap_or_else(|| panic!("{needle} at {width}"));
                click_at(&mut app, &work, column as u16, row as u16);
                click_at(&mut app, &work, column as u16, row as u16);
                assert_eq!(
                    app.selection, None,
                    "{width}: a click on {needle} selected a value"
                );
                assert!(
                    !app.settings.editing() && !app.settings.picking(),
                    "{width}: a click on {needle} edited a value"
                );
                assert!(
                    !app.settings.unsaved(),
                    "{width}: a click on {needle} changed the draft"
                );
            }
        }
    }

    #[test]
    fn a_save_refused_from_the_quit_question_on_another_tab_says_why_on_settings() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (home, panel) = settings_panel("refused-elsewhere");
        app.settings = panel;
        app.selection = Some("raul.theme".to_string());
        pick_next(&mut app, &work);
        app.on_key(key(KeyCode::Char('4')), &work, now());
        assert_eq!(app.tab, Tab::Tasks);
        app.on_key(key(KeyCode::Char('q')), &work, now());
        assert!(app.settings.asking(), "q did not ask");
        let path = coding_crew_core::config::config_path(home.path());
        std::fs::write(
            &path,
            coding_crew_core::config::Config::default()
                .to_toml()
                .replace("round_limit = 5", "round_limit = 6"),
        )
        .expect("someone else's edit");
        assert_eq!(
            app.on_key(key(KeyCode::Char('w')), &work, now()),
            Action::Redraw
        );
        assert_eq!(app.tab, Tab::Settings, "the refusal stayed on Tasks");
        assert!(!app.settings.asking());
        let note = note_of(&mut app);
        assert!(note.contains("the file changed on disk"), "{note}");
        assert!(footer_of(&mut app).contains("r reload"));
    }

    #[test]
    fn the_settings_help_names_the_keys_that_change_the_file() {
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, true);
        let (_scratch, panel) = settings_panel("help");
        app.settings = panel;
        let rows = render(&mut app, 100, 40).0;
        let help = help_popup_rows(&rows).join(
            "
",
        );
        for word in ["pick", "edit", "save", "undo", "reload", "switch tab"] {
            assert!(help.contains(word), "{help}: {word} is missing");
        }
        // The arrows switch tabs on Settings too: they change no choice.
        assert!(!help.contains("change"), "{help}");
    }

    #[test]
    fn the_arrows_switch_tabs_on_settings_as_on_the_others() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (_scratch, panel) = settings_panel("arrows");
        app.settings = panel;
        app.selection = Some("raul.icons".to_string());
        app.on_key(key(KeyCode::Left), &work, now());
        assert_eq!(app.tab, Tab::Batches, "← did not switch tabs");
        app.on_key(key(KeyCode::Char('7')), &work, now());
        app.on_key(key(KeyCode::Char('h')), &work, now());
        assert_eq!(app.tab, Tab::Batches, "h did not switch tabs");
        assert!(!app.settings.unsaved(), "an arrow changed a value");
    }

    #[test]
    fn enter_on_a_choice_opens_a_picker_that_previews_and_esc_restores() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (_scratch, panel) = settings_panel("picker-keys");
        app.settings = panel;
        app.selection = Some("raul.theme".to_string());
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(app.settings.picking(), "enter did not open the picker");
        let shown = render(&mut app, 100, 30).0.join("\n");
        for preset in ["dark", "nord", "catppuccin", "dracula", "terminal"] {
            assert!(shown.contains(preset), "{preset} is not listed: {shown}");
        }
        app.on_key(key(KeyCode::Down), &work, now());
        assert_eq!(
            app.theme.preset,
            Some(Preset::Nord),
            "the cursor did not preview"
        );
        // The keys that leave the tab wait until the pick closes.
        app.on_key(key(KeyCode::Right), &work, now());
        assert_eq!(app.tab, Tab::Settings, "a tab key worked under the pick");
        app.on_key(key(KeyCode::Esc), &work, now());
        assert!(!app.settings.picking(), "esc did not close the picker");
        assert_eq!(app.theme.preset, Some(Preset::Dark), "esc kept the preview");
        assert!(!app.settings.unsaved());
    }

    #[test]
    fn the_backlog_keys_cycle_and_reverse_the_backlog_order() {
        // `o` and `O` cycle and reverse the Backlog's own order, leaving the
        // Tasks order alone. The keys start on the default state order.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Backlog, false);
        assert_eq!(app.backlog_order, BacklogOrder::default());
        for key in [
            backlog::Key::Id,
            backlog::Key::Created,
            backlog::Key::Updated,
            backlog::Key::Kind,
            backlog::Key::State,
        ] {
            app.on_key(key_char('o'), &work, now());
            assert_eq!(app.backlog_order.key, key, "o did not reach {key:?}");
            assert_eq!(
                app.order,
                Order::default(),
                "the Backlog's o moved the Tasks order"
            );
        }
        app.on_key(key_char('O'), &work, now());
        assert_eq!(app.backlog_order, BacklogOrder::default().reversed());
        assert_eq!(app.order, Order::default());
        app.on_key(key_char('o'), &work, now());
        assert_eq!(
            app.backlog_order,
            BacklogOrder::default().cycled().reversed()
        );
    }

    fn key_char(letter: char) -> KeyEvent {
        key(KeyCode::Char(letter))
    }

    #[test]
    fn the_backlog_groups_fold_and_enter_on_a_folded_header_opens_them() {
        // Sorted by state the closed groups start folded, with their headers
        // as rows of the cursor. Enter on a folded header opens it and opens
        // no record; on the open header it folds it again.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Backlog, false);
        let folded = render(&mut app, 100, 40).0.join("\n");
        assert!(folded.contains("backlog · sorted by state ↓"), "{folded}");
        assert!(folded.contains("▸ PROMOTED  1"), "{folded}");
        assert!(folded.contains("▸ DISMISSED  1"), "{folded}");
        assert!(
            !folded.contains("ITM04") && !folded.contains("ITM05"),
            "{folded}"
        );
        let header = fold::header_id("PROMOTED");
        let ids = app.ids(&work, now()).expect("rows");
        assert!(
            ids.contains(&header),
            "the header is not a cursor row: {ids:?}"
        );
        app.selection = Some(header.clone());
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(app.folds.of(Tab::Backlog).is_open(), "enter did not unfold");
        assert!(app.detail.is_none(), "enter on a header opened a record");
        let open = render(&mut app, 100, 40).0.join("\n");
        assert!(open.contains("▾ PROMOTED  1"), "{open}");
        assert!(open.contains("▾ DISMISSED  1"), "{open}");
        assert!(open.contains("ITM05"), "{open}");
        assert!(open.contains("promoted → TSK27"), "{open}");
        assert!(open.contains("ITM04"), "{open}");
        app.selection = Some(header);
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(!app.folds.of(Tab::Backlog).is_open(), "enter did not fold");
        let folded = render(&mut app, 100, 40).0.join("\n");
        assert!(!folded.contains("ITM05"), "{folded}");
    }

    #[test]
    fn an_empty_backlog_has_no_cursor_rows_and_no_row_keys() {
        // No item and no draft: the pane says `no backlog yet`, the footer and
        // the help name no row keys, and j/k and enter do nothing.
        let work = Work::default();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Backlog, false);
        assert!(
            app.ids(&work, now()).expect("a row tab").is_empty(),
            "the empty backlog holds cursor rows"
        );
        let rows = render_work(&mut app, &work, 100, 20, now()).0;
        let text = rows.join("\n");
        assert!(text.contains("no backlog yet"), "{text}");
        let footer = rows.last().expect("a footer row").trim_end().to_string();
        for key in ["enter", "o/O"] {
            assert!(!footer.contains(key), "the footer names {key}: {footer}");
        }
        app.help = true;
        let help = render_work(&mut app, &work, 100, 24, now()).0.join("\n");
        for key in ["j/k", "pgup/pgdn", "g/G"] {
            assert!(!help.contains(key), "the help names {key}: {help}");
        }
        app.help = false;
        app.on_key(key(KeyCode::Char('j')), &work, now());
        app.on_key(key(KeyCode::Down), &work, now());
        assert!(
            app.selection.is_none(),
            "a key moved an empty backlog's cursor"
        );
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(
            !app.folds.of(Tab::Backlog).is_open(),
            "enter unfolded an empty group"
        );
        assert!(app.detail.is_none(), "enter opened a record");
    }

    #[test]
    fn the_backlog_fold_key_shows_and_hides_closed_rows_under_a_flat_sort() {
        // Under an order without closed groups the folded rows are hidden and
        // counted; `f` shows them and hides them again, with the footer
        // naming the key.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Backlog, false);
        app.on_key(key(KeyCode::Char('o')), &work, now());
        assert_eq!(app.backlog_order.key, backlog::Key::Id);
        let hidden = render(&mut app, 100, 30).0.join("\n");
        assert!(hidden.contains("backlog · sorted by id ↓"), "{hidden}");
        assert!(hidden.contains("2 closed hidden"), "{hidden}");
        assert!(hidden.contains("f show closed"), "{hidden}");
        assert!(
            !hidden.contains("ITM04") && !hidden.contains("ITM05"),
            "{hidden}"
        );
        app.on_key(key(KeyCode::Char('f')), &work, now());
        let shown = render(&mut app, 100, 30).0.join("\n");
        assert!(!shown.contains("closed hidden"), "{shown}");
        assert!(
            shown.contains("ITM04") && shown.contains("ITM05"),
            "{shown}"
        );
        assert!(shown.contains("f fold closed"), "{shown}");
        app.on_key(key(KeyCode::Char('f')), &work, now());
        let hidden = render(&mut app, 100, 30).0.join("\n");
        assert!(hidden.contains("2 closed hidden"), "{hidden}");
    }

    #[test]
    fn the_backlog_names_every_sort_key_and_its_direction() {
        for key in backlog::Key::ALL {
            for reverse in [false, true] {
                let order = BacklogOrder { key, reverse };
                let theme = Theme::preset(Preset::Dark);
                let mut app = window(&theme, Tab::Backlog, false);
                app.backlog_order = order;
                let text = render(&mut app, 100, 40).0.join("\n");
                let arrow = if reverse { "↑" } else { "↓" };
                let title = format!("backlog · sorted by {} {arrow}", key.name());
                assert!(text.contains(&title), "{title} is missing: {text}");
            }
        }
    }

    #[test]
    fn esc_restores_the_session_backlog_sort() {
        // The Backlog order is the session's own: a Settings pick previews
        // the file's order over it, and esc puts the session's back.
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Backlog, false);
        app.on_key(key(KeyCode::Char('O')), &work, now());
        let session = BacklogOrder::default().reversed();
        assert_eq!(app.backlog_order, session);
        app.on_key(key(KeyCode::Char('7')), &work, now());
        let (_scratch, panel) = settings_panel("esc-backlog-sort");
        app.settings = panel;
        app.selection = Some("raul.backlog.sort".to_string());
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(app.settings.picking(), "enter did not open the picker");
        app.on_key(key(KeyCode::Up), &work, now());
        assert_ne!(app.backlog_order, session, "the picker did not preview");
        app.on_key(key(KeyCode::Esc), &work, now());
        assert_eq!(app.backlog_order, session, "esc kept the preview");
        assert!(!app.settings.unsaved());
    }

    #[test]
    fn esc_restores_the_session_sort() {
        // The Tasks order is the session's own: a sort pick previews the file's
        // order over it, and esc puts the session's back.
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        let (_scratch, panel) = settings_panel("esc-sort");
        app.settings = panel;
        app.on_key(key(KeyCode::Char('O')), &work, now());
        let session = Order::default().reversed();
        assert_eq!(app.order, session, "O did not reverse the session's order");
        app.on_key(key(KeyCode::Char('7')), &work, now());
        assert_eq!(app.tab, Tab::Settings, "7 did not reach Settings");
        app.selection = Some("raul.tasks.sort".to_string());
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(app.settings.picking(), "enter did not open the picker");
        app.on_key(key(KeyCode::Down), &work, now());
        assert_ne!(app.order, session, "the cursor did not preview the order");
        app.on_key(key(KeyCode::Esc), &work, now());
        assert!(!app.settings.picking(), "esc did not close the picker");
        assert_eq!(app.order, session, "esc reset the order to the file's");
        assert!(!app.settings.unsaved(), "esc left a change in the draft");
    }

    #[test]
    fn a_pick_that_is_kept_changes_the_window_and_the_draft() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (_scratch, panel) = settings_panel("picker-kept");
        app.settings = panel;
        app.selection = Some("raul.theme".to_string());
        pick_next(&mut app, &work);
        assert!(!app.settings.picking());
        assert_eq!(app.theme.preset, Some(Preset::Nord));
        assert!(app.settings.unsaved(), "keep did not keep the choice");
    }

    #[test]
    fn the_settings_tab_is_reached_and_marked_like_the_others() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Overview, false);
        app.on_key(key(KeyCode::Char('7')), &work, now());
        assert_eq!(app.tab, Tab::Settings, "7 did not reach Settings");
        let (rows, paint) = render(&mut app, 100, 20);
        let bar = rows.get(1).expect("the tab bar");
        let column = bar.find(" Settings ").expect("the Settings label");
        let column = bar[..column].chars().count() + 1;
        assert_eq!(
            paint[1][column].fg,
            theme.chrome.tab_active.fg.expect("the active tab colour"),
            "Settings is not marked as the active tab"
        );
    }

    /// A press of the key a binding's first chord names.
    fn press_for(binding: &keys::Binding) -> KeyEvent {
        match binding.chords[0] {
            keys::Chord::Key(code, control) => {
                let mut event = KeyEvent::from(code);
                if control {
                    event.modifiers = KeyModifiers::CONTROL;
                }
                event
            }
            keys::Chord::Digits => KeyEvent::from(KeyCode::Char('7')),
            keys::Chord::Typed => KeyEvent::from(KeyCode::Char('x')),
        }
    }

    /// A Settings panel over a fresh file of the defaults, in a scratch home
    /// that lasts as long as the returned guard.
    fn settings_panel(name: &str) -> (tempfile::TempDir, settings::Panel) {
        let home = tempfile::Builder::new()
            .prefix(&format!("raul-app-{name}-"))
            .tempdir()
            .expect("a scratch home");
        let panel = settings::Panel::open(Some(home.path()), settings::Overrides::default());
        (home, panel)
    }

    /// The keys that move a Settings choice one place on: enter opens its pick,
    /// down moves the cursor, enter keeps it.
    fn pick_next(app: &mut App, work: &Work) {
        app.on_key(key(KeyCode::Enter), work, now());
        app.on_key(key(KeyCode::Down), work, now());
        app.on_key(key(KeyCode::Enter), work, now());
    }

    /// A Settings draft that differs from the file: the theme one choice on,
    /// picked as a user does.
    fn theme_changed(app: &mut App) {
        app.settings.begin("raul.theme");
        app.settings.step_pick(1);
        app.settings.keep_pick();
    }

    /// The name of a binding in a failure message: its act and its scopes.
    fn named(binding: &keys::Binding) -> String {
        format!("{:?} in {:?}", binding.act, binding.scopes)
    }

    #[test]
    fn every_binding_in_the_table_does_its_act() {
        // The keys group lists the table; the handling reads the table. A
        // row that does nothing, or a key that does something the table
        // does not say, fails here.
        let theme = Theme::preset(Preset::Dark);
        for binding in &keys::BINDINGS {
            for scope in binding.scopes {
                // The sort and filter keys answer on their tabs; the
                // Settings keys on the Settings tab; the rest on Path.
                let tab = match scope {
                    Scope::Tasks | Scope::Filter => Tab::Tasks,
                    Scope::Backlog => Tab::Backlog,
                    Scope::Settings | Scope::Picking | Scope::Value | Scope::Asking => {
                        Tab::Settings
                    }
                    Scope::Batches | Scope::Confirming => Tab::Batches,
                    _ => Tab::Path,
                };
                let mut app = window(&theme, tab, false);
                // The stand-in and the Settings home live as long as this
                // binding's check.
                let mut _home = None;
                let mut _talita = None;
                let work = if tab == Tab::Batches {
                    let talita = acts::stand_in::folder("every", acts::stand_in::OK);
                    app.acts = Acts::with(Some(talita.join(acts::TALITA)), "luiz".into());
                    _talita = Some(talita);
                    groomed_work()
                } else {
                    mock_work()
                };
                let ids = rows_of(&work, tab, now(), Order::default(), "", &Folds::default())
                    .unwrap_or_else(|| app.ids(&work, now()).expect("a row tab"));
                if tab == Tab::Batches {
                    app.selection = Some(
                        if binding.act == Act::Retitle {
                            "BAT02"
                        } else {
                            "BAT02/TSK11"
                        }
                        .to_string(),
                    );
                    if *scope == Scope::Confirming {
                        app.acts.confirm = Some("TSK11".to_string());
                    }
                } else if *scope == Scope::Detail {
                    let mut detail = Detail::opened("TSK13".to_string(), tab, None);
                    detail.scroll = 5;
                    app.detail = Some(detail);
                } else if *scope == Scope::Filter {
                    // The filter's keys answer while the line is open.
                    app.filter = "ab".to_string();
                    app.on_key(key(KeyCode::Char('/')), &work, now());
                } else if matches!(
                    scope,
                    Scope::Settings | Scope::Picking | Scope::Value | Scope::Asking
                ) {
                    let (home, panel) = settings_panel(&format!("every-{scope:?}"));
                    _home = Some(home);
                    app.settings = panel;
                    app.selection = Some(
                        if binding.act == Act::Begin {
                            "round_limit"
                        } else {
                            "raul.theme"
                        }
                        .to_string(),
                    );
                    match scope {
                        Scope::Picking => app.settings.begin("raul.theme"),
                        Scope::Value => app.settings.begin("round_limit"),
                        Scope::Asking => {
                            theme_changed(&mut app);
                            let ask = if binding.act == Act::Reload {
                                Ask::Reload
                            } else {
                                Ask::Quit
                            };
                            app.settings.ask(ask);
                        }
                        _ => {}
                    }
                    if binding.act == Act::Undo || binding.act == Act::Save {
                        theme_changed(&mut app);
                    }
                    if binding.act == Act::Reload {
                        theme_changed(&mut app);
                    }
                } else {
                    match binding.act {
                        Act::ClearFilter => {
                            if app.tab == Tab::Backlog {
                                app.backlog_filter = "x".to_string();
                            } else {
                                app.filter = "x".to_string();
                            }
                        }
                        Act::Move(-1) => app.selection = Some(ids[1].clone()),
                        Act::Move(1) => app.selection = Some(ids[0].clone()),
                        Act::Page(pages) => {
                            render(&mut app, 100, 10);
                            let page = app.view.page().min(ids.len() - 1);
                            let at = if pages < 0 { page } else { 0 };
                            app.selection = Some(ids[at].clone());
                        }
                        Act::Top => app.selection = Some(ids[2].clone()),
                        Act::Bottom => app.selection = Some(ids[0].clone()),
                        _ => {}
                    }
                }
                let action = app.on_key(press_for(binding), &work, now());
                match binding.act {
                    Act::Quit | Act::Exit => {
                        assert_eq!(action, Action::Quit, "{}", named(binding));
                    }
                    Act::Help => {
                        assert!(app.help, "{} did not open the help", named(binding));
                    }
                    Act::NextTab => assert_eq!(app.tab, Tab::Tasks, "{}", named(binding)),
                    Act::PreviousTab => assert_eq!(app.tab, Tab::NeedsYou, "{}", named(binding)),
                    Act::JumpTab => assert_eq!(app.tab, Tab::Settings, "{}", named(binding)),
                    Act::NextSort => {
                        if app.tab == Tab::Backlog {
                            assert_eq!(
                                app.backlog_order,
                                BacklogOrder::default().cycled(),
                                "{}",
                                named(binding)
                            );
                        } else {
                            assert_eq!(app.order, Order::default().cycled(), "{}", named(binding));
                        }
                    }
                    Act::ReverseSort => {
                        if app.tab == Tab::Backlog {
                            assert_eq!(
                                app.backlog_order,
                                BacklogOrder::default().reversed(),
                                "{}",
                                named(binding)
                            );
                        } else {
                            assert_eq!(
                                app.order,
                                Order::default().reversed(),
                                "{}",
                                named(binding)
                            );
                        }
                    }
                    Act::ToggleFold => {
                        assert!(
                            app.folds.of(tab).is_open(),
                            "{} did not show the closed work",
                            named(binding)
                        );
                    }
                    Act::Open => {
                        assert!(app.detail.is_some(), "{} did not open", named(binding));
                    }
                    Act::Back => {
                        assert!(app.detail.is_none(), "{} did not close", named(binding));
                    }
                    Act::Filter => {
                        assert!(app.typing, "{} did not open the filter", named(binding));
                    }
                    Act::KeepFilter => {
                        assert!(!app.typing, "{} did not keep the filter", named(binding));
                        assert_eq!(app.filter, "ab", "{}", named(binding));
                    }
                    Act::ClearFilter => {
                        assert!(!app.typing, "{} kept the line open", named(binding));
                        if app.tab == Tab::Backlog {
                            assert!(
                                app.backlog_filter.is_empty(),
                                "{} kept the text",
                                named(binding)
                            );
                        } else {
                            assert!(app.filter.is_empty(), "{} kept the text", named(binding));
                        }
                    }
                    Act::EraseFilter => {
                        assert_eq!(app.filter, "a", "{}", named(binding));
                    }
                    Act::TypeFilter => {
                        assert_eq!(app.filter, "abx", "{}", named(binding));
                    }
                    Act::StepPick(step) => {
                        // From the Dark theme, a step back stays on the first
                        // choice and a step forward is the next one.
                        let expected = if step < 0 { Preset::Dark } else { Preset::Nord };
                        assert_eq!(app.theme.preset, Some(expected), "{}", named(binding));
                        assert!(app.settings.picking(), "{} closed the pick", named(binding));
                    }
                    Act::KeepPick => {
                        assert!(!app.settings.picking(), "{} kept the pick", named(binding));
                    }
                    Act::DropPick => {
                        assert!(!app.settings.picking(), "{} kept the pick", named(binding));
                        assert_eq!(app.theme.preset, Some(Preset::Dark), "{}", named(binding));
                    }
                    Act::Begin => {
                        assert!(app.settings.editing(), "{} did not start", named(binding));
                    }
                    Act::Save => match scope {
                        Scope::Asking => {
                            assert_eq!(action, Action::Quit, "{} did not quit", named(binding));
                        }
                        _ => assert!(!app.settings.unsaved(), "{} did not save", named(binding)),
                    },
                    Act::Undo => {
                        assert!(
                            !app.settings.unsaved(),
                            "{} kept the change",
                            named(binding)
                        );
                        assert_eq!(app.theme.preset, Some(Preset::Dark), "{}", named(binding));
                    }
                    Act::Reload => match scope {
                        // The question's own key drops the draft; r in the
                        // Settings tab asks first, as q does.
                        Scope::Asking => {
                            assert!(!app.settings.unsaved(), "{} kept the draft", named(binding));
                        }
                        _ => assert_eq!(
                            app.settings.asked(),
                            Some(Ask::Reload),
                            "{} did not ask",
                            named(binding)
                        ),
                    },
                    Act::Keep | Act::Drop => {
                        assert!(
                            !app.settings.editing(),
                            "{} kept the value open",
                            named(binding)
                        );
                    }
                    Act::EraseValue => {
                        assert!(
                            app.settings.editing(),
                            "{} closed the value",
                            named(binding)
                        );
                    }
                    Act::TypeValue => {
                        let typed = app.settings.typing().expect("the value");
                        assert!(typed.ends_with('x'), "{}: {typed}", named(binding));
                    }
                    Act::Stay => {
                        assert!(
                            !app.settings.asking(),
                            "{} kept the question",
                            named(binding)
                        );
                    }
                    Act::NewBatch => {
                        assert_eq!(
                            app.acts.input,
                            Some((acts::Ask::Create, String::new())),
                            "{}",
                            named(binding)
                        );
                    }
                    Act::Retitle => {
                        assert!(
                            matches!(app.acts.input, Some((acts::Ask::Retitle(_), _))),
                            "{}",
                            named(binding)
                        );
                    }
                    Act::AddTasks => {
                        assert!(
                            matches!(app.acts.input, Some((acts::Ask::Add { .. }, _))),
                            "{}",
                            named(binding)
                        );
                    }
                    Act::RemoveTask | Act::MoveDown | Act::MoveUp | Act::Confirm => {
                        assert!(app.waiting(), "{} started no call", named(binding));
                        // The stand-in writes its argv while the call runs:
                        // wait for it, or its folder is removed under it.
                        app.acts.wait(std::time::Duration::from_secs(5));
                    }
                    Act::Approve => {
                        assert_eq!(
                            app.acts.confirm.as_deref(),
                            Some("TSK11"),
                            "{}",
                            named(binding)
                        );
                    }
                    Act::LookAgain => {
                        let path = std::env::var_os("PATH").unwrap_or_default();
                        assert_eq!(app.acts.talita, acts::find(&path), "{}", named(binding));
                    }
                    Act::Move(step) => {
                        if *scope == Scope::Detail {
                            let scroll = 5i64 + step as i64;
                            assert_eq!(
                                app.detail.as_ref().expect("the pane").scroll,
                                scroll as u16,
                                "{}",
                                named(binding)
                            );
                        } else {
                            let expected = if step < 0 { &ids[0] } else { &ids[1] };
                            assert_eq!(
                                app.selection.as_deref(),
                                Some(expected.as_str()),
                                "{}",
                                named(binding)
                            );
                        }
                    }
                    Act::Page(pages) => {
                        if *scope == Scope::Detail {
                            let scroll = 5i64 + pages as i64;
                            assert_eq!(
                                app.detail.as_ref().expect("the pane").scroll,
                                scroll as u16,
                                "{}",
                                named(binding)
                            );
                        } else {
                            let page = app.view.page();
                            let expected = if pages < 0 { 0 } else { page };
                            assert_eq!(
                                app.selection.as_deref(),
                                Some(ids[expected].as_str()),
                                "{}",
                                named(binding)
                            );
                        }
                    }
                    Act::Top => {
                        if *scope == Scope::Detail {
                            assert_eq!(app.detail.as_ref().expect("the pane").scroll, 0);
                        } else {
                            assert_eq!(app.selection.as_deref(), Some(ids[0].as_str()));
                        }
                    }
                    Act::Bottom => {
                        if *scope == Scope::Detail {
                            assert_eq!(app.detail.as_ref().expect("the pane").scroll, u16::MAX);
                        } else {
                            assert_eq!(app.selection.as_deref(), ids.last().map(String::as_str));
                        }
                    }
                }
            }
        }
    }

    /// The mock work with TSK11, BAT02's second member, groomed: a member
    /// `A` approves.
    fn groomed_work() -> Work {
        let mut work = mock_work();
        let task = work
            .tasks
            .iter_mut()
            .find(|task| task.id == "TSK11")
            .expect("TSK11");
        task.status = coding_crew_core::Status::Groomed;
        work
    }

    /// The mock work with a cancelled batch of its own: the Batches tab has
    /// closed work to fold.
    fn closed_batch_work() -> Work {
        let mut work = mock_work();
        let mut batch = coding_crew_core::batch::Batch::new("BAT03", "The first plan");
        batch.tasks = vec!["TSK26".to_string(), "TSK99".to_string()];
        batch.overlays.cancelled = Some(coding_crew_core::Overlay {
            reason: "replanned as BAT01".into(),
            by: "human".into(),
            at: "2026-11-10T09:00Z".into(),
            ..coding_crew_core::Overlay::default()
        });
        work.batches.push(batch);
        work
    }

    /// A window on the Batches tab whose talita is a stand-in answering
    /// `reply`, with the cursor on `row`.
    fn batches_window(name: &str, reply: &str, row: &str) -> (App, acts::stand_in::Folder) {
        let talita = acts::stand_in::folder(name, reply);
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Batches, false);
        app.acts = Acts::with(Some(talita.join(acts::TALITA)), "luiz".into());
        app.selection = Some(row.to_string());
        (app, talita)
    }

    #[test]
    fn a_relative_work_folder_names_its_absolute_project() {
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Batches, false);
        app.root = PathBuf::from("coding-crew/work");
        let cwd = std::env::current_dir().expect("a working directory");
        assert_eq!(app.project(), cwd);
        app.root = PathBuf::from("work");
        assert_eq!(app.project(), cwd.parent().expect("a parent"));
    }

    /// The argv the stand-in saw after the identity: the act's own words.
    fn act_words(app: &mut App, talita: &std::path::Path) -> Vec<String> {
        app.acts.wait(std::time::Duration::from_secs(5));
        let argv = acts::stand_in::argv(talita);
        assert_eq!(
            argv[..6],
            ["--project", "/tmp", "--role", "human", "--as", "luiz"],
            "{argv:?}"
        );
        argv[6..].to_vec()
    }

    #[test]
    fn each_batch_act_calls_talita_with_its_words() {
        let work = groomed_work();
        let words = |row: &str, keys: &[KeyCode], text: &str| {
            let (mut app, talita) = batches_window("words", acts::stand_in::OK, row);
            for (at, code) in keys.iter().enumerate() {
                if at == 1 {
                    type_text(&mut app, &work, text);
                }
                app.on_key(key(*code), &work, now());
            }
            act_words(&mut app, &talita)
        };
        assert_eq!(
            words("BAT01", &[KeyCode::Char('n'), KeyCode::Enter], "The plan"),
            ["batch", "create", "--title", "The plan"]
        );
        // The old title is in the input: typing goes after it.
        assert_eq!(
            words("BAT01", &[KeyCode::Char('t'), KeyCode::Enter], "!"),
            [
                "batch",
                "retitle",
                "BAT01",
                "--title",
                "The fixtures hold their gates!"
            ]
        );
        assert_eq!(
            words(
                "BAT01",
                &[KeyCode::Char('a'), KeyCode::Enter],
                "TSK40 TSK41"
            ),
            [
                "batch", "add", "BAT01", "--task", "TSK40", "--task", "TSK41"
            ]
        );
        assert_eq!(
            words(
                "BAT02/TSK11",
                &[KeyCode::Char('a'), KeyCode::Enter],
                "TSK40"
            ),
            [
                "batch", "add", "BAT02", "--task", "TSK40", "--after", "TSK11"
            ]
        );
        assert_eq!(
            words("BAT02/TSK11", &[KeyCode::Char('x')], ""),
            ["batch", "remove", "BAT02", "--task", "TSK11"]
        );
        assert_eq!(
            words("BAT02/TSK11", &[KeyCode::Char('+')], ""),
            ["batch", "move", "BAT02", "TSK11", "--after", "TSK16"]
        );
        assert_eq!(
            words("BAT02/TSK11", &[KeyCode::Char('-')], ""),
            ["batch", "move", "BAT02", "TSK11", "--first"]
        );
        assert_eq!(
            words("BAT02/TSK16", &[KeyCode::Char('-')], ""),
            ["batch", "move", "BAT02", "TSK16", "--after", "TSK23"]
        );
        assert_eq!(
            words("BAT02/TSK11", &[KeyCode::Char('A'), KeyCode::Char('y')], ""),
            ["task", "approve", "TSK11"]
        );
    }

    #[test]
    fn approval_asks_first_and_any_key_but_y_stays() {
        let work = groomed_work();
        let (mut app, talita) = batches_window("approve", acts::stand_in::OK, "BAT02/TSK11");
        app.on_key(key(KeyCode::Char('A')), &work, now());
        let footer = render_work(&mut app, &work, 120, 20, now()).0;
        let footer = footer.last().expect("a footer").trim().to_string();
        assert_eq!(
            footer,
            "approve TSK11? it freezes intent, scope and criteria · y approve · esc stay"
        );
        for code in [KeyCode::Esc, KeyCode::Char('n')] {
            app.on_key(key(code), &work, now());
            assert!(app.acts.confirm.is_none(), "{code:?} kept the question");
            assert!(!app.waiting(), "{code:?} approved");
            assert!(app.acts.input.is_none(), "{code:?} did its own act");
            app.on_key(key(KeyCode::Char('A')), &work, now());
        }
        app.on_key(key(KeyCode::Char('y')), &work, now());
        assert_eq!(act_words(&mut app, &talita), ["task", "approve", "TSK11"]);
        assert_eq!(
            app.acts.said,
            Some(acts::Said::Done("approved TSK11".to_string()))
        );
        assert!(
            note_row(&render_work(&mut app, &work, 120, 20, now()).0).contains("approved TSK11")
        );
    }

    #[test]
    fn a_refusal_is_drawn_with_its_remedy_above_the_footer() {
        let work = groomed_work();
        let reply = r#"{"ok":false,"error":{"code":"batch.order","message":"TSK11 depends on TSK23, which comes after it","remedy":"talita batch move BAT02 TSK11 --after TSK23"}}"#;
        let (mut app, _talita) = batches_window("refused", reply, "BAT02/TSK11");
        app.on_key(key(KeyCode::Char('-')), &work, now());
        app.acts.wait(std::time::Duration::from_secs(5));
        let (rows, paint) = render_work(&mut app, &work, 140, 20, now());
        let note = note_row(&rows);
        assert_eq!(
            note,
            "batch.order: TSK11 depends on TSK23, which comes after it → talita batch move BAT02 TSK11 --after TSK23"
        );
        let (y, x) = cell_of(&rows, "batch.order").expect("the note");
        assert_eq!(paint[y][x], paint_of(app.theme.semantic.error));
        // The line stays until the next act.
        app.on_key(key(KeyCode::Down), &work, now());
        assert!(note_of(&mut app).contains("batch.order"));
        app.on_key(key(KeyCode::Char('n')), &work, now());
        assert!(app.acts.said.is_none(), "the next act clears it");
    }

    #[test]
    fn the_footer_names_the_acts_the_cursors_row_takes() {
        let work = groomed_work();
        let footer = |row: &str| {
            let (mut app, _talita) = batches_window("footer", acts::stand_in::OK, row);
            let rows = render_work(&mut app, &work, 140, 20, now()).0;
            rows.last().expect("a footer").trim().to_string()
        };
        assert_eq!(footer("BAT01"), "n new · t title · a add · ? help · q quit");
        assert_eq!(
            footer("BAT02/TSK11"),
            "enter open · n new · a add · x remove · + - order · A approve · ? help · q quit"
        );
        assert_eq!(
            footer("BAT02/TSK23"),
            "enter open · n new · a add · x remove · + - order · ? help · q quit"
        );
    }

    #[test]
    fn without_talita_the_acts_are_off_and_the_tab_says_so() {
        let work = groomed_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Batches, false);
        app.selection = Some("BAT02/TSK11".to_string());
        let rows = render_work(&mut app, &work, 120, 20, now()).0;
        assert_eq!(note_row(&rows), acts::MISSING);
        assert_eq!(
            rows.last().expect("a footer").trim(),
            "enter open · ? help · q quit"
        );
        for code in ['n', 't', 'a', 'x', '+', '-', 'A'] {
            app.on_key(key(KeyCode::Char(code)), &work, now());
            assert!(
                app.acts.input.is_none() && app.acts.confirm.is_none() && !app.waiting(),
                "{code} acted without talita"
            );
        }
    }

    #[test]
    fn esc_drops_the_typed_line_and_runs_nothing() {
        let work = groomed_work();
        let (mut app, talita) = batches_window("drop", acts::stand_in::OK, "BAT01");
        app.on_key(key(KeyCode::Char('n')), &work, now());
        type_text(&mut app, &work, "qx");
        assert_eq!(note_of(&mut app), "new batch title: qx");
        assert_eq!(app.tab, Tab::Batches, "q typed, did not quit");
        app.on_key(key(KeyCode::Esc), &work, now());
        assert!(app.acts.input.is_none());
        assert!(!app.waiting());
        assert!(acts::stand_in::argv(&talita).is_empty());
    }

    #[test]
    fn the_window_handles_no_key_the_table_does_not_list() {
        // Input handling goes through the table: the window's own source
        // names no key code, so a key cannot act without a row that says so.
        let source = include_str!("app.rs");
        let production = source.split("#[cfg(test)]").next().expect("the tests");
        assert!(
            !production.contains("KeyCode::"),
            "app.rs names a key code outside the table"
        );
        assert!(
            !production.contains("KeyModifiers::"),
            "app.rs names a modifier outside the table"
        );
    }

    #[test]
    fn a_key_the_table_does_not_list_does_nothing() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        for code in [KeyCode::Char('8'), KeyCode::Char('x'), KeyCode::Char('c')] {
            let mut app = window(&theme, Tab::Path, false);
            let before = (app.tab, app.selection.clone(), app.detail.clone(), app.help);
            let action = app.on_key(key(code), &work, now());
            assert_eq!(action, Action::Redraw, "{code:?}");
            assert_eq!(
                (app.tab, app.selection.clone(), app.detail.clone(), app.help),
                before,
                "{code:?} moved the window"
            );
        }
    }

    #[test]
    fn esc_quits_in_the_window_and_returns_from_the_detail_pane() {
        // The orchestrator's ruling: esc quits in the window, as it did on
        // HEAD, and returns to the tab from the detail pane. A refactor that
        // drops the quit path fails here.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Path, false);
        assert_eq!(
            app.on_key(key(KeyCode::Esc), &work, now()),
            Action::Quit,
            "esc no longer quits in the window"
        );
        let mut app = window(&theme, Tab::Path, false);
        app.detail = Some(Detail::opened("TSK13".to_string(), Tab::Path, None));
        assert_eq!(
            app.on_key(key(KeyCode::Esc), &work, now()),
            Action::Redraw,
            "esc quit from the detail pane"
        );
        assert!(app.detail.is_none(), "esc did not return to the tab");
    }

    #[test]
    fn esc_closes_the_help_without_leaving_raul() {
        // The help footer names esc as the close key: it closes the overlay
        // and keeps raul open. q still leaves.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Path, true);
        assert_eq!(app.on_key(key(KeyCode::Esc), &work, now()), Action::Redraw);
        assert!(!app.help, "esc did not close the help");
        let mut app = window(&theme, Tab::Path, true);
        assert_eq!(
            app.on_key(key(KeyCode::Char('q')), &work, now()),
            Action::Quit
        );
        assert!(!app.help, "q left the help open");
    }

    #[test]
    fn the_detail_pane_lists_its_keys_on_question_mark() {
        // `?` opens the keys of the pane over it, as it opens the window's
        // help, and the pane stays open beneath.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Path, false);
        app.detail = Some(Detail::opened("TSK13".to_string(), Tab::Path, None));
        app.on_key(key(KeyCode::Char('?')), &work, now());
        assert!(app.help, "? did not open the help over the pane");
        assert!(app.detail.is_some(), "? closed the pane");
        let help = help_popup_rows(&render(&mut app, 100, 24).0).join(
            "
",
        );
        for named in [
            "esc  close",
            "↑↓ j/k",
            "pgup/pgdn",
            "g/G",
            "q  quit",
            "?  this help",
        ] {
            assert!(
                help.contains(named),
                "the pane's help omits {named}: {help}"
            );
        }
    }

    #[test]
    fn the_detail_pane_footer_and_help_name_the_keys_it_answers() {
        // Every key the footer names is handled by the pane, and every key the
        // pane handles is named in its help: a key on one and not the other
        // is a gap.
        let theme = Theme::preset(Preset::Dark);
        for code in [KeyCode::Esc, KeyCode::Char('?'), KeyCode::Char('q')] {
            assert!(
                keys::binding(Scope::Detail, &key(code)).is_some(),
                "{code:?} is in the pane's footer and does nothing there"
            );
        }
        let mut app = window(&theme, Tab::Path, true);
        app.detail = Some(Detail::opened("TSK13".to_string(), Tab::Path, None));
        let help = help_popup_rows(&render(&mut app, 100, 24).0).join(
            "
",
        );
        for binding in keys::BINDINGS
            .iter()
            .filter(|b| b.applies_to(Scope::Detail))
        {
            let named_as = match binding.act {
                Act::Back => "esc  close",
                Act::Move(_) => "↑↓ j/k",
                Act::Page(_) => "pgup/pgdn",
                Act::Top | Act::Bottom => "g/G",
                Act::Quit => "q  quit",
                Act::Help => "?  this help",
                // ctrl-c leaves raul, and the window's help does not name it
                // either.
                Act::Exit => continue,
                other => panic!("the pane handles {other:?}, and its help does not name it"),
            };
            assert!(help.contains(named_as), "{}: {help}", named(binding));
        }
    }

    #[test]
    fn esc_closes_the_help_over_the_pane_and_keeps_the_pane() {
        // The footer over the help says `esc close help`: esc closes the help,
        // and the pane stays open beneath it.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Path, false);
        app.detail = Some(Detail::opened("TSK13".to_string(), Tab::Path, None));
        app.help = true;
        assert!(footer_of(&mut app).contains("esc close help"));
        assert_eq!(app.on_key(key(KeyCode::Esc), &work, now()), Action::Redraw);
        assert!(!app.help, "esc did not close the help");
        assert!(app.detail.is_some(), "esc closed the pane with the help");
    }

    #[test]
    fn the_settings_cursor_scrolls_and_stays_drawn() {
        // The Settings tab keeps the row tabs' rule: the cursor is never on
        // a row the pane does not draw, and its line is painted.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let selection = paint_of(theme.text.selected_bg);
        let mut app = window(&theme, Tab::Settings, false);
        let (_scratch, panel) = settings_panel("scrolls");
        app.settings = panel;
        let ids = app.settings.ids();
        for height in [13u16, 9, 8] {
            render(&mut app, 100, height);
            for _ in 0..ids.len() + 2 {
                app.on_key(key(KeyCode::Down), &work, now());
                let (rows, paint) = render(&mut app, 100, height);
                let cursor = app.selection.clone().expect("a cursor");
                let index = ids
                    .iter()
                    .position(|id| *id == cursor)
                    .expect("the cursor's row");
                assert!(
                    index >= app.view.first() && index < app.view.first() + app.view.page(),
                    "{cursor} is at {index}, the window is {}..{} at {height}",
                    app.view.first(),
                    app.view.first() + app.view.page()
                );
                // The cursor's line is on the screen, its value named, and
                // painted with the selection after the selection bar.
                let key_name = cursor.rsplit('.').next().expect("a key");
                let (_, row) = rows
                    .iter()
                    .enumerate()
                    .skip(2)
                    .take(rows.len().saturating_sub(3))
                    .find(|(y, _)| paint[*y][2].bg == selection.bg)
                    .unwrap_or_else(|| panic!("{cursor} is not painted: {rows:?}"));
                assert!(
                    row.contains(&format!("{key_name} = ")),
                    "{cursor}: the selected line is {row:?}"
                );
            }
        }
    }

    /// Every screen the window can show.
    fn screens() -> Vec<(Tab, bool)> {
        let mut screens: Vec<(Tab, bool)> = Tab::ALL.iter().map(|tab| (*tab, false)).collect();
        // The help overlay is a screen of its own.
        screens.push((Tab::Overview, true));
        screens
    }

    #[test]
    fn the_presets_say_the_same_thing() {
        for (tab, help) in screens() {
            // Settings names the theme in use: its words move with the
            // preset by design, and its own test pins the mark.
            if tab == Tab::Settings {
                continue;
            }
            for (width, height) in [(100, 20), (60, 16), (40, 12)] {
                let mut rendered = Vec::new();
                for preset in Preset::ALL {
                    let rows = render(
                        &mut window(&Theme::preset(preset), tab, help),
                        width,
                        height,
                    )
                    .0;
                    rendered.push((preset.name(), rows));
                }
                let (first_name, first) = &rendered[0];
                for (name, rows) in &rendered[1..] {
                    // A theme changes the paint, never the words.
                    assert_eq!(
                        first, rows,
                        "{tab:?} help={help} {width}x{height}: {first_name} and {name} say different things"
                    );
                }
            }
        }
    }

    /// The light presets, and the screens they are drawn on.
    const LIGHT_PRESETS: [Preset; 3] = [Preset::Light, Preset::Latte, Preset::Alucard];

    #[test]
    fn light_presets_render_every_tab() {
        // The light presets are drawn on every screen at the three widths the
        // sweep uses, and they say what the dark preset says: a theme
        // changes the paint, never the words.
        for (tab, help) in screens() {
            for (width, height) in [(100, 20), (60, 16), (40, 12)] {
                let mut rendered = Vec::new();
                for preset in LIGHT_PRESETS {
                    let rows = render(
                        &mut window(&Theme::preset(preset), tab, help),
                        width,
                        height,
                    )
                    .0;
                    rendered.push((preset.name(), rows));
                }
                let (first_name, first) = &rendered[0];
                for (name, rows) in &rendered[1..] {
                    if tab == Tab::Settings {
                        // Settings names the theme in use: its words move
                        // with the preset by design.
                        continue;
                    }
                    assert_eq!(
                        first, rows,
                        "{tab:?} help={help} {width}x{height}: {first_name} and {name} say different things"
                    );
                }
            }
        }
    }

    #[test]
    fn the_presets_differ_in_paint() {
        for (tab, help) in screens() {
            let mut paints = Vec::new();
            for preset in Preset::ALL {
                let paint = render(&mut window(&Theme::preset(preset), tab, help), 100, 20).1;
                paints.push((preset.name(), paint));
            }
            for (index, (one, paint)) in paints.iter().enumerate() {
                for (other, other_paint) in &paints[index + 1..] {
                    assert_ne!(
                        paint, other_paint,
                        "{tab:?} help={help}: {one} and {other} paint the same"
                    );
                }
            }
        }
    }

    #[test]
    fn the_terminal_preset_paints_with_attributes() {
        // In the terminal preset the colours are the terminal's: what
        // tells the presets apart is the attributes.
        let terminal = render(
            &mut window(&Theme::preset(Preset::Terminal), Tab::Overview, false),
            100,
            20,
        )
        .1;
        let attributes = terminal
            .iter()
            .flatten()
            .any(|paint| paint.modifier != Modifier::empty());
        assert!(attributes, "the terminal preset paints no attributes");
    }

    /// A press of the key, as the terminal sends it.
    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::from(code)
    }

    /// What a style paints a cell with.
    fn paint_of(style: Style) -> Paint {
        Paint {
            fg: style.fg.unwrap_or(Color::Reset),
            bg: style.bg.unwrap_or(Color::Reset),
            modifier: style.add_modifier,
        }
    }

    /// The cell of the first occurrence of `needle`.
    fn cell_of(rows: &[String], needle: &str) -> Option<(usize, usize)> {
        for (y, row) in rows.iter().enumerate() {
            if let Some(byte) = row.find(needle) {
                return Some((y, row[..byte].chars().count()));
            }
        }
        None
    }

    /// The tabs whose rows the cursor moves through.
    fn row_tabs() -> Vec<Tab> {
        reachability()
            .into_iter()
            .filter_map(|(tab, opens)| opens.then_some(tab))
            .collect()
    }

    /// Every tab that is a list with rows that `rows_of` names: the row tabs.
    /// Settings' rows are its file's lines, so it has its own tests.
    fn list_tabs() -> Vec<Tab> {
        let work = mock_work();
        Tab::ALL
            .into_iter()
            .filter(|tab| {
                rows_of(&work, *tab, now(), Order::default(), "", &Folds::default())
                    .is_some_and(|ids| !ids.is_empty())
            })
            .collect()
    }

    #[test]
    fn the_lists_draw_through_the_shared_window() {
        // The window's fields and `settle` are private, so a tab cannot keep
        // its own window. A tab could still stop drawing through
        // `View::draw` and keep local state; `page` is set only by `draw`, so
        // a fresh window that has a page after a render proves the tab went
        // through the shared helper.
        for tab in list_tabs() {
            let mut app = window(&Theme::preset(Preset::Dark), tab, false);
            assert_eq!(
                app.view.page(),
                0,
                "{tab:?}: a fresh window already has a page"
            );
            render(&mut app, 100, 10);
            assert!(
                app.view.page() > 0,
                "{tab:?}: the tab does not draw through View::draw"
            );
        }
    }

    #[test]
    fn the_viewport_clamps_at_both_ends() {
        // At a short pane the tabs have rows below the last visible one.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        for tab in list_tabs() {
            let ids = rows_of(&work, tab, now(), Order::default(), "", &Folds::default())
                .expect("a list tab");
            assert!(ids.len() > 4, "{tab:?}: not enough rows to scroll");
            let mut app = window(&theme, tab, false);
            render(&mut app, 100, 10);
            assert!(app.view.page() > 0, "{tab:?}: the pane shows no rows");
            assert!(
                app.view.page() < ids.len(),
                "{tab:?}: every row fits, nothing scrolls"
            );
            // G reaches the last page and the last row.
            app.on_key(key(KeyCode::Char('G')), &work, now());
            render(&mut app, 100, 10);
            assert_eq!(
                app.selection.as_deref(),
                ids.last().map(String::as_str),
                "{tab:?}: G did not reach the last row"
            );
            let bottom = app.view.clone();
            assert_eq!(
                bottom.first() + bottom.page(),
                ids.len(),
                "{tab:?}: the last page is not at the end"
            );
            // Down at the end moves nothing: the viewport clamps.
            app.on_key(key(KeyCode::Down), &work, now());
            render(&mut app, 100, 10);
            assert_eq!(app.view, bottom, "{tab:?}: down ran past the end");
            // g reaches the first row and the top.
            app.on_key(key(KeyCode::Char('g')), &work, now());
            render(&mut app, 100, 10);
            assert_eq!(
                app.selection.as_deref(),
                Some(ids[0].as_str()),
                "{tab:?}: g did not reach the first row"
            );
            assert_eq!(app.view.first(), 0, "{tab:?}: g did not reach the top");
            // Up at the top moves nothing.
            app.on_key(key(KeyCode::Up), &work, now());
            render(&mut app, 100, 10);
            assert_eq!(app.view.first(), 0, "{tab:?}: up ran past the top");
            assert_eq!(
                app.selection.as_deref(),
                Some(ids[0].as_str()),
                "{tab:?}: up left the first row"
            );
        }
    }

    #[test]
    fn one_now_per_frame_keeps_the_row_order_and_the_draw_in_step() {
        // Two tasks at a boundary: before it both have waited zero seconds
        // and the id breaks the tie; after it TSK02 has waited five and
        // comes first. The instant is passed into the frame, so the row the
        // cursor moves through is the row the frame drew. A fresh clock in
        // the draw (the real one is before both stamps) would put TSK01
        // first and fail the check.
        let mut later = coding_crew_core::Task::new("TSK01", "the later stamp");
        later.status = coding_crew_core::Status::Groomed;
        later.status_since = "2030-01-01T00:00:10Z".to_string();
        later.created = later.status_since.clone();
        let mut earlier = coding_crew_core::Task::new("TSK02", "the earlier stamp");
        earlier.status = coding_crew_core::Status::Groomed;
        earlier.status_since = "2030-01-01T00:00:00Z".to_string();
        earlier.created = earlier.status_since.clone();
        let work = Work {
            root: PathBuf::new(),
            tasks: vec![later, earlier],
            ..Work::default()
        };
        let before = "2029-12-31T23:59:55Z";
        let after = "2030-01-01T00:00:05Z";
        assert_eq!(
            rows_of(
                &work,
                Tab::NeedsYou,
                before,
                Order::default(),
                "",
                &Folds::default()
            )
            .expect("rows"),
            ["TSK01", "TSK02"],
            "the boundary moved: before it the id breaks a zero tie"
        );
        assert_eq!(
            rows_of(
                &work,
                Tab::NeedsYou,
                after,
                Order::default(),
                "",
                &Folds::default()
            )
            .expect("rows"),
            ["TSK02", "TSK01"],
            "the boundary moved: after it TSK02 has waited"
        );
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::NeedsYou, false);
        let (rows, paint) = render_work(&mut app, &work, 100, 40, after);
        let text = rows.join("\n");
        let first = text.find("TSK02").expect("TSK02 is drawn");
        let second = text.find("TSK01").expect("TSK01 is drawn");
        assert!(
            first < second,
            "the draw did not follow the frame's now: {text}"
        );
        // The cursor is painted on the drawn first row, and the next key
        // moves to the drawn second one: one instant for the draw and both
        // keys.
        let (y, x) = cell_of(&rows, "TSK02").expect("the drawn first row");
        assert_eq!(
            paint[y][x].bg,
            paint_of(theme.text.selected_bg).bg,
            "the cursor was not painted on the row the frame drew first: {text}"
        );
        assert_eq!(app.cursor(&work, after).as_deref(), Some("TSK02"));
        app.on_key(key(KeyCode::Down), &work, after);
        assert_eq!(app.selection.as_deref(), Some("TSK01"));
    }

    #[test]
    fn a_pane_with_one_content_row_shows_the_cut_announcement() {
        // One content row, and the first Path row wraps below it: no window
        // can draw a row, so the pane shows only the cut announcement.
        let rows = render(
            &mut window(&Theme::preset(Preset::Dark), Tab::Path, false),
            20,
            9,
        )
        .0;
        let text = rows.join("\n");
        // The entry is wider than the pane, so it gives way whole and the
        // marker says more is hidden.
        assert!(
            rows.iter()
                .any(|row| row.trim_matches(|symbol| symbol == '│' || symbol == ' ') == "…"),
            "the marker is not the pane's only row: {text}"
        );
        assert!(!text.contains("TSK29"), "a row was drawn: {text}");
        // view.rs says what it renders, not that it keeps a window with a
        // row: at this height there is no such window.
        let source = include_str!("view.rs");
        assert!(
            source.contains("one content row"),
            "view.rs does not name the case that renders"
        );
        assert!(
            source.contains("cut announcement"),
            "view.rs does not name what renders"
        );
        assert!(
            !source.contains("keeps the last window"),
            "view.rs still promises a window that draws a row"
        );
    }

    #[test]
    fn the_help_title_leads_with_a_rule_after_the_corner_as_a_pane_does() {
        // The check can fail: the old title reads `╭keys`, not `╭─ keys`.
        let theme = Theme::preset(Preset::Dark);
        let rows = render(&mut window(&theme, Tab::NeedsYou, true), 100, 20).0;
        let top = help_popup_rows(&rows)[0].clone();
        assert!(top.starts_with("╭─ keys "), "{top:?}");
    }

    #[test]
    fn the_help_grows_to_its_lines_when_the_window_is_tall() {
        // Every line is drawn, the popup is exactly as tall as they are, and no
        // key scrolls the help: a key closes it, as it always did.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Tasks, true);
        let lines = help_lines(&theme, true, true, true, true, false, None, true).len();
        let rows = render(&mut app, 100, 60).0;
        let popup = help_popup_rows(&rows);
        assert_eq!(popup.len(), lines + 2, "{}", popup.join("\n"));
        let text = popup.join("\n");
        for line in [
            "g/G  top/bottom",
            "o O  sort",
            "esc  clear the filter",
            "q  quit",
        ] {
            assert!(text.contains(line), "{line} is missing: {text}");
        }
        app.on_key(key(KeyCode::Down), &work, now());
        assert!(!app.help, "a key did not close a help that fits");
    }

    #[test]
    fn a_help_taller_than_the_window_scrolls_and_keeps_every_line() {
        // At 14 rows the Tasks help cannot fit: its movement keys scroll it,
        // and the lines the scrolling shows are all of them, g/G included.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        for (width, height) in [(100u16, 14u16), (40, 10), (30, 10), (24, 8)] {
            let mut app = window(&theme, Tab::Tasks, true);
            let mut seen = String::new();
            for _ in 0..40 {
                let rows = render(&mut app, width, height).0;
                assert_eq!(
                    help_popup_rows(&rows).len(),
                    usize::from(height),
                    "{width}x{height}: the popup is not the window's height"
                );
                seen.push_str(&help_popup_rows(&rows).join("\n"));
                app.on_key(key(KeyCode::Down), &work, now());
                assert!(app.help, "{width}x{height}: a movement key closed the help");
            }
            // A narrow popup wraps a line's words, so the keys are searched for.
            for key in ["1-7", "g/G", "this help", "quit"] {
                assert!(seen.contains(key), "{width}x{height}: {key} never shown");
            }
        }
    }

    /// The help's indicator, from its bottom border: the rows in view, `first`
    /// to `last`, of `total`.
    fn help_indicator(rows: &[String]) -> Option<(usize, usize, usize)> {
        let bottom = help_popup_rows(rows).last()?.clone();
        let text = bottom.find(" of ").map(|at| &bottom[..at])?;
        let (first, last) = text.rsplit_once('–')?;
        let first = first.rsplit(' ').next()?.parse().ok()?;
        let total = bottom
            .split(" of ")
            .nth(1)?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;
        Some((first, last.trim().parse().ok()?, total))
    }

    #[test]
    fn a_help_taller_than_the_window_shows_the_rows_in_view() {
        // The indicator is on the bottom border: which rows the popup holds,
        // of how many the help has. A help that fits draws none.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Tasks, true);
        let (first, last, total) = help_indicator(&render(&mut app, 100, 14).0)
            .expect("an indicator on a help that overflows");
        assert_eq!(first, 1, "the help opens at its top");
        assert!(last < total, "{last} of {total}");
        app.on_key(key(KeyCode::Down), &work, now());
        let (first, _, _) = help_indicator(&render(&mut app, 100, 14).0).expect("an indicator");
        assert_eq!(first, 2, "a row down moves the window by one row");
        app.on_key(key(KeyCode::Char('G')), &work, now());
        let (_, last, total) = help_indicator(&render(&mut app, 100, 14).0).expect("an indicator");
        assert_eq!(last, total, "G shows the last row");
        let fits = render(&mut window(&theme, Tab::Tasks, true), 100, 60).0;
        assert_eq!(
            help_indicator(&fits),
            None,
            "a help that fits draws no indicator"
        );
    }

    #[test]
    fn the_wheel_scrolls_a_taller_help_three_rows_a_notch_and_a_click_does_not() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Tasks, true);
        render(&mut app, 100, 14);
        wheel_at(&mut app, &work, true, 5, 5);
        let (first, _, _) = help_indicator(&render(&mut app, 100, 14).0).expect("an indicator");
        assert_eq!(first, 4, "the wheel moves three rows");
        wheel_at(&mut app, &work, false, 5, 5);
        let (first, _, _) = help_indicator(&render(&mut app, 100, 14).0).expect("an indicator");
        assert_eq!(first, 1, "the wheel back up returns the window");
        click_at(&mut app, &work, 5, 5);
        assert!(app.help, "a click closed the help");
        let (first, _, _) = help_indicator(&render(&mut app, 100, 14).0).expect("an indicator");
        assert_eq!(first, 1, "a click moved the help");
    }

    #[test]
    fn the_wheel_does_nothing_to_a_help_that_fits() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Tasks, true);
        render(&mut app, 100, 60);
        assert_eq!(wheel_at(&mut app, &work, true, 5, 5), Action::Idle);
        assert!(app.help);
    }

    #[test]
    fn the_help_jumps_to_its_ends_and_other_keys_still_close_it() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        for (width, height) in [(100u16, 14u16), (24, 8)] {
            let mut app = window(&theme, Tab::Tasks, true);
            render(&mut app, width, height);
            app.on_key(key(KeyCode::Char('G')), &work, now());
            let text = help_popup_rows(&render(&mut app, width, height).0).join("\n");
            assert!(text.contains("?  this help"), "{width}x{height}: G: {text}");
            app.on_key(key(KeyCode::Char('g')), &work, now());
            let text = help_popup_rows(&render(&mut app, width, height).0).join("\n");
            assert!(text.contains("1-7  jump"), "{width}x{height}: g: {text}");
            assert_eq!(app.on_key(key(KeyCode::Esc), &work, now()), Action::Redraw);
            assert!(!app.help, "{width}x{height}: esc did not close the help");
        }
    }

    #[test]
    fn help_rows_is_the_height_the_line_wraps_to() {
        // Twenty columns of text in ten: the words break at three rows,
        // though the column count says two. The estimate is the height, not
        // a count.
        let line = Line::from(Span::raw("aaaaaa bbbbbb cccccc"));
        assert_eq!(
            Paragraph::new(line.clone())
                .wrap(Wrap { trim: true })
                .line_count(10),
            3
        );
        assert_eq!(help_rows(&line, 10), 3);
    }

    /// The help popup as drawn, from its top border to its bottom one, in the
    /// columns between its corners.
    fn help_popup_rows(rows: &[String]) -> Vec<String> {
        let top = rows
            .iter()
            .position(|row| row.contains("╭─ keys "))
            .expect("the help popup");
        let at = rows[top].find("╭─ keys ").expect("its title");
        let left = rows[top][..at].chars().count();
        let width = rows[top]
            .chars()
            .skip(left)
            .position(|c| c == '╮')
            .expect("its other corner")
            + 1;
        let bottom = (top..rows.len())
            .find(|row| rows[*row].chars().nth(left) == Some('╰'))
            .expect("its bottom corner");
        rows[top..=bottom]
            .iter()
            .map(|row| row.chars().skip(left).take(width).collect())
            .collect()
    }

    #[test]
    fn the_cursor_is_never_on_a_row_the_pane_does_not_show() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let selection = paint_of(theme.text.selected_bg);
        for tab in row_tabs() {
            let ids = rows_of(&work, tab, now(), Order::default(), "", &Folds::default())
                .expect("a row tab");
            let mut app = window(&theme, tab, false);
            render(&mut app, 100, 10);
            for _ in 0..ids.len() + 3 {
                app.on_key(key(KeyCode::Down), &work, now());
                let (rows, paint) = render(&mut app, 100, 10);
                let cursor = app.selection.clone().expect("a cursor");
                let index = ids
                    .iter()
                    .position(|id| *id == cursor)
                    .expect("the cursor's row");
                assert!(
                    index >= app.view.first() && index < app.view.first() + app.view.page(),
                    "{tab:?}: {cursor} is at {index}, the window is {}..{}",
                    app.view.first(),
                    app.view.first() + app.view.page()
                );
                assert!(
                    painted_selection(&rows, &paint, &cursor, selection),
                    "{tab:?}: {cursor} is not painted on the screen: {rows:?}"
                );
            }
        }
    }

    /// Whether the row an id names is painted with the selection.
    fn painted_selection(
        rows: &[String],
        paint: &[Vec<Paint>],
        id: &str,
        selection: Paint,
    ) -> bool {
        // A header is drawn by its label, not by the marker of its row id.
        let id = fold::header_label(id).unwrap_or(id);
        rows.iter().enumerate().any(|(y, row)| {
            row.match_indices(id).any(|(byte, _)| {
                let x = row[..byte].chars().count();
                paint
                    .get(y)
                    .and_then(|cells| cells.get(x))
                    .is_some_and(|cell| cell.bg == selection.bg)
            })
        })
    }

    #[test]
    fn a_page_key_moves_by_the_rows_the_pane_shows() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        for tab in list_tabs() {
            let ids = rows_of(&work, tab, now(), Order::default(), "", &Folds::default())
                .expect("a list tab");
            let mut app = window(&theme, tab, false);
            render(&mut app, 100, 20);
            let page = app.view.page();
            assert!(page > 1, "{tab:?}: the pane shows {page} rows");
            // One page down moves the cursor by exactly the rows on
            // display.
            app.on_key(key(KeyCode::PageDown), &work, now());
            assert_eq!(
                app.selection.as_deref(),
                Some(ids[page.min(ids.len() - 1)].as_str()),
                "{tab:?}: pgdn did not move a page"
            );
            // Further pages clamp at the last row.
            for _ in 0..ids.len() {
                app.on_key(key(KeyCode::PageDown), &work, now());
            }
            assert_eq!(
                app.selection.as_deref(),
                ids.last().map(String::as_str),
                "{tab:?}: pgdn ran past the last row"
            );
            // A page up moves back by the same distance, and clamps at the
            // first row.
            app.on_key(key(KeyCode::PageUp), &work, now());
            assert_eq!(
                app.selection.as_deref(),
                ids.get((ids.len() - 1).saturating_sub(page))
                    .map(String::as_str),
                "{tab:?}: pgup did not move a page back"
            );
            for _ in 0..ids.len() {
                app.on_key(key(KeyCode::PageUp), &work, now());
            }
            assert_eq!(
                app.selection.as_deref(),
                Some(ids[0].as_str()),
                "{tab:?}: pgup ran past the first row"
            );
        }
    }

    #[test]
    fn a_page_key_measured_before_the_first_draw_still_moves_a_row() {
        // The page is what the last draw held; a key pressed before any
        // draw moves one row rather than nothing.
        let work = mock_work();
        let ids = rows_of(
            &work,
            Tab::NeedsYou,
            now(),
            Order::default(),
            "",
            &Folds::default(),
        )
        .expect("a row tab");
        let mut app = window(&Theme::preset(Preset::Dark), Tab::NeedsYou, false);
        app.on_key(key(KeyCode::PageDown), &work, now());
        assert_eq!(
            app.selection.as_deref(),
            Some(ids[1].as_str()),
            "pgdn before a draw did not move"
        );
    }

    #[test]
    fn the_footer_and_the_help_name_the_movement_keys_that_work() {
        let theme = Theme::preset(Preset::Dark);
        for tab in list_tabs() {
            let mut app = window(&theme, tab, false);
            let rows = render(&mut app, 100, 20).0;
            let footer = rows.last().expect("a footer row").trim_end().to_string();
            for key in ["↑↓", "j/k", "pgup/pgdn", "g/G", "1-7"] {
                assert!(
                    !footer.contains(key),
                    "{tab:?}: {key} is in the footer: {footer}"
                );
            }
            // The help overlay names the movement keys. Tasks lists more lines
            // than a 20-row popup holds, so this reads a 24-row window.
            app.help = true;
            let help = render(&mut app, 100, 24).0.join("\n");
            for key in ["↑↓", "j/k", "pgup/pgdn", "g/G"] {
                assert!(help.contains(key), "{tab:?}: help omits {key}: {help}");
            }
        }
        // The Overview is a summary, not a list: no movement key does
        // anything there, and neither the footer nor the help names one.
        for tab in [Tab::Overview] {
            let rows = render(&mut window(&theme, tab, false), 100, 20).0;
            let footer = rows.last().expect("a footer row").trim_end().to_string();
            for key in ["↑↓", "j/k", "pgup/pgdn", "g/G"] {
                assert!(
                    !footer.contains(key),
                    "{tab:?}: {key} does nothing here: {footer}"
                );
            }
            let help = render(&mut window(&theme, tab, true), 100, 20).0.join("\n");
            for key in ["↑↓", "j/k", "pgup/pgdn", "g/G"] {
                assert!(
                    !help.contains(key),
                    "{tab:?}: help names {key}, which does nothing here: {help}"
                );
            }
        }
    }

    #[test]
    fn the_help_names_enter_open_on_every_row_tab_that_opens() {
        // The footer names `enter open` on these tabs, so the help must name
        // it too: a key the footer shows and the help omits is a gap.
        let theme = Theme::preset(Preset::Dark);
        for tab in list_tabs().into_iter().filter(Tab::opens) {
            let help = render(&mut window(&theme, tab, true), 100, 20).0.join("\n");
            let line = help
                .lines()
                .find(|line| line.contains("open"))
                .unwrap_or_default();
            assert!(
                line.contains("enter"),
                "{tab:?}: help omits enter open: {help}"
            );
        }
        for tab in [Tab::Overview, Tab::Settings] {
            let help = render(&mut window(&theme, tab, true), 100, 20).0.join("\n");
            assert!(!help.contains("open"), "{tab:?}: help names open: {help}");
        }
    }

    #[test]
    fn the_footer_carries_the_hidden_count_when_the_pane_cannot_announce() {
        // A one-line content pane draws the cursor's row alone. The content
        // pane says nothing about what it hides; the footer carries the count
        // beside the keys, so the same fact is never painted twice.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        for (tab, width, height) in [
            (Tab::Backlog, 100u16, 6u16),
            (Tab::NeedsYou, 31, 6),
            (Tab::Path, 80, 6),
            (Tab::Settings, 38, 6),
        ] {
            let mut app = window(&theme, tab, false);
            let rows = render(&mut app, width, height).0;
            let footer = rows.last().expect("a footer row").trim_end().to_string();
            let ids = app.ids(&work, now()).expect("a row tab");
            let hidden = ids.len() - app.view.page();
            assert!(hidden > 0, "{tab:?}: nothing is hidden");
            assert!(
                footer.contains(&format!("{hidden} hidden")),
                "{tab:?}: the footer does not carry {hidden} hidden: {footer}"
            );
            let content = rows[2..rows.len() - 1].join("\n");
            assert!(
                !content.contains("hidden") && !content.contains("not shown"),
                "{tab:?}: the content pane announces too: {content}"
            );
        }
        // Where the content pane does announce, the footer says nothing.
        for tab in [Tab::Backlog, Tab::NeedsYou, Tab::Path, Tab::Settings] {
            let mut app = window(&theme, tab, false);
            let rows = render(&mut app, 100, 12).0;
            let footer = rows.last().expect("a footer row").trim_end().to_string();
            let content = rows[2..rows.len() - 1].join("\n");
            assert!(
                content.contains("hidden") || content.contains("not shown"),
                "{tab:?}: the content pane says nothing: {content}"
            );
            assert!(
                !footer.contains("hidden"),
                "{tab:?}: the footer paints it twice: {footer}"
            );
        }
    }

    #[test]
    fn a_narrow_footer_counts_the_keys_it_drops() {
        // The Tasks footer has six chips: enter, o/O, /, f, ? and q. A narrow
        // footer shows fewer, and says how many it left out, never silently.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let app = window(&theme, Tab::Tasks, false);
        let text = |width: u16, rows: u16| -> String {
            app.footer(width, rows, &work, now(), Unsaid::default())
                .iter()
                .map(|line| {
                    line.spans
                        .iter()
                        .map(|span| span.content.as_ref())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join(" | ")
        };
        let chips = [
            "enter open",
            "o/O sort",
            "/ filter",
            "f show closed",
            "? help",
            "q quit",
        ];
        assert!(!text(66, 1).contains("keys"), "{}", text(66, 1));
        for (width, dropped) in [(60u16, 1usize), (44, 3), (30, 4), (20, 5)] {
            let line = text(width, 1);
            let shown = chips.iter().filter(|chip| line.contains(*chip)).count();
            assert_eq!(6 - shown, dropped, "{width} columns: {line}");
            assert!(
                line.contains(&format!("+{dropped} keys")),
                "{width} columns: the footer does not count {dropped} keys: {line}"
            );
        }
        // Two rows: the closing keys keep their own row, and the count rides
        // the context's.
        assert_eq!(
            text(24, 2),
            "enter open · +3 keys | ? help · q quit",
            "two rows, 24 columns"
        );
    }

    #[test]
    fn the_row_tab_footer_gives_up_open_before_the_closing_keys() {
        // A row tab's footer is `enter open`, then `? help · q quit`: a footer
        // too narrow for both gives up open, and the closing keys stay.
        let work = mock_work();
        let app = window(&Theme::preset(Preset::Dark), Tab::Path, false);
        let text = |width: u16| {
            app.footer(width, 1, &work, now(), Unsaid::default())
                .iter()
                .flat_map(|line| line.spans.iter())
                .map(|span| span.content.as_ref())
                .collect::<String>()
        };
        let whole = text(28);
        assert_eq!(whole.trim(), "enter open · ? help · q quit");
        let narrow = text(27);
        assert!(!narrow.contains("open"), "{narrow}");
        assert!(
            narrow.contains("? help") && narrow.contains("q quit"),
            "{narrow}"
        );
    }

    #[test]
    fn a_scrolled_short_pane_announces_what_it_hides() {
        // The window moves the rows; what is above it and below it is
        // counted in the tab's own announcement. The counts are pinned: a
        // count off by one is a count that lies.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        for tab in row_tabs() {
            let mut app = window(&theme, tab, false);
            render(&mut app, 100, 13);
            app.on_key(key(KeyCode::Char('G')), &work, now());
            let (rows, _) = render(&mut app, 100, 13);
            let text = rows.join("\n");
            // Each line of the announcement is checked on its own: a long one
            // wraps onto the next row of the pane.
            let expected = match tab {
                Tab::NeedsYou => vec![
                    "not shown: approve (2 hidden), review (4 hidden), escalated (0 hidden)"
                        .to_string(),
                ],
                Tab::Path => vec![
                    "not shown: EXECUTION (1 hidden), AWAITING APPROVAL (3 hidden), WAITING (1 hidden)"
                        .to_string(),
                    "BLOCKED (2 hidden), RUNNING (6 hidden), REVIEW (4 hidden), ESCALATED (1 hidden)"
                        .to_string(),
                ],
                Tab::Backlog => {
                    // The window's own announcement, group by group: the rows
                    // of a group the window does not draw. The folded headers
                    // count their rows, so they are not named when on screen.
                    let groups = backlog::groups_for(&work, BacklogOrder::default(), "");
                    groups
                        .iter()
                        .filter(|group| !group.closed)
                        .map(|group| {
                            let hidden = group
                                .rows
                                .iter()
                                .filter(|row| {
                                    !text.lines().any(|line| line.contains(row.id.as_str()))
                                })
                                .count();
                            format!("{} ({hidden} hidden)", group.kind.label())
                        })
                        .collect()
                }
                Tab::Tasks => {
                    // The window's own announcement, group by group: the rows
                    // of a group the window does not draw, read from the
                    // screen. The folded groups are not named: their headers
                    // count their rows.
                    tasks::groups(&work, Order::default(), "", now())
                        .iter()
                        .filter(|group| !group.closed)
                        .map(|group| {
                            let hidden = group
                                .rows
                                .iter()
                                .filter(|row| {
                                    !text.lines().any(|line| line.contains(row.id.as_str()))
                                })
                                .count();
                            format!("{} ({hidden} hidden)", group.value.to_uppercase())
                        })
                        .collect()
                }
                _ => unreachable!("a tab without rows"),
            };
            for line in &expected {
                assert!(
                    text.contains(line),
                    "{tab:?}: the scrolled count is not {line:?}: {text}"
                );
            }
            if tab == Tab::Tasks {
                // The folded groups are counted by their headers, and by
                // nothing else: the same fact is never painted twice.
                assert!(
                    !text.contains("DONE ("),
                    "the announcement names DONE: {text}"
                );
                assert!(
                    !text.contains("CANCELLED ("),
                    "the announcement names CANCELLED: {text}"
                );
            }
            if tab == Tab::Backlog {
                assert!(
                    !text.contains("PROMOTED ("),
                    "the announcement names PROMOTED: {text}"
                );
                assert!(
                    !text.contains("DISMISSED ("),
                    "the announcement names DISMISSED: {text}"
                );
            }
        }
    }

    #[test]
    fn the_cursor_is_painted_on_a_short_pane_in_both_directions() {
        // A short pane is where a window hides the cursor: the rows above and
        // below give way to the count. Walking down and up again, the row the
        // cursor lands on is always on the screen, with the highlight on it.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let selection = paint_of(theme.text.selected_bg);
        for tab in row_tabs() {
            let ids = rows_of(&work, tab, now(), Order::default(), "", &Folds::default())
                .expect("a row tab");
            for height in [8u16, 9, 11] {
                let mut app = window(&theme, tab, false);
                render(&mut app, 100, height);
                for code in [KeyCode::Down, KeyCode::Up] {
                    for _ in 0..ids.len() + 2 {
                        app.on_key(key(code), &work, now());
                        let (rows, paint) = render(&mut app, 100, height);
                        let cursor = app.selection.clone().expect("a cursor");
                        let index = ids
                            .iter()
                            .position(|id| *id == cursor)
                            .expect("the cursor's row");
                        assert!(
                            index >= app.view.first() && index < app.view.first() + app.view.page(),
                            "{tab:?} {height}: {cursor} is at {index}, the window is {}..{}",
                            app.view.first(),
                            app.view.first() + app.view.page()
                        );
                        assert!(
                            painted_selection(&rows, &paint, &cursor, selection),
                            "{tab:?} {height}: {cursor} is not painted on the screen: {rows:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_tab_switch_returns_the_viewport_to_the_top() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Path, false);
        render(&mut app, 100, 10);
        app.on_key(key(KeyCode::Char('G')), &work, now());
        render(&mut app, 100, 10);
        assert!(app.view.first() > 0, "the path did not scroll");
        app.on_key(key(KeyCode::Char('1')), &work, now());
        assert_eq!(app.view, View::default(), "the window outlived its tab");
    }

    #[test]
    fn the_cursor_starts_on_the_row_enter_opens_and_the_paint_says_so() {
        // The first row of a tab is what enter opens before any key: the
        // highlight is on it, so the cursor and the key agree.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let selection = paint_of(theme.text.selected_bg);
        for tab in row_tabs() {
            let mut app = window(&theme, tab, false);
            let (rows, paint) = render(&mut app, 100, 40);
            let ids = rows_of(&work, tab, now(), Order::default(), "", &Folds::default())
                .expect("a row tab");
            let first = ids.first().expect("a row");
            let (y, x) = cell_of(&rows, first)
                .unwrap_or_else(|| panic!("{tab:?}: {first} is not on screen"));
            assert_eq!(
                paint[y][x].bg, selection.bg,
                "{tab:?}: the first row is not painted with the selection"
            );
            // The bar runs to the edge of the content pane.
            assert_eq!(
                paint[y][98], selection,
                "{tab:?}: the selection bar stops short of the pane's edge"
            );
            app.on_key(key(KeyCode::Enter), &work, now());
            assert_eq!(
                app.detail.as_ref().expect("the pane opens").id,
                *first,
                "{tab:?}: enter opened another row than the painted one"
            );
        }
    }

    #[test]
    fn the_cursor_follows_the_keys_and_lands_where_enter_will_open() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let selection = paint_of(theme.text.selected_bg);
        for tab in row_tabs() {
            let ids = rows_of(&work, tab, now(), Order::default(), "", &Folds::default())
                .expect("a row tab");
            assert!(ids.len() >= 3, "{tab:?}: not enough rows to move through");
            let mut app = window(&theme, tab, false);
            // Down moves the paint to the second row.
            app.on_key(key(KeyCode::Down), &work, now());
            assert_eq!(app.selection.as_deref(), Some(ids[1].as_str()), "{tab:?}");
            let (rows, paint) = render(&mut app, 100, 40);
            let (y, x) = cell_of(&rows, &ids[1]).expect("the second row");
            assert_eq!(
                paint[y][x].bg, selection.bg,
                "{tab:?}: the paint did not follow the key"
            );
            // The row the paint is on is the row enter opens.
            app.on_key(key(KeyCode::Enter), &work, now());
            assert_eq!(
                app.detail.as_ref().expect("the pane opens").id,
                ids[1],
                "{tab:?}: enter opened another row than the painted one"
            );
            app.on_key(key(KeyCode::Esc), &work, now());
            // Up returns the paint and the cursor to the first row.
            app.on_key(key(KeyCode::Up), &work, now());
            assert_eq!(app.selection.as_deref(), Some(ids[0].as_str()), "{tab:?}");
            let (rows, paint) = render(&mut app, 100, 40);
            let (y, x) = cell_of(&rows, &ids[0]).expect("the first row");
            assert_eq!(paint[y][x].bg, selection.bg, "{tab:?}: up did not repaint");
            // `j` and `k` are the same movement as down and up.
            app.on_key(key(KeyCode::Char('j')), &work, now());
            assert_eq!(app.selection.as_deref(), Some(ids[1].as_str()), "{tab:?}");
            app.on_key(key(KeyCode::Char('k')), &work, now());
            assert_eq!(app.selection.as_deref(), Some(ids[0].as_str()), "{tab:?}");
            // The cursor stops at the ends rather than running off them.
            app.on_key(key(KeyCode::Up), &work, now());
            assert_eq!(app.selection.as_deref(), Some(ids[0].as_str()), "{tab:?}");
            for _ in 0..ids.len() + 2 {
                app.on_key(key(KeyCode::Down), &work, now());
            }
            assert_eq!(
                app.selection.as_deref(),
                ids.last().map(String::as_str),
                "{tab:?}"
            );
        }
    }

    #[test]
    fn esc_returns_the_cursor_and_its_paint_to_the_row_it_came_from() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let selection = paint_of(theme.text.selected_bg);
        for tab in row_tabs() {
            let ids = rows_of(&work, tab, now(), Order::default(), "", &Folds::default())
                .expect("a row tab");
            let target = &ids[2];
            let mut app = window(&theme, tab, false);
            app.on_key(key(KeyCode::Down), &work, now());
            app.on_key(key(KeyCode::Down), &work, now());
            app.on_key(key(KeyCode::Enter), &work, now());
            assert_eq!(
                app.detail.as_ref().expect("the pane opens").id,
                *target,
                "{tab:?}"
            );
            app.on_key(key(KeyCode::Esc), &work, now());
            assert_eq!(
                app.selection.as_deref(),
                Some(target.as_str()),
                "{tab:?}: esc lost the selection"
            );
            let (rows, paint) = render(&mut app, 100, 40);
            let (y, x) = cell_of(&rows, target).expect("the returned row");
            assert_eq!(
                paint[y][x].bg, selection.bg,
                "{tab:?}: esc lost the paint it came from"
            );
            let other = &ids[1];
            let (y, x) = cell_of(&rows, other).expect("another row");
            assert_ne!(
                paint[y][x].bg, selection.bg,
                "{tab:?}: the paint did not move back"
            );
        }
    }

    /// The tabs the detail pane opens from, and the tabs it does not.
    fn reachability() -> Vec<(Tab, bool)> {
        vec![
            (Tab::Overview, false),
            (Tab::NeedsYou, true),
            (Tab::Path, true),
            (Tab::Tasks, true),
            (Tab::Backlog, true),
            (Tab::Settings, false),
        ]
    }

    #[test]
    fn enter_opens_the_row_and_esc_returns_to_it() {
        // Enter on a row opens the task as a full-screen overlay; esc
        // returns to the tab and the selection it came from; enter again
        // reopens.
        let work = mock_work();
        for (tab, opens) in reachability() {
            let mut app = app();
            app.tab = tab;
            if !opens {
                app.on_key(key(KeyCode::Enter), &work, now());
                assert!(
                    app.detail.is_none(),
                    "{tab:?}: the pane opened where it does not"
                );
                continue;
            }
            app.on_key(key(KeyCode::Enter), &work, now());
            let detail = app
                .detail
                .as_ref()
                .unwrap_or_else(|| panic!("{tab:?}: the pane did not open"));
            assert_eq!(detail.tab, tab, "{tab:?}");
            let id = detail.id.clone();
            app.on_key(key(KeyCode::Esc), &work, now());
            assert!(app.detail.is_none(), "{tab:?}: the pane did not close");
            assert_eq!(app.tab, tab, "{tab:?}: esc did not return to the tab");
            assert_eq!(
                app.selection.as_deref(),
                Some(id.as_str()),
                "{tab:?}: esc did not return to the selection"
            );
            app.on_key(key(KeyCode::Enter), &work, now());
            assert_eq!(
                app.detail.as_ref().expect("reopened").id,
                id,
                "{tab:?}: enter did not reopen the record"
            );
        }
    }

    #[test]
    fn the_selection_it_came_from_is_returned_to() {
        let work = mock_work();
        let mut app = app();
        app.tab = Tab::Backlog;
        let ids = rows_of(
            &work,
            Tab::Backlog,
            now(),
            Order::default(),
            "",
            &Folds::default(),
        )
        .expect("rows");
        assert!(ids.len() >= 2, "{ids:?}");
        app.selection = Some(ids[1].clone());
        app.on_key(key(KeyCode::Enter), &work, now());
        assert_eq!(
            app.detail.as_ref().expect("opened").id,
            ids[1],
            "enter opened another row than the one selected"
        );
        app.on_key(key(KeyCode::Esc), &work, now());
        assert_eq!(
            app.selection.as_deref(),
            Some(ids[1].as_str()),
            "esc did not return to the selection it came from"
        );
    }

    #[test]
    fn the_sort_keys_answer_on_the_tasks_and_backlog_tabs_alone() {
        // o cycles the key and O reverses it on the Tasks and Backlog tabs;
        // the other tabs do not sort by them.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Tasks, false);
        app.on_key(key(KeyCode::Char('o')), &work, now());
        assert_eq!(app.order, Order::default().cycled());
        app.on_key(key(KeyCode::Char('O')), &work, now());
        assert_eq!(app.order, Order::default().cycled().reversed());
        let mut backlog = window(&theme, Tab::Backlog, false);
        backlog.on_key(key(KeyCode::Char('o')), &work, now());
        assert_eq!(backlog.backlog_order.key, backlog::Key::Id);
        backlog.on_key(key(KeyCode::Char('O')), &work, now());
        assert_eq!(
            backlog.backlog_order,
            BacklogOrder {
                key: backlog::Key::Id,
                reverse: true,
            }
        );
        for tab in [Tab::Overview, Tab::NeedsYou, Tab::Path, Tab::Batches] {
            let mut other = window(&theme, tab, false);
            other.on_key(key(KeyCode::Char('o')), &work, now());
            other.on_key(key(KeyCode::Char('O')), &work, now());
            assert_eq!(other.order, Order::default(), "{tab:?} sorted by o");
            assert_eq!(
                other.backlog_order,
                BacklogOrder::default(),
                "{tab:?} sorted by o"
            );
        }
    }

    #[test]
    fn the_cursor_stays_on_its_task_when_the_order_changes() {
        // The window follows the task: the cursor, and the row enter opens,
        // are the same task in whatever order the rows are in.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Tasks, false);
        app.selection = Some("TSK13".to_string());
        app.on_key(key(KeyCode::Char('o')), &work, now());
        assert_eq!(app.selection.as_deref(), Some("TSK13"));
        app.on_key(key(KeyCode::Enter), &work, now());
        assert_eq!(
            app.detail.as_ref().map(|detail| detail.id.as_str()),
            Some("TSK13")
        );
    }

    #[test]
    fn the_tasks_and_backlog_footers_name_the_sort_keys_and_no_other_tab_does() {
        let theme = Theme::preset(Preset::Dark);
        // The footer gives the sort chip up before the page keys at 100
        // columns, as it gives up any optional key; the help names it there.
        let footer = render(&mut window(&theme, Tab::Tasks, false), 120, 20)
            .0
            .join("\n");
        assert!(footer.contains("o/O"), "{footer}");
        assert!(footer.contains("sort"), "{footer}");
        let help = render(&mut window(&theme, Tab::Tasks, true), 100, 20)
            .0
            .join("\n");
        assert!(help.contains("o O"), "{help}");
        let backlog = Tab::Backlog;
        let footer = render(&mut window(&theme, backlog, false), 120, 20)
            .0
            .join("\n");
        assert!(footer.contains("o/O"), "{backlog:?}: {footer}");
        let help = render(&mut window(&theme, backlog, true), 100, 20)
            .0
            .join("\n");
        assert!(help.contains("o O"), "{backlog:?}: {help}");
        for tab in [Tab::Path, Tab::NeedsYou, Tab::Settings] {
            let text = render(&mut window(&theme, tab, false), 100, 20)
                .0
                .join("\n");
            assert!(!text.contains("o/O"), "{tab:?} names a sort key: {text}");
            let help = render(&mut window(&theme, tab, true), 100, 20).0.join("\n");
            assert!(
                !help.contains("o O"),
                "{tab:?} help names a sort key: {help}"
            );
        }
    }

    #[test]
    fn the_fold_key_shows_and_folds_closed_work_on_the_tasks_tab() {
        // `f` is the fold's key on the Tasks tab. Sorted by status it opens
        // DONE and CANCELLED, and folds them again; under another key it
        // shows the closed rows the pane counts, and hides them again.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Tasks, false);
        // A window tall enough for the whole tab: every header is on screen.
        let folded = render(&mut app, 100, 44).0.join("\n");
        assert!(
            folded.contains("▸ DONE  6") && folded.contains("▸ CANCELLED  1"),
            "{folded}"
        );
        app.on_key(key(KeyCode::Char('f')), &work, now());
        assert!(
            app.folds.of(Tab::Tasks).is_open(),
            "f did not open the fold"
        );
        let opened = render(&mut app, 100, 50).0.join("\n");
        assert!(
            opened.contains("▾ DONE  6") && opened.contains("▾ CANCELLED  1"),
            "{opened}"
        );
        assert!(
            opened.contains("TSK22") && opened.contains("TSK02"),
            "{opened}"
        );
        app.on_key(key(KeyCode::Char('f')), &work, now());
        let folded = render(&mut app, 100, 44).0.join("\n");
        assert!(folded.contains("▸ DONE  6"), "{folded}");
        assert!(!folded.contains("TSK22"), "{folded}");
        // A flat sort: the closed rows are hidden and counted, and the key
        // shows them.
        app.on_key(key(KeyCode::Char('o')), &work, now());
        assert_eq!(app.order.key, crate::tasks::Key::Priority);
        let flat = render(&mut app, 100, 20).0.join("\n");
        assert!(flat.contains("7 closed hidden"), "{flat}");
        assert!(!flat.contains("TSK22"), "{flat}");
        app.on_key(key(KeyCode::Char('f')), &work, now());
        let shown = render(&mut app, 100, 50).0.join("\n");
        assert!(!shown.contains("closed hidden"), "{shown}");
        assert!(
            shown.contains("TSK22") && shown.contains("TSK02"),
            "{shown}"
        );
        // The key answers on no other tab.
        for tab in [Tab::Overview, Tab::NeedsYou, Tab::Path, Tab::Settings] {
            let mut other = window(&theme, tab, false);
            other.on_key(key(KeyCode::Char('f')), &work, now());
            assert!(
                !other.folds.of(tab).is_open(),
                "{tab:?} answered the fold key"
            );
        }
    }

    #[test]
    fn enter_on_a_folded_header_opens_the_tasks_group_and_folds_it_again() {
        // The header of a group the fold can fold is a row of the cursor:
        // enter opens the group and opens no record, and on the open header it
        // folds the group again.
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Tasks, false);
        let done = fold::header_id("DONE");
        let ids = app.ids(&work, now()).expect("rows");
        let at = ids
            .iter()
            .position(|id| *id == done)
            .expect("the DONE header is a row of the cursor");
        app.selection = Some(ids[at - 1].clone());
        app.on_key(key(KeyCode::Down), &work, now());
        assert_eq!(app.selection.as_deref(), Some(done.as_str()));
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(app.detail.is_none(), "enter opened a record on a header");
        assert!(
            app.folds.of(Tab::Tasks).is_open(),
            "enter did not open the group"
        );
        let opened = render(&mut app, 100, 40).0.join("\n");
        assert!(
            opened.contains("▾ DONE  6") && opened.contains("TSK22"),
            "{opened}"
        );
        assert_eq!(
            app.selection.as_deref(),
            Some(done.as_str()),
            "the cursor left the header"
        );
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(
            !app.folds.of(Tab::Tasks).is_open(),
            "enter did not fold the group"
        );
        let folded = render(&mut app, 100, 40).0.join("\n");
        assert!(
            folded.contains("▸ DONE  6") && !folded.contains("TSK22"),
            "{folded}"
        );
        // A task row opens its record, as it always did.
        app.selection = Some("TSK13".to_string());
        app.on_key(key(KeyCode::Enter), &work, now());
        assert_eq!(
            app.detail.as_ref().map(|detail| detail.id.as_str()),
            Some("TSK13")
        );
    }

    #[test]
    fn enter_on_a_task_whose_id_reads_done_opens_the_task_not_the_fold() {
        // A record's id is its own: a task whose id is DONE sits beside the
        // DONE header as its own row, and enter on it opens the task rather
        // than toggling the fold.
        let mut work = mock_work();
        let mut named = coding_crew_core::Task::new("DONE", "a task named like a header");
        named.status = coding_crew_core::Status::Done;
        work.tasks.push(named);
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Tasks, false);
        app.on_key(key(KeyCode::Char('f')), &work, now());
        assert!(
            app.folds.of(Tab::Tasks).is_open(),
            "f did not open the fold"
        );
        let done = fold::header_id("DONE");
        let ids = app.ids(&work, now()).expect("rows");
        let header_at = ids
            .iter()
            .position(|id| *id == done)
            .expect("the DONE header row");
        let row_at = ids
            .iter()
            .position(|id| id == "DONE")
            .expect("the DONE task row");
        assert_ne!(header_at, row_at);
        assert_eq!(
            row_at,
            header_at + 1,
            "the task follows the header: {ids:?}"
        );
        // The cursor moves from the header onto the task's own row.
        app.selection = Some(done.clone());
        app.on_key(key(KeyCode::Down), &work, now());
        assert_eq!(app.selection.as_deref(), Some("DONE"));
        app.on_key(key(KeyCode::Enter), &work, now());
        assert_eq!(
            app.detail.as_ref().map(|detail| detail.id.as_str()),
            Some("DONE"),
            "enter on the task did not open its record"
        );
        assert!(
            app.folds.of(Tab::Tasks).is_open(),
            "enter on the task toggled the fold"
        );
        app.on_key(key(KeyCode::Esc), &work, now());
        // The header still folds the group and opens nothing.
        app.selection = Some(done.clone());
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(app.detail.is_none(), "enter on the header opened a record");
        assert!(
            !app.folds.of(Tab::Tasks).is_open(),
            "enter on the header did not fold the group"
        );
    }

    #[test]
    fn enter_on_a_batch_whose_id_reads_closed_does_not_fold_the_group() {
        // A batch whose id is CLOSED is its own row beside the CLOSED header:
        // enter on the batch row opens and folds nothing, while the header
        // still folds the group.
        let mut work = closed_batch_work();
        let batch = work
            .batches
            .iter_mut()
            .find(|batch| batch.id == "BAT03")
            .expect("the closed batch");
        batch.id = "CLOSED".to_string();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Batches, false);
        app.on_key(key(KeyCode::Char('f')), &work, now());
        assert!(
            app.folds.of(Tab::Batches).is_open(),
            "f did not open the fold"
        );
        let closed = fold::header_id("CLOSED");
        let ids = app.ids(&work, now()).expect("rows");
        let header_at = ids
            .iter()
            .position(|id| *id == closed)
            .expect("the CLOSED header row");
        assert_eq!(ids[header_at + 1], "CLOSED");
        app.selection = Some("CLOSED".to_string());
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(app.detail.is_none(), "enter on a batch row opened a record");
        assert!(
            app.folds.of(Tab::Batches).is_open(),
            "enter on the batch row folded the group"
        );
        app.selection = Some(closed.clone());
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(
            !app.folds.of(Tab::Batches).is_open(),
            "enter on the header did not fold the group"
        );
    }

    #[test]
    fn the_footer_and_help_name_the_fold_key_only_where_there_is_closed_work() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let footer = |app: &mut App| {
            render(app, 120, 20)
                .0
                .last()
                .expect("a footer row")
                .trim_end()
                .to_string()
        };
        let mut app = window(&theme, Tab::Tasks, false);
        let folded = footer(&mut app);
        assert!(folded.contains("f show closed"), "{folded}");
        assert!(folded.contains("enter open"), "{folded}");
        app.on_key(key(KeyCode::Char('f')), &work, now());
        assert!(
            footer(&mut app).contains("f fold closed"),
            "{}",
            footer(&mut app)
        );
        app.on_key(key(KeyCode::Char('f')), &work, now());
        // On a header, enter opens or folds the group, and the footer says so.
        app.selection = Some(fold::header_id("DONE"));
        let on_header = footer(&mut app);
        assert!(on_header.contains("enter unfold"), "{on_header}");
        assert!(!on_header.contains("enter open"), "{on_header}");
        app.on_key(key(KeyCode::Enter), &work, now());
        let on_header = footer(&mut app);
        assert!(on_header.contains("enter fold"), "{on_header}");
        assert!(on_header.contains("f fold closed"), "{on_header}");
        // The help names the key.
        let help = render(&mut window(&theme, Tab::Tasks, true), 100, 30)
            .0
            .join("\n");
        assert!(help.contains("f  show or fold closed work"), "{help}");
        // A folder with no closed task: the key has nothing to show, and
        // neither the footer nor the help names it.
        let mut task = coding_crew_core::Task::new("TSK01", "the one task");
        task.status = coding_crew_core::Status::Approved;
        let open = Work {
            tasks: vec![task],
            ..Work::default()
        };
        for help_open in [false, true] {
            let mut app = window(&theme, Tab::Tasks, help_open);
            let text = render_work(&mut app, &open, 120, 30, now()).0.join("\n");
            assert!(!text.contains("closed"), "help={help_open}: {text}");
        }
        // No other tab names it.
        for tab in [Tab::Overview, Tab::NeedsYou, Tab::Path, Tab::Settings] {
            for help_open in [false, true] {
                let text = render(&mut window(&theme, tab, help_open), 120, 30)
                    .0
                    .join("\n");
                assert!(!text.contains("closed"), "{tab:?} help={help_open}: {text}");
            }
        }
    }

    #[test]
    fn the_fold_is_one_state_per_tab_and_lives_for_the_session() {
        // Opening the Tasks tab's fold leaves the Batches tab's folded, and
        // the other way round. A tab switch keeps both: the fold lives for
        // the session, and a new window starts folded.
        let work = closed_batch_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Tasks, false);
        app.on_key(key(KeyCode::Char('f')), &work, now());
        app.on_key(key(KeyCode::Char('6')), &work, now());
        assert_eq!(app.tab, Tab::Batches);
        let text = render_work(&mut app, &work, 100, 20, now()).0.join("\n");
        assert!(text.contains("▸ CLOSED  1"), "{text}");
        assert!(text.contains("f show closed"), "{text}");
        app.on_key(key(KeyCode::Char('f')), &work, now());
        let text = render_work(&mut app, &work, 100, 20, now()).0.join("\n");
        assert!(
            text.contains("▾ CLOSED  1") && text.contains("BAT03"),
            "{text}"
        );
        assert!(text.contains("f fold closed"), "{text}");
        app.on_key(key(KeyCode::Char('4')), &work, now());
        assert_eq!(app.tab, Tab::Tasks);
        let text = render_work(&mut app, &work, 100, 50, now()).0.join("\n");
        assert!(
            text.contains("▾ DONE  6"),
            "the Tasks fold did not live: {text}"
        );
        // A new window starts folded, on both tabs.
        let fresh = window(&theme, Tab::Batches, false);
        assert!(!fresh.folds.of(Tab::Batches).is_open());
        assert!(!fresh.folds.of(Tab::Tasks).is_open());
    }

    #[test]
    fn the_footer_carries_the_closed_count_when_the_pane_cannot_say_it() {
        // A pane with no content row cannot draw the row that counts the
        // closed rows: the footer carries the count, as it carries the count
        // of the rows the window does not show. Where the pane says it, the
        // footer does not; and a footer too narrow for both counts keeps the
        // hidden-rows count, which gives way last.
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Tasks, false);
        app.order = Order {
            key: crate::tasks::Key::Id,
            reverse: false,
        };
        let rows = render(&mut app, 100, 6).0;
        let footer = rows.last().expect("a footer row");
        assert!(footer.contains("25 hidden"), "{footer}");
        assert!(footer.contains("7 closed hidden"), "{footer}");
        let content = rows[2..rows.len() - 1].join("\n");
        assert!(!content.contains("closed hidden"), "{content}");
        let rows = render(&mut app, 100, 20).0;
        let footer = rows.last().expect("a footer row");
        assert!(!footer.contains("closed hidden"), "{footer}");
        assert!(rows.join("\n").contains("7 closed hidden"), "{rows:?}");
        let narrow = render(&mut app, 20, 6).0;
        let footer = narrow[narrow.len() - 2..].join(" ");
        assert!(footer.contains("25 hidden"), "{footer}");
        assert!(!footer.contains("closed"), "{footer}");
    }

    #[test]
    fn enter_opens_nothing_without_rows() {
        // A folder with nothing in it: the row tabs have no rows either,
        // and enter does nothing anywhere.
        let work = Work::load(Path::new("/nowhere/coding-crew/work"));
        for (tab, _) in reachability() {
            let mut app = app();
            app.tab = tab;
            app.on_key(key(KeyCode::Enter), &work, now());
            assert!(app.detail.is_none(), "{tab:?}: the pane opened");
        }
    }

    #[test]
    fn the_footer_offers_open_only_where_a_row_can_open() {
        // The footer never names a key that does nothing.
        for (tab, offers) in reachability() {
            let rows = render(
                &mut window(&Theme::preset(Preset::Dark), tab, false),
                100,
                20,
            )
            .0;
            let footer = rows.last().expect("a footer row").trim_end().to_string();
            assert_eq!(
                footer.contains("enter") && footer.contains("open"),
                offers,
                "{tab:?}: {footer}"
            );
        }
    }

    #[test]
    fn the_footer_says_close_while_the_pane_is_open() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Path, false);
        app.on_key(key(KeyCode::Enter), &work, now());
        let rows = render(&mut app, 100, 20).0;
        let footer = rows.last().expect("a footer row").trim_end().to_string();
        assert!(
            footer.contains("esc") && footer.contains("close"),
            "{footer}"
        );
        assert!(
            !(footer.contains("enter") && footer.contains("open")),
            "{footer}: enter has already opened"
        );
    }

    /// Type the text into the filter line, one key at a time.
    fn type_text(app: &mut App, work: &Work, text: &str) {
        for letter in text.chars() {
            app.on_key(key(KeyCode::Char(letter)), work, now());
        }
    }

    #[test]
    fn slash_opens_the_filter_on_the_tasks_and_backlog_tabs_alone() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut tasks = window(&theme, Tab::Tasks, false);
        tasks.on_key(key(KeyCode::Char('/')), &work, now());
        assert!(tasks.typing, "/ did not open the filter on Tasks");
        let mut backlog = window(&theme, Tab::Backlog, false);
        backlog.on_key(key(KeyCode::Char('/')), &work, now());
        assert!(backlog.typing, "/ did not open the filter on Backlog");
        for tab in [
            Tab::Overview,
            Tab::NeedsYou,
            Tab::Path,
            Tab::Batches,
            Tab::Settings,
        ] {
            let mut other = window(&theme, tab, false);
            other.on_key(key(KeyCode::Char('/')), &work, now());
            assert!(!other.typing, "/ opened a filter on {tab:?}");
        }
    }

    #[test]
    fn typing_narrows_the_rows_live_and_the_cursor_stays_on_a_visible_row() {
        let work = mock_work();
        let total = rows_of(
            &work,
            Tab::Tasks,
            now(),
            Order::default(),
            "",
            &Folds::default(),
        )
        .expect("rows");
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        app.on_key(key(KeyCode::Char('/')), &work, now());
        type_text(&mut app, &work, "TSK13");
        assert_eq!(app.filter, "TSK13");
        let shown = rows_of(
            &work,
            Tab::Tasks,
            now(),
            Order::default(),
            &app.filter,
            &Folds::default(),
        )
        .expect("rows");
        assert_eq!(shown, ["TSK13"], "{shown:?} of {} rows", total.len());
        assert_eq!(app.cursor(&work, now()).as_deref(), Some("TSK13"));
        // A selection the narrowing hides is not the cursor: the cursor falls
        // to the first visible row.
        app.selection = Some(total[0].clone());
        assert_eq!(app.cursor(&work, now()).as_deref(), Some("TSK13"));
        // Nothing matches: no row, and no cursor.
        type_text(&mut app, &work, "zzzz");
        assert_eq!(app.cursor(&work, now()), None);
    }

    #[test]
    fn while_typing_the_other_keys_of_the_window_do_not_fire() {
        let work = mock_work();
        let theme = Theme::preset(Preset::Dark);
        let mut app = window(&theme, Tab::Tasks, false);
        app.on_key(key(KeyCode::Char('/')), &work, now());
        let action = app.on_key(key(KeyCode::Char('q')), &work, now());
        assert_eq!(action, Action::Redraw, "q quit while typing");
        app.on_key(key(KeyCode::Char('2')), &work, now());
        assert_eq!(app.tab, Tab::Tasks, "a digit changed the tab");
        app.on_key(key(KeyCode::Char('o')), &work, now());
        assert_eq!(app.order, Order::default(), "o sorted while typing");
        app.on_key(key(KeyCode::Enter), &work, now());
        assert_eq!(app.filter, "q2o", "the keys were not typed");
        assert!(app.detail.is_none(), "enter opened a row inside the filter");
    }

    #[test]
    fn while_a_settings_value_is_typed_no_other_key_fires() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (_scratch, panel) = settings_panel("typing-keys");
        app.settings = panel;
        // An unsaved change for w and u to act on, and a reload for r.
        theme_changed(&mut app);
        app.apply_look();
        app.selection = Some("round_limit".to_string());
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(app.settings.editing(), "enter did not start the edit");
        for code in [
            KeyCode::Char('q'),
            KeyCode::Char('w'),
            KeyCode::Char('u'),
            KeyCode::Char('r'),
            KeyCode::Char('2'),
            KeyCode::Char('h'),
            KeyCode::Left,
        ] {
            assert_eq!(
                app.on_key(key(code), &work, now()),
                Action::Redraw,
                "{code:?} quit the window"
            );
        }
        assert!(!app.settings.asking(), "q asked about quitting");
        assert!(app.settings.editing(), "a key closed the value");
        assert!(app.settings.unsaved(), "w saved or r reloaded the change");
        assert_eq!(app.theme.preset, Some(Preset::Nord), "u undid the change");
        assert_eq!(app.tab, Tab::Settings, "a digit or h changed the tab");
        let typed = app.settings.typing().expect("the value");
        assert!(typed.ends_with("qwur2h"), "{typed}");
    }

    #[test]
    fn enter_keeps_the_filter_and_returns_to_the_rows() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        app.on_key(key(KeyCode::Char('/')), &work, now());
        type_text(&mut app, &work, "TSK13");
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(!app.typing, "enter did not return to the rows");
        assert_eq!(app.filter, "TSK13", "enter cleared the filter");
        // The rows answer again: q quits.
        assert_eq!(
            app.on_key(key(KeyCode::Char('q')), &work, now()),
            Action::Quit
        );
    }

    #[test]
    fn esc_clears_the_line_while_typing_and_a_kept_filter_before_it_quits() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        app.on_key(key(KeyCode::Char('/')), &work, now());
        type_text(&mut app, &work, "x");
        app.on_key(key(KeyCode::Esc), &work, now());
        assert!(
            !app.typing && app.filter.is_empty(),
            "esc while typing kept the text"
        );
        // A kept filter: the first esc clears it and the window stays open.
        app.on_key(key(KeyCode::Char('/')), &work, now());
        type_text(&mut app, &work, "TSK13");
        app.on_key(key(KeyCode::Enter), &work, now());
        assert_eq!(app.on_key(key(KeyCode::Esc), &work, now()), Action::Redraw);
        assert!(app.filter.is_empty(), "esc did not clear the kept filter");
        // With no filter in force, esc quits as it always did.
        assert_eq!(app.on_key(key(KeyCode::Esc), &work, now()), Action::Quit);
    }

    #[test]
    fn backspace_deletes_a_grapheme_not_a_scalar() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        app.on_key(key(KeyCode::Char('/')), &work, now());
        // An e with a combining accent is one grapheme: one backspace takes both.
        type_text(&mut app, &work, "ae\u{301}");
        app.on_key(key(KeyCode::Backspace), &work, now());
        assert_eq!(app.filter, "a");
        app.on_key(key(KeyCode::Backspace), &work, now());
        assert_eq!(app.filter, "");
        app.on_key(key(KeyCode::Backspace), &work, now());
        assert_eq!(app.filter, "", "backspace on an empty line");
    }

    #[test]
    fn the_filter_line_is_drawn_on_the_tab_whose_filter_is_in_force_alone() {
        // Tasks and Backlog each keep their own filter: the line is drawn
        // only on the tab whose filter is in force, and never on the others.
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        app.filter = "TSK13".to_string();
        assert!(
            note_of(&mut app).starts_with("/ TSK13"),
            "Tasks shows the line"
        );
        // The Backlog has no filter of its own yet: the Tasks line is not
        // drawn there, and says nothing the tab does not do.
        app.on_key(key(KeyCode::Char('5')), &work, now());
        assert_eq!(app.tab, Tab::Backlog);
        let note = note_of(&mut app);
        assert!(!note.contains("TSK13"), "{note}");
        assert!(!note.contains("filtered out"), "{note}");
        assert!(!note.starts_with("/ "), "{note}");
        // Its own filter draws its line on Backlog, and not on Tasks.
        app.backlog_filter = "kind:idea".to_string();
        assert!(
            note_of(&mut app).starts_with("/ kind:idea"),
            "Backlog shows the line"
        );
        app.on_key(key(KeyCode::Char('4')), &work, now());
        assert_eq!(app.tab, Tab::Tasks);
        assert!(note_of(&mut app).starts_with("/ TSK13"));
        app.on_key(key(KeyCode::Char('2')), &work, now());
        assert_eq!(app.tab, Tab::NeedsYou);
        let note = note_of(&mut app);
        assert!(!note.contains("filtered out"), "{note}");
        assert!(!note.starts_with("/ "), "{note}");
    }

    #[test]
    fn the_footer_counts_the_rows_a_filter_leaves() {
        let work = mock_work();
        let total = work.tasks.len();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        app.filter = "TSK13".to_string();
        let shown = rows_of(
            &work,
            Tab::Tasks,
            now(),
            Order::default(),
            &app.filter,
            &Folds::default(),
        )
        .expect("rows")
        .len();
        let footer = note_row(&render_work(&mut app, &work, 100, 20, now()).0);
        assert!(
            footer.contains(&format!(
                "{shown} of {total} · {} filtered out",
                total - shown
            )),
            "{footer}"
        );
        assert!(
            footer.contains("/ TSK13"),
            "the filter text is not in the footer: {footer}"
        );
    }

    #[test]
    fn the_footer_names_an_unknown_token() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        app.filter = "colour:red".to_string();
        let footer = note_row(&render_work(&mut app, &work, 100, 20, now()).0);
        assert!(footer.contains("unknown key: colour"), "{footer}");
        assert!(footer.contains("0 of"), "{footer}");
    }

    #[test]
    fn a_narrow_footer_keeps_the_tail_of_the_line_and_the_count_while_typing() {
        // The spec's example is longer than the footer at 40 columns: the
        // line gives way from the left, the cursor and the count stay.
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        app.on_key(key(KeyCode::Char('/')), &work, now());
        type_text(
            &mut app,
            &work,
            "status:review status:remediating priority:high",
        );
        let footer = note_row(&render_work(&mut app, &work, 40, 20, now()).0);
        assert!(footer.contains("…"), "the line is not cut: {footer}");
        assert!(footer.contains("…rity:high "), "tail or cursor: {footer}");
        assert!(footer.contains(" of "), "the count is dropped: {footer}");
    }

    #[test]
    fn a_narrow_footer_names_an_unknown_token_while_typing() {
        // At 40 columns the count does not fit beside the error: the error
        // stays, and the typed text keeps its cursor.
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        app.on_key(key(KeyCode::Char('/')), &work, now());
        type_text(&mut app, &work, "colour:red");
        let footer = note_row(&render_work(&mut app, &work, 40, 20, now()).0);
        assert!(footer.contains("unknown key: colour"), "{footer}");
        assert!(footer.contains("colour:red"), "{footer}");
    }

    #[test]
    fn a_narrow_footer_keeps_the_count_once_the_filter_is_kept() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        app.on_key(key(KeyCode::Char('/')), &work, now());
        type_text(
            &mut app,
            &work,
            "status:review status:remediating priority:high",
        );
        app.on_key(key(KeyCode::Enter), &work, now());
        let footer = note_row(&render_work(&mut app, &work, 40, 20, now()).0);
        assert!(footer.contains("/ …"), "the line is not cut: {footer}");
        assert!(footer.contains(" of "), "the count is dropped: {footer}");
    }

    #[test]
    fn the_tail_cuts_on_a_grapheme_boundary() {
        assert_eq!(tail_to("abc", 3), "abc");
        assert_eq!(tail_to("abcdef", 4), "…def");
        // The e with its accent is one grapheme: it is kept whole or not at all.
        assert_eq!(tail_to("abe\u{301}f", 4), "abe\u{301}f");
        assert_eq!(tail_to("abe\u{301}f", 3), "…e\u{301}f");
        assert_eq!(tail_to("abe\u{301}f", 2), "…f");
    }

    #[test]
    fn a_filter_wide_text_is_cut_by_its_columns() {
        // Ten wide characters take twenty columns: a tail of ten columns keeps
        // five of them, not ten.
        let text = "界".repeat(10);
        let cut = tail_to(&text, 10);
        assert!(text_width(&cut) <= 10, "{cut:?}");
        assert_eq!(cut, format!("…{}", "界".repeat(4)));
    }

    #[test]
    fn an_empty_result_is_named_in_the_pane_with_the_filter() {
        let work = mock_work();
        for width in [40u16, 100] {
            let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
            app.filter = "zzzz".to_string();
            let rows = render_work(&mut app, &work, width, 20, now()).0.join("\n");
            assert!(rows.contains("no task matches"), "{width}: {rows}");
            assert!(rows.contains("/ zzzz"), "{width}: {rows}");
        }
    }

    #[test]
    fn the_filter_line_is_drawn_with_the_text_while_typing() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        app.on_key(key(KeyCode::Char('/')), &work, now());
        type_text(&mut app, &work, "TSK1");
        for width in [40u16, 100] {
            let rows = render_work(&mut app, &work, width, 20, now()).0;
            let note = note_row(&rows);
            assert!(note.starts_with("/ TSK1"), "{width}: {note}");
            // The footer names the keys the line answers, and no other.
            let footer = rows.last().expect("a footer row").trim_end().to_string();
            assert!(footer.contains("enter keep"), "{width}: {footer}");
            assert!(
                !footer.contains("quit"),
                "{width}: the keys show while typing: {footer}"
            );
        }
    }

    #[test]
    fn the_help_names_the_filter_keys_on_the_tasks_and_backlog_tabs_and_no_other() {
        let theme = Theme::preset(Preset::Dark);
        for tab in [Tab::Tasks, Tab::Backlog] {
            let help = render(&mut window(&theme, tab, true), 100, 20).0.join("\n");
            for words in [
                "/  filter",
                "enter  keep the filter",
                "esc  clear the filter",
            ] {
                assert!(help.contains(words), "{tab:?}: {words} is missing: {help}");
            }
        }
        for tab in [
            Tab::Overview,
            Tab::NeedsYou,
            Tab::Path,
            Tab::Batches,
            Tab::Settings,
        ] {
            let help = render(&mut window(&theme, tab, true), 100, 20).0.join("\n");
            assert!(
                !help.contains("keep the filter"),
                "{tab:?} names the filter: {help}"
            );
        }
    }

    #[test]
    fn backlog_filter_slash_opens_its_own_line_and_typing_narrows_the_rows_live() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Backlog, false);
        app.filter = "TSK01".to_string();
        app.on_key(key(KeyCode::Char('/')), &work, now());
        assert!(app.typing, "/ did not open the filter on Backlog");
        assert_eq!(
            app.backlog_filter, "",
            "opening the line changed the Backlog filter"
        );
        type_text(&mut app, &work, "ITM01");
        assert_eq!(app.backlog_filter, "ITM01");
        assert_eq!(
            app.filter, "TSK01",
            "typing on Backlog changed the Tasks filter"
        );
        let ids = app.ids(&work, now()).expect("the Backlog rows");
        assert_eq!(ids, ["ITM01"], "{ids:?}");
        assert_eq!(app.cursor(&work, now()).as_deref(), Some("ITM01"));
        // A selection the narrowing hides is not the cursor: the cursor
        // falls to the first visible row.
        app.selection = Some("TSK01".to_string());
        assert_eq!(app.cursor(&work, now()).as_deref(), Some("ITM01"));
        // Nothing matches: no row, and no cursor.
        type_text(&mut app, &work, "zzzz");
        assert_eq!(app.cursor(&work, now()), None);
        assert!(app.ids(&work, now()).expect("rows").is_empty());
        // Backspace edits the Backlog's line, not the Tasks filter.
        for _ in 0..4 {
            app.on_key(key(KeyCode::Backspace), &work, now());
        }
        assert_eq!(app.backlog_filter, "ITM01");
        assert_eq!(app.filter, "TSK01");
    }

    #[test]
    fn backlog_filter_enter_keeps_it_and_esc_clears_it_before_quitting() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Backlog, false);
        app.on_key(key(KeyCode::Char('/')), &work, now());
        type_text(&mut app, &work, "kind:idea");
        app.on_key(key(KeyCode::Enter), &work, now());
        assert!(!app.typing, "enter did not return to the rows");
        assert_eq!(app.backlog_filter, "kind:idea", "enter cleared the filter");
        // The rows answer again, and a kept filter clears on esc before quit.
        assert_eq!(app.on_key(key(KeyCode::Esc), &work, now()), Action::Redraw);
        assert!(
            app.backlog_filter.is_empty(),
            "esc did not clear the kept Backlog filter"
        );
        // A line cleared while typing keeps the window open too.
        app.on_key(key(KeyCode::Char('/')), &work, now());
        type_text(&mut app, &work, "kind:bug");
        app.on_key(key(KeyCode::Esc), &work, now());
        assert!(
            !app.typing && app.backlog_filter.is_empty(),
            "esc while typing kept the text"
        );
        // With no filter in force, esc quits as it always did.
        assert_eq!(app.on_key(key(KeyCode::Esc), &work, now()), Action::Quit);
    }

    #[test]
    fn backlog_filter_footer_counts_and_named_empty_state_are_drawn() {
        let work = mock_work();
        let total = backlog::total(&work);
        let drafts = work
            .tasks
            .iter()
            .filter(|task| task.status == coding_crew_core::Status::Draft)
            .count();
        assert_eq!(total, work.items.len() + drafts);
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Backlog, false);
        app.backlog_filter = "kind:idea".to_string();
        let shown = backlog::matching(&work, &app.backlog_filter);
        assert_eq!(shown, 1);
        let rows = render_work(&mut app, &work, 100, 20, now()).0;
        let note = note_row(&rows);
        assert!(
            note.contains(&format!(
                "{shown} of {total} · {} filtered out",
                total - shown
            )),
            "{note}"
        );
        assert!(note.contains("/ kind:idea"), "{note}");
        // The badge still counts the open work alone, not the filter's rows.
        let open = work
            .items
            .iter()
            .filter(|item| item.status == coding_crew_core::ItemStatus::Open)
            .count()
            + drafts;
        let bar = rows.get(1).expect("the tab bar");
        assert!(bar.contains(&format!("Backlog {open}")), "{bar}");
        assert!(!bar.contains(&format!("Backlog {shown}")), "{bar}");
        // An unknown key or value is named and matches nothing: the pane
        // names the empty state with the filter, never blank.
        for (filter, error) in [
            ("colour:red", "unknown key: colour"),
            ("state:done", "unknown state: done"),
            ("kind:task", "unknown kind: task"),
        ] {
            app.backlog_filter = filter.to_string();
            for width in [40u16, 100] {
                let rows = render_work(&mut app, &work, width, 20, now()).0;
                let text = rows.join("\n");
                assert!(text.contains("no item matches"), "{width} {filter}: {text}");
                assert!(
                    text.contains(&format!("/ {filter}")),
                    "{width} {filter}: {text}"
                );
                assert!(!text.contains("no backlog yet"), "{width} {filter}: {text}");
                let note = note_row(&rows);
                assert!(note.contains(error), "{width} {filter}: {note}");
                if width == 100 {
                    assert!(
                        note.contains(&format!("0 of {total} · {total} filtered out")),
                        "{filter}: {note}"
                    );
                }
            }
        }
    }

    #[test]
    fn backlog_filter_naming_a_closed_state_shows_those_items_while_the_fold_hides_them() {
        let work = mock_work();
        for (filter, id, other) in [
            ("state:promoted", "ITM05", "ITM04"),
            ("state:dismissed", "ITM04", "ITM05"),
        ] {
            for key in [backlog::Key::State, backlog::Key::Id] {
                let mut app = window(&Theme::preset(Preset::Dark), Tab::Backlog, false);
                app.backlog_order = BacklogOrder {
                    key,
                    reverse: false,
                };
                app.backlog_filter = filter.to_string();
                let text = render_work(&mut app, &work, 100, 40, now()).0.join("\n");
                assert!(text.contains(id), "{filter} {key:?}: {text}");
                assert!(!text.contains(other), "{filter} {key:?}: {text}");
                assert!(
                    !text.contains("closed hidden"),
                    "{filter} {key:?}: the filter's rows are counted hidden: {text}"
                );
                assert!(
                    !text.contains("unfold") && !text.contains("show closed"),
                    "{filter} {key:?}: the fold key is named for rows the filter shows: {text}"
                );
            }
        }
        // A filter that matches closed work but names no closed state leaves
        // it folded: the state order keeps the header, a flat order counts it.
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Backlog, false);
        app.backlog_filter = "kind:bug".to_string();
        let text = render_work(&mut app, &work, 100, 40, now()).0.join("\n");
        assert!(text.contains("ITM03"), "the open bug is shown: {text}");
        assert!(text.contains("▸ PROMOTED  1"), "{text}");
        assert!(!text.contains("ITM05"), "a promoted bug is folded: {text}");
        app.on_key(key(KeyCode::Char('o')), &work, now());
        assert_eq!(app.backlog_order.key, backlog::Key::Id);
        let text = render_work(&mut app, &work, 100, 40, now()).0.join("\n");
        assert!(text.contains("ITM03"), "{text}");
        assert!(!text.contains("ITM05"), "{text}");
        assert!(text.contains("1 closed hidden"), "{text}");
    }

    #[test]
    fn the_fold_key_leaves_the_fold_a_closed_state_filter_overrides_alone() {
        // The filter names a closed state, so it shows those rows itself
        // whether the fold is open or folded. `f` is not named there, and it
        // must not move the hidden fold: clearing the filter returns to the
        // folded groups, not to an unfolded fold the user never saw open.
        let work = mock_work();
        for filter in ["state:promoted", "state:dismissed"] {
            for order in [
                BacklogOrder::default(),
                BacklogOrder {
                    key: backlog::Key::Id,
                    reverse: false,
                },
            ] {
                let mut app = window(&Theme::preset(Preset::Dark), Tab::Backlog, false);
                app.backlog_order = order;
                app.backlog_filter = filter.to_string();
                let shown = render_work(&mut app, &work, 100, 40, now()).0.join("\n");
                assert!(
                    !shown.contains("f fold closed") && !shown.contains("f show closed"),
                    "{filter} {order:?}: the fold key is named while the filter overrides it: {shown}"
                );
                app.on_key(key(KeyCode::Char('f')), &work, now());
                assert!(
                    !app.folds.of(Tab::Backlog).is_open(),
                    "{filter} {order:?}: f moved the fold the filter overrides"
                );
                app.on_key(key(KeyCode::Esc), &work, now());
                assert!(
                    app.backlog_filter.is_empty(),
                    "{filter} {order:?}: esc did not clear the filter"
                );
                let folded = render_work(&mut app, &work, 100, 40, now()).0.join("\n");
                assert!(
                    !folded.contains("ITM05") && !folded.contains("ITM04"),
                    "{filter} {order:?}: clearing the filter left the closed rows shown: {folded}"
                );
                assert!(
                    folded.contains("closed hidden")
                        || (folded.contains("▸ PROMOTED  1") && folded.contains("▸ DISMISSED  1")),
                    "{filter} {order:?}: clearing the filter did not return to the folded state: {folded}"
                );
            }
        }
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
    fn click_at(app: &mut App, work: &Work, column: u16, row: u16) -> Action {
        app.on_mouse(
            mouse(MouseEventKind::Down(MouseButton::Left), column, row),
            work,
            now(),
        )
    }

    /// A wheel notch at a cell: down, or up.
    fn wheel_at(app: &mut App, work: &Work, down: bool, column: u16, row: u16) -> Action {
        let kind = if down {
            MouseEventKind::ScrollDown
        } else {
            MouseEventKind::ScrollUp
        };
        app.on_mouse(mouse(kind, column, row), work, now())
    }

    /// The cell of the first drawn occurrence of `needle` on the window drawn
    /// at `width` by `height`, as `(column, row)`.
    fn drawn_cell(app: &mut App, work: &Work, width: u16, height: u16, needle: &str) -> (u16, u16) {
        let rows = render_work(app, work, width, height, now()).0;
        let (row, column) = cell_of(&rows, needle).unwrap_or_else(|| panic!("{needle} not drawn"));
        (column as u16, row as u16)
    }

    /// The cell where a row is drawn, as `(column, row)`: its id, or where the
    /// pane shows no ids (`by_title`), the start of its title. A needle drawn
    /// on more than one line names no row, so the row is not found rather
    /// than guessed. A header the fold can fold is drawn with the fold's
    /// glyph before its label: the pane's announcement of what it does not
    /// show may name the label without the glyph, and that line is no row.
    fn row_cell(rows: &[String], work: &Work, id: &str, by_title: bool) -> Option<(u16, u16)> {
        // A Batches member's row draws its task's id, not its batch's.
        let id = batches::task_of(id).unwrap_or(id);
        let header = fold::is_header(id);
        let label = fold::header_label(id).unwrap_or(id);
        let needle = if by_title {
            work.record_title(id)?.chars().take(12).collect()
        } else if header {
            format!("{} {label}", fold::FOLDED)
        } else {
            id.to_string()
        };
        let drawn = |row: &String| {
            row.contains(&needle) || (header && row.contains(&format!("{} {label}", fold::OPEN)))
        };
        match rows.iter().filter(|row| drawn(row)).count() {
            1 => {
                let (row, column) = cell_of(rows, &needle)
                    .or_else(|| cell_of(rows, &format!("{} {label}", fold::OPEN)))?;
                Some((column as u16, row as u16))
            }
            _ => None,
        }
    }

    #[test]
    fn a_click_on_the_needs_you_pill_opens_the_needs_you_tab() {
        let work = mock_work();
        let mut app = app();
        let (column, row) = drawn_cell(&mut app, &work, 100, 40, "need you");
        assert_eq!(row, 0, "the pill is on the title line");
        click_at(&mut app, &work, column, row);
        assert_eq!(app.tab, Tab::NeedsYou);
    }

    #[test]
    fn a_click_on_the_title_beside_the_pill_keeps_the_tab() {
        let work = mock_work();
        let mut app = app();
        let (column, row) = drawn_cell(&mut app, &work, 100, 40, "need you");
        // The pill's leading pad is two columns before the word "need".
        click_at(&mut app, &work, column.saturating_sub(4), row);
        click_at(&mut app, &work, 1, row);
        assert_eq!(app.tab, Tab::Overview);
    }

    #[test]
    fn a_click_on_a_tab_label_switches_to_it_at_100_columns() {
        let work = mock_work();
        let mut app = app();
        let (column, row) = drawn_cell(&mut app, &work, 100, 40, "Path");
        assert_eq!(row, 1, "the tab bar is the second row");
        assert_eq!(app.tab, Tab::Overview);
        click_at(&mut app, &work, column, row);
        assert_eq!(app.tab, Tab::Path, "a click on the Path label");
    }

    #[test]
    fn a_narrow_tab_bar_takes_no_clicks_at_40_columns() {
        // At 40 columns the bar shows the active tab alone, so no label is
        // on screen to click: every cell of the bar leaves the tab where it is.
        let work = mock_work();
        let mut app = app();
        app.tab = Tab::Tasks;
        render_work(&mut app, &work, 40, 40, now());
        for column in 0..40 {
            click_at(&mut app, &work, column, 1);
            assert_eq!(app.tab, Tab::Tasks, "a click at column {column} switched");
        }
    }

    #[test]
    fn every_drawn_row_of_a_list_tab_answers_a_click_at_40_and_100() {
        // Each row a list tab draws is the row a click on its line selects:
        // the rows are found on the screen, not in the model, and the row
        // under the cursor is left for the test that opens it.
        let work = mock_work();
        for tab in list_tabs() {
            for width in [40u16, 100] {
                let ids = {
                    let app = window(&Theme::preset(Preset::Dark), tab, false);
                    app.ids(&work, now()).expect("a list tab has rows")
                };
                let mut found = 0;
                // A pane that shows no ids (the Backlog's narrow rows) is found
                // by the start of each row's title.
                let by_title = {
                    let mut app = window(&Theme::preset(Preset::Dark), tab, false);
                    let rows = render_work(&mut app, &work, width, 40, now()).0;
                    !ids.iter().any(|id| rows.iter().any(|row| row.contains(id)))
                };
                for id in ids.iter().skip(1) {
                    let mut app = window(&Theme::preset(Preset::Dark), tab, false);
                    let rows = render_work(&mut app, &work, width, 40, now()).0;
                    let Some((column, row)) = row_cell(&rows, &work, id, by_title) else {
                        continue;
                    };
                    found += 1;
                    click_at(&mut app, &work, column, row);
                    assert_eq!(
                        app.selection.as_deref(),
                        Some(id.as_str()),
                        "{tab:?} at {width}: a click on {id} selected another row"
                    );
                }
                assert!(
                    found >= 3,
                    "{tab:?} at {width}: only {found} rows were on screen to click"
                );
            }
        }
    }

    /// A Settings line's text, without the pane's border, cursor bar and
    /// padding.
    fn settings_text(row: &str) -> &str {
        row.trim_matches(|c: char| !c.is_ascii_graphic())
    }

    /// The cell where a Settings value is drawn, as `(column, row)`: its key's
    /// line under its table's header, since a key such as `model` is named in
    /// each agent's table. The search stops at the next header, so a value the
    /// pane does not show is not found in another table.
    fn settings_cell(rows: &[String], id: &str) -> Option<(u16, u16)> {
        let (section, key) = id.rsplit_once('.').unwrap_or(("", id));
        let start = if section.is_empty() {
            0
        } else {
            let header = format!("[{section}]");
            rows.iter().position(|row| settings_text(row) == header)? + 1
        };
        let needle = format!("{key} = ");
        let row = rows[start..]
            .iter()
            .take_while(|row| !settings_text(row).starts_with('['))
            .position(|row| settings_text(row).starts_with(&needle))?
            + start;
        let byte = rows[row].find(&needle)?;
        Some((rows[row][..byte].chars().count() as u16, row as u16))
    }

    #[test]
    fn every_drawn_settings_value_answers_a_click_at_40_and_100() {
        // A click on a value's line selects that value, and a second click
        // edits it, as enter does.
        let work = mock_work();
        let fresh = |width: u16| {
            let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
            let (scratch, panel) = settings_panel("clicks");
            app.settings = panel;
            let rows = render_work(&mut app, &work, width, 40, now()).0;
            (app, rows, scratch)
        };
        for width in [40u16, 100] {
            let ids = fresh(width).0.settings.ids();
            let mut found = 0;
            // The first value is under the cursor from the start, so a click on
            // it would be the second: it is left for the edit below.
            for id in ids.iter().skip(1) {
                let (mut app, rows, _scratch) = fresh(width);
                let Some((column, row)) = settings_cell(&rows, id) else {
                    continue;
                };
                found += 1;
                click_at(&mut app, &work, column, row);
                assert_eq!(
                    app.selection.as_deref(),
                    Some(id.as_str()),
                    "{width}: a click on {id} selected another value"
                );
                assert!(app.detail.is_none(), "{width}: a click opened a record");
                click_at(&mut app, &work, column, row);
                assert!(
                    app.settings.editing() || app.settings.picking(),
                    "{width}: the second click did not edit {id}"
                );
            }
            assert!(
                found >= 3,
                "{width}: only {found} values were on screen to click"
            );
        }
    }

    #[test]
    fn a_click_on_an_inline_table_value_selects_that_value() {
        // An inline table puts several values on one line: a click selects the
        // value under the pointer, not the line's first stop, and a second
        // click edits it, as enter does.
        let work = mock_work();
        let base = coding_crew_core::config::Config::default()
            .to_toml()
            .replace("[raul.tasks]\nsort = \"id\"\nreverse = false\n", "");
        let text = base.replace(
            "icons = \"nerd\"\n",
            "icons = \"nerd\"\ntasks = { sort = \"id\", reverse = false }\n",
        );
        let home = tempfile::Builder::new()
            .prefix("raul-inline-click-")
            .tempdir()
            .expect("a scratch home");
        std::fs::create_dir_all(coding_crew_core::config::home_at(home.path()))
            .expect("the config folder");
        std::fs::write(coding_crew_core::config::config_path(home.path()), text)
            .expect("the config file");
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        app.settings = settings::Panel::open(Some(home.path()), settings::Overrides::default());
        let rows = render_work(&mut app, &work, 100, 200, now()).0;
        let row = rows
            .iter()
            .position(|row| row.contains("tasks = { sort = \"id\", reverse = false }"))
            .expect("the inline table is drawn at 100 columns");
        let row_text = &rows[row];
        let byte = row_text.find("reverse = false").expect("the value") + "reverse = ".len();
        let column = row_text[..byte].chars().count() as u16;
        let line = row as u16;
        click_at(&mut app, &work, column, line);
        assert_eq!(
            app.selection.as_deref(),
            Some("raul.tasks.reverse"),
            "the click selected another value"
        );
        assert!(
            !app.settings.picking() && !app.settings.editing(),
            "the first click opened the value"
        );
        click_at(&mut app, &work, column, line);
        assert!(
            app.settings.picking() || app.settings.editing(),
            "the second click did not edit the value"
        );
    }

    #[test]
    fn the_wheel_over_settings_moves_its_cursor_three_values() {
        let work = mock_work();
        for width in [40u16, 100] {
            let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
            let (_scratch, panel) = settings_panel("wheel");
            app.settings = panel;
            let ids = app.settings.ids();
            let rows = render_work(&mut app, &work, width, 40, now()).0;
            let (column, row) = settings_cell(&rows, "round_limit").expect("a value is drawn");
            wheel_at(&mut app, &work, true, column, row);
            assert_eq!(
                app.selection.as_deref(),
                Some(ids[3].as_str()),
                "{width}: a notch is three values down"
            );
            wheel_at(&mut app, &work, false, column, row);
            assert_eq!(
                app.selection.as_deref(),
                Some(ids[0].as_str()),
                "{width}: a notch is three values up"
            );
        }
    }

    #[test]
    fn a_pointer_that_only_moves_changes_nothing_and_asks_no_redraw() {
        // A move, a drag and a release leave the window as it is and answer
        // Idle, so a pointer passing over the window costs no redraw.
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        let ids = app.ids(&work, now()).expect("rows");
        let rows = render_work(&mut app, &work, 100, 40, now()).0;
        let (column, row) = row_cell(&rows, &work, &ids[2], false).expect("the row is drawn");
        let before = (app.tab, app.selection.clone(), app.view.first());
        for kind in [
            MouseEventKind::Moved,
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            assert_eq!(
                app.on_mouse(mouse(kind, column, row), &work, now()),
                Action::Idle,
                "{kind:?} asked for a redraw"
            );
        }
        assert_eq!((app.tab, app.selection.clone(), app.view.first()), before);
        assert!(app.detail.is_none(), "a move opened a record");
    }

    #[test]
    fn a_second_click_on_the_selected_row_opens_it_like_enter() {
        // A row tab's second click on the row the cursor is on opens the
        // record, as `enter` does, and esc returns to the row.
        let work = mock_work();
        for tab in row_tabs() {
            for width in [40u16, 100] {
                let mut app = window(&Theme::preset(Preset::Dark), tab, false);
                let ids = app.ids(&work, now()).expect("rows");
                let id = ids[3].clone();
                let rows = render_work(&mut app, &work, width, 40, now()).0;
                let by_title = !rows.iter().any(|row| row.contains(&id));
                let (column, row) = row_cell(&rows, &work, &id, by_title)
                    .unwrap_or_else(|| panic!("{tab:?} at {width}: {id} not drawn"));
                click_at(&mut app, &work, column, row);
                assert!(app.detail.is_none(), "{tab:?}: one click opened {id}");
                assert_eq!(app.selection.as_deref(), Some(id.as_str()));
                click_at(&mut app, &work, column, row);
                let opened = app.detail.as_ref().map(|detail| detail.id.clone());
                assert_eq!(
                    opened,
                    Some(id),
                    "{tab:?} at {width}: the second click did not open"
                );
            }
        }
    }

    #[test]
    fn a_wheel_notch_moves_the_rows_under_the_pointer_by_three() {
        let work = mock_work();
        for width in [40u16, 100] {
            let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
            let ids = app.ids(&work, now()).expect("rows");
            render_work(&mut app, &work, width, 40, now());
            // A pointer on the title row is outside the rows: the wheel does
            // nothing there.
            wheel_at(&mut app, &work, true, 5, 0);
            assert_eq!(app.selection, None, "the wheel moved on the title row");
            wheel_at(&mut app, &work, true, 5, 12);
            assert_eq!(app.selection.as_deref(), Some(ids[3].as_str()), "{width}");
            wheel_at(&mut app, &work, false, 5, 12);
            assert_eq!(app.selection.as_deref(), Some(ids[0].as_str()), "{width}");
        }
    }

    #[test]
    fn a_burst_of_wheel_notches_moves_every_notch_before_the_next_draw() {
        // The loop answers a burst of events with one draw: each notch is
        // still counted, so ten of them move thirty rows.
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        let ids = app.ids(&work, now()).expect("rows");
        render_work(&mut app, &work, 100, 40, now());
        for _ in 0..10 {
            wheel_at(&mut app, &work, true, 5, 12);
        }
        let last = ids.len().min(31) - 1;
        assert_eq!(app.selection.as_deref(), Some(ids[last].as_str()));
    }

    #[test]
    fn a_click_outside_the_panes_does_nothing() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        let ids = app.ids(&work, now()).expect("rows");
        render_work(&mut app, &work, 100, 40, now());
        app.selection = Some(ids[1].clone());
        // The title row, the rule under the tabs, and the footer.
        for row in [0u16, 2, 39] {
            click_at(&mut app, &work, 1, row);
        }
        assert_eq!(app.tab, Tab::Tasks);
        assert_eq!(app.selection.as_deref(), Some(ids[1].as_str()));
        assert!(app.detail.is_none());
    }

    #[test]
    fn the_pointer_answers_the_frame_on_screen_and_not_the_last_one() {
        // The rows a click answers are the ones the last frame drew: after
        // the tab changes, a click where the old rows were selects nothing.
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        let ids = app.ids(&work, now()).expect("rows");
        let (column, row) = drawn_cell(&mut app, &work, 100, 40, &ids[4]);
        app.on_key(key(KeyCode::Char('1')), &work, now());
        render_work(&mut app, &work, 100, 40, now());
        click_at(&mut app, &work, column, row);
        assert_eq!(app.tab, Tab::Overview);
        assert_eq!(
            app.selection, None,
            "a click on the Overview selected a row"
        );
    }

    #[test]
    fn a_help_overlay_takes_the_pointer_away() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, true);
        render_work(&mut app, &work, 100, 40, now());
        click_at(&mut app, &work, 5, 1);
        wheel_at(&mut app, &work, true, 5, 12);
        assert_eq!(app.tab, Tab::Tasks);
        assert_eq!(app.selection, None);
    }

    #[test]
    fn the_detail_pane_takes_the_wheel_and_no_click() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Tasks, false);
        let ids = app.ids(&work, now()).expect("rows");
        app.detail = Some(Detail::opened(ids[0].clone(), Tab::Tasks, None));
        render_work(&mut app, &work, 100, 40, now());
        wheel_at(&mut app, &work, true, 5, 30);
        assert_eq!(app.detail.as_ref().expect("the pane").scroll, 3);
        click_at(&mut app, &work, 1, 1);
        assert!(app.detail.is_some(), "a click closed the pane");
        assert_eq!(app.tab, Tab::Tasks);
    }

    #[test]
    fn the_settings_picker_takes_clicks_and_wheel_at_40_and_100() {
        let work = mock_work();
        for width in [40u16, 100] {
            let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
            let (_scratch, panel) = settings_panel("picker-mouse");
            app.settings = panel;
            app.selection = Some("raul.theme".to_string());
            app.on_key(key(KeyCode::Enter), &work, now());
            assert!(app.settings.picking(), "enter did not open the picker");
            let (column, row) = drawn_cell(&mut app, &work, width, 30, "nord");
            // A click on the entry the picker is not on moves its cursor and
            // previews the choice; a click on it again keeps it.
            click_at(&mut app, &work, column, row);
            assert_eq!(
                app.theme.preset,
                Some(Preset::Nord),
                "{width}: the click did not preview"
            );
            assert!(
                app.settings.picking(),
                "{width}: the first click closed the pick"
            );
            click_at(&mut app, &work, column, row);
            assert!(
                !app.settings.picking(),
                "{width}: the second click did not keep"
            );
            assert_eq!(
                app.theme.preset,
                Some(Preset::Nord),
                "{width}: the kept choice was lost"
            );
        }
    }

    #[test]
    fn a_click_outside_the_settings_picker_keeps_it_open() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (_scratch, panel) = settings_panel("picker-outside");
        app.settings = panel;
        app.selection = Some("raul.theme".to_string());
        app.on_key(key(KeyCode::Enter), &work, now());
        render_work(&mut app, &work, 100, 30, now());
        click_at(&mut app, &work, 0, 0);
        wheel_at(&mut app, &work, true, 0, 0);
        assert!(
            app.settings.picking(),
            "a click outside the picker closed it"
        );
        assert_eq!(
            app.theme.preset,
            Some(Preset::Dark),
            "a click outside moved the pick"
        );
    }

    #[test]
    fn the_wheel_over_the_settings_picker_moves_its_cursor() {
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Settings, false);
        let (_scratch, panel) = settings_panel("picker-wheel");
        app.settings = panel;
        app.selection = Some("raul.theme".to_string());
        app.on_key(key(KeyCode::Enter), &work, now());
        let (column, row) = drawn_cell(&mut app, &work, 100, 30, "nord");
        wheel_at(&mut app, &work, true, column, row);
        assert_eq!(
            app.settings.pick_cursor(),
            Some(3),
            "three notches past the top"
        );
        assert_eq!(
            app.theme.preset,
            Some(Preset::Dracula),
            "the wheel did not preview"
        );
    }

    #[test]
    fn a_click_on_a_continuation_line_selects_the_row_it_belongs_to() {
        // A row is drawn in all its lines, and each line answers for the row:
        // the line under a Path row's title, and the line under a Backlog
        // row's title at 100 columns, select that row.
        let work = mock_work();
        let mut app = window(&Theme::preset(Preset::Dark), Tab::Path, false);
        let rows = render_work(&mut app, &work, 40, 40, now()).0;
        let (row, column) = cell_of(&rows, "TSK04").expect("TSK04 is drawn at 40");
        assert!(
            rows[row + 1].contains("says the review"),
            "the line under TSK04 is its continuation: {:?}",
            rows[row + 1]
        );
        click_at(&mut app, &work, column as u16, row as u16 + 1);
        assert_eq!(app.selection.as_deref(), Some("TSK04"));

        let mut app = window(&Theme::preset(Preset::Dark), Tab::Backlog, false);
        let ids = app.ids(&work, now()).expect("rows");
        let rows = render_work(&mut app, &work, 100, 40, now()).0;
        // The first drawn row whose next line is not another row's: its body.
        let id = ids
            .iter()
            .find(|id| {
                row_cell(&rows, &work, id, false).is_some_and(|(_, line)| {
                    let below = &rows[usize::from(line) + 1];
                    !ids.iter().any(|other| below.contains(other.as_str()))
                })
            })
            .expect("a Backlog row with a body is drawn at 100")
            .clone();
        let (column, line) = row_cell(&rows, &work, &id, false).expect("drawn");
        click_at(&mut app, &work, column, line + 1);
        assert_eq!(app.selection.as_deref(), Some(id.as_str()));
    }
}
