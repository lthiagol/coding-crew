//! The Backlog tab: what is not a task yet.
//!
//! The smaller tasks and the draft tasks, in one list. The order is the
//! window's, not the tab's: `o` cycles the key and `O` reverses it, and the
//! pane's title names the key and the direction in force. Kind and state sort
//! under the Backlog's group headers; id and the dates are flat. Closed work —
//! a promoted or dismissed item — is folded by default: under the state order
//! its groups start folded, and under any other order its rows are hidden and
//! counted on a row at the foot of the pane. One [`Fold`] a window shows both.
//!
//! A filter narrows the rows: `/` opens its line, and a filter that names a
//! closed state shows those rows even while the fold hides closed work.

use std::cmp::Ordering;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use coding_crew_core::store::by_number;
use coding_crew_core::{Item, ItemStatus, Status, Task};

use crate::announce;
use crate::data::Work;
use crate::filter::BacklogFilter;
use crate::fold::{self, Fold, Unsaid};
use crate::tasks::{by_stamp, date, empty_lines, state_lines, unreadable_lines};
use crate::view::{self, Lines, View};
use coding_crew_theme::chrome;
use coding_crew_theme::text::{cut_to, pad, text_width};
use coding_crew_theme::{Icon, IconSet, Theme, phase_style, selected_line};

/// The columns the border of the block takes.
const BORDER: usize = 2;
/// The gap between two columns.
const GAP: usize = 2;
/// The columns of a row's icon: a space, the icon and a space.
const ICON_LEAD: usize = 3;

/// A group of the backlog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKind {
    /// Ideas: a hunch, not work yet.
    Ideas,
    /// Small tasks: a feature or a bug.
    SmallTasks,
    /// Draft tasks: a task that has not been groomed.
    Drafts,
    /// Open items, under the state order.
    Open,
    /// Draft tasks, under the state order.
    Draft,
    /// Promoted items, a closed group under the state order.
    Promoted,
    /// Dismissed items, a closed group under the state order.
    Dismissed,
    /// A flat order's rows: no group header.
    Flat,
}

impl GroupKind {
    /// The kind groups, in the order of the kind sort.
    pub const ALL: [GroupKind; 3] = [GroupKind::Ideas, GroupKind::SmallTasks, GroupKind::Drafts];

    /// The state groups, in the order of the state sort.
    pub const STATE: [GroupKind; 4] = [
        GroupKind::Open,
        GroupKind::Draft,
        GroupKind::Promoted,
        GroupKind::Dismissed,
    ];

    /// The heading of the group.
    pub fn label(&self) -> &'static str {
        match self {
            GroupKind::Ideas => "IDEAS",
            GroupKind::SmallTasks => "SMALL TASKS",
            GroupKind::Drafts => "DRAFTS",
            GroupKind::Open => "OPEN",
            GroupKind::Draft => "DRAFT",
            GroupKind::Promoted => "PROMOTED",
            GroupKind::Dismissed => "DISMISSED",
            GroupKind::Flat => "",
        }
    }

    /// Whether the group is closed work the fold can fold.
    pub fn closed(&self) -> bool {
        matches!(self, GroupKind::Promoted | GroupKind::Dismissed)
    }
}

/// The key the rows are ordered by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Key {
    /// The id.
    Id,
    /// The creation stamp.
    Created,
    /// The last update stamp.
    Updated,
    /// What the row is: an idea, a feature, a bug or a draft.
    Kind,
    /// The state: open, draft, promoted or dismissed. The default.
    #[default]
    State,
}

impl Key {
    /// Every key, in the order `o` cycles them.
    pub const ALL: [Key; 5] = [Key::Id, Key::Created, Key::Updated, Key::Kind, Key::State];

    /// The key's name, as the configuration file spells it.
    pub fn name(self) -> &'static str {
        match self {
            Key::Id => "id",
            Key::Created => "created",
            Key::Updated => "updated",
            Key::Kind => "kind",
            Key::State => "state",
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

    /// The order of two rows: the key, in the direction in force, and the id
    /// when the key ties. The id breaks a tie either way, so the order is
    /// stable.
    pub fn compare(self, one: &Row, other: &Row) -> Ordering {
        let by_key = match self.key {
            Key::Id => by_number(&one.id, &other.id),
            Key::Created => by_stamp(&one.created, &other.created),
            Key::Updated => by_stamp(&one.updated, &other.updated),
            Key::Kind => kind_rank(&one.kind).cmp(&kind_rank(&other.kind)),
            Key::State => state_rank(&one.state).cmp(&state_rank(&other.state)),
        };
        let by_key = if self.reverse {
            by_key.reverse()
        } else {
            by_key
        };
        by_key.then_with(|| by_number(&one.id, &other.id))
    }

    /// The value shown in the right-hand column on this key.
    fn value(self, row: &Row) -> String {
        match self.key {
            Key::Id | Key::State => state_value(row),
            Key::Created => date(&row.created),
            Key::Updated => date(&row.updated),
            Key::Kind => row.kind.clone(),
        }
    }
}

/// The rank of a kind in the kind order: ideas first, then the small tasks,
/// then drafts.
fn kind_rank(kind: &str) -> usize {
    match kind {
        "idea" => 0,
        "feature" => 1,
        "bug" => 2,
        "draft" => 3,
        _ => 4,
    }
}

/// The rank of a state in the state order.
fn state_rank(state: &str) -> usize {
    match state {
        "open" => 0,
        "draft" => 1,
        "promoted" => 2,
        "dismissed" => 3,
        _ => 4,
    }
}

/// The state shown in the right-hand column: a promoted item names the task
/// it became.
fn state_value(row: &Row) -> String {
    if row.state == "promoted"
        && let Some(task) = row.promoted_to.as_deref().filter(|task| !task.is_empty())
    {
        return format!("promoted → {task}");
    }
    row.state.clone()
}

/// A row of the backlog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The id: `ITM01` or `TSK01`.
    pub id: String,
    /// What it is: `idea`, `feature`, `bug` or `draft`.
    pub kind: String,
    /// The title.
    pub title: String,
    /// The work, when it is known.
    pub scope: Option<String>,
    /// `open`, `dismissed`, `promoted` or `draft`.
    pub state: String,
    /// The right-hand column: the value of the sort key in force.
    pub value: String,
    /// What the item is about: the body it carries, as one line.
    pub body: Option<String>,
    /// A draft or a settled item: the row may be dimmed.
    pub settled: bool,
    /// Whether the row is closed work: promoted or dismissed.
    pub closed: bool,
    /// The creation stamp.
    pub created: String,
    /// The last update stamp.
    pub updated: String,
    /// The task a promoted item became.
    pub promoted_to: Option<String>,
    /// The tags the row carries: an item's own, or a draft task's.
    pub tags: Vec<String>,
}

/// A group of rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Which group it is.
    pub kind: GroupKind,
    /// Whether the fold can fold the group's header (under the state order).
    pub closed: bool,
    /// The rows, sorted by the order in force.
    pub rows: Vec<Row>,
}

/// The rows of the tab, before grouping.
fn base_rows(work: &Work) -> Vec<Row> {
    let mut rows: Vec<Row> = work.items.iter().map(item_row).collect();
    rows.extend(
        work.tasks
            .iter()
            .filter(|task| task.status == Status::Draft)
            .map(task_row),
    );
    rows
}

/// A smaller task, as the backlog holds it.
fn item_row(item: &Item) -> Row {
    let mut row = Row {
        id: item.id.clone(),
        kind: item.kind.as_str().to_string(),
        title: item.title.clone(),
        scope: scope_text(&item.scope),
        state: item.status.as_str().to_string(),
        value: String::new(),
        body: body_text(&item.body),
        settled: item.status != ItemStatus::Open,
        closed: matches!(item.status, ItemStatus::Promoted | ItemStatus::Dismissed),
        created: item.created.clone(),
        updated: item.updated.clone(),
        promoted_to: item.promoted_to.clone(),
        tags: item.tags.clone(),
    };
    row.value = state_value(&row);
    row
}

/// A draft task, as the backlog holds it.
fn task_row(task: &Task) -> Row {
    let mut row = Row {
        id: task.id.clone(),
        kind: "draft".to_string(),
        title: task.title.clone(),
        scope: scope_text(&task.scope.in_scope),
        state: Status::Draft.as_str().to_string(),
        value: String::new(),
        body: None,
        settled: true,
        closed: false,
        created: task.created.clone(),
        updated: task.updated.clone(),
        promoted_to: None,
        tags: task.meta.tags.clone(),
    };
    row.value = state_value(&row);
    row
}

/// The item's body as one line of text, when it has one.
///
/// The body is the item's own sentence: only its whitespace is normalised, so
/// a multi-line body still reads as the one body the item carries.
fn body_text(body: &str) -> Option<String> {
    let words: Vec<&str> = body.split_whitespace().collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// The scope, when it is known.
fn scope_text(scope: &[String]) -> Option<String> {
    let known: Vec<&str> = scope
        .iter()
        .map(String::as_str)
        .filter(|part| !part.trim().is_empty())
        .collect();
    (!known.is_empty()).then(|| known.join(", "))
}

/// How many rows the backlog holds before any filter: every item and draft.
pub fn total(work: &Work) -> usize {
    base_rows(work).len()
}

/// How many rows the filter lets through: the tab's rows before the fold.
pub fn matching(work: &Work, filter: &str) -> usize {
    let filter = BacklogFilter::parse(filter);
    base_rows(work)
        .iter()
        .filter(|row| filter.matches(row))
        .count()
}

/// The fold in force for the rows the filter leaves: a filter that names a
/// closed state shows those rows even while the fold hides closed work.
fn shown_fold(fold: Fold, filter: &BacklogFilter) -> Fold {
    if filter.names_closed_state() {
        let mut open = Fold::default();
        open.toggle();
        open
    } else {
        fold
    }
}

/// The groups of the backlog, under the order and filter in force.
pub fn groups_for(work: &Work, order: Order, filter: &str) -> Vec<Group> {
    let filter = BacklogFilter::parse(filter);
    let filtered = !filter.is_empty();
    let mut rows = base_rows(work);
    rows.retain(|row| filter.matches(row));
    for row in &mut rows {
        row.value = order.value(row);
    }
    if filtered && rows.is_empty() {
        return Vec::new();
    }
    match order.key {
        Key::Id | Key::Created | Key::Updated => {
            rows.sort_by(|one, other| order.compare(one, other));
            vec![Group {
                kind: GroupKind::Flat,
                closed: false,
                rows,
            }]
        }
        Key::Kind => {
            let kinds: Vec<GroupKind> = if order.reverse {
                GroupKind::ALL.into_iter().rev().collect()
            } else {
                GroupKind::ALL.to_vec()
            };
            kinds
                .into_iter()
                .map(|kind| {
                    let mut group_rows: Vec<Row> = rows
                        .iter()
                        .filter(|row| kind_of_row(row) == kind)
                        .cloned()
                        .collect();
                    group_rows.sort_by(|one, other| order.compare(one, other));
                    Group {
                        kind,
                        closed: false,
                        rows: group_rows,
                    }
                })
                .filter(|group| !filtered || !group.rows.is_empty())
                .collect()
        }
        Key::State => {
            let kinds: Vec<GroupKind> = if order.reverse {
                GroupKind::STATE.into_iter().rev().collect()
            } else {
                GroupKind::STATE.to_vec()
            };
            kinds
                .into_iter()
                .map(|kind| {
                    let mut group_rows: Vec<Row> = rows
                        .iter()
                        .filter(|row| state_of_row(row) == kind)
                        .cloned()
                        .collect();
                    group_rows.sort_by(|one, other| order.compare(one, other));
                    Group {
                        kind,
                        closed: kind.closed(),
                        rows: group_rows,
                    }
                })
                .filter(|group| !filtered || !group.rows.is_empty())
                .collect()
        }
    }
}

/// The kind group a row's kind sits in.
fn kind_of_row(row: &Row) -> GroupKind {
    match row.kind.as_str() {
        "idea" => GroupKind::Ideas,
        "draft" => GroupKind::Drafts,
        _ => GroupKind::SmallTasks,
    }
}

/// The state group a row's state sits in.
fn state_of_row(row: &Row) -> GroupKind {
    match row.state.as_str() {
        "draft" => GroupKind::Draft,
        "promoted" => GroupKind::Promoted,
        "dismissed" => GroupKind::Dismissed,
        _ => GroupKind::Open,
    }
}

/// The old fixed kind grouping, for tests that read the tab's model.
#[cfg(test)]
pub fn groups(work: &Work) -> Vec<Group> {
    let mut groups = groups_for(
        work,
        Order {
            key: Key::Kind,
            reverse: false,
        },
        "",
    );
    for group in &mut groups {
        group
            .rows
            .sort_by(|one, other| by_number(&one.id, &other.id));
        for row in &mut group.rows {
            row.value = state_value(row);
        }
    }
    groups
}

/// How many closed rows the fold has to show under a filter: the matching
/// closed rows, unless the filter names a closed state and shows them itself.
pub fn closed_count(work: &Work, filter: &str) -> usize {
    let filter = BacklogFilter::parse(filter);
    if filter.names_closed_state() {
        return 0;
    }
    base_rows(work)
        .iter()
        .filter(|row| row.closed && filter.matches(row))
        .count()
}

/// The cell of a group the window draws: a heading or a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    /// A group's heading, and the cursor item it is when the fold can fold it.
    Heading { group: usize, item: Option<usize> },
    /// A row: its flat index and the cursor item it is.
    Row {
        group: usize,
        row: usize,
        item: usize,
    },
}

impl Cell {
    fn group(self) -> usize {
        match self {
            Cell::Heading { group, .. } | Cell::Row { group, .. } => group,
        }
    }

    fn item(self) -> Option<usize> {
        match self {
            Cell::Heading { item, .. } => item,
            Cell::Row { item, .. } => Some(item),
        }
    }
}

/// Whether the tab holds no item and no draft: the pane says `no backlog yet`.
fn is_empty(groups: &[Group]) -> bool {
    groups.iter().all(|group| group.rows.is_empty())
}

