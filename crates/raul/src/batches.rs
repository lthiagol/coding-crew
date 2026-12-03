//! The Batches tab: the run order, written down (TM § 10a, ADR 0024).
//!
//! Each batch is a row — its id, its title, its derived status and `n of m
//! done` — with its members under it, one row each, in run order. Open
//! batches come first; done and cancelled ones follow under `CLOSED`. The
//! status is core's one rule over the work folder: no runtime record is read.
//! The tab reads; its acts are talita calls (`crate::acts`).

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use coding_crew_core::Status;
use coding_crew_core::batch::{BatchStatus, Tasks};

use crate::data::Work;
use crate::view::{self, Lines, View};
use coding_crew_theme::chrome;
use coding_crew_theme::text::{cut_to, pad, text_width};
use coding_crew_theme::{Icon, IconSet, Theme, phase_style};

/// The columns the border of the block takes.
const BORDER: usize = 2;
/// The gap between two columns.
const GAP: usize = 2;
/// The columns before a member's position.
const INDENT: usize = 2;
/// The narrowest a title is shown in before a column gives way.
const MIN_TITLE: usize = 8;
/// The label of the closed batches' header.
const CLOSED: &str = "CLOSED";
/// What separates a member's row id from its batch's.
const SEPARATOR: char = '/';

/// A member of a batch: a task, in run order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub title: String,
    /// The task's status; `None` when the work folder has no such task.
    pub status: Option<Status>,
}

/// A batch, as the tab draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub status: BatchStatus,
    pub done: usize,
    pub members: Vec<Member>,
    /// The reason of a cancelled batch.
    pub reason: Option<String>,
}

impl Entry {
    /// `ready · 0 of 3 done`.
    fn tail(&self) -> String {
        format!(
            "{} · {} of {} done",
            self.status.as_str(),
            self.done,
            self.members.len()
        )
    }
}

/// The batches: the open ones, then the closed ones, each in id order.
pub fn entries(work: &Work, now: &str) -> (Vec<Entry>, Vec<Entry>) {
    let tasks: Tasks = work
        .tasks
        .iter()
        .map(|task| (task.id.clone(), task.clone()))
        .collect();
    let (open, closed) = work
        .batches
        .iter()
        .map(|batch| Entry {
            id: batch.id.clone(),
            title: batch.title.clone(),
            status: batch.status(&tasks, now),
            done: batch.done_count(&tasks),
            members: batch
                .tasks
                .iter()
                .map(|id| {
                    let task = tasks.get(id);
                    Member {
                        id: id.clone(),
                        title: task.map_or_else(String::new, |task| task.title.clone()),
                        status: task.map(|task| task.status),
                    }
                })
                .collect(),
            reason: batch
                .overlays
                .cancelled
                .as_ref()
                .map(|overlay| crate::data::printable(&overlay.reason)),
        })
        .partition(|entry| entry.status.is_open());
    (open, closed)
}

/// The row id of a member: its batch and its task.
fn member_id(batch: &str, task: &str) -> String {
    format!("{batch}{SEPARATOR}{task}")
}

/// The task a row opens: a member's, and none for a batch row.
pub fn task_of(row: &str) -> Option<&str> {
    row.split_once(SEPARATOR).map(|(_, task)| task)
}

/// The ids of the tab's rows, in the order they are shown: each batch, then
/// its members.
pub fn row_ids(work: &Work, now: &str) -> Vec<String> {
    let (open, closed) = entries(work, now);
    open.iter()
        .chain(closed.iter())
        .flat_map(|entry| {
            std::iter::once(entry.id.clone()).chain(
                entry
                    .members
                    .iter()
                    .map(|member| member_id(&entry.id, &member.id)),
            )
        })
        .collect()
}

/// The row under the cursor, as the acts read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    /// The batch of the row.
    pub batch: String,
    /// Whether the batch takes writes: a cancelled one refuses them all.
    pub writable: bool,
    /// The batch's members, in run order.
    pub members: Vec<String>,
    /// The member's position and status, on a member's row.
    pub member: Option<(usize, Option<Status>)>,
}

impl Cursor {
    /// The member's task, on a member's row.
    pub fn task(&self) -> Option<&str> {
        self.member
            .map(|(position, _)| self.members[position].as_str())
    }
}

