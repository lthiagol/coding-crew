//! The Tasks tab: every task file, in any status.
//!
//! The index of the work. Drafts and finished tasks are here too, so a task
//! is reachable without knowing its id. A row is the Needs you row: the status
//! icon, the id and the title, with the value of the sort key in force on the
//! right. When that value is the status, the words of the overlays the task
//! carries follow it dimmed, so a held task is not read as one that is moving.
//! A subtask carries its parent in a suffix and is never nested.
//!
//! The order belongs to the window, not to the tab: `o` cycles the key and
//! `O` reverses it, and the pane's title names the key and the direction in
//! force. A categorical key groups the rows under headings.
//!
//! Closed work — a task that is done, or that carries the cancelled overlay —
//! is folded by default. Sorted by status, a cancelled task leaves its status
//! group for a CANCELLED group after DONE, and DONE and CANCELLED start
//! folded: their headers are rows of the cursor, which enter opens and folds.
//! Under any other key the closed rows are hidden, and a row at the foot of
//! the pane says how many. One [`Fold`] a window shows both.

use std::cmp::Ordering;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use coding_crew_core::store::{ACTIVITY_FILE, by_number};
use coding_crew_core::task::{Effort, Priority};
use coding_crew_core::{Status, Task, parse_rfc3339};

use crate::announce;
use crate::data::{ReadError, STATUSES, Work};
use crate::filter::Filter;
use crate::fold::{self, Fold, Unsaid};
use crate::view::{self, Lines, View};
use coding_crew_theme::chrome;
use coding_crew_theme::text::{cut_to, pad, text_width};
use coding_crew_theme::{Icon, IconSet, Theme, phase_style, selected_line};

/// The columns the border of the block takes.
const BORDER: usize = 2;
/// The gap between two columns.
const GAP: usize = 2;
/// The columns before a row's id: a space, the status icon and a space.
const LEAD: usize = 3;
/// The width of the id column, when every id is shorter.
const ID_WIDTH: usize = 5;
/// The margin at the right of a row.
const MARGIN: usize = 1;
/// The narrowest a title is shown in before a column gives way.
const MIN_TITLE: usize = 8;
/// The group a cancelled task leaves its status group for.
const CANCELLED: &str = "cancelled";

/// The priorities, most urgent first: the order `priority` sorts by.
pub(crate) const PRIORITIES: [Priority; 4] = [
    Priority::Urgent,
    Priority::High,
    Priority::Normal,
    Priority::Low,
];

/// The efforts, smallest first: the order `effort` sorts by.
pub(crate) const EFFORTS: [Effort; 3] = [Effort::Small, Effort::Medium, Effort::Large];

/// The key the rows are ordered by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Key {
    /// The id, and the order the work folder is read in.
    Id,
    /// The creation stamp.
    Created,
    /// The last update stamp.
    Updated,
    /// The lifecycle: draft first, done last. The default: live work first,
    /// closed work folded under its own headers.
    #[default]
    Status,
    /// The priority: urgent first.
    Priority,
    /// The effort: small first.
    Effort,
}

impl Key {
    /// Every key, in the order `o` cycles them.
    pub const ALL: [Key; 6] = [
        Key::Id,
        Key::Created,
        Key::Updated,
        Key::Status,
        Key::Priority,
        Key::Effort,
    ];

    /// Whether the key is a category: its rows sit under headings.
    pub fn categorical(self) -> bool {
        matches!(self, Key::Status | Key::Priority | Key::Effort)
    }

    /// The key's name, as the configuration file spells it.
    pub fn name(self) -> &'static str {
        match self {
            Key::Id => "id",
            Key::Created => "created",
            Key::Updated => "updated",
            Key::Status => "status",
            Key::Priority => "priority",
            Key::Effort => "effort",
        }
    }

    /// The key of a name, if there is one.
    pub fn from_name(name: &str) -> Option<Self> {
        Key::ALL.into_iter().find(|key| key.name() == name)
    }

    /// The key `o` moves to.
    fn next(self) -> Key {
        let index = Key::ALL
            .iter()
            .position(|key| *key == self)
            .unwrap_or_default();
        Key::ALL[(index + 1) % Key::ALL.len()]
    }
}

/// The order of the rows: the key they are sorted by, and whether they run
/// backwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Order {
    pub key: Key,
    pub reverse: bool,
}

impl Order {
    /// The order `o` moves to: the next key, in the same direction.
    pub fn cycled(self) -> Order {
        Order {
            key: self.key.next(),
            ..self
        }
    }

    /// The order `O` moves to: the same key, the other way.
    pub fn reversed(self) -> Order {
        Order {
            reverse: !self.reverse,
            ..self
        }
    }

    /// The order of two tasks: the key, in the direction in force, and the id
    /// when the key ties. The id breaks a tie either way, so the order is
    /// stable.
    pub fn compare(self, one: &Task, other: &Task) -> Ordering {
        let by_key = match self.key {
            Key::Id => by_number(&one.id, &other.id),
            Key::Created => by_stamp(&one.created, &other.created),
            Key::Updated => by_stamp(&one.updated, &other.updated),
            Key::Status => status_rank(one).cmp(&status_rank(other)),
            Key::Priority => {
                rank(&PRIORITIES, one.meta.priority).cmp(&rank(&PRIORITIES, other.meta.priority))
            }
            Key::Effort => rank(&EFFORTS, one.meta.effort).cmp(&rank(&EFFORTS, other.meta.effort)),
        };
        let by_key = if self.reverse {
            by_key.reverse()
        } else {
            by_key
        };
        by_key.then_with(|| by_number(&one.id, &other.id))
    }

    /// The value of a task on the key: the right column of its row, and the
    /// heading of its group.
    fn value(self, task: &Task) -> String {
        match self.key {
            Key::Id | Key::Status => task.status.as_str().to_string(),
            Key::Created => date(&task.created),
            Key::Updated => date(&task.updated),
            Key::Priority => task.meta.priority.as_str().to_string(),
            Key::Effort => task.meta.effort.as_str().to_string(),
        }
    }
}

/// The place of a value in the order it sorts by.
fn rank<T: PartialEq>(order: &[T], value: T) -> usize {
    order
        .iter()
        .position(|other| *other == value)
        .unwrap_or(usize::MAX)
}

/// The place of a task in the status order: its lifecycle place, and a
/// cancelled task's after `done`, in a group of its own.
fn status_rank(task: &Task) -> usize {
    if task.overlays.cancelled.is_some() {
        STATUSES.len()
    } else {
        rank(&STATUSES, task.status)
    }
}

/// The group a task sits in under a categorical order: the value of the key,
/// and `cancelled` for a task the overlay takes out of its status group.
fn group_of(order: Order, task: &Task) -> String {
    if order.key == Key::Status && task.overlays.cancelled.is_some() {
        return CANCELLED.to_string();
    }
    order.value(task)
}

/// Whether a task is closed work: done, or carrying the cancelled overlay.
/// Closed work is folded by default.
pub fn is_closed(task: &Task) -> bool {
    task.status == Status::Done || task.overlays.cancelled.is_some()
}

/// The order of two stamps: by class — a stamp before one that is not a stamp
/// — then, within a class, the instants they name and their text when the
/// instants tie.
///
/// A stamp is not compared as text: `2026-11-02T09:00Z` precedes
/// `2026-11-02T09:00:30Z`, though `Z` sorts after `:`. Ranking the classes
/// first keeps the order total: a malformed stamp that sorts between two
/// instants as text cannot form a cycle with them.
pub(crate) fn by_stamp(one: &str, other: &str) -> Ordering {
    match (parse_rfc3339(one), parse_rfc3339(other)) {
        (Some(one_instant), Some(other_instant)) => {
            one_instant.cmp(&other_instant).then_with(|| one.cmp(other))
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => one.cmp(other),
    }
}

/// The day a stamp was made: its first ten characters.
pub(crate) fn date(stamp: &str) -> String {
    stamp.chars().take(10).collect()
}

/// The overlays a task carries, as the words that follow its status word:
/// ` · cancelled`, each overlay named in the order the record keeps them.
///
/// An overlay is a hold someone set on purpose, so the status alone would
/// read as a task that is moving. A dependency wait is not an overlay and is
/// never named here.
fn overlay_words(task: &Task) -> String {
    let mut words = String::new();
    for (set, word) in [
        (task.overlays.blocked.is_some(), "blocked"),
        (task.overlays.deferred.is_some(), "deferred"),
        (task.overlays.cancelled.is_some(), "cancelled"),
    ] {
        if set {
            words.push_str(" · ");
            words.push_str(word);
        }
    }
    words
}

/// A task row: what the tab shows of a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The id of the task.
    pub id: String,
    /// The title of the task.
    pub title: String,
    /// The status the task is in: its icon and its paint.
    pub status: Status,
    /// The parent, when the task is a subtask.
    pub parent: Option<String>,
    /// The value of the sort key: the right column.
    pub value: String,
    /// The overlays the task carries, as words that follow the status word
    /// dimmed: ` · cancelled`. Empty unless the right column is the status.
    pub overlay: String,
    /// Whether the task is closed work: the fold hides the row by default.
    pub closed: bool,
}

/// The rows under one heading: a value of a categorical key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The value the rows share. Empty when the order has no headings.
    pub value: String,
    /// The status the heading names, when the order is by status. A cancelled
    /// task's group names none: the overlay took it out of its status group.
    pub status: Option<Status>,
    /// Whether the group is closed work the fold can fold: under the status
    /// order, DONE and CANCELLED.
    pub closed: bool,
    /// The rows, in the order of the tab.
    pub rows: Vec<Row>,
}