/// The cells the tab draws in the order in force, the cursor's ids in that
/// order, and every row the groups hold, in flat order.
///
/// A closed group under the state order always has its header as a cursor row;
/// its rows follow when the fold is open. Under the other orders closed rows
/// are left out while the fold is closed, and a group the fold leaves no row
/// in draws no heading. When `force_closed` says the filter names a closed
/// state, that group's rows are shown under a plain heading: the fold cannot
/// fold them while the filter shows them. An empty backlog draws its named
/// empty state, not the empty group headings: it has no cursor rows.
fn cells_for(
    groups: &[Group],
    order: Order,
    fold: Fold,
    force_closed: bool,
) -> (Vec<Cell>, Vec<String>, Vec<Row>) {
    if is_empty(groups) {
        return (Vec::new(), Vec::new(), Vec::new());
    }
    let mut rows = Vec::new();
    let mut cells = Vec::new();
    let mut ids = Vec::new();
    for (group_index, group) in groups.iter().enumerate() {
        let row_indices: Vec<usize> = (0..group.rows.len())
            .map(|offset| {
                let at = rows.len();
                rows.push(group.rows[offset].clone());
                at
            })
            .collect();
        match group.kind {
            GroupKind::Flat => {
                for row_index in row_indices {
                    if rows[row_index].closed && !fold.is_open() {
                        continue;
                    }
                    let item = ids.len();
                    ids.push(rows[row_index].id.clone());
                    cells.push(Cell::Row {
                        group: group_index,
                        row: row_index,
                        item,
                    });
                }
            }
            GroupKind::Open | GroupKind::Draft => {
                cells.push(Cell::Heading {
                    group: group_index,
                    item: None,
                });
                for row_index in row_indices {
                    let item = ids.len();
                    ids.push(rows[row_index].id.clone());
                    cells.push(Cell::Row {
                        group: group_index,
                        row: row_index,
                        item,
                    });
                }
            }
            GroupKind::Promoted | GroupKind::Dismissed if order.key == Key::State => {
                if force_closed {
                    cells.push(Cell::Heading {
                        group: group_index,
                        item: None,
                    });
                    for row_index in row_indices {
                        let item = ids.len();
                        ids.push(rows[row_index].id.clone());
                        cells.push(Cell::Row {
                            group: group_index,
                            row: row_index,
                            item,
                        });
                    }
                } else {
                    let item = ids.len();
                    ids.push(fold::header_id(group.kind.label()));
                    cells.push(Cell::Heading {
                        group: group_index,
                        item: Some(item),
                    });
                    if fold.is_open() {
                        for row_index in row_indices {
                            let item = ids.len();
                            ids.push(rows[row_index].id.clone());
                            cells.push(Cell::Row {
                                group: group_index,
                                row: row_index,
                                item,
                            });
                        }
                    }
                }
            }
            GroupKind::Ideas | GroupKind::SmallTasks | GroupKind::Drafts => {
                let visible: Vec<usize> = row_indices
                    .into_iter()
                    .filter(|index| !rows[*index].closed || fold.is_open())
                    .collect();
                if group.rows.is_empty() || !visible.is_empty() {
                    cells.push(Cell::Heading {
                        group: group_index,
                        item: None,
                    });
                }
                for row_index in visible {
                    let item = ids.len();
                    ids.push(rows[row_index].id.clone());
                    cells.push(Cell::Row {
                        group: group_index,
                        row: row_index,
                        item,
                    });
                }
            }
            _ => unreachable!("a group's kind belongs to the order in force"),
        }
    }
    (cells, ids, rows)
}

/// The ids the cursor moves through, in the order they are drawn.
pub fn row_ids_for(work: &Work, order: Order, filter: &str, fold: Fold) -> Vec<String> {
    let parsed = BacklogFilter::parse(filter);
    let groups = groups_for(work, order, filter);
    let force_closed = parsed.names_closed_state();
    let fold = shown_fold(fold, &parsed);
    cells_for(&groups, order, fold, force_closed).1
}

/// The old row ids, for tests that read the tab's model.
#[cfg(test)]
pub fn row_ids(work: &Work) -> Vec<String> {
    groups(work)
        .into_iter()
        .flat_map(|group| group.rows.into_iter().map(|row| row.id))
        .collect()
}

/// The closed rows the fold hides with no header to count them.
fn closed_hidden(groups: &[Group], order: Order, fold: Fold) -> usize {
    if order.key == Key::State || fold.is_open() {
        return 0;
    }
    groups
        .iter()
        .flat_map(|group| &group.rows)
        .filter(|row| row.closed)
        .count()
}

/// Draw the tab at the top of its rows.
#[cfg(test)]
pub fn render(frame: &mut Frame, area: Rect, work: &Work, theme: &Theme, selected: Option<&str>) {
    render_with(
        frame,
        area,
        work,
        theme,
        IconSet::Nerd,
        selected,
        &mut View::default(),
        Order::default(),
        "",
        Fold::default(),
    );
}