/// The row with the id `row`, as the acts read it.
pub fn cursor_of(work: &Work, now: &str, row: &str) -> Option<Cursor> {
    let (open, closed) = entries(work, now);
    let (batch, task) = match row.split_once(SEPARATOR) {
        Some((batch, task)) => (batch, Some(task)),
        None => (row, None),
    };
    let entry = open
        .into_iter()
        .chain(closed)
        .find(|entry| entry.id == batch)?;
    let member = match task {
        Some(task) => {
            let position = entry.members.iter().position(|m| m.id == task)?;
            Some((position, entry.members[position].status))
        }
        None => None,
    };
    Some(Cursor {
        batch: entry.id,
        writable: entry.status != BatchStatus::Cancelled,
        members: entry.members.into_iter().map(|m| m.id).collect(),
        member,
    })
}

/// One line of the tab before the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    /// The batch at an index, on the row at an index.
    Batch(usize, usize),
    /// A batch's member, by batch and position, on the row at an index.
    Member(usize, usize, usize),
    /// A cancelled batch's reason, under the row at an index.
    Reason(usize, usize),
    /// The closed batches' header.
    Closed,
    /// An unreadable batch file, by its index.
    Unreadable(usize),
}

impl Cell {
    fn row(self) -> Option<usize> {
        match self {
            Cell::Batch(_, row) | Cell::Member(_, _, row) => Some(row),
            Cell::Reason(_, row) => Some(row),
            Cell::Closed | Cell::Unreadable(_) => None,
        }
    }
}

/// The lines of the tab, in the order they are drawn.
fn cells(entries: &[Entry], open: usize, unreadable: usize) -> Vec<Cell> {
    let mut cells = Vec::new();
    let mut row = 0;
    for (index, entry) in entries.iter().enumerate() {
        if index == open {
            cells.push(Cell::Closed);
        }
        let batch_row = row;
        cells.push(Cell::Batch(index, batch_row));
        row += 1;
        if entry.reason.is_some() {
            cells.push(Cell::Reason(index, batch_row));
        }
        for position in 0..entry.members.len() {
            cells.push(Cell::Member(index, position, row));
            row += 1;
        }
    }
    cells.extend((0..unreadable).map(Cell::Unreadable));
    cells
}

/// Draw the tab through the window the keys move.
///
/// Returns the hidden count when the pane has no room to announce it: the
/// footer carries the count then.
#[allow(clippy::too_many_arguments)]
pub fn render_view(
    frame: &mut Frame,
    area: Rect,
    work: &Work,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
    view: &mut View,
    now: &str,
    acts: bool,
) -> Option<usize> {
    // The empty state names the act that ends it, when the acts are on.
    let empty = if acts {
        "no batches yet · n new batch"
    } else {
        "no batches yet"
    };
    let block = chrome::pane("batches", Icon::TabBatches, icons, false, theme);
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
        return None;
    }
    let unreadable: Vec<String> = work
        .batch_errors()
        .map(|error| format!("{}: {}", error.file, error.error))
        .collect();
    if work.batches.is_empty() && unreadable.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(empty, theme.text.dim))).block(block),
            area,
        );
        return None;
    }
    let width = usize::from(area.width).saturating_sub(BORDER);
    let height = usize::from(area.height).saturating_sub(BORDER);
    let (open, closed) = entries(work, now);
    let open_count = open.len();
    let closed_count = closed.len();
    let all: Vec<Entry> = open.into_iter().chain(closed).collect();
    let line_cells = cells(&all, open_count, unreadable.len());
    let ids = row_ids(work, now);
    let paint = Paint {
        entries: &all,
        closed: closed_count,
        unreadable: &unreadable,
        width,
        theme,
        icons,
        selected,
        ids: &ids,
    };
    let (rows_drawn, announced) = view.draw(&ids, selected, |first| {
        window(&paint, &line_cells, height, first)
    });
    frame.render_widget(
        Paragraph::new(rows_drawn)
            .wrap(Wrap { trim: false })
            .block(block),
        area,
    );
    let hidden = ids.len().saturating_sub(view.page());
    (hidden > 0 && !announced).then_some(hidden)
}

/// What every line of the tab is drawn from.
struct Paint<'a> {
    entries: &'a [Entry],
    closed: usize,
    unreadable: &'a [String],
    width: usize,
    theme: &'a Theme,
    icons: IconSet,
    selected: Option<&'a str>,
    ids: &'a [String],
}