/// The groups of the tab, in the order of its rows.
///
/// A categorical order holds one group per value, the headings in the order
/// the key runs. A flat order holds one group with no heading. Only the tasks
/// the filter text lets through are rows. The fold is not applied here: it
/// leaves the closed rows out of the lines the tab draws, in [`cells`].
pub fn groups(work: &Work, order: Order, filter: &str, now: &str) -> Vec<Group> {
    let filter = Filter::parse(filter);
    let mut tasks: Vec<&Task> = work
        .tasks
        .iter()
        .filter(|task| filter.matches(task, now))
        .collect();
    tasks.sort_by(|one, other| order.compare(one, other));
    let mut groups: Vec<Group> = Vec::new();
    for task in tasks {
        let value = if order.key.categorical() {
            group_of(order, task)
        } else {
            String::new()
        };
        let closed = is_closed(task);
        let row = Row {
            id: task.id.clone(),
            title: task.title.clone(),
            status: task.status,
            parent: task.parent.clone(),
            value: order.value(task),
            overlay: if matches!(order.key, Key::Id | Key::Status) {
                overlay_words(task)
            } else {
                String::new()
            },
            closed,
        };
        match groups.last_mut() {
            Some(group) if group.value == value => group.rows.push(row),
            _ => groups.push(Group {
                value,
                status: (order.key == Key::Status && task.overlays.cancelled.is_none())
                    .then_some(task.status),
                closed: order.key == Key::Status && closed,
                rows: vec![row],
            }),
        }
    }
    groups
}

/// The ids the cursor moves through, in the order they are drawn: the rows
/// the fold leaves in, and the header of each group it can fold, which stands
/// where that group's rows are.
///
/// The detail pane opens from this tab: the rows are what it can open, and a
/// header, marked apart by [`fold::header_id`], opens nothing.
pub fn row_ids(work: &Work, order: Order, filter: &str, now: &str, fold: Fold) -> Vec<String> {
    cells(&groups(work, order, filter, now), fold).1
}

/// How many tasks the filter lets through: the tab's rows before the fold.
pub fn matching(work: &Work, filter: &str, now: &str) -> usize {
    let filter = Filter::parse(filter);
    work.tasks
        .iter()
        .filter(|task| filter.matches(task, now))
        .count()
}

/// How many of the tasks the filter lets through are closed work: what the
/// fold key has to show.
pub fn closed_count(work: &Work, filter: &str, now: &str) -> usize {
    let filter = Filter::parse(filter);
    work.tasks
        .iter()
        .filter(|task| filter.matches(task, now) && is_closed(task))
        .count()
}

/// The widths the columns of every row share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Columns {
    /// The widest id, and never narrower than the id column.
    id: usize,
    /// The widest value of the sort key.
    value: usize,
    /// The widest overlay words: every row's own words are padded to it, so
    /// the right column gives way as a column and the status words stay
    /// aligned.
    overlay: usize,
}

impl Columns {
    fn of(groups: &[Group]) -> Self {
        let rows = || groups.iter().flat_map(|group| group.rows.iter());
        Columns {
            id: rows()
                .map(|row| text_width(&row.id))
                .max()
                .unwrap_or(0)
                .max(ID_WIDTH),
            value: rows().map(|row| text_width(&row.value)).max().unwrap_or(0),
            overlay: rows()
                .map(|row| text_width(&row.overlay))
                .max()
                .unwrap_or(0),
        }
    }
}

/// One line of the tab before the window: a heading, or a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    /// A group's heading: the group, and the cursor's row it is when the fold
    /// can fold it.
    Heading(usize, Option<usize>),
    /// A row: its place among the cursor's rows, and its index in the tab's
    /// rows.
    Row(usize, usize),
}

impl Cell {
    /// The cursor's row the cell is, when it is one.
    fn item(self) -> Option<usize> {
        match self {
            Cell::Heading(_, item) => item,
            Cell::Row(item, _) => Some(item),
        }
    }
}

/// The rows of a group the fold leaves in: every row of a group it can fold,
/// which its header counts whether they are drawn or not, and the open rows
/// of any other group.
fn rows_left(group: &Group, fold: Fold) -> usize {
    if group.closed {
        return group.rows.len();
    }
    group
        .rows
        .iter()
        .filter(|row| fold.is_open() || !row.closed)
        .count()
}

/// The lines of the tab, one cell each, in the order they are drawn, and the
/// ids of the cursor's rows in that order.
///
/// A group the fold can fold keeps its header as a row of the cursor: folded,
/// the header stands alone; open, its rows follow it. Under any other order a
/// closed row is left out while the fold is closed, and a group the fold
/// leaves no row in draws no heading at all: the row at the foot of the pane
/// counts what is hidden.
fn cells(groups: &[Group], fold: Fold) -> (Vec<Cell>, Vec<String>) {
    let mut cells = Vec::new();
    let mut ids = Vec::new();
    let mut index = 0;
    for (group_index, group) in groups.iter().enumerate() {
        let left = rows_left(group, fold);
        if !group.value.is_empty() && left > 0 {
            if group.closed {
                let item = ids.len();
                ids.push(fold::header_id(&group.value.to_uppercase()));
                cells.push(Cell::Heading(group_index, Some(item)));
                if !fold.is_open() {
                    index += group.rows.len();
                    continue;
                }
            } else {
                cells.push(Cell::Heading(group_index, None));
            }
        }
        for row in &group.rows {
            let row_index = index;
            index += 1;
            if row.closed && !fold.is_open() {
                continue;
            }
            let item = ids.len();
            ids.push(row.id.clone());
            cells.push(Cell::Row(item, row_index));
        }
    }
    (cells, ids)
}

/// The closed rows the fold hides with no header to count them: under the
/// status order the folded headers carry the count, so there are none.
fn closed_hidden(groups: &[Group], order: Order, fold: Fold) -> usize {
    if order.key == Key::Status || fold.is_open() {
        return 0;
    }
    groups
        .iter()
        .flat_map(|group| &group.rows)
        .filter(|row| row.closed)
        .count()
}

/// The files of the work folder that could not be read, in the order the load
/// reports them.
///
/// The journal and the batches are not a list tab's files — the Overview and
/// the Batches tab name those — so only the work folder's own errors are kept.
fn unreadable_files(work: &Work) -> Vec<&ReadError> {
    let elsewhere: Vec<&str> = work
        .batch_errors()
        .map(|error| error.file.as_str())
        .collect();
    work.errors
        .iter()
        .filter(|error| error.file != ACTIVITY_FILE && !elsewhere.contains(&error.file.as_str()))
        .collect()
}

/// The line naming one file that could not be read: the file, then its error,
/// in at most `width` columns.
fn unreadable_line(error: &ReadError, theme: &Theme, width: usize) -> Line<'static> {
    let name = format!("{}: ", error.file);
    let named = text_width(&name);
    // The name is what the reader looks for; the error gives way to it.
    if named >= width {
        return Line::from(Span::styled(cut_to(&name, width), theme.text.strong));
    }
    Line::from(vec![
        Span::styled(name, theme.text.strong),
        // The message of a file that could not be read is a failure, not
        // secondary text, as it is on the Overview.
        Span::styled(cut_to(&error.error, width - named), theme.semantic.error),
    ])
}

/// The lines a list tab draws for the files of the work folder that could not
/// be read, in at most `height` lines of `width` columns.
///
/// A file that could not be read is never silently left out: every file is
/// named with its error, or — when the pane cannot hold them all — the last
/// line it has says how many the pane does not name. A pane with no line at
/// all has no line to say it in, so it draws nothing. Nothing is drawn when
/// the folder read whole.
pub(crate) fn unreadable_lines(
    work: &Work,
    theme: &Theme,
    width: usize,
    height: usize,
) -> Vec<Line<'static>> {
    let files = unreadable_files(work);
    if files.is_empty() || height == 0 {
        return Vec::new();
    }
    if files.len() <= height {
        return files
            .into_iter()
            .map(|error| unreadable_line(error, theme, width))
            .collect();
    }
    // The pane cannot hold them all: the names it can hold, then the count of
    // the ones it does not name.
    let named = height - 1;
    let mut lines: Vec<Line<'static>> = files
        .iter()
        .take(named)
        .map(|error| unreadable_line(error, theme, width))
        .collect();
    lines.push(unnamed(files.len() - named, width, theme));
    lines
}

/// The line that says how many unreadable files the pane does not name.
///
/// The count is what the pane left out, as the rows' announcement counts the
/// rows the window does not show, and the marker says the names above it are
/// cut. The count is never cut: the words give way to it.
fn unnamed(hidden: usize, width: usize, theme: &Theme) -> Line<'static> {
    let count = hidden.to_string();
    let word = if hidden == 1 {
        " more unreadable file"
    } else {
        " more unreadable files"
    };
    let marker = "… ";
    if text_width(marker) + text_width(&count) + text_width(word) <= width {
        return Line::from(vec![
            Span::styled(marker, theme.text.dim),
            Span::styled(count, theme.text.strong),
            Span::styled(word.to_string(), theme.text.dim),
        ]);
    }
    if text_width(marker) + text_width(&count) <= width {
        return Line::from(vec![
            Span::styled(marker, theme.text.dim),
            Span::styled(count, theme.text.strong),
        ]);
    }
    Line::from(Span::styled(cut_to(&count, width), theme.text.strong))
}

/// The lines a list tab draws when it has no rows: every file that could not
/// be read, named with its error, or `empty` when the folder read whole, in
/// at most `height` lines of `width` columns.
///
/// A tab with no rows cannot say the folder holds nothing while a file in it
/// could not be read — the file may be the very task the tab would list — so
/// it names the files instead. This, with [`unreadable_lines`] and
/// [`state_lines`], is the one rule the four list tabs share.
pub(crate) fn empty_lines(
    work: &Work,
    theme: &Theme,
    width: usize,
    height: usize,
    empty: &'static str,
) -> Vec<Line<'static>> {
    if unreadable_files(work).is_empty() {
        return vec![Line::from(Span::styled(empty, theme.text.dim))];
    }
    unreadable_lines(work, theme, width, height)
}