/// Draw the tab through the window the keys move.
///
/// `selected` is the row the cursor is on: its cells take the selection's
/// paint. Every other row keeps its own. The window is settled so the cursor
/// is on a row the pane shows. Returns what the pane had no room to say: the
/// footer carries the counts then.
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
    fold: Fold,
) -> Unsaid {
    render_with(
        frame, area, work, theme, icons, selected, view, order, filter, fold,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_with(
    frame: &mut Frame,
    area: Rect,
    work: &Work,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
    view: &mut View,
    order: Order,
    filter: &str,
    fold: Fold,
) -> Unsaid {
    let block = chrome::pane(
        &caption(order, usize::from(area.width), icons),
        Icon::TabBacklog,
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
    if total(work) == 0 {
        frame.render_widget(
            Paragraph::new(empty_lines(work, theme, width, height, "no backlog yet")).block(block),
            area,
        );
        return Unsaid::default();
    }
    let parsed = BacklogFilter::parse(filter);
    let groups = groups_for(work, order, filter);
    if is_empty(&groups) {
        // Only the filter empties the tab: a folder with no item and no draft
        // was named above.
        let lines = state_lines(
            work,
            theme,
            width,
            height,
            vec![
                Line::from(Span::styled(
                    cut_to("no item matches", width),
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
    let force_closed = parsed.names_closed_state();
    let fold = shown_fold(fold, &parsed);
    let (cells, ids, rows) = cells_for(&groups, order, fold, force_closed);
    // The unreadable files are drawn under the rows, and the rows give way to
    // them: a file that could not be read is never silently left out. The row
    // that counts closed rows the fold hides is drawn under the rows too.
    let unreadable = unreadable_lines(work, theme, width, height);
    let room = height.saturating_sub(unreadable.len());
    let closed = closed_hidden(&groups, order, fold);
    let closed_row = (closed > 0 && room > 0).then(|| fold::hidden(closed, width, theme));
    let rows_height = room.saturating_sub(usize::from(closed_row.is_some()));
    let (mut drawn, announced) = view.draw(&ids, selected, |first| {
        window(
            &groups,
            &rows,
            &cells,
            &ids,
            width,
            rows_height,
            theme,
            icons,
            selected,
            order,
            fold,
            first,
        )
    });
    drawn.extend(closed_row);
    drawn.extend(unreadable);
    frame.render_widget(
        Paragraph::new(drawn)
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

/// The pane's title: the tab, and the sort in force — the key the rows are
/// ordered by and the direction they run in.
fn caption(order: Order, width: usize, icons: IconSet) -> String {
    let arrow = if order.reverse { "↑" } else { "↓" };
    let key = order.key.name();
    let room = width.saturating_sub(BORDER + 4 + text_width(Icon::TabBacklog.glyph(icons)));
    let full = format!("backlog · sorted by {key} {arrow}");
    if text_width(&full) <= room {
        return full;
    }
    cut_to(&format!("backlog · {key} {arrow}"), room)
}

/// The columns of a row: the fixed ones, and the ones that give way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Columns {
    icon: bool,
    id: bool,
    kind: bool,
    state: bool,
    scope: bool,
}

/// The candidates, in the order the columns give way.
const CANDIDATES: [Columns; 6] = [
    Columns {
        icon: true,
        id: true,
        kind: true,
        state: true,
        scope: true,
    },
    Columns {
        icon: false,
        id: true,
        kind: true,
        state: true,
        scope: true,
    },
    Columns {
        icon: false,
        id: true,
        kind: false,
        state: true,
        scope: true,
    },
    Columns {
        icon: false,
        id: true,
        kind: false,
        state: false,
        scope: true,
    },
    Columns {
        icon: false,
        id: false,
        kind: false,
        state: false,
        scope: true,
    },
    Columns {
        icon: false,
        id: false,
        kind: false,
        state: false,
        scope: false,
    },
];

/// The width of the id column: the widest id.
fn id_width(groups: &[Group]) -> usize {
    groups
        .iter()
        .flat_map(|group| group.rows.iter())
        .map(|row| text_width(&row.id))
        .max()
        .unwrap_or(0)
}

/// The width of the kind column: the widest kind.
fn kind_width(groups: &[Group]) -> usize {
    groups
        .iter()
        .flat_map(|group| group.rows.iter())
        .map(|row| text_width(&row.kind))
        .max()
        .unwrap_or(0)
}

/// The width of the right-hand column: the widest value of the sort key.
fn state_width(groups: &[Group]) -> usize {
    groups
        .iter()
        .flat_map(|group| group.rows.iter())
        .map(|row| text_width(&row.value))
        .max()
        .unwrap_or(0)
}

/// The lines of the tab through the old fixed grouping, for the geometry
/// tests.
#[cfg(test)]
fn lines(
    groups: &[Group],
    width: usize,
    height: usize,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
) -> Vec<Line<'static>> {
    let order = Order {
        key: Key::Kind,
        reverse: false,
    };
    let fold = Fold::default();
    let mut open = fold;
    open.toggle();
    let (cells, ids, rows) = cells_for(groups, order, open, false);
    window(
        groups, &rows, &cells, &ids, width, height, theme, icons, selected, order, open, 0,
    )
    .0
    .lines
}

/// The old window entry for the geometry tests: the fixed kind groups, all
/// rows shown.
#[cfg(test)]
fn old_window(
    groups: &[Group],
    width: usize,
    height: usize,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
    first: usize,
) -> (Lines, bool, Vec<usize>, bool) {
    let order = Order {
        key: Key::Kind,
        reverse: false,
    };
    let mut open = Fold::default();
    open.toggle();
    let (cells, ids, rows) = cells_for(groups, order, open, false);
    window(
        groups, &rows, &cells, &ids, width, height, theme, icons, selected, order, open, first,
    )
}

/// The lines of the tab, from the row at `first`, and the rows they show.
#[allow(clippy::too_many_arguments)]
fn window(
    groups: &[Group],
    rows: &[Row],
    cells: &[Cell],
    ids: &[String],
    width: usize,
    height: usize,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
    order: Order,
    fold: Fold,
    first: usize,
) -> (Lines, bool, Vec<usize>, bool) {
    if height == 0 {
        return (Lines::default(), false, Vec::new(), false);
    }
    let wanted: usize = cells
        .iter()
        .map(|cell| match *cell {
            Cell::Heading { .. } => 1,
            Cell::Row { row, .. } => row_height(&rows[row]),
        })
        .sum();
    if first == 0 && wanted <= height {
        let drawn = draw_cells(groups, rows, cells, width, theme, icons, selected, fold);
        let shown: Vec<usize> = cells.iter().filter_map(|cell| cell.item()).collect();
        return (drawn, false, shown, true);
    }
    let mut shortest: Option<(Lines, Lines, Vec<usize>)> = None;
    let mut with_cursor: Option<(Lines, Lines, Vec<usize>)> = None;
    for capacity in (0..=height).rev() {
        let (drawn, omitted, headers, present, shown) = layout_cells(
            groups, rows, cells, capacity, width, theme, icons, selected, first, order, fold,
        );
        let room = height.saturating_sub(drawn.len());
        let (word, cut) = announcement(groups, &omitted, &headers, &present, width, room, theme);
        let said = Lines::of(word, None);
        let has_cursor = selected.is_none_or(|id| {
            shown
                .iter()
                .any(|item| ids.get(*item).is_some_and(|other| other == id))
        });
        if cut {
            if selected.is_some() && has_cursor {
                let score = (said.len(), usize::MAX - drawn.len());
                let better = with_cursor
                    .as_ref()
                    .is_none_or(|(rows, said, _)| score > (said.len(), usize::MAX - rows.len()));
                if better {
                    with_cursor = Some((drawn.clone(), said.clone(), shown.clone()));
                }
            }
            shortest = Some((drawn, said, shown));
            continue;
        }
        if !has_cursor {
            continue;
        }
        let mut out = drawn;
        let announced = !said.is_empty();
        out.append(said);
        return (out, announced, shown, true);
    }
    if let Some((mut out, said, shown)) = with_cursor.or(shortest) {
        if let Some(id) = selected
            && !shown
                .iter()
                .any(|index| ids.get(*index).is_some_and(|other| other == id))
            && let Some((index, mut drawn)) =
                cursor_lines(groups, rows, cells, width, theme, icons, order, fold, id)
        {
            drawn.truncate(height);
            let room = height - drawn.len();
            let mut announced = false;
            if room > 0 {
                let omitted = omitted_with_only(cells, groups, index);
                let present = present_with_only(cells, groups.len(), index);
                let headers = vec![false; groups.len()];
                let (word, _) =
                    announcement(groups, &omitted, &headers, &present, width, room, theme);
                announced = !word.is_empty();
                drawn.append(Lines::of(word, None));
            }
            return (drawn, announced, vec![index], false);
        }
        if said.is_empty()
            && height >= 2
            && let Some(id) = selected
            && let Some(cursor) = ids.iter().position(|other| other == id)
            && let Some((_, mut drawn)) =
                cursor_lines(groups, rows, cells, width, theme, icons, order, fold, id)
            && drawn.len() < height
        {
            let omitted = omitted_with_only(cells, groups, cursor);
            let present = present_with_only(cells, groups.len(), cursor);
            let headers = vec![false; groups.len()];
            let room = height - drawn.len();
            let (word, _) = announcement(groups, &omitted, &headers, &present, width, room, theme);
            if !word.is_empty() {
                drawn.append(Lines::of(word, None));
                return (drawn, true, vec![cursor], false);
            }
        }
        let announced = !said.is_empty();
        out.append(said);
        return (out, announced, shown, false);
    }
    if let Some(id) = selected
        && let Some((index, mut drawn)) =
            cursor_lines(groups, rows, cells, width, theme, icons, order, fold, id)
    {
        drawn.truncate(height);
        return (drawn, false, vec![index], false);
    }
    (Lines::default(), false, Vec::new(), false)
}

/// What each group hides when only the row at `cursor` is shown.
fn omitted_with_only(cells: &[Cell], groups: &[Group], cursor: usize) -> Vec<usize> {
    let cursor_group = cells
        .iter()
        .find(|cell| cell.item() == Some(cursor))
        .map(|cell| cell.group());
    groups
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let rows = cells
                .iter()
                .filter(|cell| cell.group() == index && matches!(cell, Cell::Row { .. }))
                .count();
            if cursor_group == Some(index) && rows > 0 {
                rows - 1
            } else {
                rows
            }
        })
        .collect()
}

/// Which groups have a row on screen.
fn present_with_only(cells: &[Cell], total: usize, cursor: usize) -> Vec<bool> {
    let mut present = vec![false; total];
    if let Some(group) = cells
        .iter()
        .find(|cell| cell.item() == Some(cursor))
        .map(|cell| cell.group())
        && let Some(p) = present.get_mut(group)
    {
        *p = true;
    }
    present
}

/// The lines of the cursor's row, and its place among the tab's rows.
#[allow(clippy::too_many_arguments)]
fn cursor_lines(
    groups: &[Group],
    rows: &[Row],
    cells: &[Cell],
    width: usize,
    theme: &Theme,
    icons: IconSet,
    order: Order,
    fold: Fold,
    id: &str,
) -> Option<(usize, Lines)> {
    // Find the item index by matching the cursor's id in the cells: a row by
    // its row id, a foldable heading by the header marker.
    let (index, at) = cells.iter().enumerate().find_map(|(at, cell)| {
        let item = cell.item()?;
        let matches = match *cell {
            Cell::Row { row, .. } => rows[row].id == id,
            Cell::Heading { group, .. } => fold::header_id(groups[group].kind.label()) == id,
        };
        matches.then_some((item, at))
    })?;
    let cell = cells[at];
    let lines = match cell {
        Cell::Row { group, row, .. } => {
            let metrics = group_metrics(groups, &groups[group], width);
            Lines::of(
                row_lines(&rows[row], width, metrics, icons, theme, Some(id)),
                Some(index),
            )
        }
        Cell::Heading { group, .. } => {
            let group = &groups[group];
            let selected = order.key == Key::State
                && group.closed
                && fold::header_id(group.kind.label()) == id;
            let line = if selected {
                let label = group.kind.label();
                let line = fold::header(
                    label,
                    group.rows.len(),
                    fold.is_open(),
                    width.saturating_sub(view::BAR),
                    group_style(group.kind, theme),
                    theme,
                );
                view::barred(line, width, true, icons, theme)
            } else {
                header_for(group, fold, width, theme)
            };
            Lines::of(vec![line], Some(index))
        }
    };
    Some((index, lines))
}

/// The rows of a group the fold leaves in.
fn rows_left(group: &Group, fold: Fold) -> usize {
    group
        .rows
        .iter()
        .filter(|row| fold.is_open() || !row.closed)
        .count()
}

/// Every cell drawn, in order: each heading and row, with its cursor item.
#[allow(clippy::too_many_arguments)]
fn draw_cells(
    groups: &[Group],
    rows: &[Row],
    cells: &[Cell],
    width: usize,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
    fold: Fold,
) -> Lines {
    let mut out = Lines::default();
    for cell in cells {
        match *cell {
            Cell::Heading { group, item } => {
                let g = &groups[group];
                let line = match item {
                    Some(_) => {
                        let id = fold::header_id(g.kind.label());
                        let chosen = selected == Some(id.as_str());
                        let line = fold::header(
                            g.kind.label(),
                            g.rows.len(),
                            fold.is_open(),
                            width.saturating_sub(view::BAR),
                            group_style(g.kind, theme),
                            theme,
                        );
                        view::barred(line, width, chosen, icons, theme)
                    }
                    None => header_for(g, fold, width, theme),
                };
                out.push(line, item);
            }
            Cell::Row { group, row, item } => {
                let g = &groups[group];
                let metrics = group_metrics(groups, g, width);
                out.extend(
                    row_lines(&rows[row], width, metrics, icons, theme, selected),
                    Some(item),
                );
            }
        }
    }
    out
}

/// The layout of the tab in `capacity` lines, from the cursor's row `first`:
/// lines drawn, omitted rows per group, headers drawn, groups with a row
/// drawn, and the cursor items shown.
#[allow(clippy::too_many_arguments)]
fn layout_cells(
    groups: &[Group],
    rows: &[Row],
    cells: &[Cell],
    capacity: usize,
    width: usize,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
    first: usize,
    order: Order,
    fold: Fold,
) -> (Lines, Vec<usize>, Vec<bool>, Vec<bool>, Vec<usize>) {
    let mut out = Lines::default();
    let mut omitted = vec![0usize; groups.len()];
    let mut headers = vec![false; groups.len()];
    let mut present = vec![false; groups.len()];
    let mut shown = Vec::new();
    let mut used = 0usize;
    let start_group = if first == 0 {
        0
    } else {
        cells
            .iter()
            .find(|cell| cell.item() == Some(first))
            .map(|cell| cell.group())
            .unwrap_or(0)
    };
    for group_index in 0..groups.len() {
        let group = &groups[group_index];
        let group_cells: Vec<Cell> = cells
            .iter()
            .filter(|cell| cell.group() == group_index)
            .copied()
            .collect();
        if group_cells.is_empty() {
            continue;
        }
        let row_cells: Vec<(usize, usize)> = group_cells
            .iter()
            .filter_map(|cell| match *cell {
                Cell::Row { row, item, .. } => Some((row, item)),
                Cell::Heading { .. } => None,
            })
            .collect();
        let header_cell = group_cells.iter().find_map(|cell| match *cell {
            Cell::Heading { item, .. } => Some(item),
            Cell::Row { .. } => None,
        });
        let folded_here = order.key == Key::State && group.closed && !fold.is_open();
        if group_index < start_group {
            headers[group_index] = false;
            omitted[group_index] = if row_cells.is_empty() {
                if folded_here || group.closed {
                    group.rows.len()
                } else {
                    0
                }
            } else {
                row_cells.len()
            };
            continue;
        }
        if let Some(header_item) = header_cell {
            if used + 1 > capacity {
                omitted[group_index] = if folded_here {
                    group.rows.len()
                } else if row_cells.is_empty() {
                    0
                } else {
                    row_cells.len()
                };
                continue;
            }
            let line = match header_item {
                Some(item) => {
                    let id = fold::header_id(group.kind.label());
                    let chosen = selected == Some(id.as_str());
                    let line = fold::header(
                        group.kind.label(),
                        group.rows.len(),
                        fold.is_open(),
                        width.saturating_sub(view::BAR),
                        group_style(group.kind, theme),
                        theme,
                    );
                    let line = view::barred(line, width, chosen, icons, theme);
                    out.push(line, Some(item));
                    shown.push(item);
                    used += 1;
                    headers[group_index] = true;
                    None
                }
                None => Some(header_for(group, fold, width, theme)),
            };
            if let Some(line) = line {
                out.push(line, None);
                used += 1;
                headers[group_index] = true;
            }
        }
        let mut shown_rows = 0usize;
        let metrics = group_metrics(groups, group, width);
        for (row, item) in &row_cells {
            if group_index == start_group && *item < first {
                continue;
            }
            let height = row_height(&rows[*row]);
            if used + height > capacity {
                break;
            }
            out.extend(
                row_lines(&rows[*row], width, metrics, icons, theme, selected),
                Some(*item),
            );
            present[group_index] = true;
            shown.push(*item);
            shown_rows += 1;
            used += height;
        }
        if (folded_here && headers[group_index]) || row_cells.is_empty() {
            omitted[group_index] = 0;
        } else {
            omitted[group_index] = row_cells.len() - shown_rows;
        }
    }
    (out, omitted, headers, present, shown)
}

/// The widths of the fixed columns, and the candidate the group shows.
#[derive(Debug, Clone, Copy)]
struct Metrics {
    id: usize,
    kind: usize,
    state: usize,
    columns: Columns,
    /// Whether a title may be cut before a fixed column gives way.
    cut: bool,
}

/// The metrics of a group of a pane `width` wide.
fn group_metrics(groups: &[Group], group: &Group, width: usize) -> Metrics {
    let width = width.saturating_sub(view::BAR);
    let titles_whole = group.rows.iter().all(|row| text_width(&row.title) <= width);
    let metrics = Metrics {
        id: id_width(groups),
        kind: kind_width(groups),
        state: state_width(groups),
        columns: CANDIDATES[0],
        cut: !titles_whole,
    };
    let columns = CANDIDATES
        .into_iter()
        .find(|candidate| {
            group.rows.iter().all(|row| {
                (!candidate.icon || row_icon(row).is_some())
                    && fit(row, width, metrics, *candidate).is_some()
            })
        })
        .unwrap_or(CANDIDATES[CANDIDATES.len() - 1]);
    Metrics { columns, ..metrics }
}

/// How a row is laid out in the pane.
#[derive(Debug, Clone, Copy)]
struct Layout {
    columns: Columns,
    title: usize,
    scope: usize,
}

/// The layout of a row.
fn layout(row: &Row, width: usize, metrics: Metrics) -> Layout {
    CANDIDATES
        .iter()
        .skip_while(|candidate| **candidate != metrics.columns)
        .find_map(|candidate| fit(row, width, metrics, *candidate))
        .unwrap_or(Layout {
            columns: Columns {
                icon: false,
                id: false,
                kind: false,
                state: false,
                scope: false,
            },
            title: width,
            scope: 0,
        })
}

/// The layout of a row in a candidate, if the candidate's fixed columns fit.
fn fit(row: &Row, width: usize, metrics: Metrics, candidate: Columns) -> Option<Layout> {
    let title = text_width(&row.title);
    let scope = row.scope.as_deref().map(text_width).unwrap_or(0);
    let mut columns = candidate;
    if row.scope.is_none() {
        columns.scope = false;
    }
    if row_icon(row).is_none() {
        columns.icon = false;
    }
    let (fixed, gaps) = fixed_width(columns, metrics);
    let flex = 1 + usize::from(columns.scope);
    if fixed + gaps + flex > width {
        return None;
    }
    let available = width - fixed - gaps;
    let has_fixed = columns.id || columns.kind || columns.state;
    if has_fixed && !metrics.cut && title + scope > available {
        return None;
    }
    let (title_width, scope_width) = flex_widths(title, scope, available, columns.scope);
    Some(Layout {
        columns,
        title: title_width,
        scope: scope_width,
    })
}

/// The icon of a row: its kind's, or the draft phase's for a draft task.
fn row_icon(row: &Row) -> Option<Icon> {
    if row.kind == "draft" {
        Some(Icon::StatusDraft)
    } else {
        Icon::for_kind(&row.kind)
    }
}

/// The width of the fixed columns, and the gaps between every column.
fn fixed_width(columns: Columns, metrics: Metrics) -> (usize, usize) {
    let mut fixed = 0;
    let mut count: usize = 1; // the title is always there
    if columns.icon {
        fixed += ICON_LEAD;
    }
    if columns.id {
        fixed += metrics.id;
        count += 1;
    }
    if columns.kind {
        fixed += metrics.kind;
        count += 1;
    }
    if columns.state {
        fixed += metrics.state;
        count += 1;
    }
    if columns.scope {
        count += 1;
    }
    (fixed, GAP * count.saturating_sub(1))
}

/// The width of the title and the scope in the room left.
fn flex_widths(title: usize, scope: usize, available: usize, has_scope: bool) -> (usize, usize) {
    if !has_scope {
        return (available.min(title), 0);
    }
    if title + scope <= available {
        return (title, scope);
    }
    let mut scope_width = scope.min(available / 2);
    let mut title_width = title.min(available - scope_width);
    let leftover = available - title_width - scope_width;
    let to_title = leftover.min(title - title_width);
    title_width += to_title;
    let leftover = leftover - to_title;
    scope_width += leftover.min(scope - scope_width);
    (title_width, scope_width)
}

/// The lines a row takes in the pane.
fn row_height(row: &Row) -> usize {
    1 + usize::from(row.body.is_some())
}

/// The lines of a row: its columns, and its body under them.
fn row_lines(
    row: &Row,
    width: usize,
    metrics: Metrics,
    icons: IconSet,
    theme: &Theme,
    selected: Option<&str>,
) -> Vec<Line<'static>> {
    let layout = layout(row, width.saturating_sub(view::BAR), metrics);
    let mut lines = vec![columns_line(
        row, &layout, width, metrics, icons, theme, selected,
    )];
    if let Some(line) = body_line(row, &layout, width, metrics, theme, selected) {
        lines.push(line);
    }
    lines
}

/// The row's columns line.
#[cfg(test)]
fn row_line(
    row: &Row,
    width: usize,
    metrics: Metrics,
    icons: IconSet,
    theme: &Theme,
    selected: Option<&str>,
) -> Line<'static> {
    let layout = layout(row, width.saturating_sub(view::BAR), metrics);
    columns_line(row, &layout, width, metrics, icons, theme, selected)
}

/// The row's own line: the bar, the icon, the id, the kind, the title, the
/// scope and the right-hand value.
fn columns_line(
    row: &Row,
    layout: &Layout,
    width: usize,
    metrics: Metrics,
    icons: IconSet,
    theme: &Theme,
    selected: Option<&str>,
) -> Line<'static> {
    if width == 0 {
        return Line::from("");
    }
    let inner = width.saturating_sub(view::BAR);
    let row_style = if row.settled {
        theme.text.dim
    } else {
        theme.text.normal
    };
    let id_style = if row.settled {
        theme.text.dim
    } else {
        theme.text.strong
    };
    let mut lead: Vec<Span<'static>> = Vec::new();
    if layout.columns.icon
        && let Some(icon) = row_icon(row)
    {
        lead.push(Span::raw(" "));
        lead.push(Span::styled(icon.glyph(icons), row_style));
        lead.push(Span::raw(" "));
    }
    let mut spans: Vec<Span<'static>> = Vec::new();
    if layout.columns.id {
        spans.push(Span::styled(pad(&row.id, metrics.id), id_style));
    }
    if layout.columns.kind {
        push_gap(&mut spans);
        spans.push(Span::styled(pad(&row.kind, metrics.kind), row_style));
    }
    push_gap(&mut spans);
    spans.push(Span::styled(
        pad(&cut_to(&row.title, layout.title), layout.title),
        row_style,
    ));
    if layout.columns.scope
        && let Some(scope) = &row.scope
    {
        push_gap(&mut spans);
        spans.push(Span::styled(cut_to(scope, layout.scope), row_style));
    }
    if layout.columns.state {
        push_gap(&mut spans);
        spans.push(Span::styled(pad(&row.value, metrics.state), row_style));
    }
    trim_trailing(&mut spans);
    let mut line = Line::from(spans);
    if line.width() == 0 && width > 0 {
        if inner == 0 {
            return Line::from(Span::styled(cut_to("…", width), theme.text.dim));
        }
        line = Line::from(Span::styled(cut_to("…", inner), theme.text.dim));
    }
    let mut spans = lead;
    spans.extend(line.spans);
    view::barred(
        Line::from(spans),
        width,
        selected == Some(row.id.as_str()),
        icons,
        theme,
    )
}

/// The column the row's title starts at.
fn title_start(layout: &Layout, metrics: Metrics) -> usize {
    let mut start = 0;
    if layout.columns.icon {
        start += ICON_LEAD;
    }
    if layout.columns.id {
        start += metrics.id + GAP;
    }
    if layout.columns.kind {
        start += metrics.kind + GAP;
    }
    start
}

/// The column the row's body starts at.
fn body_indent(layout: &Layout, metrics: Metrics, width: usize) -> usize {
    let indent = view::BAR + title_start(layout, metrics);
    if indent < width { indent } else { 0 }
}

/// The row's second line: the item's own body, cut, under the row's text.
fn body_line(
    row: &Row,
    layout: &Layout,
    width: usize,
    metrics: Metrics,
    theme: &Theme,
    selected: Option<&str>,
) -> Option<Line<'static>> {
    let body = row.body.as_deref()?;
    if width == 0 {
        return Some(Line::from(""));
    }
    let indent = body_indent(layout, metrics, width);
    let room = width - indent;
    let mut spans: Vec<Span<'static>> = Vec::new();
    if indent > 0 {
        spans.push(Span::raw(" ".repeat(indent)));
    }
    spans.push(Span::styled(cut_to(body, room), theme.text.dim));
    let line = Line::from(spans);
    if selected == Some(row.id.as_str()) {
        return Some(selected_line(line, width, theme));
    }
    Some(line)
}

/// Add the gap between two columns.
fn push_gap(spans: &mut Vec<Span<'static>>) {
    if !spans.is_empty() {
        spans.push(Span::raw(" ".repeat(GAP)));
    }
}

/// Remove the trailing spaces of the last span.
fn trim_trailing(spans: &mut Vec<Span<'static>>) {
    let Some(last) = spans.last_mut() else {
        return;
    };
    let trimmed = last.content.trim_end_matches(' ').to_string();
    if trimmed != last.content.as_ref() {
        last.content = trimmed.into();
    }
    while spans.last().is_some_and(|span| span.content.is_empty()) {
        spans.pop();
    }
}

/// The style of a group's label.
fn group_style(kind: GroupKind, theme: &Theme) -> Style {
    match kind {
        GroupKind::Ideas | GroupKind::SmallTasks | GroupKind::Open => theme.text.normal,
        GroupKind::Drafts | GroupKind::Draft => phase_style(theme, Status::Draft),
        GroupKind::Promoted | GroupKind::Dismissed | GroupKind::Flat => theme.text.dim,
    }
}

/// The header of a group the fold cannot fold: its label and the count of the
/// rows the fold leaves in it as a badge.
fn header_for(group: &Group, fold: Fold, width: usize, theme: &Theme) -> Line<'static> {
    let count = if group.kind.closed() {
        group.rows.len()
    } else {
        rows_left(group, fold)
    };
    header(group.kind, count, width, theme)
}

/// The header of a group: its label, and the count of its rows as a badge.
fn header(kind: GroupKind, count: usize, width: usize, theme: &Theme) -> Line<'static> {
    let label = kind.label();
    let digits = count.to_string();
    let style = group_style(kind, theme);
    let separator = "  ";
    let fixed = text_width(separator) + text_width(&digits);
    if width >= text_width(label) + fixed {
        return Line::from(vec![
            Span::styled(label.to_string(), style),
            Span::raw(separator),
            chrome::badge(count, theme),
        ]);
    }
    if width > fixed {
        let room = width - fixed;
        return Line::from(vec![
            Span::styled(cut_to(label, room), style),
            Span::raw(separator),
            chrome::badge(count, theme),
        ]);
    }
    if width >= text_width(&digits) {
        return Line::from(chrome::badge(count, theme));
    }
    Line::from(Span::styled(cut_to(label, width), style))
}