impl Paint<'_> {
    fn line(&self, cell: Cell) -> Line<'static> {
        let theme = self.theme;
        match cell {
            Cell::Batch(index, row) => {
                let line = batch_line(&self.entries[index], self.width - view::BAR, theme);
                self.barred(line, row)
            }
            Cell::Member(index, position, row) => {
                let entry = &self.entries[index];
                let line = member_line(
                    &entry.members[position],
                    position + 1,
                    entry.members.len(),
                    self.width - view::BAR,
                    self.icons,
                    theme,
                );
                self.barred(line, row)
            }
            Cell::Reason(index, _) => {
                let reason = self.entries[index].reason.clone().unwrap_or_default();
                let indent = view::BAR + INDENT + GAP + 1;
                Line::from(vec![
                    Span::raw(" ".repeat(indent.min(self.width))),
                    Span::styled(
                        cut_to(&reason, self.width.saturating_sub(indent)),
                        theme.text.dim,
                    ),
                ])
            }
            Cell::Closed => header(self.closed, self.width, theme),
            Cell::Unreadable(index) => Line::from(Span::styled(
                cut_to(&self.unreadable[index], self.width),
                theme.semantic.error,
            )),
        }
    }

    /// A row with its selection bar; the bar gives way on a pane too narrow.
    fn barred(&self, line: Line<'static>, row: usize) -> Line<'static> {
        let selected = self.selected == Some(self.ids[row].as_str());
        view::barred(line, self.width, selected, self.icons, self.theme)
    }
}

/// The lines of the tab from the row at `first`: see `View::draw`.
///
/// The announcement at the foot names how many rows the window leaves out.
fn window(
    paint: &Paint,
    cells: &[Cell],
    height: usize,
    first: usize,
) -> (Lines, bool, Vec<usize>, bool) {
    if height == 0 || paint.width <= view::BAR {
        return (Lines::default(), false, Vec::new(), false);
    }
    let total = paint.ids.len();
    let start = cells
        .iter()
        .position(|cell| cell.row() == Some(first))
        .map_or(0, |at| {
            match at.checked_sub(1).map(|before| cells[before]) {
                Some(Cell::Closed) => at - 1,
                _ => at,
            }
        });
    let draw = |capacity: usize| {
        let mut taken: Vec<Cell> = cells[start..].iter().take(capacity).copied().collect();
        // A header is drawn with a row under it, or not at all.
        if matches!(taken.last(), Some(Cell::Closed)) {
            taken.pop();
        }
        let mut out = Lines::default();
        let mut shown = Vec::new();
        for cell in taken {
            let owner = cell.row();
            if let Cell::Batch(_, row) | Cell::Member(_, _, row) = cell {
                shown.push(row);
            }
            out.push(paint.line(cell), owner);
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
    let (mut out, shown) = draw(height - 1);
    out.push(
        announcement(total - shown.len(), paint.width, paint.theme),
        None,
    );
    (out, true, shown, true)
}

/// The paint of a batch's status.
fn status_style(status: BatchStatus, theme: &Theme) -> Style {
    match status {
        BatchStatus::Ready | BatchStatus::Done => theme.semantic.ok,
        BatchStatus::Running => theme.semantic.info,
        BatchStatus::Stuck => theme.semantic.warn,
        BatchStatus::Draft | BatchStatus::Cancelled => theme.text.dim,
    }
}

/// A batch row: the id, the title, then the status and `n of m done`.
///
/// The count gives way first, then the status; the id is never cut while it
/// fits.
fn batch_line(entry: &Entry, width: usize, theme: &Theme) -> Line<'static> {
    let id = text_width(&entry.id);
    let status = entry.status.as_str().to_string();
    let tails = [entry.tail(), status, String::new()];
    for tail in tails {
        let tail_width = if tail.is_empty() {
            0
        } else {
            GAP + text_width(&tail)
        };
        let Some(title) = width.checked_sub(id + GAP + tail_width) else {
            continue;
        };
        if title < MIN_TITLE && !tail.is_empty() {
            continue;
        }
        let mut spans = vec![
            Span::styled(entry.id.clone(), theme.text.strong),
            Span::raw(" ".repeat(GAP)),
            Span::styled(pad(&cut_to(&entry.title, title), title), theme.text.normal),
        ];
        if !tail.is_empty() {
            spans.push(Span::raw(" ".repeat(GAP)));
            spans.push(Span::styled(tail, status_style(entry.status, theme)));
        }
        return Line::from(spans);
    }
    Line::from(Span::styled(cut_to(&entry.id, width), theme.text.strong))
}

/// A member row: the position, the status icon, the id, the title and the
/// status. The status gives way first; a task the folder lacks says so.
fn member_line(
    member: &Member,
    position: usize,
    count: usize,
    width: usize,
    icons: IconSet,
    theme: &Theme,
) -> Line<'static> {
    let digits = count.to_string().len();
    let head = INDENT + digits + 1 + 1 + 1 + text_width(&member.id) + GAP;
    let (icon, icon_style, status, status_style) = match member.status {
        Some(status) => (
            Icon::for_status(status.as_str())
                .expect("every status has a phase icon")
                .glyph(icons),
            phase_style(theme, status),
            status.as_str().to_string(),
            phase_style(theme, status),
        ),
        None => (
            " ",
            theme.text.dim,
            "missing".to_string(),
            theme.semantic.error,
        ),
    };
    let title_text = if member.status.is_some() {
        member.title.clone()
    } else {
        "not in the work folder".to_string()
    };
    let lead = vec![
        Span::raw(" ".repeat(INDENT)),
        Span::styled(format!("{position:>digits$}"), theme.text.dim),
        Span::raw(" "),
        Span::styled(icon, icon_style),
        Span::raw(" "),
        Span::styled(member.id.clone(), theme.text.strong),
        Span::raw(" ".repeat(GAP)),
    ];
    for with_status in [true, false] {
        let tail = if with_status {
            GAP + text_width(&status)
        } else {
            0
        };
        let Some(title) = width.checked_sub(head + tail) else {
            continue;
        };
        if title < MIN_TITLE && with_status {
            continue;
        }
        let mut spans = lead.clone();
        spans.push(Span::styled(
            pad(&cut_to(&title_text, title), title),
            theme.text.normal,
        ));
        if with_status {
            spans.push(Span::raw(" ".repeat(GAP)));
            spans.push(Span::styled(status.clone(), status_style));
        }
        return Line::from(spans);
    }
    let text: String = lead.iter().map(|span| span.content.as_ref()).collect();
    Line::from(Span::styled(cut_to(&text, width), theme.text.strong))
}