/// The lines a list tab draws when it has no rows but says why in lines of its
/// own — the filter that matches nothing, the tree with no live work — with
/// the files that could not be read under them, in at most `height` lines of
/// `width` columns.
///
/// A file that could not be read is never silently left out, so the state's own
/// lines give way to it as the rows give way to the names: a pane with no line
/// left for the count keeps its last line for the count. This is the one rule
/// the two such states share.
pub(crate) fn state_lines(
    work: &Work,
    theme: &Theme,
    width: usize,
    height: usize,
    mut state: Vec<Line<'static>>,
) -> Vec<Line<'static>> {
    if unreadable_files(work).is_empty() {
        return state;
    }
    let rest = height.saturating_sub(state.len());
    if rest > 0 {
        state.extend(unreadable_lines(work, theme, width, rest));
        return state;
    }
    // The pane's lines are all the state's: the last one is the count's.
    state.truncate(height.saturating_sub(1));
    state.extend(unreadable_lines(work, theme, width, height.min(1)));
    state
}

/// The pane's title: the tab, and the sort in force — the key the rows are
/// ordered by and the direction they run in.
///
/// The words give way before the key does: a narrow pane drops `sorted by`
/// and keeps the key and its arrow, and a pane narrower still cuts what is
/// left with `…`. The title never runs past the border it sits in.
fn caption(order: Order, width: usize, icons: IconSet) -> String {
    let arrow = if order.reverse { "↑" } else { "↓" };
    let key = order.key.name();
    // The columns the pane's title may take: the border's two columns, the
    // rule segment and the space that lead it, the icon and the two spaces
    // around it, and the space that closes it.
    let room = width.saturating_sub(BORDER + 4 + text_width(Icon::TabTasks.glyph(icons)));
    let full = format!("tasks · sorted by {key} {arrow}");
    if text_width(&full) <= room {
        return full;
    }
    cut_to(&format!("tasks · {key} {arrow}"), room)
}

/// Draw the tab through the window the keys move.
///
/// `selected` is the row the cursor is on: its cells take the selection's
/// paint. The window is settled so the cursor is on a row the pane shows.
/// Returns what the pane had no room to say: the footer carries the counts
/// then.
#[allow(clippy::too_many_arguments)]
pub fn render_view(
    frame: &mut Frame,
    area: Rect,
    work: &Work,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
    view: &mut View,
    order: Order,
    filter: &str,
    now: &str,
    fold: Fold,
) -> Unsaid {
    let block = chrome::pane(
        &caption(order, usize::from(area.width), icons),
        Icon::TabTasks,
        icons,
        false,
        theme,
    );
    if let Some(missing) = work.missing {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled(missing.headline(), theme.semantic.error)),
                Line::from(Span::styled(
                    format!("looked in {}", work.root.display()),
                    theme.text.dim,
                )),
            ])
            .wrap(Wrap { trim: true })
            .block(block),
            area,
        );
        return Unsaid::default();
    }
    let width = usize::from(area.width).saturating_sub(BORDER);
    let height = usize::from(area.height).saturating_sub(BORDER);
    if work.tasks.is_empty() {
        frame.render_widget(
            Paragraph::new(empty_lines(work, theme, width, height, "no tasks yet")).block(block),
            area,
        );
        return Unsaid::default();
    }
    let groups = groups(work, order, filter, now);
    if groups.is_empty() {
        // Only the filter empties the tab: a folder with no tasks was named above.
        // The file that could not be read may be the task the filter would
        // match, so it is named here too.
        let lines = state_lines(
            work,
            theme,
            width,
            height,
            vec![
                Line::from(Span::styled(
                    cut_to("no task matches", width),
                    theme.text.dim,
                )),
                Line::from(Span::styled(
                    cut_to(&format!("/ {filter}"), width),
                    theme.text.normal,
                )),
            ],
        );
        frame.render_widget(Paragraph::new(lines).block(block), area);
        return Unsaid::default();
    }
    let columns = Columns::of(&groups);
    let rows: Vec<&Row> = groups.iter().flat_map(|group| group.rows.iter()).collect();
    let (line_cells, ids) = cells(&groups, fold);
    // The unreadable files are drawn under the rows, and the rows give way to
    // them: a file that could not be read is never silently left out. The row
    // that counts the closed rows the fold hides is drawn under the rows too,
    // and the rows give way to it; a pane with no line for it leaves the
    // count to the footer.
    let unreadable = unreadable_lines(work, theme, width, height);
    let room = height.saturating_sub(unreadable.len());
    let closed = closed_hidden(&groups, order, fold);
    let closed_row = (closed > 0 && room > 0).then(|| fold::hidden(closed, width, theme));
    let rows_height = room.saturating_sub(usize::from(closed_row.is_some()));
    let (mut rows_drawn, announced) = view.draw(&ids, selected, |first| {
        window(
            &groups,
            &rows,
            &line_cells,
            &ids,
            columns,
            width,
            rows_height,
            theme,
            icons,
            selected,
            fold,
            first,
        )
    });
    rows_drawn.extend(closed_row);
    rows_drawn.extend(unreadable);
    frame.render_widget(
        Paragraph::new(rows_drawn)
            .wrap(Wrap { trim: false })
            .block(block),
        area,
    );
    let hidden = ids.len().saturating_sub(view.page());
    Unsaid {
        rows: (hidden > 0 && !announced).then_some(hidden),
        closed: (closed > 0 && room == 0).then_some(closed),
    }
}

/// The lines of the tab from the cursor's row at `first`, each with the row it
/// belongs to, whether the pane announced what it hides, the rows they show,
/// and whether the window may stop there.
///
/// The announcement sits at the foot of the pane and names what the window
/// leaves out, group by group under a categorical order and as one count
/// under a flat one. The rows give way to it: the window keeps the most rows
/// that leave the announcement whole, and a pane too short for that cuts it
/// with `…`. The window starts with the heading of the first row's group when
/// the row opens that group.
#[allow(clippy::too_many_arguments)]
fn window(
    groups: &[Group],
    rows: &[&Row],
    lines: &[Cell],
    ids: &[String],
    columns: Columns,
    width: usize,
    height: usize,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
    fold: Fold,
    first: usize,
) -> (Lines, bool, Vec<usize>, bool) {
    if height == 0 {
        return (Lines::default(), false, Vec::new(), false);
    }
    let total = ids.len();
    let at = lines.iter().position(|cell| cell.item() == Some(first));
    // A group the fold has folded away: its header stands alone.
    let folded = |group: usize| groups[group].closed && !fold.is_open();
    let draw = |capacity: usize| {
        // The window starts with the heading of the first row's group when
        // the row opens that group and the pane has a line for both: a
        // one-line pane draws the row alone, so the cursor is on a row it
        // shows.
        let start = match at {
            Some(at) if capacity > 1 && at > 0 && matches!(lines[at - 1], Cell::Heading(..)) => {
                at - 1
            }
            Some(at) => at,
            None => 0,
        };
        let mut taken: Vec<Cell> = lines[start..].iter().take(capacity).copied().collect();
        // A heading is drawn with a row under it, or not at all — unless the
        // fold folded its rows away.
        if matches!(taken.last(), Some(Cell::Heading(group, _)) if !folded(*group)) {
            taken.pop();
        }
        // A window with no row of the cursor in it draws nothing: its
        // headings would stand over nothing.
        if taken.iter().all(|cell| cell.item().is_none()) {
            taken.clear();
        }
        let mut out = Lines::default();
        let mut shown = Vec::new();
        for cell in taken {
            match cell {
                Cell::Heading(index, item) => {
                    let group = &groups[index];
                    match item {
                        // The header of a group the fold can fold is a row of
                        // the cursor, barred and painted like one.
                        Some(item) => {
                            let line = fold::header(
                                &group.value.to_uppercase(),
                                group.rows.len(),
                                fold.is_open(),
                                width.saturating_sub(view::BAR),
                                group_style(group, theme),
                                theme,
                            );
                            let selected = selected == Some(ids[item].as_str());
                            out.push(
                                view::barred(line, width, selected, icons, theme),
                                Some(item),
                            );
                            shown.push(item);
                        }
                        None => out.push(heading(group, fold, width, theme), None),
                    }
                }
                Cell::Row(item, index) => {
                    out.push(
                        row_line(rows[index], width, columns, icons, theme, selected),
                        Some(item),
                    );
                    shown.push(item);
                }
            }
        }
        (out, shown)
    };
    let (out, shown) = draw(height);
    if shown.len() == total {
        return (out, false, shown, true);
    }
    if height == 1 {
        return (out, false, shown, false);
    }
    // The most rows, from the top, that leave the announcement whole, and at
    // least one row: a window of headings alone draws no row to keep. When no
    // such window is whole, the rows give the announcement one line and it is
    // cut.
    let announce_within = |capacity: usize| {
        let (mut out, shown) = draw(capacity);
        let room = height - out.len();
        let (said, cut) = foot(
            groups,
            lines,
            &shown,
            total - shown.len(),
            width,
            room,
            theme,
        );
        let announced = !said.is_empty();
        out.extend(said, None);
        (out, announced, shown, cut)
    };
    let (out, announced, shown, _) = (1..height)
        .rev()
        .map(&announce_within)
        .find(|(_, _, shown, cut)| !cut && !shown.is_empty())
        .unwrap_or_else(|| announce_within(height - 1));
    (out, announced, shown, true)
}