/// What the tab does not show, announced through the shared rule: each group
/// with the rows of it that are left out. A group whose header was dropped for
/// room is named as hidden, not as zero. Under a flat order the count is one
/// summary row, as on the Tasks tab.
fn announcement(
    groups: &[Group],
    omitted: &[usize],
    headers: &[bool],
    present: &[bool],
    width: usize,
    room: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, bool) {
    if groups.len() == 1 && groups[0].kind == GroupKind::Flat {
        let count = omitted.first().copied().unwrap_or(0);
        let digits = count.to_string();
        let line = if text_width(&digits) + text_width(" hidden") <= width {
            Line::from(vec![
                Span::styled(digits, theme.text.strong),
                Span::styled(" hidden".to_string(), theme.text.dim),
            ])
        } else {
            Line::from(Span::styled(cut_to(&digits, width), theme.text.strong))
        };
        if room == 0 {
            return (Vec::new(), true);
        }
        return (vec![line], false);
    }
    let named: Vec<announce::Group> = groups
        .iter()
        .enumerate()
        .filter_map(|(index, group)| {
            if group.closed && headers[index] && omitted[index] == 0 {
                return None;
            }
            Some(announce::Group {
                label: group.kind.label().to_string(),
                style: group_style(group.kind, theme),
                count: omitted[index],
                dropped: omitted[index] == 0 && !headers[index] && !present[index],
            })
        })
        .collect();
    announce::lines(&named, width, room, theme)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;

    use super::*;
    use coding_crew_core::ItemKind;
    use coding_crew_theme::Preset;

    fn mock_work() -> Work {
        Work::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mock-data/coding-crew/work"))
    }

    fn theme() -> Theme {
        Theme::preset(Preset::Dark)
    }

    /// Draw the tab and return the rows it shows.
    fn draw(work: &Work, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        terminal
            .draw(|frame| render(frame, frame.area(), work, &theme(), None))
            .expect("drawing the backlog");
        let buffer = terminal.backend().buffer();
        let area = *buffer.area();
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buffer.cell((x, y)).map(|cell| cell.symbol()).unwrap_or(" "))
                    .collect::<String>()
            })
            .collect()
    }

    /// Draw the tab under an order and fold of the test's choosing.
    fn render_with_order(
        work: &Work,
        width: u16,
        height: u16,
        order: Order,
        fold: Fold,
    ) -> Vec<String> {
        render_filtered(work, width, height, order, fold, "")
    }

    /// Draw the tab under an order, fold and filter of the test's choosing.
    fn render_filtered(
        work: &Work,
        width: u16,
        height: u16,
        order: Order,
        fold: Fold,
        filter: &str,
    ) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        terminal
            .draw(|frame| {
                let _ = render_with(
                    frame,
                    frame.area(),
                    work,
                    &theme(),
                    IconSet::Nerd,
                    None,
                    &mut View::default(),
                    order,
                    filter,
                    fold,
                );
            })
            .expect("drawing the backlog");
        let buffer = terminal.backend().buffer();
        let area = *buffer.area();
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buffer.cell((x, y)).map(|cell| cell.symbol()).unwrap_or(" "))
                    .collect::<String>()
            })
            .collect()
    }

    /// A fold that shows the closed rows.
    fn open_fold() -> Fold {
        let mut fold = Fold::default();
        fold.toggle();
        fold
    }

    /// Compare fixture rows by the fields the model pins, leaving the stamps
    /// and the derived values to the sort tests.
    fn assert_fixture(actual: &[Row], expected: &[Row]) {
        assert_eq!(actual.len(), expected.len());
        for (row, want) in actual.iter().zip(expected) {
            assert_eq!(row.id, want.id);
            assert_eq!(row.kind, want.kind);
            assert_eq!(row.title, want.title);
            assert_eq!(row.scope, want.scope);
            assert_eq!(row.state, want.state);
            assert_eq!(row.body, want.body);
            assert_eq!(row.settled, want.settled);
            assert_eq!(row.closed, want.closed);
        }
    }

    /// Draw the tab and return every cell, with its colour.
    fn draw_cells(work: &Work, width: u16, height: u16) -> Vec<Vec<(char, Color)>> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        terminal
            .draw(|frame| render(frame, frame.area(), work, &theme(), None))
            .expect("drawing the backlog");
        let buffer = terminal.backend().buffer();
        let area = *buffer.area();
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| {
                        let cell = buffer.cell((x, y)).expect("a cell");
                        (cell.symbol().chars().next().unwrap_or(' '), cell.fg)
                    })
                    .collect()
            })
            .collect()
    }

    /// The text of some lines.
    fn text_of(lines: &[Line<'_>]) -> String {
        lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<String>>()
            .join("\n")
    }

    /// The text of one built line.
    fn line_text(line: &Line<'_>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>()
    }

    /// The widths of the fixed columns, with every column shown.
    fn metrics(groups: &[Group]) -> Metrics {
        Metrics {
            id: id_width(groups),
            kind: kind_width(groups),
            state: state_width(groups),
            columns: CANDIDATES[0],
            cut: false,
        }
    }

    /// The metrics of the group that holds the row `id`, `width` wide.
    fn metrics_of(groups: &[Group], id: &str, width: usize) -> Metrics {
        let group = groups
            .iter()
            .find(|group| group.rows.iter().any(|row| row.id == id))
            .expect("a row of the tab");
        group_metrics(groups, group, width)
    }

    /// The lines of the tab that are wider than the pane.
    ///
    /// The check the width test is made of: it must be able to fail.
    fn too_wide(lines: &[Line<'_>], width: usize) -> Vec<String> {
        lines
            .iter()
            .filter(|line| line.width() > width)
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect()
    }

    /// A work folder with the tasks and items given.
    fn work_of(tasks: Vec<Task>, items: Vec<Item>) -> Work {
        Work {
            root: PathBuf::new(),
            tasks,
            items,
            batches: Vec::new(),
            errors: Vec::new(),
            activity: None,
            missing: None,
        }
    }

    /// A row as the test expects it.
    fn row(
        id: &str,
        kind: &str,
        title: &str,
        scope: Option<&str>,
        state: &str,
        body: Option<&str>,
        settled: bool,
    ) -> Row {
        Row {
            id: id.to_string(),
            kind: kind.to_string(),
            title: title.to_string(),
            scope: scope.map(str::to_string),
            state: state.to_string(),
            value: if state == "promoted" {
                "promoted".to_string()
            } else {
                state.to_string()
            },
            body: body.map(str::to_string),
            settled,
            closed: matches!(state, "promoted" | "dismissed"),
            created: String::new(),
            updated: String::new(),
            promoted_to: None,
            tags: Vec::new(),
        }
    }

    #[test]
    fn the_groups_and_the_fixture_rows_are_pinned() {
        let work = mock_work();
        let groups = groups(&work);
        assert_eq!(
            [groups[0].kind, groups[1].kind, groups[2].kind],
            GroupKind::ALL,
            "the three groups are in the order of the tab"
        );
        assert_eq!(groups[0].rows.len(), 1, "ideas");
        assert_eq!(groups[1].rows.len(), 4, "small tasks");
        assert_eq!(groups[2].rows.len(), 6, "drafts");
        assert_fixture(
            &groups[0].rows,
            &[row(
                "ITM01",
                "idea",
                "The Overview says how long the run has been going",
                Some("the Overview's activity block"),
                "open",
                Some("The activity block says what happened; it does not say when the run began."),
                false,
            )],
        );

        assert_fixture(
            &groups[1].rows,
            &[
                row(
                    "ITM02",
                    "feature",
                    "The Path row names the round it waits on",
                    Some("the Path rows, the review state"),
                    "open",
                    Some("A task in review waits on a round number the Path row does not show."),
                    false,
                ),
                row(
                    "ITM03",
                    "bug",
                    "hugo says its configuration home could not be made",
                    Some("hugo's sidebar, the configuration home"),
                    "open",
                    Some(
                        "A home that cannot be created blanks the sidebar instead of naming the path.",
                    ),
                    false,
                ),
                row(
                    "ITM04",
                    "feature",
                    "The light theme families",
                    Some("Catppuccin Latte, Nord Light, Dracula Alucard"),
                    "dismissed",
                    Some(
                        "Catppuccin Latte, Nord Light and Dracula Alucard would finish the families.",
                    ),
                    true,
                ),
                row(
                    "ITM05",
                    "bug",
                    "The candidate row cuts a wide title",
                    Some("the candidate row"),
                    "promoted",
                    Some("The candidate row overflows when the title is wider than the row."),
                    true,
                ),
            ],
        );

        assert_fixture(
            &groups[2].rows,
            &[
                row(
                    "TSK01",
                    "draft",
                    "The Settings tab remembers the chosen theme",
                    None,
                    "draft",
                    None,
                    true,
                ),
                row(
                    "TSK02",
                    "draft",
                    "The footer says how many rows it hides",
                    None,
                    "draft",
                    None,
                    true,
                ),
                row(
                    "TSK03",
                    "draft",
                    "hugo opens the herdr tab and starts its agent",
                    None,
                    "draft",
                    None,
                    true,
                ),
                row(
                    "TSK27",
                    "draft",
                    "The candidate row cuts a wide title",
                    Some("the candidate row"),
                    "draft",
                    None,
                    true,
                ),
                row(
                    "TSK28",
                    "draft",
                    "The review nests a round with no findings",
                    None,
                    "draft",
                    None,
                    true,
                ),
                row(
                    "TSK30",
                    "draft",
                    "The review shows a finding that belongs to no round",
                    None,
                    "draft",
                    None,
                    true,
                ),
            ],
        );
    }

    #[test]
    fn a_one_row_pane_names_every_group_it_hides() {
        // At content width 38 the packed `group (count hidden)` rows do not
        // fit a one- or two-row pane. The compact shape names every group
        // and count instead of falling back to a bare total.
        let groups = groups(&mock_work());
        for height in [1usize, 2] {
            let text = text_of(&lines(&groups, 38, height, &theme(), IconSet::Nerd, None));
            for group in &groups {
                let name = group.kind.label();
                assert!(text.contains(name), "{height}: {name} is missing: {text}");
                assert!(
                    text.contains(&group.rows.len().to_string()),
                    "{height}: the count of {name} is missing: {text}"
                );
            }
        }
    }

    #[test]
    fn a_dropped_header_is_announced_as_hidden_not_as_zero() {
        // The two empty groups' headers are dropped for room. Their entries
        // say the groups are hidden, not that they hide zero rows.
        let theme = theme();
        let groups = groups(&mock_work());
        let (rows, _) = announcement(
            &groups,
            &[0, 0, 0],
            &[true, false, false],
            &[false; 3],
            40,
            10,
            &theme,
        );
        let text = said_text(&rows);
        assert!(text.contains("SMALL TASKS (hidden)"), "{text}");
        assert!(text.contains("DRAFTS (hidden)"), "{text}");
        assert!(!text.contains("SMALL TASKS (0 hidden)"), "{text}");
        assert!(!text.contains("DRAFTS (0 hidden)"), "{text}");
    }

    /// The text of some announcement lines.
    fn said_text(rows: &[Line<'_>]) -> String {
        rows.iter()
            .map(|row| {
                row.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<String>>()
            .join(" ")
    }

    #[test]
    fn a_shown_group_is_not_announced_as_wholly_hidden() {
        // A rescue draws the cursor's only row of IDEAS. The header is gone,
        // but the group is on screen: the announcement says none of it is
        // hidden rather than claiming the whole group is.
        let theme = theme();
        let groups = groups(&mock_work());
        let (rows, _) = announcement(
            &groups,
            &[0, 4, 5],
            &[false, false, false],
            &[true, false, false],
            40,
            10,
            &theme,
        );
        let text = said_text(&rows);
        assert!(text.contains("IDEAS (0 hidden)"), "{text}");
        assert!(!text.contains("IDEAS (hidden)"), "{text}");
    }

    #[test]
    fn an_empty_first_group_keeps_its_header_in_a_short_pane() {
        // No ideas and many small tasks: the empty IDEAS group leads the tab.
        // Its header is drawn, and the announcement does not call it hidden.
        let groups = [
            Group {
                kind: GroupKind::Ideas,
                closed: false,
                rows: Vec::new(),
            },
            Group {
                kind: GroupKind::SmallTasks,
                closed: false,
                rows: (1..=8)
                    .map(|n| {
                        row(
                            &format!("ITM{n:02}"),
                            "bug",
                            "a small task",
                            None,
                            "open",
                            None,
                            true,
                        )
                    })
                    .collect(),
            },
        ];
        for height in [3usize, 4, 5, 6] {
            let text = text_of(&lines(&groups, 60, height, &theme(), IconSet::Nerd, None));
            assert!(text.contains("IDEAS  0"), "{height}: {text}");
            assert!(!text.contains("IDEAS (hidden)"), "{height}: {text}");
        }
    }

    #[test]
    fn a_compact_announcement_that_cannot_say_hidden_is_marked() {
        // The compact shape names every group and count, but the word does
        // not fit beside them. It is not dropped silently: the row is marked
        // with `…`.
        let theme = theme();
        let groups = groups(&mock_work());
        let (rows, cut) = announcement(
            &groups,
            &[0, 4, 5],
            &[true, false, false],
            &[true, false, false],
            36,
            1,
            &theme,
        );
        assert!(cut);
        let text = said_text(&rows);
        for name in ["IDEAS", "SMALL TASKS", "DRAFTS"] {
            assert!(text.contains(name), "{text}");
        }
        assert!(text.contains('…'), "{text}");
    }

    #[test]
    fn a_two_column_pane_does_not_panic() {
        // A pane narrower than its border has no content columns. It draws
        // nothing rather than panicking, and the footer carries the count.
        let work = mock_work();
        let groups = groups(&work);
        let (rows, announced, shown, _) =
            old_window(&groups, 0, 1, &theme(), IconSet::Nerd, Some("ITM01"), 0);
        assert!(rows.len() <= 1, "{rows:?}");
        assert!(!announced);
        assert!(shown.len() <= 1);
        // And the rendered tab at the reported size.
        let _ = draw(&work, 2, 5);
    }

    #[test]
    fn a_one_row_announcement_is_cut_with_a_word() {
        // However narrow the pane, an announcement that cannot name every
        // group says what it is: the word, or the marker that says it was
        // cut. (Above 29 columns every group and count fits on the row.)
        let groups = groups(&mock_work());
        for width in 10..=29 {
            let text = text_of(&lines(&groups, width, 1, &theme(), IconSet::Nerd, None));
            let last = text
                .lines()
                .last()
                .unwrap_or_else(|| panic!("{width}: no announcement"));
            assert!(
                last.contains("hidden") || last.ends_with('…'),
                "{width}: {last:?} is cut without a word"
            );
        }
    }

    #[test]
    fn a_row_whose_content_is_zero_width_says_so() {
        // A row with an empty title and no scope has nothing to draw at a
        // one-column pane: it says the content was dropped rather than
        // drawing a blank line.
        let mut item = Item::new("ITM01", "");
        item.scope = Vec::new();
        let work = work_of(Vec::new(), vec![item]);
        let groups = groups(&work);
        let metrics = Metrics {
            id: id_width(&groups),
            kind: kind_width(&groups),
            state: state_width(&groups),
            columns: CANDIDATES[0],
            cut: false,
        };
        let line = row_line(
            &groups[0].rows[0],
            1,
            metrics,
            IconSet::Nerd,
            &theme(),
            None,
        );
        assert!(line.width() > 0, "the row is blank");
        let text = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>();
        assert_eq!(text, "…", "the dropped row is not announced");
    }

    #[test]
    fn a_dismissed_and_a_promoted_item_are_visible_as_such() {
        // The group keeps its states once every one of its rows fits them: at
        // 110 inside the border every row of SMALL TASKS does.
        let rows =
            render_with_order(&mock_work(), 112, 40, Order::default(), open_fold()).join("\n");
        let dismissed = rows
            .lines()
            .find(|line| line.contains("ITM04"))
            .unwrap_or_else(|| panic!("no dismissed row: {rows}"));
        assert!(dismissed.contains("dismissed"), "{dismissed}");
        let promoted = rows
            .lines()
            .find(|line| line.contains("ITM05"))
            .unwrap_or_else(|| panic!("no promoted row: {rows}"));
        assert!(promoted.contains("promoted"), "{promoted}");
        assert!(promoted.contains("TSK27"), "{promoted}");
    }

    #[test]
    fn every_draft_task_is_in_the_backlog_and_no_other_task_is() {
        let work = mock_work();
        let groups = groups(&work);
        let shown: Vec<&str> = groups[2].rows.iter().map(|row| row.id.as_str()).collect();
        let drafts: Vec<&str> = work
            .tasks
            .iter()
            .filter(|task| task.status == Status::Draft)
            .map(|task| task.id.as_str())
            .collect();
        assert_eq!(shown, drafts);
        for task in &work.tasks {
            if task.status != Status::Draft {
                assert!(
                    !shown.contains(&task.id.as_str()),
                    "{} is not a draft",
                    task.id
                );
            }
        }
    }

    #[test]
    fn the_rows_are_sorted_by_id_within_their_group() {
        let groups = groups(&mock_work());
        for group in groups {
            let ids: Vec<&str> = group.rows.iter().map(|row| row.id.as_str()).collect();
            let mut sorted = ids.clone();
            sorted.sort_unstable();
            assert_eq!(ids, sorted, "{:?}", group.kind);
        }
    }

    #[test]
    fn the_groups_have_the_shape_of_the_spec() {
        let work = mock_work();
        let text = draw(&work, 100, 40).join("\n");
        for (name, count) in [("OPEN", 3), ("DRAFT", 6)] {
            let heading = format!("{name}  {count}");
            assert!(text.contains(&heading), "{heading} is missing: {text}");
        }
        for (name, count) in [("PROMOTED", 1), ("DISMISSED", 1)] {
            let heading = format!("▸ {name}  {count}");
            assert!(text.contains(&heading), "{heading} is missing: {text}");
        }
        let open = text.find("OPEN  3").expect("the open heading");
        let draft = text.find("DRAFT  6").expect("the draft heading");
        let promoted = text.find("PROMOTED  1").expect("the promoted heading");
        let dismissed = text.find("DISMISSED  1").expect("the dismissed heading");
        assert!(
            open < draft && draft < promoted && promoted < dismissed,
            "{text}"
        );
        // The kind order keeps the Backlog's three kind groups.
        let kind = render_with_order(
            &work,
            100,
            40,
            Order {
                key: Key::Kind,
                reverse: false,
            },
            Fold::default(),
        )
        .join("\n");
        for (name, count) in [("IDEAS", 1), ("SMALL TASKS", 2), ("DRAFTS", 6)] {
            let heading = format!("{name}  {count}");
            assert!(
                kind.contains(&heading),
                "{heading} is missing in the kind order: {kind}"
            );
        }
        assert!(kind.contains("2 closed hidden"), "{kind}");
        let ideas = kind.find("IDEAS  1").expect("the ideas heading");
        let small = kind
            .find("SMALL TASKS  2")
            .expect("the small tasks heading");
        let drafts = kind.find("DRAFTS  6").expect("the drafts heading");
        assert!(ideas < small && small < drafts, "{kind}");
    }

    #[test]
    fn a_wide_row_shows_every_column() {
        // A group shows its kind and state only when every one of its rows
        // fits them beside its title and scope: at 118 inside the border every
        // row of SMALL TASKS does, and the selection bar and the icon's lead
        // take their columns.
        let text =
            render_with_order(&mock_work(), 120, 40, Order::default(), open_fold()).join("\n");
        let row = text
            .lines()
            .find(|line| line.contains("ITM04"))
            .unwrap_or_else(|| panic!("no ITM04 row: {text}"));
        assert!(row.contains("feature"), "{row}");
        assert!(row.contains("The light theme families"), "{row}");
        assert!(row.contains("dismissed"), "{row}");
        let row = text
            .lines()
            .find(|line| line.contains("TSK27"))
            .unwrap_or_else(|| panic!("no TSK27 row: {text}"));
        assert!(row.contains("the candidate row"), "{row}");
        assert!(row.contains("draft"), "{row}");
    }

    #[test]
    fn the_empty_backlog_says_so() {
        let mut task = Task::new("TSK01", "a task");
        task.status = Status::Approved;
        for work in [Work::default(), work_of(vec![task], Vec::new())] {
            let text = draw(&work, 40, 10).join("\n");
            assert!(text.contains("no backlog yet"), "{text}");
            assert!(!text.contains("IDEAS"), "{text}");
        }
    }

    #[test]
    fn no_built_line_is_wider_than_the_pane() {
        let work = mock_work();
        let groups = groups(&work);
        for width in 1..=120 {
            for height in 1..=40 {
                let lines = lines(&groups, width, height, &theme(), IconSet::Nerd, None);
                assert!(
                    too_wide(&lines, width).is_empty(),
                    "{width}x{height}: {:?}",
                    too_wide(&lines, width)
                );
                assert!(
                    lines.len() <= height,
                    "{width}x{height}: {} lines",
                    lines.len()
                );
            }
        }
    }

    #[test]
    fn the_width_check_can_fail() {
        let wide = vec![Line::from(Span::raw("x".repeat(41)))];
        assert_eq!(too_wide(&wide, 40).len(), 1);
        let exact = vec![Line::from(Span::raw("x".repeat(40)))];
        assert!(too_wide(&exact, 40).is_empty());
    }

    #[test]
    fn a_narrow_row_drops_whole_columns() {
        let work = mock_work();
        let groups = groups(&work);
        for width in 1..=120 {
            let built = lines(&groups, width, 40, &theme(), IconSet::Nerd, None);
            let mut at = 0;
            for group in &groups {
                if group.rows.is_empty() {
                    continue;
                }
                at += 1; // the header
                let metrics = group_metrics(&groups, group, width);
                for row in &group.rows {
                    let text = built[at]
                        .spans
                        .iter()
                        .map(|span| span.content.as_ref())
                        .collect::<String>();
                    // The row's next line is its body, when it has one.
                    at += row_height(row);
                    let layout = layout(row, width.saturating_sub(view::BAR), metrics);
                    // The selection bar and the icon's lead come before the
                    // columns: the columns are what the test reads.
                    let lead = view::BAR + if layout.columns.icon { ICON_LEAD } else { 0 };
                    let text: String = text.chars().skip(lead).collect();
                    // A fixed column is shown whole, or not at all.
                    if layout.columns.id {
                        assert!(text.starts_with(&row.id), "{width}: {text:?}");
                    }
                    if layout.columns.kind {
                        let start = if layout.columns.id {
                            metrics.id + GAP
                        } else {
                            0
                        };
                        assert!(
                            text[start..].starts_with(&row.kind),
                            "{width}: a cut kind: {text:?}"
                        );
                    }
                    if layout.columns.state {
                        assert!(
                            text.trim_end().ends_with(&row.value),
                            "{width}: a cut value: {text:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_row_shows_the_item_body_on_its_second_line() {
        // The body is the row's own second line, indented to where the row's
        // title starts and painted dim, so it reads as the row's and never
        // competes with the title.
        let work = mock_work();
        let groups = groups(&work);
        let metrics = metrics(&groups);
        let theme = theme();
        let row = &groups[0].rows[0];
        let body = row.body.clone().expect("the idea carries a body");
        let built = row_lines(row, 98, metrics, IconSet::Nerd, &theme, None);
        assert_eq!(built.len(), 2, "the row is not two lines");
        let layout = layout(row, 98 - view::BAR, metrics);
        let indent = " ".repeat(body_indent(&layout, metrics, 98));
        assert!(!indent.is_empty(), "the body is not indented");
        assert_eq!(line_text(&built[1]), format!("{indent}{body}"));
        let body_span = built[1]
            .spans
            .iter()
            .find(|span| !span.content.trim().is_empty())
            .expect("the body span");
        assert_eq!(body_span.style, theme.text.dim, "the body is not dim");
        let title_span = built[0]
            .spans
            .iter()
            .find(|span| span.content.as_ref() == row.title)
            .expect("the title span");
        assert_eq!(title_span.style, theme.text.normal);
        // The screen draws the same two lines.
        let screen = draw(&work, 100, 40);
        let at = screen
            .iter()
            .position(|line| line.contains("ITM01"))
            .unwrap_or_else(|| panic!("no ITM01 row: {screen:#?}"));
        assert!(screen[at + 1].contains(&body), "{:#?}", &screen[at..at + 3]);
    }

    #[test]
    fn a_body_that_does_not_fit_is_cut_with_the_tab_marker() {
        // Only the body gives way: the columns keep their widths, and a cut
        // body always ends in the tab's own marker. The cut is on a grapheme
        // boundary, so half a grapheme is never drawn.
        let body = "é👩‍💻e\u{0301}界abc ".repeat(4);
        let mut item = Item::new("ITM01", "a title");
        item.body = body.clone();
        let work = work_of(Vec::new(), vec![item]);
        let groups = groups(&work);
        let metrics = metrics(&groups);
        let row = &groups[0].rows[0];
        let body = row.body.clone().expect("the body the row carries");
        assert_eq!(row_height(row), 2);
        for width in 1..=120 {
            let built = row_lines(row, width, metrics, IconSet::Nerd, &theme(), None);
            assert_eq!(built.len(), 2, "{width}: the row is not two lines");
            assert!(built[1].width() <= width, "{width}: a wider body");
            let layout = layout(row, width.saturating_sub(view::BAR), metrics);
            let indent = " ".repeat(body_indent(&layout, metrics, width));
            let text = line_text(&built[1]);
            let shown = text
                .strip_prefix(&indent)
                .unwrap_or_else(|| panic!("{width}: the body is not indented: {text:?}"));
            let head = shown.strip_suffix('…').unwrap_or(shown);
            assert!(
                is_grapheme_prefix(head, &body),
                "{width}: {shown:?} cuts a grapheme"
            );
            if text_width(&body) + indent.len() > width {
                assert!(
                    shown.ends_with('…'),
                    "{width}: a cut body reads as the whole one: {shown:?}"
                );
            }
        }
    }

    #[test]
    fn a_row_with_a_body_is_drawn_in_both_lines_or_in_neither() {
        // The row is atomic: its columns and its body are drawn together, so
        // the row the window counts is the row it draws. A two-line row is
        // never counted as one.
        let work = mock_work();
        let groups = groups(&work);
        let theme = theme();
        let rows: Vec<&Row> = groups.iter().flat_map(|group| group.rows.iter()).collect();
        for width in [40usize, 60, 98] {
            for height in 1..=14 {
                let (built, _, shown, _) =
                    old_window(&groups, width, height, &theme, IconSet::Nerd, None, 0);
                assert!(
                    built.len() <= height,
                    "{width}x{height}: {} lines",
                    built.len()
                );
                let texts: Vec<String> = built.lines.iter().map(line_text).collect();
                for index in &shown {
                    let row = rows[*index];
                    let metrics = metrics_of(&groups, &row.id, width);
                    for line in row_lines(row, width, metrics, IconSet::Nerd, &theme, None) {
                        let text = line_text(&line);
                        assert!(
                            texts.contains(&text),
                            "{width}x{height}: {} is drawn in half: {texts:#?}",
                            row.id
                        );
                    }
                }
                // A row with no body draws no second line at all.
                assert!(
                    !texts.iter().any(|text| text.trim().is_empty()),
                    "{width}x{height}: a blank second line: {texts:#?}"
                );
            }
        }
    }

    #[test]
    fn a_two_line_row_is_counted_as_two_in_the_announcement() {
        // At five content rows the idea's row fits only when its body line is
        // counted: the header, the row and its body fill three, the second
        // header one, and the announcement one. The next row is left out
        // whole rather than squeezed in as its columns alone.
        let work = mock_work();
        let groups = groups(&work);
        let (built, announced, shown, whole) =
            old_window(&groups, 98, 5, &theme(), IconSet::Nerd, None, 0);
        assert!(announced && whole, "the window did not choose to announce");
        assert_eq!(shown, vec![0], "the window shows one row");
        let text = text_of(&built.lines);
        assert!(text.contains("ITM01"), "{text}");
        assert!(text.contains("The activity block"), "{text}");
        assert!(!text.contains("ITM02"), "{text}");
        let small = groups[1].rows.len();
        assert!(
            text.contains(&format!("SMALL TASKS ({small} hidden)")),
            "{text}"
        );
    }

    #[test]
    fn a_two_line_row_is_drawn_whole_from_any_first_row() {
        // Scrolled to any first row, a shown two-line row is drawn with its
        // body under its columns, and the lines drawn fit the pane.
        let work = mock_work();
        let groups = groups(&work);
        let theme = theme();
        let rows: Vec<&Row> = groups.iter().flat_map(|group| group.rows.iter()).collect();
        assert!(
            rows.iter().any(|row| row.body.is_some()),
            "the mock holds no two-line row"
        );
        for first in 0..rows.len() {
            for height in 2..=12 {
                let (built, _, shown, _) =
                    old_window(&groups, 98, height, &theme, IconSet::Nerd, None, first);
                assert!(
                    built.len() <= height,
                    "{first}/{height}: {} lines in the pane",
                    built.len()
                );
                let drawn: Vec<String> = built.lines.iter().map(line_text).collect();
                for index in &shown {
                    let row = rows[*index];
                    let metrics = metrics_of(&groups, &row.id, 98);
                    let mut from = 0;
                    for line in row_lines(row, 98, metrics, IconSet::Nerd, &theme, None) {
                        let text = line_text(&line);
                        let at = drawn[from..].iter().position(|other| *other == text);
                        assert!(
                            at.is_some(),
                            "{first}/{height}: {} is drawn in half: {drawn:?}",
                            row.id
                        );
                        from += at.unwrap_or(0) + 1;
                    }
                }
            }
        }
    }

    #[test]
    fn a_zero_width_body_is_a_blank_line_as_the_columns_are() {
        // A pane with no content columns draws both lines of a two-line row
        // blank, so the row is counted as the two lines it takes.
        let work = mock_work();
        let groups = groups(&work);
        let row = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.body.is_some())
            .expect("a two-line row");
        let metrics = metrics_of(&groups, &row.id, 98);
        let lines = row_lines(row, 0, metrics, IconSet::Nerd, &theme(), None);
        assert_eq!(lines.len(), 2, "the row is not counted as two lines");
        assert!(
            lines.iter().all(|line| line_text(line).is_empty()),
            "{lines:?}"
        );
    }

    #[test]
    fn an_item_with_no_body_draws_the_row_it_draws_today() {
        // An item with no body is one line, byte for byte the row of today.
        let mut item = Item::new("ITM01", "only an idea");
        item.body = String::new();
        item.scope = Vec::new();
        let work = work_of(Vec::new(), vec![item]);
        let groups = groups(&work);
        let metrics = metrics(&groups);
        let row = &groups[0].rows[0];
        assert_eq!(row.body, None, "an empty body is not a body");
        assert_eq!(row_height(row), 1);
        assert_eq!(
            row_lines(row, 98, metrics, IconSet::Nerd, &theme(), None),
            vec![row_line(row, 98, metrics, IconSet::Nerd, &theme(), None)]
        );
        // Three headers and the row: no second line is drawn for it.
        let built = lines(&groups, 98, 40, &theme(), IconSet::Nerd, None);
        assert_eq!(built.len(), 4, "{built:#?}");
        assert!(text_of(&built).contains("only an idea"));
    }

    #[test]
    fn a_multi_line_body_is_drawn_as_the_one_body_it_is() {
        // The body is one sentence: its whitespace is normalised, never cut at
        // the first line, so the row never shows a summary of it.
        let mut item = Item::new("ITM01", "a title");
        item.body = "first line\nsecond   line".to_string();
        let work = work_of(Vec::new(), vec![item]);
        let groups = groups(&work);
        assert_eq!(
            groups[0].rows[0].body,
            Some("first line second line".to_string())
        );
    }

    #[test]
    fn the_cursor_is_never_on_a_row_drawn_in_half() {
        // At every height from two up, the cursor's row is drawn whole: its
        // columns and its body. Only a one-line pane cannot hold the body,
        // and there the row is drawn in the one line it is counted as.
        let work = mock_work();
        let groups = groups(&work);
        let theme = theme();
        let ids = row_ids(&work);
        let rows: Vec<&Row> = groups.iter().flat_map(|group| group.rows.iter()).collect();
        for id in &ids {
            let index = ids.iter().position(|other| other == id).expect("an id");
            let row = rows[index];
            let metrics = metrics_of(&groups, id, 98);
            for height in 2..=10 {
                let (built, _, _, _) =
                    old_window(&groups, 98, height, &theme, IconSet::Nerd, Some(id), 0);
                for line in row_lines(row, 98, metrics, IconSet::Nerd, &theme, Some(id)) {
                    let text = line_text(&line);
                    assert!(
                        built
                            .lines
                            .iter()
                            .any(|built_line| line_text(built_line) == text),
                        "{id} at {height}: the cursor's row is drawn in half: {built:#?}"
                    );
                }
            }
            // A one-line pane draws the columns line, and counts one row.
            let (built, announced, shown, _) =
                old_window(&groups, 98, 1, &theme, IconSet::Nerd, Some(id), 0);
            assert_eq!(built.len(), 1, "{id}: a one-line pane drew more");
            assert!(!announced, "{id}: a one-line pane announced");
            assert_eq!(shown, vec![index], "{id}: the cursor's row is not counted");
            assert_eq!(
                line_text(&built.lines[0]),
                line_text(&row_line(row, 98, metrics, IconSet::Nerd, &theme, Some(id))),
                "{id}: a one-line pane did not draw the row"
            );
        }
    }

    #[test]
    fn a_selected_row_paints_its_body_with_the_selection_too() {
        let theme = theme();
        let groups = groups(&mock_work());
        let metrics = metrics(&groups);
        let row = &groups[0].rows[0];
        let selection = theme.text.selected_bg;
        let built = row_lines(row, 98, metrics, IconSet::Nerd, &theme, Some("ITM01"));
        assert_eq!(built.len(), 2);
        // The bar is on the first line only, in its own paint: the rest of
        // both lines is the selection's.
        assert_eq!(built[0].spans[0].content, "▌");
        for (index, line) in built.iter().enumerate() {
            assert_eq!(line.width(), 98, "the selection bar stops short");
            let painted = if index == 0 {
                &line.spans[1..]
            } else {
                &line.spans[..]
            };
            for span in painted {
                assert_eq!(span.style.bg, selection.bg, "{span:?} is not the selection");
            }
        }
    }

    #[test]
    fn the_title_and_the_scope_keep_their_room() {
        // The icon, the kind, the state and then the id give way, whole,
        // before the title and the scope are cut: at 81 the title and the scope
        // of ITM02 are still whole, and its group's ids have given way with the
        // rest of the group's fixed columns.
        let groups = groups(&mock_work());
        let text = text_of(&lines(&groups, 81, 40, &theme(), IconSet::Nerd, None));
        let row = text
            .lines()
            .find(|line| line.contains("The Path row"))
            .unwrap_or_else(|| panic!("no 'The Path row' row: {text}"));
        assert!(
            row.contains("The Path row names the round it waits on"),
            "{row}"
        );
        assert!(row.contains("the Path rows"), "{row}");
        assert!(!row.contains("feature"), "{row}");
        // Narrower still: the id gives way before the title and the scope,
        // which keep their room.
        let text = text_of(&lines(&groups, 58, 40, &theme(), IconSet::Nerd, None));
        assert!(!text.contains("ITM02"), "{text}");
        assert!(
            text.contains("The Path row names the roun…"),
            "the title is cut without its marker: {text}"
        );
        assert!(text.contains("the Path rows"), "{text}");
        let row = text
            .lines()
            .find(|line| line.contains("The Path row"))
            .expect("the smallest row");
        assert!(!row.contains("feature"), "{row}");
    }

    #[test]
    fn a_narrow_row_cuts_the_title_and_the_scope_and_nothing_else() {
        let groups = groups(&mock_work());
        for width in 4..=40 {
            let lines = lines(&groups, width, 40, &theme(), IconSet::Nerd, None);
            for line in &lines {
                let text = line
                    .spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>();
                for part in ["ITM", "TSK", "feature", "dismissed", "promoted"] {
                    if text.contains(part) {
                        assert!(!text.contains(&format!("{part}…")), "{width}: {text:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_counts_are_strong_the_ids_strong_and_the_titles_normal() {
        let theme = theme();
        let groups = groups(&mock_work());
        let lines = lines(&groups, 100, 40, &theme, IconSet::Nerd, None);
        for (index, heading) in ["IDEAS", "SMALL TASKS", "DRAFTS"].into_iter().enumerate() {
            let count = groups[index].rows.len().to_string();
            let header = lines
                .iter()
                .find(|line| {
                    line.spans
                        .iter()
                        .any(|span| span.content.as_ref() == heading)
                })
                .unwrap_or_else(|| panic!("no {heading} header"));
            let counted = header
                .spans
                .iter()
                .find(|span| span.content.as_ref() == count)
                .unwrap_or_else(|| panic!("no {heading} count"));
            assert_eq!(counted.style, theme.text.strong, "{heading}");
        }
        let title = groups[0].rows[0].title.clone();
        let title_span = lines
            .iter()
            .flat_map(|line| line.spans.iter())
            .find(|span| span.content.as_ref() == title)
            .unwrap_or_else(|| panic!("no title span"));
        assert_eq!(title_span.style, theme.text.normal);
        let id = &groups[0].rows[0].id;
        let id_span = lines
            .iter()
            .flat_map(|line| line.spans.iter())
            .find(|span| span.content.trim() == id)
            .unwrap_or_else(|| panic!("no id span"));
        assert_eq!(id_span.style, theme.text.strong);
    }

    #[test]
    fn a_draft_or_settled_row_is_dim() {
        let theme = theme();
        let groups = groups(&mock_work());
        let lines = lines(&groups, 100, 40, &theme, IconSet::Nerd, None);
        let text_of_line = |line: &Line<'_>| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        };
        let settled = lines
            .iter()
            .find(|line| text_of_line(line).contains("ITM05"))
            .expect("the promoted row");
        assert!(
            settled
                .spans
                .iter()
                .any(|span| span.style == theme.text.dim),
            "the settled row is not dim"
        );
    }

    #[test]
    fn a_selected_row_takes_the_selection_slot_and_the_others_keep_their_own() {
        let theme = theme();
        let selection = theme.text.selected_bg;
        let groups = groups(&mock_work());
        let metrics = Metrics {
            id: id_width(&groups),
            kind: kind_width(&groups),
            state: state_width(&groups),
            columns: CANDIDATES[0],
            cut: false,
        };
        let open = &groups[0].rows[0];
        let settled = &groups[1].rows[2];
        // A row that is not the cursor's keeps its own paint.
        let plain = row_line(open, 100, metrics, IconSet::Nerd, &theme, None);
        assert_eq!(span_style(&plain, "ITM01"), theme.text.strong, "an open id");
        let plain = row_line(settled, 100, metrics, IconSet::Nerd, &theme, None);
        assert_eq!(span_style(&plain, "ITM04"), theme.text.dim, "a settled id");
        // The cursor's row takes the selection's pair on every cell after its
        // bar, and the bar runs to the edge of the pane. The rule is a
        // narrow-pane rule as much as a wide one: at 60 the title and the
        // scope are cut, and the bar still reaches the edge.
        for width in [60, 100] {
            let selected = row_line(open, width, metrics, IconSet::Nerd, &theme, Some("ITM01"));
            assert_eq!(
                selected.width(),
                width,
                "{width}: the selection bar stops short"
            );
            assert_eq!(selected.spans[0].content, "▌");
            assert_eq!(selected.spans[0].style, theme.chrome.border_focus);
            for span in &selected.spans[1..] {
                assert_eq!(
                    span.style.bg, selection.bg,
                    "{width}: {span:?} is not the selection"
                );
            }
        }
        // Another row is not painted as the selection, and keeps its bar's
        // column blank.
        let other = row_line(settled, 100, metrics, IconSet::Nerd, &theme, Some("ITM01"));
        assert_eq!(other.spans[0].content, " ");
        assert_eq!(span_style(&other, "ITM04"), theme.text.dim);
    }

    #[test]
    fn a_row_leads_with_its_kind_icon_and_a_draft_with_the_draft_icon() {
        // At 120 the lead fits beside the whole row: after the bar's column,
        // an idea leads with its kind's icon and a draft with the draft
        // phase's.
        let groups = groups(&mock_work());
        let metrics = metrics(&groups);
        let theme = theme();
        for (row, icon) in [
            (&groups[0].rows[0], Icon::KindIdea),
            (&groups[2].rows[0], Icon::StatusDraft),
        ] {
            let line = row_line(row, 120, metrics, IconSet::Unicode, &theme, None);
            assert_eq!(line.spans[0].content, " ", "{}: the bar's column", row.id);
            assert_eq!(line.spans[1].content, " ", "{}", row.id);
            assert_eq!(
                line.spans[2].content,
                icon.glyph(IconSet::Unicode),
                "{}",
                row.id
            );
            assert_eq!(line.spans[3].content, " ", "{}", row.id);
            assert_eq!(line.spans[4].content, row.id, "{}", row.id);
        }
    }

    #[test]
    fn the_ids_of_a_group_share_a_column() {
        // The columns are decided for the group: at 100 and 120 every row
        // keeps its id; at 80 the group gives its ids way together. Either way
        // the ids of a group share a column, or none of its rows shows one.
        let groups = groups(&mock_work());
        let theme = theme();
        for width in [80, 100, 120] {
            for icons in [IconSet::Nerd, IconSet::Unicode] {
                for group in &groups {
                    let metrics = group_metrics(&groups, group, width);
                    let starts: Vec<Option<usize>> = group
                        .rows
                        .iter()
                        .map(|row| {
                            let text =
                                line_text(&row_line(row, width, metrics, icons, &theme, None));
                            text.find(&row.id).map(|at| text_width(&text[..at]))
                        })
                        .collect();
                    if width >= 100 {
                        assert!(
                            starts.iter().all(Option::is_some),
                            "width {width}: a row lost its id"
                        );
                    }
                    assert!(
                        starts.windows(2).all(|pair| pair[0] == pair[1]),
                        "width {width}: the ids start at {starts:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_group_shows_the_same_icon_id_kind_and_state_on_every_row() {
        // The icon, the id, the kind and the state are decided for the group: a
        // row does not drop one of them while the row beside it keeps it, so
        // the titles of a group start in one column. The scope stays the row's
        // own: a row without one has nothing to show.
        let groups = groups(&mock_work());
        for width in 1..=120 {
            for group in &groups {
                let metrics = group_metrics(&groups, group, width);
                let shown: Vec<(bool, bool, bool, bool)> = group
                    .rows
                    .iter()
                    .map(|row| {
                        let columns = layout(row, width.saturating_sub(view::BAR), metrics).columns;
                        (columns.icon, columns.id, columns.kind, columns.state)
                    })
                    .collect();
                assert!(
                    shown.windows(2).all(|pair| pair[0] == pair[1]),
                    "width {width}: the columns of a group differ: {shown:?}"
                );
            }
        }
    }

    #[test]
    fn a_group_keeps_its_icons_when_another_group_gives_them_up() {
        // SMALL TASKS holds the long row that cannot keep its icon, and only
        // that group gives its icons up: at 100 the drafts keep theirs, and at
        // 120 the ideas and the drafts do.
        let groups = groups(&mock_work());
        let theme = theme();
        assert!(!group_metrics(&groups, &groups[1], 100).columns.icon);
        for (width, index, icon) in [
            (100, 2, Icon::StatusDraft),
            (120, 0, Icon::KindIdea),
            (120, 2, Icon::StatusDraft),
        ] {
            let group = &groups[index];
            let metrics = group_metrics(&groups, group, width);
            for row in &group.rows {
                let line = row_line(row, width, metrics, IconSet::Unicode, &theme, None);
                assert_eq!(
                    line.spans[2].content,
                    icon.glyph(IconSet::Unicode),
                    "{} at {width}",
                    row.id
                );
            }
        }
    }

    /// The style of the span that holds `text`.
    fn span_style(line: &Line<'_>, text: &str) -> Style {
        line.spans
            .iter()
            .find(|span| span.content.trim() == text)
            .unwrap_or_else(|| panic!("no span {text:?} in {line:?}"))
            .style
    }

    #[test]
    fn a_title_too_wide_for_the_pane_keeps_the_ids_of_its_group() {
        // Two short drafts and one title that cannot fit whole at 120 columns:
        // the title is cut, and every row of the group keeps its id.
        let mut tasks = Vec::new();
        for (id, title) in [
            ("TSK01", "short".to_string()),
            ("TSK02", "short".to_string()),
            ("TSK03", "d".repeat(120)),
        ] {
            let mut task = Task::new(id, title);
            task.status = Status::Draft;
            tasks.push(task);
        }
        let work = work_of(tasks, Vec::new());
        let groups = groups(&work);
        let theme = theme();
        let metrics = group_metrics(&groups, &groups[2], 120);
        for row in &groups[2].rows {
            let line = row_line(row, 120, metrics, IconSet::Unicode, &theme, None);
            let text: String = line
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect();
            assert!(text.contains(&row.id), "{} lost its id: {text:?}", row.id);
        }
    }

    #[test]
    fn a_missing_folder_says_so_and_names_the_path() {
        let work = Work::load(Path::new("/nowhere/coding-crew/work"));
        let text = draw(&work, 60, 12).join("\n");
        assert!(text.contains("no coding-crew folder found"), "{text}");
        assert!(
            text.contains("looked in /nowhere/coding-crew/work"),
            "{text}"
        );
    }

    #[test]
    fn every_row_is_on_screen_at_the_default_size() {
        // With the fold open every item and draft is on screen at the default
        // size; with the fold closed the closed rows are folded away.
        let work = mock_work();
        let text = render_with_order(&work, 100, 40, Order::default(), open_fold()).join("\n");
        for group in groups(&work) {
            for row in group.rows {
                assert!(text.contains(&row.id), "{} is missing", row.id);
            }
        }
        let folded = draw(&work, 100, 40).join("\n");
        assert!(folded.contains("▸ PROMOTED  1"), "{folded}");
        assert!(folded.contains("▸ DISMISSED  1"), "{folded}");
        assert!(!folded.contains("ITM04"), "{folded}");
        assert!(!folded.contains("ITM05"), "{folded}");
    }

    #[test]
    fn a_zero_count_group_keeps_its_header() {
        // The three groups are derived facts: an empty one is still a fact,
        // and its header is shown whenever the pane has the room.
        let work = work_of(Vec::new(), vec![Item::new("ITM01", "only an idea")]);
        let text = draw(&work, 100, 40).join("\n");
        assert!(text.contains("OPEN  1"), "{text}");
        assert!(text.contains("DRAFT  0"), "{text}");
        assert!(text.contains("▸ PROMOTED  0"), "{text}");
        assert!(text.contains("▸ DISMISSED  0"), "{text}");
        let kind = render_with_order(
            &work,
            100,
            40,
            Order {
                key: Key::Kind,
                reverse: false,
            },
            Fold::default(),
        )
        .join("\n");
        assert!(kind.contains("IDEAS  1"), "{kind}");
        assert!(kind.contains("SMALL TASKS  0"), "{kind}");
        assert!(kind.contains("DRAFTS  0"), "{kind}");
        let ideas = kind.find("IDEAS  1").expect("the ideas header");
        let small = kind.find("SMALL TASKS  0").expect("the small tasks header");
        let drafts = kind.find("DRAFTS  0").expect("the drafts header");
        assert!(ideas < small && small < drafts, "{kind}");
    }

    #[test]
    fn the_default_size_announces_nothing() {
        let text = draw(&mock_work(), 100, 40).join("\n");
        assert!(!text.contains("hidden"), "{text}");
        assert!(!text.contains("not shown"), "{text}");
    }

    #[test]
    fn a_short_pane_announces_every_group_and_its_hidden_rows() {
        // At 30x8 the pane cannot hold the packed `group (count hidden)`
        // rows. The compact shape names the groups and their counts, and the
        // lead-in says the counts are the counts of what is hidden.
        let text = draw(&mock_work(), 30, 8).join("\n");
        assert!(text.contains("not shown"), "{text}");
        for name in ["OPEN", "DRAFT", "PROMOTED", "DISMISSED"] {
            let line = text
                .lines()
                .find(|line| line.contains(name) && !line.contains('·'))
                .unwrap_or_else(|| panic!("{name} is not named in the announcement: {text}"));
            assert!(
                line.chars().any(|ch| ch.is_ascii_digit()),
                "{name} has no hidden count: {line}"
            );
        }
        // The announcement is not the header's shape.
        let announced = text
            .lines()
            .find(|line| line.contains("not shown"))
            .unwrap_or_else(|| panic!("no announcement: {text}"));
        assert!(!announced.contains(" · "), "{announced}");
        assert!(!announced.contains("· "), "{announced}");
    }

    #[test]
    fn the_announcement_counts_the_hidden_rows_and_not_the_group_total() {
        // At 100x11 the DRAFT header holds the whole group's count, and the
        // announcement says what is left out of view instead.
        let work = mock_work();
        let drafts = work
            .tasks
            .iter()
            .filter(|task| task.status == Status::Draft)
            .count();
        let text = draw(&work, 100, 11).join("\n");
        assert!(text.contains(&format!("DRAFT  {drafts}")), "{text}");
        assert!(text.contains(&format!("DRAFT ({drafts} hidden)")), "{text}");
        assert!(!text.contains(&format!("DRAFT  {}", drafts - 1)), "{text}");
    }

    #[test]
    fn every_height_that_omits_a_row_says_so() {
        let work = mock_work();
        let groups = groups(&work);
        // The pane counts lines: a row with a body is two of them.
        let wanted: usize = groups
            .iter()
            .map(|group| 1 + group.rows.iter().map(row_height).sum::<usize>())
            .sum();
        for height in 1..=wanted + 2 {
            let built = lines(&groups, 100, height, &theme(), IconSet::Nerd, None);
            let text = text_of(&built);
            if wanted > height {
                assert!(text.contains("hidden"), "{height}: {text}");
                for group in &groups {
                    assert!(
                        text.contains(group.kind.label()),
                        "{height}: {} is missing: {text}",
                        group.kind.label()
                    );
                }
            } else {
                assert!(!text.contains("hidden"), "{height}: {text}");
            }
        }
    }

    /// The colour of the first cell of `needle` on a row.
    fn colour_at<'a>(row: &'a [(char, Color)], needle: &str) -> Option<&'a Color> {
        let chars: Vec<char> = row.iter().map(|(symbol, _)| *symbol).collect();
        let needle: Vec<char> = needle.chars().collect();
        let start = chars
            .windows(needle.len())
            .position(|window| window == needle.as_slice())?;
        row.get(start).map(|(_, colour)| colour)
    }

    #[test]
    fn the_draft_heading_is_painted_with_the_draft_phase_slot() {
        // The heading and the rows under it are the same fact: the draft
        // phase, which is `text.dim`. The count stays `text.strong`.
        let theme = theme();
        let dim = theme.text.dim.fg.expect("the dim colour");
        let strong = theme.text.strong.fg.expect("the strong colour");
        assert_ne!(
            theme.text.normal.fg,
            Some(dim),
            "the test cannot tell normal from dim"
        );
        let work = mock_work();
        let drafts = work
            .tasks
            .iter()
            .filter(|task| task.status == Status::Draft)
            .count();
        let cells = draw_cells(&work, 100, 40);
        let row = cells
            .iter()
            .find(|row| {
                let text: String = row.iter().map(|(symbol, _)| *symbol).collect();
                text.contains(&format!("DRAFT  {drafts}"))
            })
            .unwrap_or_else(|| panic!("no DRAFT header"));
        assert_eq!(
            colour_at(row, "DRAFT"),
            Some(&dim),
            "the draft heading is not dim"
        );
        let count = row.iter().map(|(symbol, _)| *symbol).collect::<Vec<char>>();
        let at = count
            .windows(2)
            .position(|window| window == [' ', ' '])
            .expect("the DRAFT count");
        let colour = row
            .get(at + 2)
            .map(|(_, colour)| *colour)
            .expect("the DRAFT count");
        assert_eq!(colour, strong, "the draft count is not strong");
    }

    /// The title fixture: one wide, one combining and one joined grapheme.
    const GRAPHEME_TITLE: &str = "é👩‍💻e\u{0301}界abc";

    /// Whether `prefix` is a whole number of graphemes at the start of
    /// `text`, by the same grapheme iterator ratatui draws with.
    fn is_grapheme_prefix(prefix: &str, text: &str) -> bool {
        let span = Span::raw(text.to_string());
        let mut built = String::new();
        if built == prefix {
            return true;
        }
        for grapheme in span.styled_graphemes(Style::default()) {
            built.push_str(grapheme.symbol);
            if built == prefix {
                return true;
            }
        }
        built == prefix
    }

    #[test]
    fn a_wide_combining_and_joined_title_is_cut_on_grapheme_boundaries() {
        // The measured width is pinned, so a change in the width table is
        // the test's problem rather than a silent one.
        assert_eq!(text_width(GRAPHEME_TITLE), 9, "the fixture measures");
        // The scalar cut kept the woman and the joiner and dropped the
        // laptop; the grapheme cut keeps the emoji whole.
        assert_eq!(cut_to(GRAPHEME_TITLE, 4), "é👩‍💻…");
        assert_eq!(cut_to(GRAPHEME_TITLE, 3), "é…");
        for width in 1..=text_width(GRAPHEME_TITLE) {
            let cut = cut_to(GRAPHEME_TITLE, width);
            let head = cut.strip_suffix('…').unwrap_or(&cut);
            assert!(
                is_grapheme_prefix(head, GRAPHEME_TITLE),
                "{width}: {cut:?} cuts a grapheme"
            );
        }
        let mut item = Item::new("ITM01", GRAPHEME_TITLE);
        item.scope = vec![GRAPHEME_TITLE.to_string()];
        let work = work_of(Vec::new(), vec![item]);
        let groups = groups(&work);
        for width in 1..=120 {
            let built = lines(&groups, width, 40, &theme(), IconSet::Nerd, None);
            assert!(
                too_wide(&built, width).is_empty(),
                "{width}: {:?}",
                too_wide(&built, width)
            );
        }
    }
    fn fixture_item(
        id: &str,
        kind: ItemKind,
        status: ItemStatus,
        created: &str,
        updated: &str,
        promoted_to: Option<&str>,
    ) -> Item {
        let mut item = Item::new(id, format!("title of {id}"));
        item.kind = kind;
        item.status = status;
        item.created = created.to_string();
        item.updated = updated.to_string();
        item.promoted_to = promoted_to.map(str::to_string);
        item
    }

    fn fixture_draft(id: &str, created: &str, updated: &str) -> Task {
        let mut task = Task::new(id, format!("title of {id}"));
        task.status = Status::Draft;
        task.created = created.to_string();
        task.updated = updated.to_string();
        task
    }

    fn sort_work() -> Work {
        work_of(
            vec![fixture_draft(
                "TSK01",
                "2026-02-01T10:00:00Z",
                "2026-01-05T09:00:00Z",
            )],
            vec![
                fixture_item(
                    "ITM02",
                    ItemKind::Bug,
                    ItemStatus::Open,
                    "2026-01-02T09:00:00Z",
                    "2026-01-03T09:00:00Z",
                    None,
                ),
                fixture_item(
                    "ITM01",
                    ItemKind::Feature,
                    ItemStatus::Dismissed,
                    "2026-01-01T09:00:00Z",
                    "2026-01-04T09:00:00Z",
                    None,
                ),
                fixture_item(
                    "ITM03",
                    ItemKind::Feature,
                    ItemStatus::Promoted,
                    "2026-01-03T09:00:00Z",
                    "2026-01-01T09:00:00Z",
                    Some("TSK09"),
                ),
            ],
        )
    }

    fn flat_ids(work: &Work, order: Order) -> Vec<String> {
        groups_for(work, order, "")
            .into_iter()
            .flat_map(|group| group.rows.into_iter().map(|row| row.id))
            .collect()
    }

    #[test]
    fn the_backlog_orders_by_every_key_and_reverses() {
        let work = sort_work();
        let at = |key: Key, reverse: bool| flat_ids(&work, Order { key, reverse });
        assert_eq!(at(Key::Id, false), ["ITM01", "ITM02", "ITM03", "TSK01"]);
        assert_eq!(at(Key::Id, true), ["TSK01", "ITM03", "ITM02", "ITM01"]);
        assert_eq!(
            at(Key::Created, false),
            ["ITM01", "ITM02", "ITM03", "TSK01"]
        );
        assert_eq!(at(Key::Created, true), ["TSK01", "ITM03", "ITM02", "ITM01"]);
        assert_eq!(
            at(Key::Updated, false),
            ["ITM03", "ITM02", "ITM01", "TSK01"]
        );
        assert_eq!(at(Key::Updated, true), ["TSK01", "ITM01", "ITM02", "ITM03"]);
        // Kind: ideas, then features, bugs, then drafts.
        assert_eq!(at(Key::Kind, false), ["ITM01", "ITM03", "ITM02", "TSK01"]);
        assert_eq!(at(Key::Kind, true), ["TSK01", "ITM02", "ITM01", "ITM03"]);
        // State: open, draft, promoted, dismissed.
        assert_eq!(at(Key::State, false), ["ITM02", "TSK01", "ITM03", "ITM01"]);
        assert_eq!(at(Key::State, true), ["ITM01", "ITM03", "TSK01", "ITM02"]);
    }

    #[test]
    fn the_backlog_groups_kind_and_state_and_is_flat_for_id_and_dates() {
        let work = sort_work();
        let state = groups_for(&work, Order::default(), "");
        assert_eq!(
            state.iter().map(|group| group.kind).collect::<Vec<_>>(),
            [
                GroupKind::Open,
                GroupKind::Draft,
                GroupKind::Promoted,
                GroupKind::Dismissed,
            ]
        );
        assert!(!state[0].closed && !state[1].closed);
        assert!(state[2].closed && state[3].closed);
        let reversed = groups_for(
            &work,
            Order {
                key: Key::State,
                reverse: true,
            },
            "",
        );
        assert_eq!(
            reversed.iter().map(|group| group.kind).collect::<Vec<_>>(),
            [
                GroupKind::Dismissed,
                GroupKind::Promoted,
                GroupKind::Draft,
                GroupKind::Open,
            ]
        );
        let kind = groups_for(
            &work,
            Order {
                key: Key::Kind,
                reverse: false,
            },
            "",
        );
        assert_eq!(
            kind.iter().map(|group| group.kind).collect::<Vec<_>>(),
            [GroupKind::Ideas, GroupKind::SmallTasks, GroupKind::Drafts]
        );
        for key in [Key::Id, Key::Created, Key::Updated] {
            let groups = groups_for(
                &work,
                Order {
                    key,
                    reverse: false,
                },
                "",
            );
            assert_eq!(groups.len(), 1);
            assert_eq!(groups[0].kind, GroupKind::Flat);
            assert_eq!(groups[0].kind.label(), "");
        }
    }

    #[test]
    fn the_right_column_shows_the_sort_keys_value() {
        let work = sort_work();
        let rows = |key: Key| -> Vec<(String, String)> {
            groups_for(
                &work,
                Order {
                    key,
                    reverse: false,
                },
                "",
            )
            .into_iter()
            .flat_map(|group| group.rows)
            .map(|row| (row.id, row.value))
            .collect()
        };
        assert_eq!(
            rows(Key::Id),
            vec![
                ("ITM01".to_string(), "dismissed".to_string()),
                ("ITM02".to_string(), "open".to_string()),
                ("ITM03".to_string(), "promoted → TSK09".to_string()),
                ("TSK01".to_string(), "draft".to_string()),
            ]
        );
        assert_eq!(
            rows(Key::Created),
            vec![
                ("ITM01".to_string(), "2026-01-01".to_string()),
                ("ITM02".to_string(), "2026-01-02".to_string()),
                ("ITM03".to_string(), "2026-01-03".to_string()),
                ("TSK01".to_string(), "2026-02-01".to_string()),
            ]
        );
        assert_eq!(
            rows(Key::Updated),
            vec![
                ("ITM03".to_string(), "2026-01-01".to_string()),
                ("ITM02".to_string(), "2026-01-03".to_string()),
                ("ITM01".to_string(), "2026-01-04".to_string()),
                ("TSK01".to_string(), "2026-01-05".to_string()),
            ]
        );
        assert_eq!(
            rows(Key::Kind),
            vec![
                ("ITM01".to_string(), "feature".to_string()),
                ("ITM03".to_string(), "feature".to_string()),
                ("ITM02".to_string(), "bug".to_string()),
                ("TSK01".to_string(), "draft".to_string()),
            ]
        );
    }

    #[test]
    fn ties_break_by_id_in_both_directions() {
        let work = work_of(
            Vec::new(),
            vec![
                fixture_item(
                    "ITM02",
                    ItemKind::Bug,
                    ItemStatus::Open,
                    "2026-01-01T09:00:00Z",
                    "2026-01-01T09:00:00Z",
                    None,
                ),
                fixture_item(
                    "ITM01",
                    ItemKind::Bug,
                    ItemStatus::Open,
                    "2026-01-01T09:00:00Z",
                    "2026-01-01T09:00:00Z",
                    None,
                ),
            ],
        );
        for key in [Key::Created, Key::Updated, Key::Kind, Key::State] {
            for reverse in [false, true] {
                assert_eq!(
                    flat_ids(&work, Order { key, reverse }),
                    ["ITM01", "ITM02"],
                    "{key:?} reversed={reverse}"
                );
            }
        }
        // An id order has no ties to break: reversing it reverses the ids.
        assert_eq!(
            flat_ids(
                &work,
                Order {
                    key: Key::Id,
                    reverse: false,
                }
            ),
            ["ITM01", "ITM02"]
        );
        assert_eq!(
            flat_ids(
                &work,
                Order {
                    key: Key::Id,
                    reverse: true,
                }
            ),
            ["ITM02", "ITM01"]
        );
    }

    #[test]
    fn dates_order_by_instant_and_text_order_breaks_the_ties() {
        // `09:00:00Z` precedes `09:00:30Z` as an instant, though `:` sorts
        // after `Z` as text; stamps that do not parse order after instants.
        let work = work_of(
            Vec::new(),
            vec![
                fixture_item(
                    "ITM03",
                    ItemKind::Idea,
                    ItemStatus::Open,
                    "2026-11-02T09:00:30Z",
                    "",
                    None,
                ),
                fixture_item(
                    "ITM02",
                    ItemKind::Idea,
                    ItemStatus::Open,
                    "2026-11-02T09:00:00Z",
                    "",
                    None,
                ),
                fixture_item(
                    "ITM01",
                    ItemKind::Idea,
                    ItemStatus::Open,
                    "not a stamp",
                    "",
                    None,
                ),
            ],
        );
        assert_eq!(
            flat_ids(
                &work,
                Order {
                    key: Key::Created,
                    reverse: false
                }
            ),
            ["ITM02", "ITM03", "ITM01"]
        );
        assert_eq!(
            flat_ids(
                &work,
                Order {
                    key: Key::Created,
                    reverse: true
                }
            ),
            ["ITM01", "ITM03", "ITM02"]
        );
    }

    #[test]
    fn closed_work_is_hidden_in_other_sorts_and_folded_in_state() {
        let work = sort_work();
        let state = groups_for(&work, Order::default(), "");
        let (_, ids, _) = cells_for(&state, Order::default(), Fold::default(), false);
        assert!(ids.contains(&fold::header_id("PROMOTED")));
        assert!(ids.contains(&fold::header_id("DISMISSED")));
        assert!(!ids.iter().any(|id| id == "ITM01" || id == "ITM03"));
        let open = open_fold();
        let (_, open_ids, _) = cells_for(&state, Order::default(), open, false);
        assert!(open_ids.iter().any(|id| id == "ITM01"));
        assert!(open_ids.iter().any(|id| id == "ITM03"));
        let flat = groups_for(
            &work,
            Order {
                key: Key::Id,
                reverse: false,
            },
            "",
        );
        let (_, hidden, _) = cells_for(
            &flat,
            Order {
                key: Key::Id,
                reverse: false,
            },
            Fold::default(),
            false,
        );
        assert!(!hidden.iter().any(|id| id == "ITM01" || id == "ITM03"));
        assert_eq!(
            closed_hidden(
                &flat,
                Order {
                    key: Key::Id,
                    reverse: false
                },
                Fold::default()
            ),
            2
        );
        let (_, shown, _) = cells_for(
            &flat,
            Order {
                key: Key::Id,
                reverse: false,
            },
            open,
            false,
        );
        assert!(shown.iter().any(|id| id == "ITM01"));
        assert!(shown.iter().any(|id| id == "ITM03"));
        assert_eq!(
            closed_hidden(
                &flat,
                Order {
                    key: Key::Id,
                    reverse: false
                },
                open
            ),
            0
        );
        // The state order has no foot count: the folded headers carry it.
        assert_eq!(closed_hidden(&state, Order::default(), Fold::default()), 0);
    }

    #[test]
    fn an_empty_backlog_has_no_cursor_rows() {
        // No item and no draft: the pane says `no backlog yet`, and no group
        // header stands in as a cursor row under any order.
        let work = work_of(Vec::new(), Vec::new());
        for key in Key::ALL {
            for reverse in [false, true] {
                let order = Order { key, reverse };
                assert!(
                    row_ids_for(&work, order, "", Fold::default()).is_empty(),
                    "{key:?} reversed={reverse}"
                );
                let groups = groups_for(&work, order, "");
                let (cells, ids, rows) = cells_for(&groups, order, Fold::default(), false);
                assert!(ids.is_empty(), "{key:?} reversed={reverse}");
                assert!(cells.is_empty(), "{key:?} reversed={reverse}");
                assert!(rows.is_empty(), "{key:?} reversed={reverse}");
            }
        }
    }

    #[test]
    fn the_backlog_caption_names_the_sort_and_narrows_as_the_tasks_title_does() {
        let icons = IconSet::Nerd;
        let state = Order::default();
        let full = caption(state, 100, icons);
        assert_eq!(full, "backlog · sorted by state ↓");
        let reversed = caption(
            Order {
                key: Key::Kind,
                reverse: true,
            },
            100,
            icons,
        );
        assert_eq!(reversed, "backlog · sorted by kind ↑");
        for width in 0..=100usize {
            let text = caption(state, width, icons);
            let room = width.saturating_sub(BORDER + 4 + text_width(Icon::TabBacklog.glyph(icons)));
            assert!(text_width(&text) <= room, "{width}: {text:?}");
            let short = "backlog · state ↓";
            if text_width("backlog · sorted by state ↓") <= room {
                assert_eq!(text, "backlog · sorted by state ↓");
            } else if text_width(short) <= room {
                assert_eq!(text, short, "{width}");
            } else if room > 0 {
                assert!(text.ends_with('…'), "{width}: {text:?}");
            }
        }
    }

    #[test]
    fn the_filter_narrows_the_rows_and_counts_only_what_it_lets_through() {
        let work = mock_work();
        assert_eq!(total(&work), 11);
        assert_eq!(matching(&work, ""), total(&work));
        assert_eq!(matching(&work, "kind:idea"), 1);
        assert_eq!(matching(&work, "state:draft"), 6);
        assert_eq!(matching(&work, "state:promoted"), 1);
        assert_eq!(matching(&work, "state:dismissed"), 1);
        assert_eq!(matching(&work, "alucard"), 1, "a plain word matches a body");
        assert_eq!(
            matching(&work, "colour:red"),
            0,
            "an unknown key matches none"
        );

        let ideas = groups_for(&work, Order::default(), "kind:idea");
        assert_eq!(ideas.len(), 1, "a filtered group with no row is not drawn");
        assert_eq!(ideas[0].kind, GroupKind::Open);
        assert_eq!(ideas[0].rows.len(), 1);
        assert_eq!(ideas[0].rows[0].id, "ITM01");
        assert_eq!(ideas[0].rows[0].tags, ["mock"]);

        let promoted = groups_for(&work, Order::default(), "state:promoted");
        assert_eq!(promoted.len(), 1);
        assert_eq!(promoted[0].kind, GroupKind::Promoted);
        assert_eq!(promoted[0].rows[0].id, "ITM05");
        assert_eq!(promoted[0].rows[0].promoted_to.as_deref(), Some("TSK27"));

        let drafts = groups_for(&work, Order::default(), "state:draft");
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].kind, GroupKind::Draft);
        assert_eq!(drafts[0].rows.len(), 6);

        // A body word narrows to the one item that says it.
        let body = groups_for(&work, Order::default(), "alucard");
        assert_eq!(body.len(), 1);
        assert_eq!(body[0].rows[0].id, "ITM04");

        // The closed rows the fold has to show are the matching ones, unless
        // the filter names a closed state and shows them itself.
        assert_eq!(closed_count(&work, ""), 2);
        assert_eq!(closed_count(&work, "kind:bug"), 1);
        assert_eq!(closed_count(&work, "kind:idea"), 0);
        assert_eq!(closed_count(&work, "state:promoted"), 0);
    }

    #[test]
    fn a_filter_that_names_a_closed_state_shows_its_rows_while_folded() {
        let work = mock_work();
        for (filter, id, other) in [
            ("state:promoted", "ITM05", "ITM04"),
            ("state:dismissed", "ITM04", "ITM05"),
        ] {
            let state_order =
                render_filtered(&work, 100, 40, Order::default(), Fold::default(), filter)
                    .join("\n");
            assert!(state_order.contains(id), "{filter}: {state_order}");
            assert!(!state_order.contains(other), "{filter}: {state_order}");
            assert!(
                !state_order.contains("closed hidden"),
                "{filter}: {state_order}"
            );
            assert!(
                state_order.contains("PROMOTED  1") || state_order.contains("DISMISSED  1"),
                "{filter}: {state_order}"
            );
            assert!(
                !state_order.contains("▸ ") && !state_order.contains("▾ "),
                "the filter shows the group outright, not a fold header: {state_order}"
            );
            let flat = Order {
                key: Key::Id,
                reverse: false,
            };
            let flat_order =
                render_filtered(&work, 100, 40, flat, Fold::default(), filter).join("\n");
            assert!(flat_order.contains(id), "{filter} flat: {flat_order}");
            assert!(!flat_order.contains(other), "{filter} flat: {flat_order}");
            assert!(
                !flat_order.contains("closed hidden"),
                "{filter} flat: {flat_order}"
            );
            // The cursor moves through the row the filter named, even while
            // the fold is closed.
            let ids = row_ids_for(&work, Order::default(), filter, Fold::default());
            assert!(ids.iter().any(|row| row == id), "{filter}: {ids:?}");
            assert!(
                !ids.iter().any(|row| fold::is_header(row)),
                "{filter}: the filter's group is not a fold header: {ids:?}"
            );
        }
    }

    #[test]
    fn a_filter_that_does_not_name_a_closed_state_keeps_closed_rows_folded() {
        let work = mock_work();
        // kind:bug matches ITM03, an open bug, and ITM05, a promoted one.
        let state_order = render_filtered(
            &work,
            100,
            40,
            Order::default(),
            Fold::default(),
            "kind:bug",
        )
        .join("\n");
        assert!(state_order.contains("ITM03"), "{state_order}");
        assert!(!state_order.contains("ITM05"), "{state_order}");
        assert!(state_order.contains("▸ PROMOTED  1"), "{state_order}");
        let flat = Order {
            key: Key::Id,
            reverse: false,
        };
        let folded = render_filtered(&work, 100, 40, flat, Fold::default(), "kind:bug").join("\n");
        assert!(folded.contains("ITM03"), "{folded}");
        assert!(!folded.contains("ITM05"), "{folded}");
        assert!(folded.contains("1 closed hidden"), "{folded}");
        let open = render_filtered(&work, 100, 40, flat, open_fold(), "kind:bug").join("\n");
        assert!(open.contains("ITM03") && open.contains("ITM05"), "{open}");
        assert!(!open.contains("closed hidden"), "{open}");
        // A promoted-only filter stays folded until it names the closed state.
        let promoted = render_filtered(
            &work,
            100,
            40,
            Order::default(),
            Fold::default(),
            "promoted:TSK27",
        )
        .join("\n");
        assert!(!promoted.contains("ITM05"), "{promoted}");
        assert!(promoted.contains("▸ PROMOTED  1"), "{promoted}");
        let shown = render_filtered(
            &work,
            100,
            40,
            Order::default(),
            open_fold(),
            "promoted:TSK27",
        )
        .join("\n");
        assert!(shown.contains("ITM05"), "{shown}");
    }

    #[test]
    fn a_filter_that_matches_nothing_names_no_item_matches_and_the_filter() {
        let work = mock_work();
        for filter in ["zzzz", "colour:red", "kind:task", "state:done"] {
            for width in [40u16, 100] {
                let text =
                    render_filtered(&work, width, 40, Order::default(), Fold::default(), filter)
                        .join("\n");
                assert!(text.contains("no item matches"), "{width} {filter}: {text}");
                assert!(
                    text.contains(&format!("/ {filter}")),
                    "{width} {filter}: {text}"
                );
                assert!(
                    !text.contains("no backlog yet"),
                    "{width} {filter}: the folder is not empty: {text}"
                );
            }
        }
    }
}