/// The closed batches' header: `CLOSED` and the count as a badge.
fn header(count: usize, width: usize, theme: &Theme) -> Line<'static> {
    let digits = count.to_string();
    let separator = "  ";
    let fixed = text_width(separator) + text_width(&digits);
    if width >= text_width(CLOSED) + fixed {
        return Line::from(vec![
            Span::styled(CLOSED, theme.text.normal),
            Span::raw(separator),
            chrome::badge(count, theme),
        ]);
    }
    Line::from(Span::styled(cut_to(CLOSED, width), theme.text.normal))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const NOW: &str = "2026-11-12T00:00Z";

    fn mock_work() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../mock-data/coding-crew/work")
    }

    /// A project copied from the mock data, under a fresh temp folder.
    fn copy_project(tag: &str) -> (tempfile::TempDir, PathBuf) {
        let scratch = tempfile::Builder::new()
            .prefix(&format!("raul-batches-{tag}-"))
            .tempdir()
            .expect("a scratch folder");
        let work = scratch.path().join("coding-crew/work");
        fs::create_dir_all(&work).expect("a work folder");
        for entry in fs::read_dir(mock_work()).expect("the mock work folder") {
            let path = entry.expect("an entry").path();
            fs::copy(&path, work.join(path.file_name().expect("a name"))).expect("a copy");
        }
        (scratch, work)
    }

    #[test]
    fn the_mock_batches_read_in_order_with_their_members() {
        let work = Work::load(&mock_work());
        let (open, closed) = entries(&work, NOW);
        assert!(closed.is_empty());
        let ids: Vec<&str> = open.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(ids, ["BAT01", "BAT02"]);
        let members: Vec<&str> = open[1].members.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(members, ["TSK23", "TSK11", "TSK16"], "the run order");
        let rows = row_ids(&work, NOW);
        assert_eq!(rows[0], "BAT01");
        assert_eq!(rows[1], "BAT01/TSK26");
        assert_eq!(task_of(&rows[1]), Some("TSK26"));
        assert_eq!(task_of(&rows[0]), None, "a batch row opens nothing");
    }

    #[test]
    fn a_project_without_batches_has_no_rows() {
        let (_scratch, work) = copy_project("empty");
        let work = Work::load(&work);
        assert!(work.batches.is_empty());
        assert!(row_ids(&work, NOW).is_empty());
    }

    #[test]
    fn an_unreadable_batch_file_is_named_and_the_rest_still_reads() {
        let (_scratch, work) = copy_project("broken");
        let batches = work.parent().expect("a data folder").join("batches");
        fs::create_dir_all(&batches).expect("a batches folder");
        let mock = mock_work().parent().expect("mock").join("batches");
        for entry in fs::read_dir(mock).expect("the mock batches") {
            let path = entry.expect("an entry").path();
            fs::copy(&path, batches.join(path.file_name().expect("a name"))).expect("a copy");
        }
        fs::write(batches.join("BAT09-broken.json"), "{ not json").expect("a broken file");
        let work = Work::load(&work);
        assert_eq!(work.batches.len(), 2, "the readable batches still read");
        let broken: Vec<&str> = work.batch_errors().map(|e| e.file.as_str()).collect();
        assert_eq!(broken, ["BAT09-broken.json"]);
    }

    #[test]
    fn a_batches_folder_that_cannot_be_listed_is_named_not_empty() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;
        let work = Work {
            errors: vec![crate::data::ReadError {
                file: coding_crew_core::batch::BATCHES_DIR.into(),
                error: "permission denied".into(),
            }],
            ..Work::default()
        };
        let backend = TestBackend::new(60, 8);
        let mut terminal = Terminal::new(backend).expect("a terminal");
        let mut view = View::default();
        let theme = theme();
        terminal
            .draw(|frame| {
                render_view(
                    frame,
                    frame.area(),
                    &work,
                    &theme,
                    IconSet::Unicode,
                    None,
                    &mut view,
                    NOW,
                    false,
                );
            })
            .expect("a frame");
        let buffer = terminal.backend().buffer().clone();
        let text: String = (0..8)
            .map(|y| {
                (0..60)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("batches: permission denied"), "{text}");
        assert!(!text.contains("no batches yet"), "{text}");
    }

    #[test]
    fn a_cancelled_batch_is_closed_with_its_reason() {
        let (_scratch, work) = copy_project("cancelled");
        let batches = work.parent().expect("a data folder").join("batches");
        fs::create_dir_all(&batches).expect("a batches folder");
        fs::write(
            batches.join("BAT03-the-first-plan.json"),
            r#"{"schema_version":1,"id":"BAT03","title":"The first plan","slug":"the-first-plan",
               "tasks":["TSK26","TSK99"],
               "overlays":{"cancelled":{"reason":"replanned as BAT01","by":"human","at":"2026-11-10T09:00Z"}}}"#,
        )
        .expect("a cancelled batch");
        let work = Work::load(&work);
        let (open, closed) = entries(&work, NOW);
        assert!(open.is_empty());
        assert_eq!(closed[0].status, BatchStatus::Cancelled);
        assert_eq!(closed[0].reason.as_deref(), Some("replanned as BAT01"));
        assert_eq!(closed[0].members[1].status, None, "a missing task says so");
        let line = member_line(&closed[0].members[1], 2, 2, 60, IconSet::Unicode, &theme());
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.contains("TSK99") && text.contains("missing"), "{text}");
    }

    fn theme() -> Theme {
        Theme::preset(coding_crew_theme::Preset::Dark)
    }

    #[test]
    fn a_batch_row_gives_way_count_first_then_status() {
        let entry = Entry {
            id: "BAT01".into(),
            title: "The fixtures hold their gates".into(),
            status: BatchStatus::Ready,
            done: 0,
            members: vec![],
            reason: None,
        };
        let text = |width| {
            batch_line(&entry, width, &theme())
                .spans
                .iter()
                .map(|s| s.content.to_string())
                .collect::<String>()
        };
        assert!(text(60).ends_with("ready · 0 of 0 done"), "{}", text(60));
        assert!(text(28).trim_end().ends_with("ready"), "{}", text(28));
        assert!(!text(18).contains("ready"), "{}", text(18));
        for width in [10, 18, 28, 60] {
            assert!(
                text_width(&text(width)) <= width,
                "{width}: {}",
                text(width)
            );
        }
    }
}