/// The announcement at the foot of the window, in at most `room` lines: the
/// groups the window leaves out with their counts, or under a flat order the
/// count of hidden rows. Returns the lines and whether they are cut.
///
/// The count is of the rows the window leaves out, never of the rows the fold
/// hides. A group the fold keeps out of the tab is left out of the
/// announcement while its header is on screen — the header counts its rows —
/// and named with all of them when the header is out of view too, since
/// nothing else on screen says how many it has.
fn foot(
    groups: &[Group],
    lines: &[Cell],
    shown: &[usize],
    hidden: usize,
    width: usize,
    room: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, bool) {
    if groups.iter().all(|group| group.value.is_empty()) {
        return (vec![announcement(hidden, width, theme)], false);
    }
    // Each group's rows in the tab and in the window, and whether its header
    // is drawn. The lines run group by group, so a row belongs to the heading
    // before it.
    let mut in_tab = vec![0usize; groups.len()];
    let mut in_view = vec![0usize; groups.len()];
    let mut header_shown = vec![false; groups.len()];
    let mut current = 0;
    for cell in lines {
        match *cell {
            Cell::Heading(group, item) => {
                current = group;
                header_shown[group] = item.is_some_and(|item| shown.contains(&item));
            }
            Cell::Row(item, _) => {
                in_tab[current] += 1;
                if shown.contains(&item) {
                    in_view[current] += 1;
                }
            }
        }
    }
    let omitted: Vec<announce::Group> = groups
        .iter()
        .enumerate()
        .filter_map(|(index, group)| {
            let count = if in_tab[index] > 0 {
                in_tab[index] - in_view[index]
            } else if group.closed && !header_shown[index] {
                group.rows.len()
            } else {
                return None;
            };
            Some(announce::Group {
                label: group.value.to_uppercase(),
                style: group_style(group, theme),
                count,
                dropped: false,
            })
        })
        .collect();
    announce::lines(&omitted, width, room, theme)
}

/// The paint of a group's label: a status group takes its phase's colour, the
/// cancelled group the dim of an overlay's word, any other group the plain
/// text.
fn group_style(group: &Group, theme: &Theme) -> Style {
    match group.status {
        Some(status) => phase_style(theme, status),
        None if group.closed => theme.text.dim,
        None => theme.text.normal,
    }
}

/// The heading of a group the fold cannot fold: its value in capitals, and the
/// count of the rows it draws as a badge.
///
/// The count is never cut. When the pane is too narrow for the whole heading
/// the value gives way first, and a count never shows without its value.
fn heading(group: &Group, fold: Fold, width: usize, theme: &Theme) -> Line<'static> {
    let label = group.value.to_uppercase();
    let count = rows_left(group, fold);
    let digits = count.to_string();
    let style = group_style(group, theme);
    let separator = "  ";
    let fixed = text_width(separator) + text_width(&digits);
    if width >= text_width(&label) + fixed {
        return Line::from(vec![
            Span::styled(label, style),
            Span::raw(separator),
            chrome::badge(count, theme),
        ]);
    }
    if width > fixed {
        return Line::from(vec![
            Span::styled(cut_to(&label, width - fixed), style),
            Span::raw(separator),
            chrome::badge(count, theme),
        ]);
    }
    if width >= text_width(&digits) {
        return Line::from(chrome::badge(count, theme));
    }
    Line::from(Span::styled(cut_to(&label, width), style))
}

/// The announcement: how many rows the window does not show.
fn announcement(hidden: usize, width: usize, theme: &Theme) -> Line<'static> {
    let count = hidden.to_string();
    if text_width(&count) + text_width(" hidden") <= width {
        return Line::from(vec![
            Span::styled(count, theme.text.strong),
            Span::styled(" hidden".to_string(), theme.text.dim),
        ]);
    }
    Line::from(Span::styled(cut_to(&count, width), theme.text.strong))
}

/// A row, barred: the selection bar, then the row in the columns after it.
fn row_line(
    row: &Row,
    width: usize,
    columns: Columns,
    icons: IconSet,
    theme: &Theme,
    selected: Option<&str>,
) -> Line<'static> {
    let selected = selected == Some(row.id.as_str());
    // The bar gives way before the id is cut, as the Needs you row does.
    if width < view::BAR + columns.id {
        let line = row_line_plain(row, width, columns, icons, theme);
        return if selected {
            selected_line(line, width, theme)
        } else {
            line
        };
    }
    let line = row_line_plain(row, width - view::BAR, columns, icons, theme);
    view::barred(line, width, selected, icons, theme)
}

/// A row in its own paint, before the selection.
///
/// The columns give way whole, in order: the parent suffix, then the value of
/// the sort key with the overlay words that follow it. The title keeps
/// `MIN_TITLE` columns before either gives way. The id is never cut while a
/// row can show it whole.
///
/// The right column is one column for every row: its width is the widest
/// overlay words the tab draws, so no row gives up its status word alone.
fn row_line_plain(
    row: &Row,
    width: usize,
    columns: Columns,
    icons: IconSet,
    theme: &Theme,
) -> Line<'static> {
    let icon = Icon::for_status(row.status.as_str()).expect("every status has a phase icon");
    let head = LEAD + columns.id + GAP;
    let suffix = row
        .parent
        .as_ref()
        .map(|parent| format!("{} {parent}", Icon::Parent.glyph(icons)));
    let suffix_width = suffix.as_ref().map_or(0, |suffix| GAP + text_width(suffix));
    let value_width = GAP + columns.value + columns.overlay + MARGIN;
    for (with_suffix, with_value) in [(true, true), (false, true), (false, false)] {
        let tail =
            if with_suffix { suffix_width } else { 0 } + if with_value { value_width } else { 0 };
        let Some(title) = width.checked_sub(head + tail) else {
            continue;
        };
        if title < MIN_TITLE && (with_suffix || with_value) {
            continue;
        }
        let mut spans = vec![
            Span::raw(" "),
            Span::styled(icon.glyph(icons), phase_style(theme, row.status)),
            Span::raw(" "),
            Span::styled(
                pad(&cut_to(&row.id, columns.id), columns.id),
                theme.text.strong,
            ),
            Span::raw(" ".repeat(GAP)),
            Span::styled(pad(&cut_to(&row.title, title), title), theme.text.normal),
        ];
        if let Some(suffix) = suffix.as_ref().filter(|_| with_suffix) {
            spans.push(Span::raw(" ".repeat(GAP)));
            spans.push(Span::styled(suffix.clone(), theme.text.dim));
        }
        if with_value {
            spans.push(Span::raw(" ".repeat(GAP)));
            spans.push(Span::styled(
                format!("{:>width$}", row.value, width = columns.value),
                theme.text.dim,
            ));
            if !row.overlay.is_empty() {
                spans.push(Span::styled(row.overlay.clone(), theme.text.dim));
            }
            // The column is the widest overlay's: a row with narrower words
            // pads to it, so every status word ends on the same column.
            let pad = columns.overlay.saturating_sub(text_width(&row.overlay));
            if pad > 0 {
                spans.push(Span::raw(" ".repeat(pad)));
            }
            spans.push(Span::raw(" ".repeat(MARGIN)));
        }
        return Line::from(spans);
    }
    // Nothing but the id fits.
    Line::from(Span::styled(cut_to(&row.id, width), theme.text.strong))
}

#[cfg(test)]
mod tests {
    use super::*;
    use coding_crew_theme::Preset;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    /// The instant every test reads a claim's lease at.
    const NOW: &str = "2026-11-19T08:00:00Z";

    /// A task in a status, with a priority and an effort.
    fn task(id: &str, status: Status, priority: Priority, effort: Effort) -> Task {
        let mut task = Task::new(id, format!("title of {id}"));
        task.status = status;
        task.meta.priority = priority;
        task.meta.effort = effort;
        task.created = format!("2026-11-{:02}T09:00:00Z", id.len() + 10);
        task.updated = "2026-11-21T10:00:00Z".to_string();
        task
    }

    /// Every status, once, with the ids TSK01 to TSK08 in order.
    fn every_status() -> Work {
        let tasks = [
            Status::Draft,
            Status::Groomed,
            Status::Approved,
            Status::Executing,
            Status::CodeReview,
            Status::Remediating,
            Status::NeedsHuman,
            Status::Done,
        ]
        .into_iter()
        .enumerate()
        .map(|(index, status)| {
            task(
                &format!("TSK{:02}", index + 1),
                status,
                Priority::Normal,
                Effort::Medium,
            )
        })
        .collect();
        Work {
            tasks,
            ..Work::default()
        }
    }

    fn by(key: Key) -> Order {
        Order {
            key,
            reverse: false,
        }
    }

    /// The fold that shows closed work: the tests that read every row draw
    /// with it.
    fn open() -> Fold {
        let mut fold = Fold::default();
        fold.toggle();
        fold
    }

    fn ids(work: &Work, order: Order) -> Vec<String> {
        row_ids(work, order, "", NOW, open())
    }

    fn theme() -> Theme {
        Theme::preset(Preset::Dark)
    }

    /// The tab drawn at a size, as plain text.
    fn draw(
        work: &Work,
        order: Order,
        width: u16,
        height: u16,
        selected: Option<&str>,
    ) -> Vec<String> {
        draw_filtered(work, order, width, height, selected, "")
    }

    /// The tab drawn at a size through a filter, as plain text.
    fn draw_filtered(
        work: &Work,
        order: Order,
        width: u16,
        height: u16,
        selected: Option<&str>,
        filter: &str,
    ) -> Vec<String> {
        draw_with(work, order, width, height, selected, filter, open())
    }

    /// The tab drawn at a size through a filter and a fold, as plain text.
    fn draw_with(
        work: &Work,
        order: Order,
        width: u16,
        height: u16,
        selected: Option<&str>,
        filter: &str,
        fold: Fold,
    ) -> Vec<String> {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("a terminal");
        let mut view = View::default();
        let theme = theme();
        terminal
            .draw(|frame| {
                let area = frame.area();
                render_view(
                    frame,
                    area,
                    work,
                    &theme,
                    IconSet::Unicode,
                    selected,
                    &mut view,
                    order,
                    filter,
                    NOW,
                    fold,
                );
            })
            .expect("a frame");
        let buffer = terminal.backend().buffer().clone();
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect()
    }

    /// The rows of a flat list of lines drawn with no heading and no bar, for
    /// the width checks.
    fn plain_lines(work: &Work, order: Order, width: usize, icons: IconSet) -> Vec<Line<'static>> {
        let groups = groups(work, order, "", NOW);
        let columns = Columns::of(&groups);
        groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .map(|row| row_line(row, width, columns, icons, &theme(), None))
            .collect()
    }

    fn line_width(line: &Line<'_>) -> usize {
        line.spans
            .iter()
            .map(|span| text_width(&span.content))
            .sum()
    }

    #[test]
    fn every_task_is_a_row_in_every_status() {
        // Drafts and finished tasks are rows too: the tab is the index.
        let work = every_status();
        let shown = ids(&work, by(Key::Id));
        assert_eq!(shown.len(), 8, "{shown:?}");
        assert_eq!(shown.first().map(String::as_str), Some("TSK01"));
        assert!(shown.contains(&"TSK08".to_string()));
    }

    #[test]
    fn the_id_order_counts_numbers_by_value() {
        // TSK10 comes before TSK100, in the id order and in the tie-break of
        // every other key.
        let mut work = every_status();
        work.tasks = ["TSK100", "TSK11", "TSK10", "TSK09"]
            .into_iter()
            .map(|id| task(id, Status::Approved, Priority::Normal, Effort::Medium))
            .collect();
        assert_eq!(
            ids(&work, by(Key::Id)),
            ["TSK09", "TSK10", "TSK11", "TSK100"]
        );
        assert_eq!(
            ids(&work, by(Key::Status)),
            ["TSK09", "TSK10", "TSK11", "TSK100"]
        );
    }

    #[test]
    fn the_default_order_is_the_status_ascending() {
        // A window that is given no order opens on the lifecycle, closed work
        // folded under its headers: live work first.
        let order = Order::default();
        assert_eq!(order.key, Key::Status);
        assert!(!order.reverse);
    }

    #[test]
    fn sort_indicator_names_key_and_direction() {
        // The pane's title names the sort in force, so the order is not only
        // implied by the right-hand column: every key, both directions, at
        // the three widths the sweep reads.
        let work = every_status();
        for key in Key::ALL {
            for reverse in [false, true] {
                let order = Order { key, reverse };
                let arrow = if reverse { "↑" } else { "↓" };
                let named = format!("sorted by {} {arrow}", key.name());
                for width in [40u16, 60, 100] {
                    let text = draw(&work, order, width, 12, None);
                    let joined = text.join("\n");
                    assert!(
                        joined.contains(&named),
                        "{order:?} at {width} does not name {named:?}:\n{joined}"
                    );
                    for line in &text {
                        assert!(text_width(line) <= usize::from(width), "{line:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_narrow_pane_cuts_the_sort_indicator_and_keeps_the_border() {
        // The words give way before the key does, and the title never runs
        // past the border it sits in.
        let work = every_status();
        let order = Order {
            key: Key::Priority,
            reverse: true,
        };
        for width in 1..=40u16 {
            let text = draw(&work, order, width, 6, None);
            for line in &text {
                assert!(
                    text_width(line) <= usize::from(width),
                    "at {width}: {line:?}"
                );
            }
            let title = text.first().expect("the pane's border");
            if width >= 4 {
                assert!(
                    title.ends_with('╮'),
                    "the title ran over the border at {width}: {title:?}"
                );
            }
        }
        // Wide enough for the key and its arrow, too narrow for `sorted by`:
        // the words give way and the sort is still named.
        let narrow = draw(&work, order, 26, 6, None).join("\n");
        assert!(narrow.contains("tasks · priority ↑"), "{narrow}");
        // Narrower still: what is left is cut, and marked as cut.
        let cut = draw(&work, order, 20, 6, None).join("\n");
        assert!(cut.contains("tasks · prio…"), "{cut}");
    }

    #[test]
    fn stamps_sort_by_the_instant_they_name_and_by_text_when_they_tie() {
        // `2026-11-02T09:00Z` is the instant `2026-11-02T09:00:30Z`
        // precedes, though the text sorts the other way: `Z` follows `:`.
        let stamped = |id: &str, created: &str, updated: &str| {
            let mut task = task(id, Status::Approved, Priority::Normal, Effort::Medium);
            task.created = created.to_string();
            task.updated = updated.to_string();
            task
        };
        let work = Work {
            tasks: vec![
                stamped("TSK01", "2026-11-02T09:00Z", "2026-11-02T09:00:30Z"),
                stamped("TSK02", "2026-11-02T09:00:30Z", "2026-11-02T09:00Z"),
                // The same instant, written two ways: the text decides.
                stamped("TSK03", "2026-11-02T09:00:00Z", "2026-11-02T09:00:00Z"),
            ],
            ..Work::default()
        };
        assert_eq!(
            ids(&work, by(Key::Created)),
            ["TSK03", "TSK01", "TSK02"],
            "created is ordered by instant"
        );
        assert_eq!(
            ids(&work, by(Key::Updated)),
            ["TSK03", "TSK02", "TSK01"],
            "updated is ordered by instant, and by text when the instants tie"
        );
        // A stamp that is not one is ordered by its text, and never panics.
        let mut broken = stamped("TSK01", "2026-11-02T09:00Z", "2026-11-02T09:00:30Z");
        broken.created = "not a stamp".to_string();
        let broken = Work {
            tasks: vec![
                broken,
                stamped("TSK02", "2026-11-02T09:00:30Z", "2026-11-02T09:00Z"),
            ],
            ..Work::default()
        };
        assert_eq!(ids(&broken, by(Key::Created)), ["TSK02", "TSK01"]);
    }

    #[test]
    fn date_sort_is_a_total_order() {
        // The comparator is a total order, so the sort cannot be handed a
        // cycle. Three stamps: two instants and a malformed one that sorts
        // between them as text.
        let a = "2026-11-02T09:00Z";
        let b = "2026-11-02T09:00:30Z";
        let c = "2026-11-02T09:00:5";
        assert_eq!(by_stamp(a, b), Ordering::Less, "the instant decides");
        assert_eq!(by_stamp(b, a), Ordering::Greater);
        assert_eq!(by_stamp(a, a), Ordering::Equal);
        // A malformed stamp sorts after every stamp, and among themselves by
        // their text: no pair of them is incomparable.
        assert_eq!(by_stamp(c, a), Ordering::Greater);
        assert_eq!(by_stamp(a, c), Ordering::Less);
        assert_eq!(by_stamp(c, b), Ordering::Greater);
        assert_eq!(by_stamp("not a stamp", c), Ordering::Greater);
        // The order is antisymmetric and transitive over every triple of these
        // stamps, whichever way round they are compared: on the old comparator
        // a < b, b < c and c < a were a cycle the sort may panic on.
        let stamps = [a, b, c, "not a stamp", "2026-11-02T09:00:00Z"];
        for one in stamps {
            for other in stamps {
                assert_eq!(
                    by_stamp(one, other),
                    by_stamp(other, one).reverse(),
                    "{one:?} against {other:?} is not antisymmetric"
                );
                for third in stamps {
                    // Transitivity, in both directions: when one does not
                    // follow other and other does not follow third, one never
                    // follows third.
                    if by_stamp(one, other) != Ordering::Greater
                        && by_stamp(other, third) != Ordering::Greater
                    {
                        assert_ne!(
                            by_stamp(one, third),
                            Ordering::Greater,
                            "{one:?} < {other:?} < {third:?} is a cycle"
                        );
                    }
                }
            }
        }
        // And the sort itself: a slice long enough to leave the small sort,
        // every third stamp malformed, sorts without a panic.
        let mut many: Vec<String> = (0..300)
            .map(|index| match index % 3 {
                0 => format!("2026-11-{:02}T09:00:{:02}Z", index % 28 + 1, index % 60),
                1 => format!("2026-11-{:02}T09:00:5", index % 28 + 1),
                _ => "not a stamp".to_string(),
            })
            .collect();
        many.sort_by(|one, other| by_stamp(one, other));
        let sorted: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(
            sorted
                .windows(2)
                .all(|pair| by_stamp(pair[0], pair[1]) != Ordering::Greater),
            "{sorted:?}"
        );
    }

    #[test]
    fn o_cycles_every_key_and_returns_to_the_first() {
        let mut order = by(Key::Id);
        let mut seen = Vec::new();
        for _ in 0..Key::ALL.len() {
            seen.push(order.key);
            order = order.cycled();
        }
        assert_eq!(seen, Key::ALL);
        assert_eq!(order.key, Key::Id, "six presses come back to the id");
        // The window opens on the status: the cycle comes back to it too.
        let mut back = Order::default();
        for _ in 0..Key::ALL.len() {
            back = back.cycled();
        }
        assert_eq!(back, Order::default());
    }

    #[test]
    fn o_keeps_the_direction_and_big_o_keeps_the_key() {
        let order = Order {
            key: Key::Priority,
            reverse: true,
        };
        assert_eq!(order.cycled().key, Key::Effort);
        assert!(order.cycled().reverse, "o changed the direction");
        let reversed = Order::default().reversed();
        assert_eq!(reversed.key, Key::Status);
        assert!(reversed.reverse);
        assert!(!reversed.reversed().reverse, "O is its own undo");
    }

    #[test]
    fn ties_break_by_id_whatever_the_direction() {
        // Two tasks in one status: the id decides their order, forwards and
        // back, so the order is stable.
        let work = Work {
            tasks: vec![
                task("TSK02", Status::Groomed, Priority::High, Effort::Small),
                task("TSK01", Status::Groomed, Priority::High, Effort::Small),
            ],
            ..Work::default()
        };
        let forward = ids(
            &work,
            Order {
                key: Key::Priority,
                reverse: false,
            },
        );
        let back = ids(
            &work,
            Order {
                key: Key::Priority,
                reverse: true,
            },
        );
        assert_eq!(forward, ["TSK01", "TSK02"]);
        assert_eq!(back, ["TSK01", "TSK02"]);
    }

    #[test]
    fn status_runs_in_the_lifecycle_order() {
        let work = every_status();
        let by_status: Vec<String> = ids(&work, by(Key::Status))
            .into_iter()
            .filter(|id| !fold::is_header(id))
            .collect();
        assert_eq!(
            by_status,
            [
                "TSK01", "TSK02", "TSK03", "TSK04", "TSK05", "TSK06", "TSK07", "TSK08"
            ],
            "draft first, done last"
        );
        let back = ids(
            &work,
            Order {
                key: Key::Status,
                reverse: true,
            },
        );
        assert_eq!(back.last().map(String::as_str), Some("TSK01"));
    }

    #[test]
    fn priority_and_effort_run_in_their_own_order() {
        let work = Work {
            tasks: vec![
                task("TSK01", Status::Draft, Priority::Low, Effort::Large),
                task("TSK02", Status::Draft, Priority::Urgent, Effort::Small),
                task("TSK03", Status::Draft, Priority::Normal, Effort::Medium),
            ],
            ..Work::default()
        };
        assert_eq!(ids(&work, by(Key::Priority)), ["TSK02", "TSK03", "TSK01"]);
        assert_eq!(ids(&work, by(Key::Effort)), ["TSK02", "TSK03", "TSK01"]);
    }

    #[test]
    fn a_categorical_order_groups_under_headings_and_a_flat_one_does_not() {
        let mut work = every_status();
        work.tasks.push(task(
            "TSK09",
            Status::Done,
            Priority::Normal,
            Effort::Medium,
        ));
        let grouped = groups(&work, by(Key::Status), "", NOW);
        assert_eq!(grouped.len(), 8, "one group per status present");
        let done = grouped
            .iter()
            .find(|group| group.value == "done")
            .expect("done");
        assert_eq!(done.rows.len(), 2);
        assert_eq!(done.status, Some(Status::Done));
        let flat = groups(&work, by(Key::Id), "", NOW);
        assert_eq!(flat.len(), 1, "a flat order has one group");
        assert!(flat[0].value.is_empty(), "and no heading");
        assert_eq!(cells(&flat, open()).0.len(), 9, "nine rows, no headings");
        assert_eq!(
            cells(&grouped, open()).0.len(),
            9 + 8,
            "nine rows and eight headings"
        );
    }

    #[test]
    fn the_right_column_is_the_value_of_the_key_in_force() {
        let work = every_status();
        let value_of = |key: Key, id: &str| {
            groups(&work, by(key), "", NOW)
                .into_iter()
                .flat_map(|group| group.rows)
                .find(|row| row.id == id)
                .map(|row| row.value)
                .expect("the row")
        };
        assert_eq!(value_of(Key::Id, "TSK04"), "executing", "by id: the status");
        assert_eq!(value_of(Key::Status, "TSK04"), "executing");
        assert_eq!(value_of(Key::Created, "TSK04"), "2026-11-15");
        assert_eq!(value_of(Key::Updated, "TSK04"), "2026-11-21");
        assert_eq!(value_of(Key::Priority, "TSK04"), "normal");
        assert_eq!(value_of(Key::Effort, "TSK04"), "M");
    }

    #[test]
    fn a_subtask_is_a_flat_row_with_its_parent_in_the_suffix() {
        let mut child = task("TSK05", Status::Approved, Priority::Normal, Effort::Small);
        child.parent = Some("TSK03".to_string());
        let work = Work {
            tasks: vec![
                task("TSK03", Status::Approved, Priority::Normal, Effort::Large),
                child,
            ],
            ..Work::default()
        };
        let text = draw(&work, by(Key::Id), 100, 8, None).join("\n");
        let row = text
            .lines()
            .find(|line| line.contains("TSK05"))
            .expect("the subtask row");
        assert!(row.contains("↑ TSK03"), "no parent suffix: {row}");
        // Flat: the subtask is not indented under its parent.
        let parent = text
            .lines()
            .find(|line| line.contains("TSK03"))
            .expect("the parent row");
        assert!(
            !parent.contains("→"),
            "the parent carries a suffix: {parent}"
        );
    }

    #[test]
    fn a_cancelled_task_reads_its_status_with_the_overlay_beside_it() {
        // The status word stays, and the overlay word follows it dimmed: a
        // cancelled task cannot be taken for one that is moving.
        let mut cancelled = task("TSK01", Status::Approved, Priority::Normal, Effort::Medium);
        cancelled.overlays.cancelled = Some(coding_crew_core::Overlay {
            reason: "obsolete".into(),
            by: "human".into(),
            at: "2026-11-30T15:40:25Z".into(),
            ..coding_crew_core::Overlay::default()
        });
        let work = Work {
            tasks: vec![
                cancelled,
                task("TSK02", Status::Approved, Priority::Normal, Effort::Medium),
            ],
            ..Work::default()
        };
        let line = plain_lines(&work, by(Key::Id), 100, IconSet::Unicode)
            .into_iter()
            .next()
            .expect("the row");
        let text: String = line
            .spans
            .iter()
            .map(|span| span.content.to_string())
            .collect();
        assert!(text.contains("approved · cancelled"), "{text}");
        // The overlay word is its own span, dimmed, after the status word.
        let overlay = line
            .spans
            .iter()
            .find(|span| span.content.as_ref() == " · cancelled")
            .expect("the overlay word");
        assert_eq!(overlay.style, theme().text.dim, "{overlay:?}");
        // A task with no overlay is the row it was.
        let plain = plain_lines(&work, by(Key::Id), 100, IconSet::Unicode)
            .into_iter()
            .nth(1)
            .expect("the row");
        let text: String = plain
            .spans
            .iter()
            .map(|span| span.content.to_string())
            .collect();
        assert!(text.contains("approved"), "{text}");
        assert!(!text.contains("cancelled"), "{text}");
        // The overlay words belong to the status: under another sort key the
        // right column is that key's value, and says nothing of the overlay.
        let by_priority = plain_lines(&work, by(Key::Priority), 100, IconSet::Unicode);
        for line in by_priority {
            let text: String = line
                .spans
                .iter()
                .map(|span| span.content.to_string())
                .collect();
            assert!(!text.contains("cancelled"), "{text}");
        }
    }

    #[test]
    fn the_right_column_gives_way_as_a_column_and_keeps_the_status_words_aligned() {
        // The overlay words belong to the column, so its width is the widest
        // of them: every row's status word ends on the same column, and a
        // pane too narrow for the column drops it for every row at once. A
        // held task never loses its status word while its neighbours keep
        // theirs — it would read as the plain status the overlay words exist
        // to mark.
        let overlay = || coding_crew_core::Overlay {
            reason: "held on purpose".into(),
            by: "human".into(),
            at: "2026-11-30T15:40:25Z".into(),
            ..coding_crew_core::Overlay::default()
        };
        let mut cancelled = task("TSK01", Status::Approved, Priority::Normal, Effort::Medium);
        cancelled.overlays.cancelled = Some(overlay());
        let mut blocked = task("TSK02", Status::Approved, Priority::Normal, Effort::Medium);
        blocked.overlays.blocked = Some(overlay());
        let work = Work {
            tasks: vec![
                cancelled,
                blocked,
                task("TSK03", Status::Approved, Priority::Normal, Effort::Medium),
            ],
            ..Work::default()
        };
        let text_of = |line: &Line<'_>| -> String {
            line.spans
                .iter()
                .map(|span| span.content.to_string())
                .collect()
        };
        for width in 1..=100usize {
            let lines = plain_lines(&work, by(Key::Id), width, IconSet::Unicode);
            let shown: Vec<bool> = lines
                .iter()
                .map(|line| text_of(line).contains("approved"))
                .collect();
            assert!(
                shown.iter().all(|shown| *shown) || shown.iter().all(|shown| !*shown),
                "at {width} the right column gives way row by row: {lines:?}"
            );
        }
        // Aligned: at a width that holds the whole column, every status word
        // ends on the same column, whatever overlay words follow it.
        let lines = plain_lines(&work, by(Key::Id), 80, IconSet::Unicode);
        let ends: Vec<usize> = lines
            .iter()
            .map(|line| {
                let text = text_of(line);
                text.find("approved").expect("the status word") + "approved".len()
            })
            .collect();
        assert!(
            ends.windows(2).all(|pair| pair[0] == pair[1]),
            "the status words are ragged: {ends:?}"
        );
        assert_eq!(ends.len(), 3, "every row keeps its status word");
    }

    #[test]
    fn every_row_fits_its_width_at_every_column_and_icon_set() {
        // The sweep's rule: no row is wider than the pane, at any width, for
        // any sort key, in either icon set.
        let mut work = every_status();
        let mut child = task("TSK09", Status::Done, Priority::Urgent, Effort::Large);
        child.parent = Some("TSK01".to_string());
        child.title = "a much longer title that will not fit in the narrow columns at all".into();
        work.tasks.push(child);
        // A task carrying every overlay: its status reads with all three
        // words, the widest right column the tab draws.
        let mut held = task("TSK10", Status::Approved, Priority::Normal, Effort::Medium);
        for overlay in [
            &mut held.overlays.blocked,
            &mut held.overlays.deferred,
            &mut held.overlays.cancelled,
        ] {
            *overlay = Some(coding_crew_core::Overlay {
                reason: "held on purpose".into(),
                by: "human".into(),
                at: "2026-11-30T15:40:25Z".into(),
                ..coding_crew_core::Overlay::default()
            });
        }
        work.tasks.push(held);
        let mut order = Order::default();
        for _ in 0..Key::ALL.len() {
            for reverse in [false, true] {
                let at = Order { reverse, ..order };
                for icons in IconSet::ALL {
                    for width in 1..=120usize {
                        for line in plain_lines(&work, at, width, icons) {
                            assert!(
                                line_width(&line) <= width,
                                "{at:?} at {width}: {} columns",
                                line_width(&line)
                            );
                        }
                    }
                }
            }
            order = order.cycled();
        }
    }

    #[test]
    fn a_wide_row_shows_the_id_the_title_the_value_and_the_parent() {
        let mut child = task("TSK09", Status::Done, Priority::Urgent, Effort::Large);
        child.parent = Some("TSK01".to_string());
        let work = Work {
            tasks: vec![child],
            ..Work::default()
        };
        let line = plain_lines(&work, by(Key::Priority), 100, IconSet::Unicode)
            .into_iter()
            .next()
            .expect("the row");
        let text: String = line
            .spans
            .iter()
            .map(|span| span.content.to_string())
            .collect();
        assert!(text.contains("TSK09"), "{text}");
        assert!(text.contains("title of TSK09"), "{text}");
        assert!(text.contains("urgent"), "{text}");
        assert!(text.contains("↑ TSK01"), "{text}");
    }

    #[test]
    fn a_heading_names_its_value_and_counts_its_rows() {
        let work = every_status();
        let grouped = groups(&work, by(Key::Status), "", NOW);
        let done = grouped
            .iter()
            .find(|group| group.value == "done")
            .expect("done");
        let text: String = heading(done, open(), 40, &theme())
            .spans
            .iter()
            .map(|span| span.content.to_string())
            .collect();
        assert_eq!(text, "DONE  1");
        let narrow: String = heading(done, open(), 4, &theme())
            .spans
            .iter()
            .map(|span| span.content.to_string())
            .collect();
        assert!(text_width(&narrow) <= 4, "{narrow:?}");
        assert!(
            narrow.ends_with('1'),
            "a narrow heading loses its count: {narrow:?}"
        );
    }

    #[test]
    fn the_window_follows_the_cursor_and_announces_what_it_hides() {
        let work = every_status();
        // Eight rows in a pane with room for three: the cursor's row is
        // drawn, and the foot says how many rows are hidden.
        let text = draw(&work, by(Key::Id), 40, 5, Some("TSK07"));
        let joined = text.join("\n");
        assert!(
            joined.contains("TSK07"),
            "the cursor's row is not drawn:\n{joined}"
        );
        assert!(joined.contains("hidden"), "nothing is announced:\n{joined}");
        for line in &text {
            assert!(text_width(line) <= 40, "{line:?}");
        }
    }

    #[test]
    fn a_categorical_sort_names_the_groups_it_hides() {
        // Eight groups of one row each, sorted by status, in a pane with room
        // for three rows: the cursor's row is drawn, and the foot names the
        // group it leaves out with its count, not the flat count of the rows.
        let work = every_status();
        let text = draw(&work, by(Key::Status), 40, 5, Some("TSK04"));
        let joined = text.join("\n");
        assert!(
            joined.contains("TSK04"),
            "the cursor's row is not drawn:\n{joined}"
        );
        assert!(joined.contains("not shown: DRAFT (1 hidden)"), "{joined}");
        assert!(!joined.contains("7 hidden"), "a flat count:\n{joined}");
        for line in &text {
            assert!(text_width(line) <= 40, "{line:?}");
        }
    }

    #[test]
    fn a_pane_with_room_for_every_row_says_nothing_about_hiding() {
        let work = every_status();
        let joined = draw(&work, by(Key::Id), 60, 14, None).join("\n");
        assert!(!joined.contains("hidden"), "{joined}");
        assert!(joined.contains("TSK08"), "{joined}");
    }

    #[test]
    fn a_filter_narrows_the_rows_and_its_words_and_tokens_combine() {
        let work = every_status();
        assert_eq!(
            row_ids(&work, by(Key::Id), "status:done", NOW, open()),
            ["TSK08"]
        );
        assert_eq!(
            row_ids(&work, by(Key::Id), "status:draft status:done", NOW, open()),
            ["TSK01", "TSK08"],
            "the same key is OR'd"
        );
        assert_eq!(
            row_ids(
                &work,
                by(Key::Id),
                "status:draft priority:high",
                NOW,
                open()
            ),
            Vec::<String>::new(),
            "different keys are AND'd"
        );
        assert_eq!(
            row_ids(&work, by(Key::Id), "TSK03 TSK04", NOW, open()),
            Vec::<String>::new()
        );
        // The groups of a categorical order hold the rows the filter lets
        // through, and only those.
        let grouped = groups(&work, by(Key::Status), "status:draft status:done", NOW);
        assert_eq!(grouped.len(), 2, "{grouped:?}");
    }

    #[test]
    fn the_tab_draws_a_row_under_claimed_yes_only_while_its_lease_is_live() {
        // The tab's rows are where the reader meets the rule: an expired
        // lease is not a claim, so its task is filtered out of `claimed:yes`
        // and is a row under `claimed:no`.
        let claimed = |id: &str, lease_expires_at: &str| {
            let mut task = task(id, Status::Executing, Priority::Normal, Effort::Medium);
            task.claim = Some(coding_crew_core::task::Claim {
                by: "runner-1".to_string(),
                lease_expires_at: lease_expires_at.to_string(),
                ..Default::default()
            });
            task
        };
        let work = Work {
            tasks: vec![
                claimed("TSK01", "2026-11-19T10:00:00Z"),
                claimed("TSK02", "2026-11-19T07:00:00Z"),
            ],
            ..Work::default()
        };
        assert_eq!(
            row_ids(&work, by(Key::Id), "claimed:yes", NOW, open()),
            ["TSK01"]
        );
        assert_eq!(
            row_ids(&work, by(Key::Id), "claimed:no", NOW, open()),
            ["TSK02"]
        );
        for width in [40u16, 100] {
            let text = draw_filtered(&work, by(Key::Id), width, 8, None, "claimed:yes").join("\n");
            assert!(text.contains("TSK01"), "{width}: {text}");
            assert!(!text.contains("TSK02"), "{width}: {text}");
        }
    }

    #[test]
    fn a_filter_that_matches_nothing_says_so_at_forty_and_one_hundred_columns() {
        let work = every_status();
        for width in [40u16, 100] {
            let text = draw_filtered(&work, by(Key::Id), width, 6, None, "zzz").join("\n");
            assert!(text.contains("no task matches"), "{width}: {text}");
            assert!(text.contains("/ zzz"), "{width}: {text}");
            assert!(!text.contains("TSK01"), "{width}: a row is drawn: {text}");
        }
    }

    #[test]
    fn a_filter_that_matches_nothing_says_the_files_it_could_not_read_without_a_line_to_spare() {
        // The state's own two lines take the whole pane here, so the count of
        // the files the pane does not name has its last line: a file that could
        // not be read is never silently left out.
        let mut work = every_status();
        work.errors = [
            "TSK09-broken.json",
            "TSK10-broken.json",
            "TSK11-broken.json",
        ]
        .into_iter()
        .map(|file| ReadError {
            file: file.to_string(),
            error: "not json".to_string(),
        })
        .collect();
        // Two lines of pane: the state's first line, then the count.
        let text = draw_filtered(&work, by(Key::Id), 60, 4, None, "zzz").join("\n");
        assert!(text.contains("no task matches"), "{text}");
        assert!(
            text.contains("… 3 more unreadable files"),
            "the pane says nothing about the files it could not read: {text}"
        );
        assert!(
            !text.contains("/ zzz"),
            "the state's second line is drawn: {text}"
        );
        // One line of pane: the count has it all.
        let text = draw_filtered(&work, by(Key::Id), 60, 3, None, "zzz").join("\n");
        assert!(
            text.contains("… 3 more unreadable files"),
            "the pane says nothing about the files it could not read: {text}"
        );
        assert!(
            !text.contains("no task matches"),
            "the state's own line did not give way to the count: {text}"
        );
    }

    /// A task carrying the cancelled overlay.
    fn cancelled(mut task: Task) -> Task {
        task.overlays.cancelled = Some(coding_crew_core::Overlay {
            reason: "obsolete".into(),
            by: "human".into(),
            at: "2026-11-30T15:40:25Z".into(),
            ..coding_crew_core::Overlay::default()
        });
        task
    }

    /// Every status once, a task cancelled before it started, and a task
    /// cancelled after it was done: TSK09 and TSK10 are closed with TSK08.
    fn closed_work() -> Work {
        let mut work = every_status();
        work.tasks.push(cancelled(task(
            "TSK09",
            Status::Approved,
            Priority::Normal,
            Effort::Medium,
        )));
        work.tasks.push(cancelled(task(
            "TSK10",
            Status::Done,
            Priority::Normal,
            Effort::Medium,
        )));
        work
    }

    #[test]
    fn a_cancelled_task_leaves_its_status_group_for_cancelled_after_done() {
        // The overlay takes the task out of the group its status names: it
        // was never finished, and it is not moving. Cancelled is the last
        // group, after DONE, and it names no status of its own.
        let work = closed_work();
        let grouped = groups(&work, by(Key::Status), "", NOW);
        let values: Vec<&str> = grouped.iter().map(|group| group.value.as_str()).collect();
        assert_eq!(
            values,
            [
                "draft",
                "groomed",
                "approved",
                "executing",
                "code-review",
                "remediating",
                "needs-human",
                "done",
                "cancelled"
            ]
        );
        let cancelled = grouped.last().expect("the cancelled group");
        let ids: Vec<&str> = cancelled.rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["TSK09", "TSK10"]);
        assert_eq!(cancelled.status, None, "the group names no status");
        assert!(cancelled.closed, "the fold can fold the group");
        assert_eq!(
            group_style(cancelled, &theme()),
            theme().text.dim,
            "the group is painted as an overlay's word is"
        );
        // The approved group holds the task that is not cancelled, and only it.
        let approved = &grouped[2];
        let ids: Vec<&str> = approved.rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["TSK03"]);
        assert!(!approved.closed);
        // The other way round, the groups run the other way: CANCELLED first.
        let back = groups(
            &work,
            Order {
                key: Key::Status,
                reverse: true,
            },
            "",
            NOW,
        );
        assert_eq!(back[0].value, "cancelled");
        assert_eq!(back[1].value, "done");
        // Under another key the task keeps its place among the rows: only the
        // status order groups it apart.
        let flat = groups(&work, by(Key::Priority), "", NOW);
        assert!(flat.iter().all(|group| !group.closed));
    }

    #[test]
    fn closed_groups_start_folded_and_the_fold_opens_them() {
        // Sorted by status, DONE and CANCELLED start folded: the header is a
        // row of the cursor that counts its rows, and no closed row is drawn
        // or reached. The fold opens both.
        let work = closed_work();
        let done = fold::header_id("DONE");
        let cancelled = fold::header_id("CANCELLED");
        let folded = row_ids(&work, by(Key::Status), "", NOW, Fold::default());
        let headers: Vec<&str> = folded.iter().map(String::as_str).collect();
        assert_eq!(
            &headers[headers.len() - 2..],
            [done.as_str(), cancelled.as_str()],
            "{headers:?}"
        );
        assert_eq!(
            headers.len(),
            9,
            "seven open rows and two headers: {headers:?}"
        );
        assert!(fold::is_header(&done) && fold::is_header(&cancelled));
        assert!(!fold::is_header("TSK08") && !fold::is_header("DRAFT"));
        let text = draw_with(&work, by(Key::Status), 60, 20, None, "", Fold::default()).join("\n");
        assert!(text.contains("▸ DONE  1"), "{text}");
        assert!(text.contains("▸ CANCELLED  2"), "{text}");
        for id in ["TSK08", "TSK09", "TSK10"] {
            assert!(!text.contains(id), "{id} is drawn folded: {text}");
        }
        let opened = row_ids(&work, by(Key::Status), "", NOW, open());
        let headers: Vec<&str> = opened.iter().map(String::as_str).collect();
        assert_eq!(
            &headers[headers.len() - 5..],
            [done.as_str(), "TSK08", cancelled.as_str(), "TSK09", "TSK10"],
            "{headers:?}"
        );
        let text = draw_with(&work, by(Key::Status), 60, 24, None, "", open()).join("\n");
        assert!(text.contains("▾ DONE  1"), "{text}");
        assert!(text.contains("▾ CANCELLED  2"), "{text}");
        for id in ["TSK08", "TSK09", "TSK10"] {
            assert!(text.contains(id), "{id} is not drawn open: {text}");
        }
    }

    #[test]
    fn a_folded_header_is_a_row_of_the_cursor_and_a_plain_heading_is_not() {
        // The cursor reaches a header the fold can fold, and the bar and the
        // tint are on it as on any row. A plain heading is not a row.
        let work = closed_work();
        let done = fold::header_id("DONE");
        let text = draw_with(
            &work,
            by(Key::Status),
            60,
            20,
            Some(done.as_str()),
            "",
            Fold::default(),
        )
        .join("\n");
        assert!(
            text.lines().any(|line| line.contains("│▌▸ DONE  1")),
            "the cursor is not on the header: {text}"
        );
        // A task row under the cursor is the row it always was.
        let text = draw_with(
            &work,
            by(Key::Status),
            60,
            20,
            Some("TSK01"),
            "",
            Fold::default(),
        )
        .join("\n");
        assert!(
            text.lines().any(|line| line.contains("│▌ ○ TSK01")),
            "the cursor is not on the row: {text}"
        );
    }

    #[test]
    fn a_task_whose_id_reads_done_is_its_own_row_apart_from_the_header() {
        // A header row has an id no record holds: a task whose record id is
        // DONE stays its own row under the DONE header rather than sharing
        // the header's id.
        let mut work = closed_work();
        work.tasks
            .push(task("DONE", Status::Done, Priority::Normal, Effort::Medium));
        let done = fold::header_id("DONE");
        assert!(fold::is_header(&done));
        assert!(!fold::is_header("DONE"), "a record id is not a header");
        let folded = row_ids(&work, by(Key::Status), "", NOW, Fold::default());
        assert!(folded.contains(&done), "the header row: {folded:?}");
        assert!(
            !folded.iter().any(|id| id == "DONE"),
            "the closed task is folded under its header: {folded:?}"
        );
        let opened = row_ids(&work, by(Key::Status), "", NOW, open());
        let at = opened
            .iter()
            .position(|id| *id == done)
            .expect("the DONE header");
        assert_eq!(
            opened[at + 1],
            "DONE",
            "the task follows the header as its own row: {opened:?}"
        );
    }

    #[test]
    fn a_flat_sort_hides_the_closed_rows_and_a_row_says_how_many() {
        // Under every key but the status, the closed rows are hidden by
        // default and the pane says how many: `3 closed hidden`. The fold
        // shows them, and then nothing is hidden to count.
        let work = closed_work();
        for key in [
            Key::Id,
            Key::Created,
            Key::Updated,
            Key::Priority,
            Key::Effort,
        ] {
            let order = by(key);
            let shown = row_ids(&work, order, "", NOW, Fold::default());
            assert_eq!(shown.len(), 7, "{key:?}: {shown:?}");
            let text = draw_with(&work, order, 60, 14, None, "", Fold::default()).join("\n");
            assert!(text.contains("3 closed hidden"), "{key:?}: {text}");
            for id in ["TSK08", "TSK09", "TSK10"] {
                assert!(!text.contains(id), "{key:?}: {id} is drawn folded: {text}");
            }
            let all = row_ids(&work, order, "", NOW, open());
            assert_eq!(all.len(), 10, "{key:?}: {all:?}");
            let text = draw_with(&work, order, 60, 16, None, "", open()).join("\n");
            assert!(!text.contains("closed hidden"), "{key:?}: {text}");
            for id in ["TSK08", "TSK09", "TSK10"] {
                assert!(text.contains(id), "{key:?}: {id} is not drawn open: {text}");
            }
        }
    }

    #[test]
    fn a_categorical_order_counts_the_rows_the_fold_leaves_in_each_group() {
        // Under a priority, a group's badge counts the rows it draws: the
        // closed rows are counted once, by the row at the foot of the pane.
        let work = closed_work();
        let text =
            draw_with(&work, by(Key::Priority), 60, 14, None, "", Fold::default()).join("\n");
        assert!(text.contains("NORMAL  7"), "{text}");
        assert!(text.contains("3 closed hidden"), "{text}");
        let text = draw_with(&work, by(Key::Priority), 60, 16, None, "", open()).join("\n");
        assert!(text.contains("NORMAL  10"), "{text}");
        assert!(!text.contains("closed hidden"), "{text}");
    }

    #[test]
    fn the_status_order_counts_its_closed_rows_on_the_headers_alone() {
        // The folded headers count their rows, so the announcement at the
        // foot of a scrolled pane names them only when the header is out of
        // view too: the same fact is never painted twice.
        let work = closed_work();
        let announced = |text: &str| -> String {
            text.lines()
                .filter(|line| line.contains("not shown") || line.contains(" hidden"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        // A pane too short for the whole tab, the cursor at the top: both
        // headers are out of view, and the announcement names them.
        let text = draw_with(
            &work,
            by(Key::Status),
            100,
            10,
            Some("TSK01"),
            "",
            Fold::default(),
        )
        .join("\n");
        let said = announced(&text);
        assert!(said.contains("DONE 1"), "{text}");
        assert!(said.contains("CANCELLED 2"), "{text}");
        // The cursor on the last header: the window shows both headers, and
        // the announcement leaves them out.
        let cancelled = fold::header_id("CANCELLED");
        let text = draw_with(
            &work,
            by(Key::Status),
            60,
            14,
            Some(cancelled.as_str()),
            "",
            Fold::default(),
        )
        .join("\n");
        assert!(text.contains("▸ DONE  1"), "{text}");
        let said = announced(&text);
        assert!(!said.is_empty(), "{text}");
        assert!(!said.contains("DONE"), "{text}");
        assert!(!said.contains("CANCELLED"), "{text}");
        // A pane that holds every row says nothing about what it hides.
        let text = draw_with(&work, by(Key::Status), 60, 20, None, "", Fold::default()).join("\n");
        assert!(announced(&text).is_empty(), "{text}");
    }

    #[test]
    fn the_fold_counts_only_the_rows_the_filter_lets_through() {
        // The filter narrows the rows first: what it lets through is what the
        // fold counts, and the pane's own count of the filter is unchanged
        // by the fold.
        let work = closed_work();
        assert_eq!(matching(&work, "", NOW), 10);
        assert_eq!(closed_count(&work, "", NOW), 3);
        assert_eq!(matching(&work, "status:done", NOW), 2);
        assert_eq!(closed_count(&work, "status:done", NOW), 2);
        assert_eq!(closed_count(&work, "status:draft", NOW), 0);
        // A filter that lets through closed rows alone leaves the tab with
        // nothing to draw but the count: it does not say nothing matches.
        let text = draw_with(
            &work,
            by(Key::Id),
            60,
            8,
            None,
            "status:done",
            Fold::default(),
        )
        .join("\n");
        assert!(text.contains("2 closed hidden"), "{text}");
        assert!(!text.contains("no task matches"), "{text}");
        // Sorted by status the same filter leaves one folded header.
        let text = draw_with(
            &work,
            by(Key::Status),
            60,
            8,
            None,
            "status:done",
            Fold::default(),
        )
        .join("\n");
        assert!(text.contains("▸ DONE  1"), "{text}");
        assert!(text.contains("▸ CANCELLED  1"), "{text}");
        assert!(!text.contains("closed hidden"), "{text}");
    }

    #[test]
    fn every_line_of_the_folded_tab_fits_its_width() {
        // The sweep's rule, for the lines the fold adds: no line of the tab
        // is wider than the pane, at any width, folded or open.
        let work = closed_work();
        let done = fold::header_id("DONE");
        for key in [Key::Id, Key::Status, Key::Priority] {
            for fold in [Fold::default(), open()] {
                for width in 1..=80u16 {
                    for height in [4u16, 9, 20] {
                        for selected in [None, Some(done.as_str()), Some("TSK08")] {
                            for line in draw_with(&work, by(key), width, height, selected, "", fold)
                            {
                                assert!(
                                    text_width(&line) <= usize::from(width),
                                    "{key:?} {fold:?} at {width}x{height}: {line:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_empty_tasks_tab_says_so() {
        let text = draw(&Work::default(), by(Key::Id), 60, 6, None).join("\n");
        assert!(text.contains("no tasks yet"), "{text}");
    }

    #[test]
    fn a_missing_work_folder_is_named() {
        let work = Work {
            missing: Some(crate::data::Missing::NoWork),
            ..Work::default()
        };
        let text = draw(&work, by(Key::Id), 60, 6, None).join("\n");
        assert!(text.contains("this project has no work folder"), "{text}");
    }
}
