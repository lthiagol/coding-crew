//! The Path tab: what happens next, in order.
//!
//! A spine of what can run now, with branches for what is waiting: a task
//! that waits on a dependency that is not done is forked under the dependency
//! it waits on, and a task an overlay or a claim holds is in the blocked
//! branch. A wait is not a hold, and the two read apart.
//!
//! The tree holds the live work: the tasks that are neither `draft` nor
//! `done`. A ready, blocked or running task takes its branch's colour (ok,
//! error, info); any other row takes its status's. The branch says who the
//! next action belongs to. The finished work is counted, not listed:
//! a FINISHED branch closes the tree in one summary row. The Tasks tab holds
//! the finished tasks themselves.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use coding_crew_core::store::by_number;
use coding_crew_core::{Status, Task};

use crate::data::{Work, cancelled, has_overlay, live_claim, printable};
use crate::review_state::{self, Part};
use crate::tabs::Tab;
use crate::tasks::{empty_lines, state_lines, unreadable_lines};
use crate::view::{self, Lines, View};
use coding_crew_theme::chrome;
use coding_crew_theme::text::{cut_to, first_grapheme, head_to, text_width};
use coding_crew_theme::{Icon, IconSet, Theme, phase_style};

/// The columns the border of the block takes.
const BORDER: usize = 2;
/// The gap between the id of a row and its title.
const GAP: usize = 3;
/// The name of the spine, for the announcement.
const SPINE: &str = "EXECUTION";
/// The lines the fork takes: a bar and the fork line.
const FORK: usize = 2;
/// The least room a branch row is drawn in under a cut spine: the fork, the
/// branch header and the row.
const BRANCH_ROOM: usize = FORK + 2;

/// The branches of the tree, in the order they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branch {
    /// `groomed` — the human approves it.
    AwaitingApproval,
    /// `approved`, waiting on a dependency that is not done.
    Waiting,
    /// `approved`, held: an overlay, or a claim another session holds.
    Blocked,
    /// `executing` and `remediating`.
    Running,
    /// `code-review`.
    Review,
    /// `needs-human` — the review budget ran out.
    Escalated,
}

impl Branch {
    /// Every branch, in the order of the tree.
    pub const ALL: [Branch; 6] = [
        Branch::AwaitingApproval,
        Branch::Waiting,
        Branch::Blocked,
        Branch::Running,
        Branch::Review,
        Branch::Escalated,
    ];

    /// The name of the branch.
    pub fn label(&self) -> &'static str {
        match self {
            Branch::AwaitingApproval => "AWAITING APPROVAL",
            Branch::Waiting => "WAITING",
            Branch::Blocked => "BLOCKED",
            Branch::Running => "RUNNING",
            Branch::Review => "REVIEW",
            Branch::Escalated => "ESCALATED",
        }
    }

    /// The phase the branch names — the slot its label takes.
    pub fn phase(&self) -> Status {
        match self {
            Branch::AwaitingApproval => Status::Groomed,
            Branch::Waiting => Status::Approved,
            Branch::Blocked => Status::Approved,
            Branch::Running => Status::Executing,
            Branch::Review => Status::CodeReview,
            Branch::Escalated => Status::NeedsHuman,
        }
    }
}

/// What holds a task that is not waiting on a dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// The `blocked` overlay: the task is held on purpose.
    Blocked,
    /// The `deferred` overlay: the task is held on purpose.
    Deferred,
    /// Both the `blocked` and `deferred` overlays.
    BlockedAndDeferred,
    /// A claim another session holds.
    Claim,
}

impl Hold {
    /// The words that say what holds the task.
    pub fn label(&self) -> &'static str {
        match self {
            Hold::Blocked => "blocked",
            Hold::Deferred => "deferred",
            Hold::BlockedAndDeferred => "blocked and deferred",
            Hold::Claim => "claim held elsewhere",
        }
    }
}

/// The hold the task's overlays put on it: `blocked`, `deferred`, or both.
///
/// A cancelled task is not live work and leaves the tree before its overlays
/// are read here.
fn overlay_hold(task: &Task) -> Option<Hold> {
    match (
        task.overlays.blocked.is_some(),
        task.overlays.deferred.is_some(),
    ) {
        (true, true) => Some(Hold::BlockedAndDeferred),
        (true, false) => Some(Hold::Blocked),
        (false, true) => Some(Hold::Deferred),
        (false, false) => None,
    }
}

/// A task in the tree.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The id of the task.
    pub id: String,
    /// The title of the task.
    pub title: String,
    /// The status of the task — the colour of its row.
    pub status: Status,
    /// The dependencies it still waits on.
    pub waits_on: Vec<String>,
    /// What holds it, when it is not only the dependencies.
    pub hold: Option<Hold>,
    /// The review state the row carries, when there is one to carry.
    pub review: Option<Vec<Part>>,
}

/// A group of the waiting branch: the tasks that wait on the same
/// dependency.
#[derive(Debug, Clone)]
pub struct Group {
    /// The dependency the group is forked under. A group of the waiting
    /// branch always has one; the branches that are not forked have none.
    pub blocker: Option<String>,
    /// The tasks of the group.
    pub rows: Vec<Entry>,
}

/// A branch of the tree.
#[derive(Debug, Clone)]
pub struct BranchView {
    /// The branch.
    pub branch: Branch,
    /// The tasks in the branch.
    pub count: usize,
    /// The groups of the branch.
    pub groups: Vec<Group>,
}

/// The tree of the live work.
#[derive(Debug, Clone)]
pub struct Tree {
    /// The claimable tasks, in dependency order. The first is what happens
    /// next.
    pub spine: Vec<Entry>,
    /// The branches, in the order they are drawn.
    pub branches: Vec<BranchView>,
    /// The done tasks: the FINISHED branch counts them. They are not rows, so
    /// the cursor never reaches them.
    pub finished: usize,
}

impl Tree {
    /// Whether the tree holds nothing.
    pub fn is_empty(&self) -> bool {
        self.spine.is_empty() && self.branches.is_empty() && self.finished == 0
    }

    /// The ids of the tree's rows, in the order they are drawn: the spine,
    /// then the branches.
    ///
    /// The detail pane opens from this tab: the rows are what it can open.
    /// This is the one assembly of the drawn order: the cursor's row list
    /// and the tree's window both read it.
    pub fn row_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.spine.iter().map(|entry| entry.id.clone()).collect();
        ids.extend(
            self.branches
                .iter()
                .flat_map(|view| view.groups.iter())
                .flat_map(|group| group.rows.iter())
                .map(|entry| entry.id.clone()),
        );
        ids
    }

    /// The tasks of a branch.
    #[cfg(test)]
    pub fn rows(&self, branch: Branch) -> usize {
        self.branches
            .iter()
            .find(|view| view.branch == branch)
            .map_or(0, |view| view.count)
    }
}

/// The tree of the live work in the folder, at `now`.
///
/// `now` is the frame's instant, read once by the caller: the spine's claim
/// test, the BLOCKED branch's held test and the cursor's row list all answer
/// from the same clock, so a lease cannot expire between them.
pub fn tree(work: &Work, now: &str) -> Tree {
    let spine = work
        .claimable_at(now)
        .into_iter()
        .map(|task| entry(task, work))
        .collect();
    let branches = Tab::Path
        .sort()
        .branches()
        .iter()
        .map(|branch| branch_view(work, *branch, now))
        .filter(|view| view.count > 0)
        .collect();
    let finished = work
        .tasks
        .iter()
        .filter(|task| task.status == Status::Done)
        .filter(|task| !cancelled(task))
        .count();
    Tree {
        spine,
        branches,
        finished,
    }
}

/// A task, as the tree holds it.
fn entry(task: &Task, work: &Work) -> Entry {
    Entry {
        id: task.id.clone(),
        title: task.title.clone(),
        status: task.status,
        waits_on: unfinished(task, work),
        hold: None,
        review: review_state::state(task),
    }
}

/// The dependencies of a task that are not done.
///
/// A dependency the folder does not hold is one that is not done either:
/// nothing says it is finished.
fn unfinished(task: &Task, work: &Work) -> Vec<String> {
    task.depends_on
        .iter()
        .filter(|dependency| {
            work.task(dependency)
                .is_none_or(|dependency| dependency.status != Status::Done)
        })
        .cloned()
        .collect()
}

/// The branch of the tree.
fn branch_view(work: &Work, branch: Branch, now: &str) -> BranchView {
    match branch {
        Branch::AwaitingApproval => {
            // A cancelled task is not live work and leaves the branch; a task
            // with another overlay still waits on the human's approval, and
            // its row says that it is held too.
            let rows = work
                .tasks
                .iter()
                .filter(|task| task.status == Status::Groomed)
                .filter(|task| !cancelled(task))
                .map(|task| Entry {
                    hold: overlay_hold(task),
                    ..entry(task, work)
                })
                .collect();
            simple(branch, rows)
        }
        Branch::Waiting => waiting(work, now),
        Branch::Blocked => blocked(work, now),
        Branch::Running => live(branch, work, |task| {
            matches!(task.status, Status::Executing | Status::Remediating)
        }),
        Branch::Review => live(branch, work, |task| task.status == Status::CodeReview),
        Branch::Escalated => live(branch, work, |task| task.status == Status::NeedsHuman),
    }
}

/// A branch of the work in flight: the tasks of one set of statuses.
///
/// A cancelled task is not live work: it leaves the branch, and the count with
/// it, whatever its status. A blocked or deferred one is still in flight, and
/// its row names its hold.
fn live(branch: Branch, work: &Work, is_in: impl Fn(&Task) -> bool) -> BranchView {
    let rows = work
        .tasks
        .iter()
        .filter(|task| is_in(task))
        .filter(|task| !cancelled(task))
        .map(|task| Entry {
            hold: overlay_hold(task),
            ..entry(task, work)
        })
        .collect();
    simple(branch, rows)
}

/// A branch whose tasks are not grouped under a blocker.
fn simple(branch: Branch, rows: Vec<Entry>) -> BranchView {
    let count = rows.len();
    BranchView {
        branch,
        count,
        groups: vec![Group {
            blocker: None,
            rows,
        }],
    }
}

/// The approved tasks that wait on a dependency that is not done.
///
/// A dependency wait is not a hold: nothing holds the task on purpose, it
/// only waits. The branch is forked under the first of a task's dependencies
/// that is not done, and the row names every dependency it waits on, that one
/// included. A task an overlay or a claim holds is in the blocked branch
/// whatever it waits on.
fn waiting(work: &Work, now: &str) -> BranchView {
    let mut groups: Vec<Group> = Vec::new();
    for task in work
        .tasks
        .iter()
        .filter(|task| task.status == Status::Approved)
        .filter(|task| !has_overlay(task) && !live_claim(task, now))
    {
        let waits_on = unfinished(task, work);
        if waits_on.is_empty() {
            // Nothing holds it and nothing is unfinished: it is claimable,
            // and it is on the spine.
            continue;
        }
        let row = Entry {
            id: task.id.clone(),
            title: task.title.clone(),
            status: task.status,
            waits_on,
            hold: None,
            review: review_state::state(task),
        };
        // The group of a task is the first of its dependencies that is not
        // done.
        let blocker = row.waits_on.first().cloned();
        match groups.iter_mut().find(|group| group.blocker == blocker) {
            Some(group) => group.rows.push(row),
            None => groups.push(Group {
                blocker,
                rows: vec![row],
            }),
        }
    }
    // The groups in the order of the dependencies they wait on.
    groups.sort_by(|one, other| match (&one.blocker, &other.blocker) {
        (Some(one), Some(other)) => by_number(one, other),
        (one, other) => one.is_some().cmp(&other.is_some()),
    });
    let count = groups.iter().map(|group| group.rows.len()).sum();
    BranchView {
        branch: Branch::Waiting,
        count,
        groups,
    }
}

/// The approved tasks a hold keeps from being claimed.
///
/// A hold is deliberate: an overlay the human set, or a claim another session
/// holds. A dependency wait is not a hold, so a task that only waits on
/// unfinished work is in the waiting branch; a task that is held says what it
/// waits on on its row, beside the hold.
fn blocked(work: &Work, now: &str) -> BranchView {
    let rows = work
        .tasks
        .iter()
        .filter(|task| task.status == Status::Approved)
        .filter(|task| !cancelled(task))
        .filter_map(|task| {
            let hold = if let Some(hold) = overlay_hold(task) {
                Some(hold)
            } else if live_claim(task, now) {
                Some(Hold::Claim)
            } else {
                None
            };
            hold.map(|hold| Entry {
                id: task.id.clone(),
                title: task.title.clone(),
                status: task.status,
                waits_on: unfinished(task, work),
                hold: Some(hold),
                review: review_state::state(task),
            })
        })
        .collect();
    simple(Branch::Blocked, rows)
}

/// The ids of the tree's rows, in the order they are drawn: the spine,
/// then the branches.
///
/// The detail pane opens from this tab: the rows are what it can open.
pub fn row_ids(work: &Work, now: &str) -> Vec<String> {
    tree(work, now).row_ids()
}

/// Draw the tab through the window the keys move.
///
/// `selected` is the row the cursor is on: its cells take the selection's
/// paint. Every other row keeps its own. The window is settled so the cursor
/// is on a row the pane shows. `now` is the frame's instant: the cursor's
/// rows and the drawn tree answer from the same one.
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
) -> Option<usize> {
    let block = chrome::pane("path tree", Icon::TabPath, icons, false, theme);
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
    let width = usize::from(area.width).saturating_sub(BORDER);
    let height = usize::from(area.height).saturating_sub(BORDER);
    if work.is_empty() {
        frame.render_widget(
            Paragraph::new(empty_lines(work, theme, width, height, "no tasks yet")).block(block),
            area,
        );
        return None;
    }
    let tree = tree(work, now);
    if tree.is_empty() {
        // The file that could not be read may hold the live work the tree
        // would draw, so it is named here too.
        let lines = state_lines(
            work,
            theme,
            width,
            height,
            vec![Line::from(Span::styled(
                cut_to("no live work yet", width),
                theme.text.dim,
            ))],
        );
        frame.render_widget(Paragraph::new(lines).block(block), area);
        return None;
    }
    let ids = tree.row_ids();
    // The unreadable files are drawn under the rows, and the rows give way to
    // them: a file that could not be read is never silently left out.
    let unreadable = unreadable_lines(work, theme, width, height);
    let rows_height = height.saturating_sub(unreadable.len());
    // The pieces are built once a draw, and the settle starts where no
    // window above it can hold the cursor (see `settle_reach`).
    let pieces = pieces(&tree, width, theme, icons, selected);
    let reach = settle_reach(&tree, &pieces, &ids, selected, rows_height, view.first());
    let (mut rows, announced) = view.draw_within(&ids, selected, reach, |first| {
        window_of(&pieces, &ids, width, rows_height, theme, selected, first)
    });
    rows.extend(unreadable);
    frame.render_widget(
        Paragraph::new(rows).wrap(Wrap { trim: false }).block(block),
        area,
    );
    let hidden = ids.len().saturating_sub(view.page());
    (hidden > 0 && !announced).then_some(hidden)
}

/// A piece of the tree.
enum Piece {
    /// The head: the heading and the spine.
    Head(HeadPiece),
    /// A branch: its header and its blocks.
    Branch(BranchPiece),
    /// The FINISHED branch: one summary row, after every other branch.
    Finished(FinishedPiece),
}

/// The FINISHED branch, ready to be drawn.
struct FinishedPiece {
    /// The summary row. `None` when the pane is too narrow for it.
    line: Option<Line<'static>>,
}

/// The head of the tree: the heading and the spine.
struct HeadPiece {
    /// The heading of the tree.
    heading: Line<'static>,
    /// The rows of the spine: one block per task.
    spine: Vec<Chunk>,
    /// The tasks of the spine.
    tasks: usize,
}

/// A block of the tree: the lines of a task, or of a group of tasks.
///
/// A block is shown whole or not at all: a row of the tree is never cut in
/// half. The lines that head it — the blocker of a group — are not part of
/// the row: they give way when the pane is too short to hold both.
struct Chunk {
    lines: Vec<Line<'static>>,
    /// The lines at the start of the block that head it rather than being
    /// the row itself.
    lead: usize,
    /// The row of the tree the block holds, in the order the rows are drawn.
    row: usize,
    /// The tasks the block holds.
    tasks: usize,
}

impl Chunk {
    /// The block's lines, each with the row it belongs to: the lines that head
    /// the block belong to no row.
    fn drawn(&self) -> Lines {
        let mut drawn = Lines::default();
        for (at, line) in self.lines.iter().enumerate() {
            drawn.push(line.clone(), (at >= self.lead).then_some(self.row));
        }
        drawn
    }
}

/// A branch, ready to be drawn.
struct BranchPiece {
    /// The header of the branch.
    header: Option<Line<'static>>,
    /// The prefix of the rows of the branch.
    prefix: String,
    /// The blocks of the branch.
    blocks: Vec<Chunk>,
    /// The tasks in the branch.
    count: usize,
    /// The name of the branch, for the announcement.
    name: &'static str,
}

/// A branch that is not shown.
#[derive(Debug)]
struct Dropped {
    name: &'static str,
    count: usize,
}

/// A layout the tree could use for the window.
struct Candidate {
    /// The layout shows the cursor's row.
    has_cursor: bool,
    /// The announcement is whole.
    whole: bool,
    /// The layout painted the announcement.
    announced: bool,
    /// The rows of the tree, before the announcement.
    tree_rows: usize,
    lines: Lines,
    /// The rows of the tree the layout shows.
    rows: Vec<usize>,
}

/// The lines of the tree at the top of its rows.
#[cfg(test)]
fn lines(
    tree: &Tree,
    width: usize,
    height: usize,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
) -> Vec<Line<'static>> {
    window(tree, width, height, theme, icons, selected, 0)
        .0
        .lines
}

/// How far above the cursor the settle of a Path window starts.
///
/// A window holds a spine row only with every spine row from its first to
/// it, one line each at the least, save the rows too wide to draw: a spine
/// cursor reaches the pane's lines and those rows. Branch rows are drawn in
/// order from the first branch row (a window in the spine) or from the
/// window's first (a window in the branches), one line each at the least: a
/// window holds branch row `c` only if `c - spine < height` or its first is
/// above `c - height`. Nearer the fork, a window in the spine draws a branch
/// row only when the spine under its first is drawn whole or cut at a row of
/// more than [`BRANCH_ROOM`] lines: a row is cut only when its lines exceed
/// the room left, and a branch row needs that much room. The drawn spine
/// rows from its first to that row take a line each, and leave one for the
/// cursor. The walk starts from `old`, so that row is the first one at or
/// after `old`.
fn settle_reach(
    tree: &Tree,
    pieces: &[Piece],
    ids: &[String],
    selected: Option<&str>,
    height: usize,
    old: usize,
) -> usize {
    let spine = tree.spine.len();
    let cursor = selected.and_then(|id| ids.iter().position(|other| other == id));
    let drawn = pieces.iter().find_map(|piece| match piece {
        Piece::Head(head) => Some(&head.spine),
        _ => None,
    });
    match cursor {
        Some(cursor) if cursor >= spine => {
            if cursor - spine >= height {
                return height;
            }
            let old = old.min(cursor);
            let Some(drawn) = drawn else {
                return ids.len();
            };
            // The drawn spine rows from `old` to the first one too tall to
            // leave a branch row room when cut.
            let rows: Vec<usize> = drawn
                .iter()
                .filter(|chunk| chunk.row >= old)
                .take_while(|chunk| chunk.lines.len() <= BRANCH_ROOM)
                .map(|chunk| chunk.row)
                .collect();
            // A window holds the cursor only with fewer than `height` of
            // them under its first.
            let floor = match rows.len().checked_sub(height) {
                Some(index) if height > 0 => rows[index] + 1,
                _ => old,
            };
            cursor - floor.min(cursor)
        }
        _ => height + spine.saturating_sub(drawn.map_or(0, Vec::len)),
    }
}

/// [`window_of`] with the tree's pieces built for this one window.
#[cfg(test)]
fn window(
    tree: &Tree,
    width: usize,
    height: usize,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
    first: usize,
) -> (Lines, bool, Vec<usize>, bool) {
    let pieces = pieces(tree, width, theme, icons, selected);
    window_of(
        &pieces,
        &tree.row_ids(),
        width,
        height,
        theme,
        selected,
        first,
    )
}

/// The lines of the tree, from the row at `first`, and the rows they show.
/// `pieces` are the tree's, built once a draw; `all` are its rows.
///
/// The tree is taller than a pane now and then. What does not fit is said
/// out loud: a count is never shown without the group it counts, and a
/// group that is not shown says how many tasks it holds. The rows above the
/// window are named the same way.
///
/// The task that happens next is never lost without a word: when the spine
/// does not fit, the trunk is named in the announcement.
///
/// FINISHED is the one exception: it is not announced. It is cut only from a
/// window that has to reach the end of the tree, so it is off screen only
/// while the window has not reached the end (`screens.md` § Path).
///
/// A pane too short for the announcement and the cursor's row draws the row
/// alone: the selection is never on nothing. The returned flag says whether
/// the pane painted the announcement itself; when it did not, the window's
/// caller carries the hidden count to the footer. An announcement is cut
/// only between whole entries, never inside a group's name and count.
fn window_of(
    pieces: &[Piece],
    all: &[String],
    width: usize,
    height: usize,
    theme: &Theme,
    selected: Option<&str>,
    first: usize,
) -> (Lines, bool, Vec<usize>, bool) {
    // FINISHED is cut only from a window that has to reach the end: the
    // cursor on the last row. Any other cursor on screen needs no scroll.
    let at_end = selected.is_some_and(|id| all.last().is_some_and(|last| last == id));
    // The tree that is shown is the one that still leaves room to say what
    // is not shown. The announcement comes first: a name that is cut is a
    // name the reader does not have. A layout that shows the cursor wins
    // over one that leaves it off the screen.
    //
    // The bars of the spine are decoration: when the pane is tight they
    // give way, so that a task is not lost to a bar.
    let mut best: Option<Candidate> = None;
    for bars in [true, false] {
        for capacity in (0..=height).rev() {
            let (shown, dropped, rows, finished_left_out) =
                layout(pieces, capacity, width, bars, theme, first);
            let has_cursor = selected.is_none_or(|id| {
                rows.iter()
                    .any(|index| all.get(*index).is_some_and(|other| other == id))
            });
            if dropped.is_empty() && has_cursor {
                // Every live row fits and shows the cursor: nothing is named,
                // and the window is whole only when FINISHED is drawn too.
                return (shown, false, rows, !(finished_left_out && at_end));
            }
            if dropped.is_empty() && !finished_left_out {
                // The whole tree fits: there is nothing to say.
                continue;
            }
            let summary = summary(&dropped, width, theme);
            let room = height.saturating_sub(shown.len());
            if room == 0 {
                // There is no room to say what is hidden: a shorter tree is
                // tried next.
                continue;
            }
            // A tree that leaves FINISHED out is not whole when the cursor is
            // on the last row: the window moves on until the row has room.
            let whole = !(finished_left_out && at_end) && summary.len() <= room;
            let mut out = shown;
            let tree_rows = out.len();
            let mut summary_rows = summary.into_iter().take(room).collect::<Vec<_>>();
            if !whole {
                // The announcement is cut between whole entries: the kept
                // entries stay whole, and the last row says more is hidden.
                mark_last(&mut summary_rows, width, theme);
            }
            let announced = !summary_rows.is_empty();
            out.extend(summary_rows, None);
            let candidate = Candidate {
                has_cursor,
                whole,
                announced,
                tree_rows,
                lines: out,
                rows,
            };
            let better = best.as_ref().is_none_or(|best| {
                (candidate.has_cursor, candidate.whole, candidate.tree_rows)
                    > (best.has_cursor, best.whole, best.tree_rows)
            });
            if better {
                best = Some(candidate);
            }
        }
    }
    // The pane is too short for the window and its announcement, but the
    // cursor's row still has to be drawn: the row is shown alone. The lines
    // that head its block give way first; a row taller than the pane stays
    // off screen.
    if let Some(id) = selected
        && !best.as_ref().is_some_and(|best| best.has_cursor)
        && let Some(cursor) = all.iter().position(|other| other == id)
        && let Some(chunk) = cursor_chunk(pieces, cursor)
        && chunk.lines.len() - chunk.lead <= height
    {
        return (
            Lines::of(chunk.lines[chunk.lead..].to_vec(), Some(cursor)),
            false,
            vec![cursor],
            false,
        );
    }
    best.map_or_else(
        || (Lines::default(), false, Vec::new(), false),
        |best| {
            (
                best.lines,
                best.announced,
                best.rows,
                selected.is_none() || (best.has_cursor && best.whole),
            )
        },
    )
}

#[cfg(test)]
thread_local! {
    /// The layouts made on this thread, for the test that bounds a jump.
    static LAYOUTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The tree, laid out in `capacity` rows.
///
/// What does not fit is returned, so that it can be named: the branches that
/// are not shown, and the trunk when the spine is cut. The flag says whether
/// the whole tree is drawn but the FINISHED row has no room.
fn layout(
    pieces: &[Piece],
    capacity: usize,
    width: usize,
    bars: bool,
    theme: &Theme,
    first: usize,
) -> (Lines, Vec<Dropped>, Vec<usize>, bool) {
    #[cfg(test)]
    LAYOUTS.with(|count| count.set(count.get() + 1));
    let mut out = Lines::default();
    let mut dropped: Vec<Dropped> = Vec::new();
    let mut shown_rows: Vec<usize> = Vec::new();
    let mut used = 0usize;

    let branches: Vec<&BranchPiece> = pieces
        .iter()
        .filter_map(|piece| match piece {
            Piece::Branch(branch) => Some(branch),
            _ => None,
        })
        .collect();

    let Some(Piece::Head(head)) = pieces.first() else {
        return (out, dropped, shown_rows, false);
    };

    let finished = pieces.iter().find_map(|piece| match piece {
        Piece::Finished(finished) => Some(finished),
        _ => None,
    });

    if capacity == 0 {
        // Nothing fits: everything is named in the announcement.
        if head.tasks > 0 {
            dropped.push(Dropped {
                name: SPINE,
                count: head.tasks,
            });
        }
        dropped.extend(branches.iter().map(|branch| Dropped {
            name: branch.name,
            count: branch.count,
        }));
        return (out, dropped, shown_rows, false);
    }

    // The head: the heading and the spine. The heading belongs to the top
    // of the tree: a window that starts lower does not repeat it.
    if first == 0 {
        out.push(head.heading.clone(), None);
        used += 1;
    }
    // Whether every branch the window reaches is drawn whole. The FINISHED row
    // closes the tree, and it is shown only then.
    let mut complete = true;
    let mut shown_tasks = 0usize;
    for chunk in &head.spine {
        if chunk.row < first {
            continue;
        }
        let rows = chunk.lines.len();
        if bars && used + 1 + rows <= capacity {
            // The bar that holds the row, and the row.
            out.push(bar(theme), None);
            used += 1;
        } else if used + rows > capacity {
            // The row does not fit: the spine is cut here, and the tree is
            // not closed under it.
            complete = false;
            break;
        }
        out.append(chunk.drawn());
        used += rows;
        shown_tasks += chunk.tasks;
        shown_rows.push(chunk.row);
    }
    if shown_tasks < head.tasks {
        // The spine is cut: the trunk is named in the announcement. The
        // rows above the window are part of what is not shown.
        dropped.push(Dropped {
            name: SPINE,
            count: head.tasks - shown_tasks,
        });
    }

    // The branches, in the order of the tree. The fork belongs to the
    // boundary between the spine and the branches: a window that starts at
    // or below it has already passed the fork.
    let mut forked = first > 0 && first >= head.tasks;
    for (index, branch) in branches.iter().enumerate() {
        let start = branch.blocks.first().map_or(0, |block| block.row);
        if branch.count > 0 && start + branch.count <= first {
            // The whole branch is above the window.
            dropped.push(Dropped {
                name: branch.name,
                count: branch.count,
            });
            continue;
        }
        let room = capacity.saturating_sub(used);
        let Some(header) = branch.header.clone() else {
            // The branch cannot be headed: it is not shown.
            complete = false;
            dropped.extend(branches[index..].iter().map(|branch| Dropped {
                name: branch.name,
                count: branch.count,
            }));
            break;
        };
        let skip = first.saturating_sub(start).min(branch.count);
        let visible = branch.count - skip;
        // The fork: the place where the branches leave the trunk. It is
        // drawn once, before the first branch that is shown.
        let fork_rows = if forked {
            0
        } else if room >= FORK {
            FORK
        } else if room == 1 {
            1
        } else {
            0
        };
        let room = room - fork_rows;
        // The header needs a row of its own.
        let (whole, whole_tasks, whole_height, whole_rows) =
            take(&branch.blocks, room.saturating_sub(1), skip);
        if room >= 1 && whole_tasks == visible {
            // The whole branch fits. The rows above the window are not
            // drawn: they are named, as every other hidden row is.
            let above = branch.count - whole_tasks;
            if above > 0 {
                dropped.push(Dropped {
                    name: branch.name,
                    count: above,
                });
            }
            if !forked {
                fork(&mut out, fork_rows, theme);
                used += fork_rows;
                forked = true;
            }
            out.push(header, None);
            out.append(whole);
            used += 1 + whole_height;
            shown_rows.extend(whole_rows);
            continue;
        }
        // The branch is cut: it needs the header, some rows, and the
        // announcement of what is not shown.
        complete = false;
        let (rows, shown, _, row_indices) = take(&branch.blocks, room.saturating_sub(2), skip);
        if room >= 3 && !rows.is_empty() {
            if !forked {
                fork(&mut out, fork_rows, theme);
            }
            out.push(header, None);
            out.append(rows);
            out.push(
                announcement(branch.count - shown, &branch.prefix, width, theme),
                None,
            );
            shown_rows.extend(row_indices);
        } else if room >= 2 {
            // No row of the branch fits: it keeps its header, and says how
            // many of its tasks are not shown.
            if !forked {
                fork(&mut out, fork_rows, theme);
            }
            out.push(header, None);
            out.push(
                announcement(branch.count, &branch.prefix, width, theme),
                None,
            );
        } else {
            // The branch does not fit: it is not shown at all.
            dropped.push(Dropped {
                name: branch.name,
                count: branch.count,
            });
        }
        // The branches after this one are not shown either.
        dropped.extend(branches[index + 1..].iter().map(|branch| Dropped {
            name: branch.name,
            count: branch.count,
        }));
        break;
    }
    // The FINISHED row is the last thing of the tree: it is drawn after the
    // branches, and only when they were all drawn whole and it fits. It is
    // not named in the announcement when it is left out: the announcement
    // is for the live work, and a row too many would push a live branch's
    // count out of it. Left out for want of room, it makes the window
    // incomplete, so that the window moves on until it fits.
    let mut finished_left_out = false;
    if let Some(finished) = finished
        && let Some(line) = &finished.line
        && complete
    {
        let room = capacity.saturating_sub(used);
        let fork_rows = if forked {
            0
        } else if room >= 3 {
            2
        } else {
            1
        };
        if room > fork_rows {
            if !forked {
                fork(&mut out, fork_rows, theme);
            }
            out.push(line.clone(), None);
        } else {
            finished_left_out = true;
        }
    }
    (out, dropped, shown_rows, finished_left_out)
}

/// The block of the tree that holds a row.
fn cursor_chunk(pieces: &[Piece], cursor: usize) -> Option<&Chunk> {
    for piece in pieces {
        let chunks = match piece {
            Piece::Head(head) => &head.spine,
            Piece::Branch(branch) => &branch.blocks,
            Piece::Finished(_) => continue,
        };
        if let Some(chunk) = chunks.iter().find(|chunk| chunk.row == cursor) {
            return Some(chunk);
        }
    }
    None
}

/// The blocks that fit in `room` rows: their lines, the tasks they hold, the
/// rows they take and the rows of the tree they show.
///
/// The first `skip` rows of the branch are above the window and are left
/// out.
fn take(blocks: &[Chunk], room: usize, skip: usize) -> (Lines, usize, usize, Vec<usize>) {
    let mut lines = Lines::default();
    let mut tasks = 0usize;
    let mut height = 0usize;
    let mut rows: Vec<usize> = Vec::new();
    for block in blocks.iter().skip(skip) {
        if height + block.lines.len() > room {
            break;
        }
        height += block.lines.len();
        tasks += block.tasks;
        lines.append(block.drawn());
        rows.push(block.row);
    }
    (lines, tasks, height, rows)
}

/// The lines that name what is not shown.
///
/// The summary sits in the tree's column, like everything else. A count is
/// never parted from the group it counts: an entry is never broken over two
/// rows, and an entry that cannot fit the width is not cut — the entries
/// give way whole and the last row is marked with `…`.
fn summary(dropped: &[Dropped], width: usize, theme: &Theme) -> Vec<Line<'static>> {
    if dropped.is_empty() {
        return Vec::new();
    }
    // The summary is in the tree's column: it starts one column in.
    let width = width.saturating_sub(1);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut first = true;
    let mut cut = false;
    for branch in dropped {
        let entry = format!("{} ({} hidden)", branch.name, branch.count);
        let entry_width = text_width(&entry);
        if entry_width > width {
            // Not even the group and its count fit whole: it is not cut.
            cut = true;
            break;
        }
        let separator = if first { "" } else { ", " };
        if !current.is_empty() && text_width(&current) + text_width(separator) + entry_width > width
        {
            // The entry does not fit on this row: it starts the next one.
            lines.push(std::mem::take(&mut current));
            current.push_str(&entry);
            first = false;
            continue;
        }
        if current.is_empty() && first {
            // The words that say what the row is about, when there is room
            // for them.
            let prefix = "not shown: ";
            if text_width(prefix) + entry_width <= width {
                current.push_str(prefix);
            }
        }
        current.push_str(separator);
        current.push_str(&entry);
        first = false;
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if cut {
        mark_string_last(&mut lines, width);
    }
    lines
        .into_iter()
        .map(|line| Line::from(Span::styled(format!(" {line}"), theme.text.dim)))
        .collect()
}

/// Mark the last summary line that has room for the marker, dropping whole
/// lines to make room.
fn mark_string_last(lines: &mut Vec<String>, width: usize) {
    while let Some(last) = lines.last_mut() {
        if text_width(last) < width {
            last.push('…');
            return;
        }
        lines.pop();
    }
    lines.push("…".to_string());
}

/// Mark the last line of an announcement, dropping whole lines to make room.
fn mark_last(lines: &mut [Line<'static>], width: usize, theme: &Theme) {
    let mut keep = lines.len();
    while keep > 0 {
        let last = &lines[keep - 1];
        if last.width() < width {
            lines[keep - 1]
                .spans
                .push(Span::styled("…", theme.text.dim));
            return;
        }
        keep -= 1;
    }
    // Every line fills the width: the marker is the whole announcement.
    if let Some(first) = lines.first_mut() {
        *first = Line::from(Span::styled("…", theme.text.dim));
    }
}

/// The pieces of the tree: the head, then the branches.
fn pieces(
    tree: &Tree,
    width: usize,
    theme: &Theme,
    icons: IconSet,
    selected: Option<&str>,
) -> Vec<Piece> {
    let mut pieces = Vec::new();

    // The head: what the spine is, and the spine itself.
    let spine: Vec<Chunk> = tree
        .spine
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let prefix = if index == 0 {
                format!(" {} ", Icon::Next.glyph(icons))
            } else {
                " ├─ ".to_string()
            };
            Chunk {
                lines: row(
                    &prefix,
                    entry,
                    tone(theme, None, entry.status),
                    width,
                    theme,
                    icons,
                    is_selected(entry, selected),
                ),
                lead: 0,
                row: index,
                tasks: 1,
            }
        })
        .filter(|chunk| chunk.lines.iter().all(|line| columns_of(line) <= width))
        .collect();
    pieces.push(Piece::Head(HeadPiece {
        heading: heading(width, theme),
        spine,
        tasks: tree.spine.len(),
    }));

    // The branches, in the order of the tree.
    let last = tree.branches.len().saturating_sub(1);
    let mut branch_base = tree.spine.len();
    for (index, view) in tree.branches.iter().enumerate() {
        // The FINISHED row closes the tree: no branch is the last one while it
        // is there.
        let is_last = index == last && tree.finished == 0;
        // The branch hangs on the trunk: the trunk's column comes first.
        let branch_prefix = if is_last { "     " } else { " │   " };
        let mut blocks: Vec<Chunk> = Vec::new();
        let mut row_index = branch_base;
        branch_base += view.count;
        if view.branch == Branch::Waiting {
            // The waiting branch is forked: a group per dependency waited on,
            // and the tasks of the group under it. The name of the dependency
            // heads the first row of its group.
            let last_group = view.groups.len().saturating_sub(1);
            for (group_index, group) in view.groups.iter().enumerate() {
                let group_is_last = group_index == last_group;
                // A group without a blocker has no header: its rows hang on
                // the branch itself.
                let group_prefix = match &group.blocker {
                    None => "",
                    Some(_) if group_is_last => "    ",
                    Some(_) => "│   ",
                };
                let last_row = group.rows.len().saturating_sub(1);
                for (row_at, entry) in group.rows.iter().enumerate() {
                    let mut lines: Vec<Line<'static>> = Vec::new();
                    let mut lead = 0;
                    if row_at == 0
                        && let Some(blocker) = &group.blocker
                    {
                        // The name of the blocker heads its group.
                        let prefix = format!("{branch_prefix}{}", connector(group_is_last));
                        lines.push(group_header(&prefix, blocker, width, theme));
                        lead = 1;
                    }
                    // A group without a blocker is a sibling of the groups after
                    // it: its last row ends the branch only when no group follows.
                    let is_last_sibling = match &group.blocker {
                        None => group_is_last && row_at == last_row,
                        Some(_) => row_at == last_row,
                    };
                    let prefix = format!(
                        "{branch_prefix}{group_prefix}{}",
                        connector(is_last_sibling)
                    );
                    lines.extend(row(
                        &prefix,
                        entry,
                        tone(theme, Some(view.branch), entry.status),
                        width,
                        theme,
                        icons,
                        is_selected(entry, selected),
                    ));
                    blocks.push(Chunk {
                        lines,
                        lead,
                        row: row_index,
                        tasks: 1,
                    });
                    row_index += 1;
                }
            }
        } else {
            let last_row = view
                .groups
                .first()
                .map_or(0, |group| group.rows.len())
                .saturating_sub(1);
            if let Some(group) = view.groups.first() {
                for (row_at, entry) in group.rows.iter().enumerate() {
                    let prefix = format!("{branch_prefix}{}", connector(row_at == last_row));
                    blocks.push(Chunk {
                        lines: row(
                            &prefix,
                            entry,
                            tone(theme, Some(view.branch), entry.status),
                            width,
                            theme,
                            icons,
                            is_selected(entry, selected),
                        ),
                        lead: 0,
                        row: row_index,
                        tasks: 1,
                    });
                    row_index += 1;
                }
            }
        }
        // A branch whose rows do not fit the pane is not shown at all: it
        // is named in the announcement.
        let fits = blocks
            .iter()
            .all(|block| block.lines.iter().all(|line| columns_of(line) <= width));
        let header = if fits {
            branch_header(view, is_last, width, icons, theme)
        } else {
            None
        };
        pieces.push(Piece::Branch(BranchPiece {
            header,
            prefix: branch_prefix.to_string(),
            blocks,
            count: view.count,
            name: view.branch.label(),
        }));
    }

    // The FINISHED row: the done tasks counted, and no row of the tree.
    if tree.finished > 0 {
        pieces.push(Piece::Finished(FinishedPiece {
            line: finished_line(tree.finished, width, icons, theme),
        }));
    }
    pieces
}

/// The FINISHED row: its icon and name in the done phase's slot, and the
/// done tasks it counts, dim.
///
/// It is a branch that is one summary row: the count is said in words, so
/// the row reads as what it is. A row too narrow for the icon gives it up
/// first; the count is cut last.
fn finished_line(
    count: usize,
    width: usize,
    icons: IconSet,
    theme: &Theme,
) -> Option<Line<'static>> {
    let prefix = " └─ ";
    let style = phase_style(theme, Status::Done);
    let label = "FINISHED";
    let separator = "  ";
    let words = if count == 1 {
        "1 task finished".to_string()
    } else {
        format!("{count} tasks finished")
    };
    let mark = Icon::for_status(Status::Done.as_str())
        .map(|icon| format!("{} ", icon.glyph(icons)))
        .unwrap_or_default();
    let fixed = |mark: &str| {
        prefix.chars().count()
            + mark.chars().count()
            + label.chars().count()
            + separator.chars().count()
    };
    let (mark, room) = if fixed(&mark) + words.chars().count() <= width {
        let room = width - fixed(&mark);
        (mark, room)
    } else {
        (String::new(), width.saturating_sub(fixed("")))
    };
    if room == 0 {
        return None;
    }
    let words = if words.chars().count() <= room {
        words
    } else {
        cut_to(&words, room)
    };
    Some(Line::from(vec![
        Span::styled(prefix.to_string(), theme.text.dim),
        Span::styled(mark, style),
        Span::styled(label.to_string(), style),
        Span::raw(separator.to_string()),
        Span::styled(words, theme.text.dim),
    ]))
}

/// The connector of an item: the last of its siblings hangs on a `└─`, the
/// others on a `├─`.
fn connector(is_last: bool) -> &'static str {
    if is_last { "└─ " } else { "├─ " }
}

/// The bars of a prefix, for the lines under a row: a `├─` goes on below the
/// row, and so does the spine's marker, so both become a bar; every other mark
/// is blank. The width is kept.
fn bars_of(prefix: &str, icons: IconSet) -> String {
    let next = Icon::Next.glyph(icons);
    prefix
        .chars()
        .map(|mark| {
            if mark == '│' || mark == '├' || next.starts_with(mark) {
                '│'
            } else {
                ' '
            }
        })
        .collect()
}

/// The name of the dependency a group waits on, heading its group.
fn group_header(prefix: &str, blocker: &str, width: usize, theme: &Theme) -> Line<'static> {
    let room = width.saturating_sub(prefix.chars().count());
    Line::from(vec![
        Span::styled(prefix.to_string(), theme.text.dim),
        Span::styled(
            cut_to(&format!("waiting on {blocker}"), room),
            theme.text.normal,
        ),
    ])
}

/// The heading of the tree: what the spine is.
fn heading(width: usize, theme: &Theme) -> Line<'static> {
    let forms = [
        ("  ready · approved · deps met", "EXECUTION"),
        ("  ready", "EXECUTION"),
        ("", "EXECUTION"),
    ];
    let (note, label) = forms
        .iter()
        .find(|(note, label)| 1 + label.chars().count() + note.chars().count() <= width)
        .unwrap_or(&("", "EXECUTION"));
    let mut label = label.to_string();
    let mut note = note.to_string();
    if 1 + label.chars().count() > width {
        // The pane is too narrow for the name: it is cut, and the note
        // gives way.
        label = cut_to(&label, width.saturating_sub(1));
        note = String::new();
    }
    Line::from(vec![
        Span::styled(format!(" {label}"), theme.text.strong),
        Span::styled(note, theme.text.dim),
    ])
}

/// The bar of the spine.
fn bar(theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(" │", theme.text.dim))
}

/// The mark of the place where the branches fork off.
///
/// The fork sits on the trunk's column, so the bar above it, the fork and the
/// branch headers that hang from it run in one column.
fn fork_line(theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(" ╵", theme.text.dim))
}

/// The fork: the bar that holds it, and the fork itself.
fn fork(out: &mut Lines, rows: usize, theme: &Theme) {
    if rows >= 2 {
        out.push(bar(theme), None);
    }
    out.push(fork_line(theme), None);
}

/// The header of a branch: its status icon, its name, and the number of tasks
/// in it as a badge.
///
/// The icon is the phase's, in the phase's slot. It is the first thing a
/// narrow header gives up: the name and the count are what the header says.
fn branch_header(
    view: &BranchView,
    is_last: bool,
    width: usize,
    icons: IconSet,
    theme: &Theme,
) -> Option<Line<'static>> {
    let prefix = if is_last { " └─ " } else { " ├─ " };
    let label = view.branch.label();
    let count = view.count.to_string();
    let separator = "  ";
    let style = phase_style(theme, view.branch.phase());
    let fixed = |mark: usize| {
        prefix.chars().count() + mark + separator.chars().count() + count.chars().count()
    };
    // The icon gives way before the name is cut: a header with room for the
    // whole name and not the icon too is drawn without the icon.
    let mark = Icon::for_status(view.branch.phase().as_str())
        .map(|icon| format!("{} ", icon.glyph(icons)))
        .filter(|mark| fixed(mark.chars().count()) + label.chars().count() <= width)
        .unwrap_or_default();
    let fixed = fixed(mark.chars().count());
    if fixed > width {
        // Not even the count fits: the branch is not shown, and the
        // announcement says so.
        return None;
    }
    let room = width - fixed;
    let label = if label.chars().count() <= room {
        label.to_string()
    } else {
        cut_to(label, room)
    };
    Some(Line::from(vec![
        Span::styled(prefix.to_string(), theme.text.dim),
        Span::styled(mark, style),
        Span::styled(label, style),
        Span::raw(separator.to_string()),
        chrome::badge(view.count, theme),
    ]))
}

/// The colour of a row: the spine's (`None`, ready) is ok, the blocked
/// branch's is error and the running branch's is info. Any other branch keeps
/// its status's slot — a task that only waits on a dependency is not an error.
fn tone(theme: &Theme, branch: Option<Branch>, status: Status) -> Style {
    match branch {
        None => theme.semantic.ok,
        Some(Branch::Blocked) => theme.semantic.error,
        Some(Branch::Running) => theme.semantic.info,
        Some(_) => phase_style(theme, status),
    }
}

/// A row of the tree: the prefix, the status icon, the id, the title and what
/// it waits on.
///
/// The prefix opens with a blank column, and the row's bar takes it: the bar
/// is in the same column on every row, so the tree's columns line up whether
/// the row is selected or not.
///
/// The title is never cut: when it does not fit on one row, it wraps under
/// its own column. A selected row is painted whole: its wrapped lines and
/// its note are part of it.
fn row(
    prefix: &str,
    entry: &Entry,
    style: Style,
    width: usize,
    theme: &Theme,
    icons: IconSet,
    selected: bool,
) -> Vec<Line<'static>> {
    let rest = prefix.strip_prefix(' ').unwrap_or(prefix);
    let id = entry.id.as_str();
    // The status icon stands before the id, in the row's style. A row too
    // narrow for it gives the icon up first.
    let mark = Icon::for_status(entry.status.as_str())
        .map(|icon| format!("{} ", icon.glyph(icons)))
        .filter(|mark| text_width(prefix) + text_width(mark) + text_width(id) <= width)
        .unwrap_or_default();
    let content = text_width(prefix) + text_width(&mark);
    let title_col = content + text_width(id) + GAP;
    let available = width.saturating_sub(title_col);
    // The title is never lost: when the pane is too narrow for it beside
    // the id, it goes under it.
    let beside = available > 0;
    // The lines under the first one keep the tree's bars, so the spine runs
    // past a wrapped row. Under the id they are followed by blanks up to the
    // title; under it they stand alone, when the pane has room for them.
    let bars = bars_of(rest, icons);
    let indent = if beside {
        format!("{bars}{}", " ".repeat(title_col - 1 - text_width(&bars)))
    } else if text_width(&bars) + 2 <= width {
        bars
    } else {
        String::new()
    };
    let text_col = text_width(&indent) + 1;
    let chunks = wrap(
        &entry.title,
        if beside {
            available
        } else {
            width.saturating_sub(text_col).max(1)
        },
    );
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut head = vec![
        view::bar(selected, icons, theme),
        Span::styled(rest.to_string(), theme.text.dim),
        Span::styled(mark, style),
        Span::styled(id.to_string(), style),
    ];
    let mut used = content + text_width(id);
    let mut chunks = chunks.iter();
    let first = chunks.next();
    if let Some(first) = first.filter(|_| beside) {
        head.push(Span::raw(" ".repeat(GAP)));
        head.push(Span::styled(first.clone(), style));
        used += GAP + text_width(first);
    }
    lines.push(Line::from(head));
    // Beside the id the first piece is on the id's line; under it, every
    // piece is drawn from the column.
    for chunk in first.filter(|_| !beside).into_iter().chain(chunks) {
        lines.push(Line::from(vec![
            view::bar(selected, icons, theme),
            Span::raw(indent.clone()),
            Span::styled(chunk.clone(), style),
        ]));
        used = text_col + text_width(chunk);
    }
    // What the row says about the task: what it waits on, and what holds
    // it when it is not only the dependencies.
    let mut note: Vec<String> = Vec::new();
    if !entry.waits_on.is_empty() {
        let blocked = Icon::Blocked.glyph(icons);
        note.push(format!("{blocked} waits on {}", entry.waits_on.join(", ")));
    }
    if let Some(hold) = entry.hold {
        let blocked = Icon::Blocked.glyph(icons);
        note.push(format!("{blocked} {}", hold.label()));
    }
    if !note.is_empty() {
        let note = note.join(" · ");
        let note_width = text_width(&note);
        if used + 2 + note_width <= width {
            if let Some(line) = lines.last_mut() {
                line.spans.push(Span::raw("  "));
                line.spans.push(Span::styled(note, theme.text.dim));
            }
        } else {
            for chunk in wrap(&note, width.saturating_sub(text_col).max(1)) {
                lines.push(Line::from(vec![
                    view::bar(selected, icons, theme),
                    Span::raw(indent.clone()),
                    Span::styled(chunk, theme.text.dim),
                ]));
            }
        }
    }
    // The review state trails the row, after the title and its note: how far
    // the review has got and what it found. It gives way before the title:
    // it takes only the room the last line leaves, so no row grows a line
    // and the tree's row arithmetic does not move.
    if let Some(parts) = entry.review.as_deref()
        && let Some(used) = lines.last().map(columns_of)
    {
        let room = width.saturating_sub(used).saturating_sub(2);
        if let Some(state) = review_state::fit(parts, room)
            && let Some(last) = lines.last_mut()
        {
            last.spans.push(Span::raw("  "));
            last.spans.extend(review_state::paint(&state, theme, icons));
        }
    }
    lines
        .into_iter()
        .map(|line| view::selected_row(line, width, selected, theme))
        .collect()
}

/// The columns a line takes, measured the way the rows are laid out.
///
/// The layout and its checks share this measure: a line that fills the pane
/// by one count and overflows by the other would drop its whole branch.
fn columns_of(line: &Line) -> usize {
    line.spans
        .iter()
        .map(|span| text_width(&span.content))
        .sum()
}

/// Whether the row is the one the cursor is on.
fn is_selected(entry: &Entry, selected: Option<&str>) -> bool {
    selected == Some(entry.id.as_str())
}

/// The line that says how much is not shown.
fn announcement(count: usize, prefix: &str, width: usize, theme: &Theme) -> Line<'static> {
    let text = format!("{prefix}+{count} more tasks");
    Line::from(Span::styled(cut_to(&text, width), theme.text.dim))
}

/// The text, wrapped into rows of `width` columns.
///
/// A word longer than a row is broken over rows: no letter of it is lost.
/// The break is on a grapheme boundary, as the shared helper cuts titles: a
/// scalar break can leave a combining mark stranded on the next row.
fn wrap(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        // The cut takes bytes from `rest`, so it must hold only what the
        // terminal draws: a control character is drawn as nothing, and a
        // head that skipped one would be shorter than the bytes it took.
        let mut rest = printable(word);
        while text_width(&rest) > width {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            let mut head = head_to(&rest, width);
            if head.is_empty() {
                // The first grapheme is wider than the row: it goes on a
                // row of its own rather than looping here.
                head = first_grapheme(&rest);
            }
            if head.is_empty() {
                break;
            }
            rest = rest[head.len()..].to_string();
            lines.push(head);
        }
        if current.is_empty() {
            current = rest;
        } else if text_width(&current) + 1 + text_width(&rest) <= width {
            current.push(' ');
            current.push_str(&rest);
        } else {
            lines.push(std::mem::take(&mut current));
            current = rest;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Style;

    use super::*;
    use crate::data::Missing;
    use coding_crew_core::Overlay;
    use coding_crew_core::task::Priority;

    fn mock_work() -> Work {
        Work::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mock-data/coding-crew/work"))
    }

    fn theme() -> Theme {
        Theme::preset(coding_crew_theme::Preset::Dark)
    }

    /// The tests' clock: one instant for the tree and the draw that shows it.
    const NOW: &str = "2026-11-19T08:00:00Z";

    fn now() -> &'static str {
        NOW
    }

    /// Draw the tab and return the rows it shows.
    fn draw(work: &Work, width: u16, height: u16) -> Vec<String> {
        let mut view = View::default();
        draw_at(work, width, height, now(), &mut view)
    }

    /// Draw the tab at a given instant.
    fn draw_at(work: &Work, width: u16, height: u16, now: &str, view: &mut View) -> Vec<String> {
        draw_with(work, width, height, now, None, view)
    }

    /// Draw the tab at a given instant, the cursor on the row `selected`.
    fn draw_with(
        work: &Work,
        width: u16,
        height: u16,
        now: &str,
        selected: Option<&str>,
        view: &mut View,
    ) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        terminal
            .draw(|frame| {
                render_view(
                    frame,
                    frame.area(),
                    work,
                    &theme(),
                    IconSet::Nerd,
                    selected,
                    view,
                    now,
                );
            })
            .expect("drawing the path");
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

    /// The text of the rows, without the border.
    fn text_of(rows: &[String]) -> String {
        rows.iter()
            .map(|row| row.trim_end().to_string())
            .collect::<Vec<String>>()
            .join("\n")
    }

    /// The rows of the pane, without the border of the block.
    fn inner(rows: &[String]) -> Vec<String> {
        rows.iter()
            .skip(1)
            .take(rows.len().saturating_sub(2))
            .map(|row| {
                let row = row.trim_end();
                match row.strip_prefix('│').and_then(|row| row.strip_suffix('│')) {
                    Some(inner) => inner.trim_end().to_string(),
                    None => row.to_string(),
                }
            })
            .collect()
    }

    /// The text of a line of the tree.
    fn text_of_line(line: &Line<'_>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>()
    }

    /// The lines of the tree that are wider than the pane.
    ///
    /// The check the width test is made of: it must be able to fail.
    fn too_wide(lines: &[Line<'_>], width: usize) -> Vec<String> {
        lines
            .iter()
            .filter(|line| line.width() > width)
            .map(text_of_line)
            .collect()
    }

    #[test]
    fn the_counts_of_the_fixtures_are_pinned() {
        // The tree of the mock data, in numbers: the spine, and the six
        // branches. The numbers are pinned here, so a tree that drifts from
        // the spec fails here.
        let tree = tree(&mock_work(), now());
        assert_eq!(tree.spine.len(), 1, "the trunk of the fixtures");
        assert_eq!(tree.rows(Branch::AwaitingApproval), 3);
        assert_eq!(tree.rows(Branch::Waiting), 1);
        assert_eq!(tree.rows(Branch::Blocked), 2);
        assert_eq!(tree.rows(Branch::Running), 6);
        assert_eq!(tree.rows(Branch::Review), 4);
        assert_eq!(tree.rows(Branch::Escalated), 3);
    }

    #[test]
    fn an_overlaid_groomed_task_waits_in_awaiting_approval_with_its_hold() {
        // The mock's TSK05 is groomed and held by an overlay. It still waits
        // on the human's approval, so it stays in the branch, and its row says
        // that it is held.
        let tree = tree(&mock_work(), now());
        let branch = tree
            .branches
            .iter()
            .find(|branch| branch.branch == Branch::AwaitingApproval)
            .expect("the awaiting branch");
        let row = branch
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.id == "TSK05")
            .expect("TSK05 in awaiting approval");
        assert_eq!(row.hold, Some(Hold::Blocked));
    }

    #[test]
    fn a_held_row_names_its_hold() {
        // A held task names the overlay that holds it: blocked, deferred, or
        // both when both are set. The word `overlay` is the model's, not the
        // row's.
        let mut blocked = approved_at("TSK01", Priority::Normal, &[]);
        blocked.overlays.blocked = Some(overlay("blocked"));
        let mut deferred = approved_at("TSK02", Priority::Normal, &[]);
        deferred.overlays.deferred = Some(overlay("deferred"));
        let mut both = approved_at("TSK03", Priority::Normal, &[]);
        both.overlays.blocked = Some(overlay("blocked"));
        both.overlays.deferred = Some(overlay("deferred"));
        let mut groomed = Task::new("TSK04", "groomed task");
        groomed.status = Status::Groomed;
        groomed.overlays.blocked = Some(overlay("blocked"));
        let mut running = Task::new("TSK05", "running task");
        running.status = Status::Executing;
        running.overlays.deferred = Some(overlay("deferred"));
        let work = work_with(vec![blocked, deferred, both, groomed, running]);
        let hold = |id: &str| -> Hold {
            tree(&work, now())
                .branches
                .iter()
                .flat_map(|view| view.groups.iter())
                .flat_map(|group| group.rows.iter())
                .find(|row| row.id == id)
                .and_then(|row| row.hold)
                .unwrap_or_else(|| panic!("{id} is held"))
        };
        assert_eq!(hold("TSK01"), Hold::Blocked);
        assert_eq!(hold("TSK02"), Hold::Deferred);
        assert_eq!(hold("TSK03"), Hold::BlockedAndDeferred);
        assert_eq!(hold("TSK04"), Hold::Blocked);
        assert_eq!(hold("TSK05"), Hold::Deferred);
        let text = text_of(&draw(&work, 100, 40));
        for (id, words) in [
            ("TSK01", "blocked"),
            ("TSK02", "deferred"),
            ("TSK03", "blocked and deferred"),
            ("TSK04", "blocked"),
            ("TSK05", "deferred"),
        ] {
            let row = text
                .lines()
                .find(|line| line.contains(id))
                .unwrap_or_else(|| panic!("{id} is drawn: {text}"));
            assert!(row.contains(words), "{id}: {row}");
        }
        assert!(!text.contains("overlay"), "{text}");
        let mock = text_of(&draw(&mock_work(), 100, 40));
        assert!(!mock.contains("overlay"), "{mock}");
    }

    #[test]
    fn the_path_reads_one_instant_for_the_rows_and_the_draw() {
        // A lease expiring between two instants: before it the task is held
        // and sits under BLOCKED; at it the task is claimable and sits on the
        // spine. The cursor's row list and the drawn tree answer from the
        // instant they are given, so one frame cannot show the task in both
        // places or in neither.
        let mut task = Task::new("TSK01", "the claimed task");
        task.status = Status::Approved;
        task.claim = Some(coding_crew_core::Claim {
            by: "runner-01".into(),
            session: Some("session-runner-01".into()),
            at: "2029-12-31T23:00:00Z".into(),
            lease_expires_at: "2030-01-01T00:00:00Z".into(),
            ..coding_crew_core::Claim::default()
        });
        let work = Work {
            root: std::path::PathBuf::new(),
            tasks: vec![task],
            items: Vec::new(),
            batches: Vec::new(),
            errors: Vec::new(),
            activity: None,
            missing: None,
        };
        let held = "2029-12-31T23:59:59Z";
        let free = "2030-01-01T00:00:00Z";
        let before = tree(&work, held);
        assert!(
            before.spine.is_empty(),
            "a live claim is on the spine: {before:?}"
        );
        assert_eq!(before.rows(Branch::Blocked), 1, "the claim holds the task");
        let after = tree(&work, free);
        assert_eq!(after.spine.len(), 1, "the expired claim frees the task");
        assert_eq!(after.rows(Branch::Blocked), 0, "the task is still blocked");
        assert_eq!(row_ids(&work, free), vec!["TSK01".to_string()]);
        let mut view = View::default();
        let text = text_of(&draw_at(&work, 60, 12, free, &mut view));
        let spine = format!(
            " {} {} TSK01",
            Icon::Next.glyph(IconSet::Nerd),
            phase_glyph("approved")
        );
        assert!(text.contains(&spine), "the spine is not drawn: {text}");
        assert!(
            !text.contains("BLOCKED"),
            "a freed task is still blocked: {text}"
        );
        let text = text_of(&draw_at(&work, 60, 12, held, &mut view));
        assert!(
            text.contains("BLOCKED  1"),
            "the branch is not drawn: {text}"
        );
        assert!(
            !text.contains(" ● TSK01"),
            "a held task is on the spine: {text}"
        );
        assert!(text.contains("claim held elsewhere"), "{text}");
    }

    /// The row range of each group of the tree, in the drawn order: the
    /// spine, then the branches.
    fn ranges(tree: &Tree) -> Vec<(&'static str, usize, usize)> {
        let mut out = vec![(SPINE, 0, tree.spine.len())];
        let mut at = tree.spine.len();
        for view in &tree.branches {
            out.push((view.branch.label(), at, at + view.count));
            at += view.count;
        }
        out
    }

    #[test]
    fn a_scrolled_window_names_the_rows_above_and_below() {
        // A group whose rows are partly shown is never announced as wholly
        // hidden, and every hidden row of every group is named: the count
        // and the rows agree. A pane of four rows is left out: the six
        // branches of the fixtures cannot all be named in four rows, and the
        // announcement is cut between whole entries there.
        let tree = tree(&mock_work(), now());
        let total = tree.row_ids().len();
        for width in [40usize, 58, 100] {
            for first in 0..total {
                for height in [6usize, 10, 16] {
                    let (rows, _, shown, _) =
                        window(&tree, width, height, &theme(), IconSet::Nerd, None, first);
                    let text: Vec<String> = rows.lines.iter().map(text_of_line).collect();
                    let text = text.join("\n");
                    let Some((_, summary)) = text.split_once("not shown:") else {
                        continue;
                    };
                    for (at, (name, start, end)) in ranges(&tree).into_iter().enumerate() {
                        let shown_here = shown
                            .iter()
                            .filter(|row| (start..end).contains(row))
                            .count();
                        let hidden = end - start - shown_here;
                        if hidden == 0 {
                            continue;
                        }
                        let claimed = summary.contains(&format!("{name} ({hidden} hidden)"));
                        // The inline form belongs to its own group: an
                        // announcement inside another branch is not this
                        // group's word about its hidden rows.
                        let inline = at > 0 && {
                            let branch = at - 1;
                            // The FINISHED row closes the tree: no branch is
                            // the last one while it is there.
                            let prefix = if branch == tree.branches.len() - 1 && tree.finished == 0
                            {
                                "     "
                            } else {
                                " │   "
                            };
                            let form = format!("{prefix}+{hidden} more tasks");
                            text.lines().any(|line| line == form)
                        };
                        assert!(
                            claimed || inline,
                            "{width}/{first}/{height}: {name} hides {hidden} and says neither\n{text}"
                        );
                        if shown_here > 0 {
                            assert!(
                                !summary.contains(&format!("{name} ({} hidden)", end - start)),
                                "{width}/{first}/{height}: a partly shown {name} is announced as wholly hidden\n{text}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_scrolled_announcement_counts_the_rows_above_the_window() {
        // The window starts in the middle of RUNNING: the rows above it are
        // named with the count of what is hidden, and the count is the
        // rows not drawn, not the group's total.
        let tree = tree(&mock_work(), now());
        let (rows, _, shown, _) = window(&tree, 58, 7, &theme(), IconSet::Nerd, None, 11);
        let text = rows
            .lines
            .iter()
            .map(text_of_line)
            .collect::<Vec<String>>()
            .join("\n");
        assert!(text.contains("RUNNING  6"), "the header: {text}");
        assert!(
            text.contains("RUNNING (4 hidden)"),
            "the hidden count: {text}"
        );
        assert_eq!(shown.len(), 2, "{shown:?}");
    }

    #[test]
    fn the_spine_is_the_claimable_task() {
        let tree = tree(&mock_work(), now());
        assert_eq!(tree.spine[0].id, "TSK29");
        assert!(tree.spine[0].waits_on.is_empty(), "it waits on nothing");
    }

    /// An approved task with the given priority and dependencies.
    fn approved_at(id: &str, priority: Priority, depends_on: &[&str]) -> Task {
        let mut task = Task::new(id, format!("task {id}"));
        task.status = Status::Approved;
        task.meta.priority = priority;
        task.depends_on = depends_on.iter().map(|id| id.to_string()).collect();
        task
    }

    fn overlay(reason: &str) -> Overlay {
        Overlay {
            reason: reason.into(),
            by: "human".into(),
            at: "2026-11-02T09:00Z".into(),
            ..Overlay::default()
        }
    }

    fn cancelled_task(mut task: Task) -> Task {
        task.overlays.cancelled = Some(overlay("cancelled"));
        task
    }

    #[test]
    fn a_cancelled_task_leaves_its_branch_whatever_its_status() {
        for status in [
            Status::Draft,
            Status::Groomed,
            Status::Approved,
            Status::Executing,
            Status::CodeReview,
            Status::Remediating,
            Status::NeedsHuman,
            Status::Done,
        ] {
            let mut task = Task::new("TSK01", "cancelled");
            task.status = status;
            let work = work_with(vec![cancelled_task(task)]);
            let tree = tree(&work, now());
            assert!(
                tree.is_empty(),
                "{status:?}: a cancelled task is still in the tree"
            );
        }
    }

    #[test]
    fn a_task_cancelled_at_groomed_leaves_awaiting_approval() {
        let mut cancelled_groomed = Task::new("TSK01", "cancelled before approval");
        cancelled_groomed.status = Status::Groomed;
        let mut blocked = Task::new("TSK02", "blocked while groomed");
        blocked.status = Status::Groomed;
        blocked.overlays.blocked = Some(overlay("blocked"));
        let mut deferred = Task::new("TSK03", "deferred while groomed");
        deferred.status = Status::Groomed;
        deferred.overlays.deferred = Some(overlay("deferred"));
        let work = work_with(vec![cancelled_task(cancelled_groomed), blocked, deferred]);
        let tree = tree(&work, now());
        let awaiting = tree
            .branches
            .iter()
            .find(|view| view.branch == Branch::AwaitingApproval)
            .expect("the awaiting branch");
        let ids: Vec<&str> = awaiting
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .map(|row| row.id.as_str())
            .collect();
        assert_eq!(ids, ["TSK02", "TSK03"]);
        assert_eq!(awaiting.count, 2);
        assert!(!tree.row_ids().contains(&"TSK01".to_string()));
        let text = text_of(&draw(&work, 100, 40));
        assert!(!text.contains("TSK01"), "{text}");
    }

    #[test]
    fn a_task_cancelled_at_approved_leaves_blocked_and_waiting() {
        let mut cancelled_approved = Task::new("TSK01", "cancelled after approval");
        cancelled_approved.status = Status::Approved;
        let mut cancelled_waiting = Task::new("TSK02", "cancelled while waiting");
        cancelled_waiting.status = Status::Approved;
        cancelled_waiting.depends_on = vec!["TSK09".into()];
        let mut blocked = Task::new("TSK03", "blocked at approved");
        blocked.status = Status::Approved;
        blocked.overlays.blocked = Some(overlay("blocked"));
        let mut deferred = Task::new("TSK04", "deferred at approved");
        deferred.status = Status::Approved;
        deferred.overlays.deferred = Some(overlay("deferred"));
        let work = work_with(vec![
            cancelled_task(cancelled_approved),
            cancelled_task(cancelled_waiting),
            blocked,
            deferred,
        ]);
        let tree = tree(&work, now());
        assert!(tree.spine.is_empty(), "a cancelled task is on the spine");
        assert!(
            !tree
                .branches
                .iter()
                .any(|view| view.branch == Branch::Waiting),
            "a cancelled task is in the waiting branch"
        );
        let blocked_branch = tree
            .branches
            .iter()
            .find(|view| view.branch == Branch::Blocked)
            .expect("the blocked branch");
        let ids: Vec<&str> = blocked_branch
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .map(|row| row.id.as_str())
            .collect();
        assert_eq!(ids, ["TSK03", "TSK04"]);
        assert_eq!(blocked_branch.count, 2);
        for id in ["TSK01", "TSK02"] {
            assert!(!tree.row_ids().contains(&id.to_string()), "{id} is drawn");
        }
        let text = text_of(&draw(&work, 100, 40));
        assert!(!text.contains("TSK01"), "{text}");
        assert!(!text.contains("TSK02"), "{text}");
    }

    fn work_with(tasks: Vec<Task>) -> Work {
        Work {
            root: std::path::PathBuf::new(),
            tasks,
            items: Vec::new(),
            batches: Vec::new(),
            errors: Vec::new(),
            activity: None,
            missing: None,
        }
    }

    #[test]
    fn path_priority_puts_the_urgent_task_first_at_one_depth() {
        let work = work_with(vec![
            approved_at("TSK01", Priority::Normal, &[]),
            approved_at("TSK02", Priority::Urgent, &[]),
            approved_at("TSK03", Priority::High, &[]),
            approved_at("TSK04", Priority::Urgent, &[]),
        ]);
        let spine: Vec<String> = tree(&work, now())
            .spine
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        assert_eq!(spine, ["TSK02", "TSK04", "TSK03", "TSK01"]);
        // The first row is the one marked as what happens next.
        let text = text_of(&draw(&work, 100, 40));
        let first = text
            .lines()
            .find(|line| line.contains("TSK02"))
            .expect("the urgent task is drawn");
        assert!(first.contains(Icon::Next.glyph(IconSet::Nerd)), "{text}");
    }

    #[test]
    fn path_priority_keeps_the_shallower_chain_before_urgency() {
        // TSK02 is urgent but waits on a done task, one level deeper than TSK01.
        let mut done = Task::new("TSK00", "done");
        done.status = Status::Done;
        let work = work_with(vec![
            done,
            approved_at("TSK01", Priority::Low, &[]),
            approved_at("TSK02", Priority::Urgent, &["TSK00"]),
        ]);
        let spine: Vec<String> = tree(&work, now())
            .spine
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        assert_eq!(spine, ["TSK01", "TSK02"]);
    }

    #[test]
    fn the_waiting_tasks_are_forked_under_what_they_wait_on() {
        let tree = tree(&mock_work(), now());
        let waiting = tree
            .branches
            .iter()
            .find(|view| view.branch == Branch::Waiting)
            .expect("the waiting branch");
        // Only a task that waits on a dependency is here, and it is forked
        // under the first of its dependencies that is not done. The overlay
        // and the claim fixtures are in the blocked branch.
        let blockers: Vec<Option<&str>> = waiting
            .groups
            .iter()
            .map(|group| group.blocker.as_deref())
            .collect();
        assert_eq!(blockers, vec![Some("TSK04")]);
        // The waiting branch forks a task under the first of its
        // dependencies that is not done, and the row names every dependency
        // it waits on — the fork parent included.
        let group = waiting
            .groups
            .iter()
            .find(|group| group.blocker.as_deref() == Some("TSK04"))
            .expect("the group forked under TSK04");
        let row = &group.rows[0];
        assert_eq!(row.id, "TSK07");
        assert_eq!(row.waits_on, vec!["TSK04".to_string(), "TSK05".to_string()]);
        assert!(
            row.waits_on.iter().any(|other| other == "TSK04"),
            "the fork parent is not named: {:?}",
            row.waits_on
        );
        assert_eq!(row.hold, None, "a wait is not a hold");
    }

    #[test]
    fn the_summary_is_cut_only_between_whole_entries() {
        // An entry that cannot fit whole is not cut: the summary drops whole
        // entries and marks the last kept row with `…`.
        let theme = theme();
        let dropped = vec![
            Dropped {
                name: "EXECUTION",
                count: 1,
            },
            Dropped {
                name: "AWAITING APPROVAL",
                count: 2,
            },
        ];
        let text = summary(&dropped, 22, &theme)
            .iter()
            .map(text_of_line)
            .collect::<Vec<String>>()
            .join("\n");
        assert!(text.contains("EXECUTION (1 hidden)…"), "{text}");
        assert!(!text.contains("AWAITING APPROVAL"), "{text}");
        assert!(!text.contains("AWAIT…"), "{text}");
        // Not even the first entry fits: the marker is the whole summary.
        let text = summary(&dropped[1..], 10, &theme)
            .iter()
            .map(text_of_line)
            .collect::<Vec<String>>()
            .join("\n");
        assert_eq!(text.trim(), "…", "{text}");
    }

    #[test]
    fn ready_blocked_and_running_rows_take_ok_error_and_info_under_every_preset() {
        let work = mock_work();
        let tree = tree(&work, NOW);
        let ids = |branch: Branch| -> Vec<String> {
            tree.branches
                .iter()
                .filter(|view| view.branch == branch)
                .flat_map(|view| view.groups.iter().flat_map(|group| group.rows.iter()))
                .map(|entry| entry.id.clone())
                .collect()
        };
        let ready: Vec<String> = tree.spine.iter().map(|entry| entry.id.clone()).collect();
        let (blocked, running) = (ids(Branch::Blocked), ids(Branch::Running));
        let waiting = ids(Branch::Waiting);
        assert!(!ready.is_empty() && !blocked.is_empty() && !running.is_empty());
        assert!(!waiting.is_empty());
        for preset in coding_crew_theme::Preset::ALL {
            let theme = Theme::preset(preset);
            let drawn = lines(&tree, 120, 400, &theme, IconSet::Nerd, None);
            let style_of = |id: &str| {
                drawn
                    .iter()
                    .flat_map(|line| line.spans.iter())
                    .find(|span| span.content == id)
                    .unwrap_or_else(|| panic!("{id} not drawn"))
                    .style
            };
            for (ids, style) in [
                (&ready, theme.semantic.ok),
                (&blocked, theme.semantic.error),
                (&running, theme.semantic.info),
            ] {
                for id in ids {
                    assert_eq!(style_of(id), style, "{preset:?} {id}");
                }
            }
            // A task that only waits on a dependency is not an error: its
            // row keeps the slot of its status.
            for id in &waiting {
                assert_eq!(
                    style_of(id),
                    phase_style(&theme, Status::Approved),
                    "{preset:?} {id}"
                );
            }
        }
    }

    #[test]
    fn a_blocked_row_names_every_dependency_including_the_fork_parent() {
        // The fork parent is also a dependency: the row names it with the
        // rest, so the note is the whole set the task waits on.
        let entry = Entry {
            id: "TSK07".to_string(),
            title: "a blocked task".to_string(),
            status: Status::Approved,
            waits_on: vec!["TSK04".to_string(), "TSK05".to_string()],
            hold: None,
            review: None,
        };
        let lines = row(
            " ● ",
            &entry,
            phase_style(&theme(), entry.status),
            100,
            &theme(),
            IconSet::Nerd,
            false,
        );
        let text = lines
            .iter()
            .map(text_of_line)
            .collect::<Vec<String>>()
            .join(" ");
        assert!(text.contains("waits on TSK04, TSK05"), "{text}");
        // Narrower than the note: it wraps, and no part of it is lost.
        let lines = row(
            " ● ",
            &entry,
            phase_style(&theme(), entry.status),
            20,
            &theme(),
            IconSet::Nerd,
            false,
        );
        let text = lines
            .iter()
            .map(text_of_line)
            .collect::<Vec<String>>()
            .join(" ");
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(words.contains("waits on TSK04, TSK05"), "{words}");
        assert!(text.contains("TSK04"), "{text}");
        assert!(text.contains("TSK05"), "{text}");
    }

    #[test]
    fn the_fixtures_cover_every_blocking_reason() {
        // A dependency that is not done, an overlay, and a claim held
        // elsewhere: the three reasons a task is not claimable. A dependency
        // wait is not a hold, so it has a branch of its own; the overlay and
        // the claim fixtures wait only on done work, so each is held by one
        // reason alone.
        let tree = tree(&mock_work(), now());
        let blocked = tree
            .branches
            .iter()
            .find(|view| view.branch == Branch::Blocked)
            .expect("the blocked branch");
        let holds: Vec<Option<Hold>> = blocked
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .map(|row| row.hold)
            .collect();
        assert_eq!(holds, vec![Some(Hold::Blocked), Some(Hold::Claim)]);
        for row in blocked
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .filter(|row| row.hold.is_some())
        {
            assert!(
                row.waits_on.is_empty(),
                "{} is held by two things: {:?}",
                row.id,
                row.waits_on
            );
        }
        let waiting = tree
            .branches
            .iter()
            .find(|view| view.branch == Branch::Waiting)
            .expect("the waiting branch");
        let dependency = waiting
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.hold.is_none())
            .expect("the dependency-blocked row");
        assert_eq!(dependency.id, "TSK07");
        assert_eq!(dependency.waits_on.len(), 2, "it waits on two tasks");
    }

    #[test]
    fn the_tree_holds_no_draft_and_no_done_task() {
        let work = mock_work();
        let tree = tree(&work, now());
        let seen = tree.row_ids();
        for task in &work.tasks {
            if task.status == Status::Draft || task.status == Status::Done {
                assert!(!seen.contains(&task.id), "{} is history", task.id);
            }
        }
    }

    #[test]
    fn the_finished_work_is_counted_and_is_no_row() {
        let work = mock_work();
        let tree = tree(&work, now());
        // The mock data holds six done tasks, and the tree counts them.
        assert_eq!(tree.finished, 6);
        // The count is not a row: the cursor's rows are the live tasks only.
        for task in work.tasks.iter().filter(|task| task.status == Status::Done) {
            assert!(!tree.row_ids().contains(&task.id), "{} is a row", task.id);
        }
    }

    #[test]
    fn the_finished_branch_is_one_summary_row_at_the_end() {
        // The six done tasks are one row after every branch: its icon and
        // name in the done phase's slot, the count in words, and no task is
        // drawn under it.
        let icon = Icon::for_status("done")
            .expect("the done icon")
            .glyph(IconSet::Nerd);
        for width in [40u16, 100] {
            // Tall enough for the whole tree: at 40 columns the titles wrap.
            let rows = inner(&draw(&mock_work(), width, 80));
            let finished: Vec<&String> =
                rows.iter().filter(|row| row.contains("FINISHED")).collect();
            assert_eq!(finished.len(), 1, "{width}: {rows:?}");
            let line = finished[0];
            assert!(
                line.starts_with(&format!(" └─ {icon} FINISHED")),
                "{width}: {line:?}"
            );
            assert!(line.ends_with("6 tasks finished"), "{width}: {line:?}");
            let last = rows
                .iter()
                .rposition(|row| !row.trim().is_empty())
                .expect("the tree has rows");
            assert_eq!(&rows[last], line, "{width}: the row is not the last");
        }
    }

    #[test]
    fn the_finished_count_says_one_task_or_many() {
        let one = text_of_line(&finished_line(1, 60, IconSet::Nerd, &theme()).expect("a row"));
        assert!(one.ends_with("1 task finished"), "{one:?}");
        let many = text_of_line(&finished_line(12, 60, IconSet::Nerd, &theme()).expect("a row"));
        assert!(many.ends_with("12 tasks finished"), "{many:?}");
    }

    #[test]
    fn a_finished_row_keeps_its_count_when_the_pane_is_narrow() {
        // The icon gives way first; the count is cut last, and the row never
        // runs past the pane.
        for width in 8..=40 {
            let Some(line) = finished_line(5, width, IconSet::Nerd, &theme()) else {
                continue;
            };
            let text = text_of_line(&line);
            assert!(line.width() <= width, "{width}: {text:?}");
            if width >= 30 {
                assert!(text.contains("5 tasks"), "{width}: {text:?}");
            }
        }
    }

    #[test]
    fn no_finished_row_without_a_done_task() {
        // With no done task the branch is skipped like any empty branch.
        let mut work = mock_work();
        work.tasks.retain(|task| task.status != Status::Done);
        assert_eq!(tree(&work, now()).finished, 0);
        let rows = inner(&draw(&work, 100, 40));
        assert!(rows.iter().all(|row| !row.contains("FINISHED")), "{rows:?}");
    }

    #[test]
    fn finished_is_on_screen_with_the_cursor_on_the_last_task() {
        // The cursor on the last task scrolls the tree to its end, and the
        // end keeps the room for the FINISHED row. Every pane tall enough to
        // show the cursor's row shows FINISHED too.
        let work = mock_work();
        let last = tree(&work, now()).row_ids().last().cloned().expect("a row");
        for width in [40u16, 100] {
            for height in 10..=70u16 {
                let rows = inner(&draw_with(
                    &work,
                    width,
                    height,
                    now(),
                    Some(&last),
                    &mut View::default(),
                ));
                if rows.iter().any(|row| row.contains(&last)) {
                    assert!(
                        rows.iter().any(|row| row.contains("FINISHED")),
                        "{width}x{height}: {rows:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_live_rows_all_show_when_they_fit_with_the_cursor_on_the_first() {
        // FINISHED may be left out for want of room, but it never costs a
        // live row: at every height where the live rows fit, the cursor on
        // the first row shows all of them.
        let tree = tree(&mock_work(), now());
        let ids = tree.row_ids();
        let first = ids.first().cloned().expect("a row");
        let live_only = Tree {
            finished: 0,
            ..tree.clone()
        };
        for width in [40usize, 100] {
            for height in 4..=70usize {
                let (_, _, live, _) = window(
                    &live_only,
                    width,
                    height,
                    &theme(),
                    IconSet::Nerd,
                    Some(&first),
                    0,
                );
                if live.len() != ids.len() {
                    continue;
                }
                let (_, _, shown, _) = window(
                    &tree,
                    width,
                    height,
                    &theme(),
                    IconSet::Nerd,
                    Some(&first),
                    0,
                );
                assert_eq!(shown.len(), ids.len(), "{width}x{height}: {shown:?}");
            }
        }
    }

    #[test]
    fn the_window_stays_put_until_the_cursor_is_on_the_last_row() {
        // The live rows fit at 100x34 and at 40x80 with FINISHED left out. A cursor that
        // is not on the last row is on screen already, so it must not scroll
        // the tree: the first row stays up, whichever row the cursor is on.
        let work = mock_work();
        let ids = tree(&work, now()).row_ids();
        let last = ids.len() - 1;
        for (width, height) in [(100u16, 34u16), (40, 80)] {
            for index in 0..last {
                let rows = inner(&draw_with(
                    &work,
                    width,
                    height,
                    now(),
                    Some(&ids[index]),
                    &mut View::default(),
                ));
                assert!(
                    rows.iter().any(|row| row.contains(&ids[0])),
                    "cursor on row {index} of {width}x{height} scrolled off row 0: {rows:?}"
                );
            }
        }
    }

    #[test]
    fn a_cut_spine_does_not_close_the_tree() {
        // A spine taller than the pane, no live branch, one done task: the
        // spine is cut and its trunk is named. The tree does not read as
        // ended, so FINISHED is not drawn under the cut.
        let mut work = mock_work();
        let approved = work
            .tasks
            .iter()
            .find(|task| task.status == Status::Approved)
            .cloned()
            .expect("an approved task");
        let done = work
            .tasks
            .iter()
            .find(|task| task.status == Status::Done)
            .cloned()
            .expect("a done task");
        work.tasks = vec![done];
        for index in 0..40 {
            let mut task = approved.clone();
            task.id = format!("SPN{index:02}");
            task.depends_on.clear();
            task.claim = None;
            work.tasks.push(task);
        }
        let rows = inner(&draw(&work, 100, 17));
        let text = text_of(&rows);
        assert!(text.contains("EXECUTION ("), "{rows:?}");
        assert!(rows.iter().all(|row| !row.contains("FINISHED")), "{rows:?}");
    }

    /// The first row of the window the old walk settles at, a row at a time
    /// from the top, the cursor on `selected`.
    fn walked_first(work: &Work, width: u16, height: u16, selected: &str) -> usize {
        walked_from(work, width, height, selected, View::default())
    }

    /// [`walked_first`] from the window `view` was left at.
    fn walked_from(work: &Work, width: u16, height: u16, selected: &str, mut view: View) -> usize {
        let tree = tree(work, now());
        let ids = tree.row_ids();
        let width = usize::from(width) - BORDER;
        let height = usize::from(height) - BORDER;
        let pieces = pieces(&tree, width, &theme(), IconSet::Nerd, Some(selected));
        view.draw(&ids, Some(selected), |first| {
            window_of(
                &pieces,
                &ids,
                width,
                height,
                &theme(),
                Some(selected),
                first,
            )
        });
        view.first()
    }

    #[test]
    fn a_jump_settles_where_the_old_walk_did() {
        // A tall row cuts the spine, and a branch is drawn in the room left:
        // a window far above the branch cursor holds it. The settle starts
        // near the cursor only where no window above that start holds it.
        let mut tasks: Vec<Task> = (0..30)
            .map(|index| approved_at(&format!("TSK{index:03}"), Priority::Normal, &[]))
            .collect();
        tasks[10].title = "a title that wraps ".repeat(30);
        let mut review = Task::new("TSK900", "in review");
        review.status = Status::CodeReview;
        tasks.push(review);
        let work = work_with(tasks);
        for (width, height) in [(100u16, 20u16), (80, 18)] {
            for cursor in ["TSK900", "TSK029"] {
                let mut view = View::default();
                draw_with(&work, width, height, now(), None, &mut view);
                assert_eq!(view.first(), 0);
                draw_with(&work, width, height, now(), Some(cursor), &mut view);
                assert_eq!(
                    view.first(),
                    walked_first(&work, width, height, cursor),
                    "{cursor} at {width}x{height}"
                );
            }
        }
        // A branch cursor far below the fork settles from the pane's lines
        // above it.
        let mut tasks: Vec<Task> = (0..30)
            .map(|index| approved_at(&format!("TSK{index:03}"), Priority::Normal, &[]))
            .collect();
        tasks.extend((900..960).map(|index| {
            let mut review = Task::new(format!("TSK{index}"), "in review");
            review.status = Status::CodeReview;
            review
        }));
        let work = work_with(tasks);
        for (width, height) in [(100u16, 20u16), (80, 18)] {
            for cursor in ["TSK959", "TSK930", "TSK905"] {
                let mut view = View::default();
                draw_with(&work, width, height, now(), None, &mut view);
                draw_with(&work, width, height, now(), Some(cursor), &mut view);
                assert_eq!(
                    view.first(),
                    walked_first(&work, width, height, cursor),
                    "{cursor} at {width}x{height}"
                );
            }
        }
        // Spine rows too wide for the pane are not drawn: they cost no line.
        let mut tasks: Vec<Task> = (100..=130)
            .map(|index| approved_at(&format!("TSK{index}"), Priority::Normal, &[]))
            .collect();
        tasks.push(approved_at("TSK99", Priority::Low, &[]));
        let work = work_with(tasks);
        let mut view = View::default();
        draw_with(&work, 11, 12, now(), None, &mut view);
        draw_with(&work, 11, 12, now(), Some("TSK99"), &mut view);
        assert_eq!(view.first(), walked_first(&work, 11, 12, "TSK99"));
    }

    #[test]
    fn a_long_jump_on_path_is_bounded() {
        // A jump to the last of 400 live rows settles in about as many layouts
        // as the pane has lines, not one walk a row at a time from the top:
        // on the spine, and on a branch.
        let spine: Vec<Task> = (0..400)
            .map(|index| approved_at(&format!("TSK{index:03}"), Priority::Normal, &[]))
            .collect();
        let mut branched: Vec<Task> = (0..200)
            .map(|index| approved_at(&format!("TSK{index:03}"), Priority::Normal, &[]))
            .collect();
        branched.extend((200..400).map(|index| {
            let mut review = Task::new(format!("TSK{index:03}"), "in review");
            review.status = Status::CodeReview;
            review
        }));
        // A short branch under a long spine.
        let mut short: Vec<Task> = (0..395)
            .map(|index| approved_at(&format!("TSK{index:03}"), Priority::Normal, &[]))
            .collect();
        short.extend((395..400).map(|index| {
            let mut review = Task::new(format!("TSK{index:03}"), "in review");
            review.status = Status::CodeReview;
            review
        }));
        // The same, with a two-line spine row near the top.
        let mut wrapped = short.clone();
        wrapped[3].title = "word ".repeat(24).trim_end().to_string();
        for tasks in [spine, branched, short, wrapped] {
            a_long_jump_is_bounded(&work_with(tasks));
        }
    }

    #[test]
    fn every_jump_settles_where_the_old_walk_did() {
        // Over Path shapes, pane sizes and every cursor, from the top and
        // from where the previous cursor left the window, the settle starts
        // no lower than the old walk a row at a time would settle.
        let spine = |count: usize| -> Vec<Task> {
            (0..count)
                .map(|index| approved_at(&format!("TSK{index:03}"), Priority::Normal, &[]))
                .collect()
        };
        let branch = |from: usize, count: usize, status: Status| -> Vec<Task> {
            (from..from + count)
                .map(|index| {
                    let mut task = Task::new(format!("TSK{index:03}"), "a branch task");
                    task.status = status;
                    task
                })
                .collect()
        };
        let tall = |mut tasks: Vec<Task>, at: usize| -> Vec<Task> {
            tasks[at].title = "a title that wraps ".repeat(12);
            tasks
        };
        // Spine rows of `lines` lines at 100 columns.
        let wrap = |mut tasks: Vec<Task>, at: &[usize], lines: usize| -> Vec<Task> {
            for &index in at {
                tasks[index].title = "word ".repeat(16 * lines - 8).trim_end().to_string();
            }
            tasks
        };
        let shapes: Vec<(&str, Vec<Task>)> = vec![
            ("all spine", spine(18)),
            (
                "short branch",
                [spine(18), branch(500, 3, Status::CodeReview)].concat(),
            ),
            (
                "long branch",
                [spine(8), branch(500, 14, Status::CodeReview)].concat(),
            ),
            (
                "several branches",
                [
                    spine(10),
                    branch(500, 4, Status::CodeReview),
                    branch(600, 6, Status::Executing),
                    branch(700, 3, Status::Remediating),
                ]
                .concat(),
            ),
            (
                "tall early",
                [tall(spine(18), 2), branch(500, 4, Status::CodeReview)].concat(),
            ),
            (
                "tall late",
                [tall(spine(18), 12), branch(500, 4, Status::CodeReview)].concat(),
            ),
            (
                "tall at fork",
                [tall(spine(18), 17), branch(500, 4, Status::CodeReview)].concat(),
            ),
            (
                "two-line rows",
                [
                    wrap(spine(18), &[2, 9], 2),
                    branch(500, 4, Status::CodeReview),
                ]
                .concat(),
            ),
            (
                "three-line rows",
                [
                    wrap(spine(18), &[2, 9], 3),
                    branch(500, 4, Status::CodeReview),
                ]
                .concat(),
            ),
            (
                "four-line rows",
                [
                    wrap(spine(18), &[2, 9], 4),
                    branch(500, 4, Status::CodeReview),
                ]
                .concat(),
            ),
            (
                "five-line rows",
                [
                    wrap(spine(18), &[2, 9], 5),
                    branch(500, 4, Status::CodeReview),
                ]
                .concat(),
            ),
            (
                "too wide",
                [
                    (100..=115)
                        .map(|index| approved_at(&format!("TSK{index}"), Priority::Normal, &[]))
                        .collect(),
                    vec![approved_at("TSK99", Priority::Low, &[])],
                    branch(500, 3, Status::CodeReview),
                ]
                .concat(),
            ),
        ];
        for (name, tasks) in shapes {
            let work = work_with(tasks);
            let ids = row_ids(&work, now());
            for (width, height) in [(11u16, 12u16), (40, 10), (80, 18), (100, 20)] {
                let mut carried = View::default();
                draw_with(&work, width, height, now(), None, &mut carried);
                for (step, cursor) in ids.iter().chain(ids.iter().rev()).enumerate() {
                    let walked = walked_from(&work, width, height, cursor, carried.clone());
                    draw_with(&work, width, height, now(), Some(cursor), &mut carried);
                    assert_eq!(
                        carried.first(),
                        walked,
                        "{name}: {cursor} at {width}x{height}"
                    );
                    if step >= ids.len() {
                        continue;
                    }
                    let mut view = View::default();
                    draw_with(&work, width, height, now(), None, &mut view);
                    draw_with(&work, width, height, now(), Some(cursor), &mut view);
                    assert_eq!(
                        view.first(),
                        walked_first(&work, width, height, cursor),
                        "{name}: jump to {cursor} at {width}x{height}"
                    );
                }
            }
        }
    }

    fn a_long_jump_is_bounded(work: &Work) {
        let ids = row_ids(work, now());
        assert!(ids.len() >= 400, "{}", ids.len());
        let last = ids.last().cloned().expect("a row");
        let height = 20u16;
        let mut view = View::default();
        draw_with(work, 100, height, now(), None, &mut view);
        LAYOUTS.with(|count| count.set(0));
        let rows = inner(&draw_with(work, 100, height, now(), Some(&last), &mut view));
        assert!(rows.iter().any(|row| row.contains(&last)), "{rows:?}");
        // Each window tries every capacity twice; the walk tries at most the
        // pane's lines and a few more windows.
        let per_window = 2 * (usize::from(height) + 1);
        let layouts = LAYOUTS.with(std::cell::Cell::get);
        assert!(
            layouts <= per_window * (usize::from(height) + 4),
            "{layouts} layouts"
        );
        assert_eq!(view.first(), walked_first(work, 100, height, &last));
    }

    #[test]
    fn the_tree_has_the_shape_of_the_spec() {
        let rows = draw(&mock_work(), 100, 40);
        let text = text_of(&rows);
        // The spine, with the marker of what happens next.
        let spine = format!(
            " {} {} TSK29",
            Icon::Next.glyph(IconSet::Nerd),
            phase_glyph("approved")
        );
        assert!(text.contains(&spine), "{text}");
        // The branch headers, with the count of the group they count.
        assert!(text.contains("AWAITING APPROVAL  3"), "{text}");
        assert!(text.contains("WAITING  1"), "{text}");
        assert!(text.contains("BLOCKED  2"), "{text}");
        assert!(text.contains("RUNNING  6"), "{text}");
        assert!(text.contains("REVIEW  4"), "{text}");
        assert!(text.contains("ESCALATED  3"), "{text}");
        // The waiting tasks are forked under the dependency they wait on,
        // and a task held by an overlay or a claim is in the blocked branch.
        assert!(text.contains("waiting on TSK04"), "{text}");
        assert!(!text.contains("blocked-by"), "{text}");
        assert!(!text.contains("overlay"), "{text}");
        assert!(
            text.contains(&format!(
                "{blocked} blocked",
                blocked = Icon::Blocked.glyph(IconSet::Nerd)
            )),
            "{text}"
        );
        assert!(text.contains("claim held elsewhere"), "{text}");
        // A row names what it waits on, the fork parent included.
        assert!(text.contains("waits on TSK04, TSK05"), "{text}");
    }

    #[test]
    fn the_tree_has_one_trunk_column() {
        // The sketch of the spec: the trunk holds the spine and the
        // branches, and the branches hang off it.
        let rows = inner(&draw(&mock_work(), 100, 40));
        // The spine hangs on the trunk.
        let spine = format!(
            " {} {} TSK29",
            Icon::Next.glyph(IconSet::Nerd),
            phase_glyph("approved")
        );
        assert!(rows.iter().any(|row| row.starts_with(&spine)), "{rows:?}");
        // The fork sits on the trunk.
        assert!(rows.iter().any(|row| row.starts_with(" ╵")), "{rows:?}");
        // The branch headers hang on the trunk.
        assert!(
            rows.iter().any(|row| {
                row.starts_with(&format!(
                    " ├─ {} AWAITING APPROVAL  3",
                    phase_glyph("groomed")
                ))
            }),
            "{rows:?}"
        );
        // The rows of a branch hang under its header.
        assert!(
            rows.iter().any(|row| {
                row.starts_with(&format!(" │   ├─ {} TSK04", phase_glyph("groomed")))
            }),
            "{rows:?}"
        );
        // The waiting group is forked under the dependency it waits on.
        assert!(
            rows.iter()
                .any(|row| row.starts_with(" │   └─ waiting on TSK04")),
            "{rows:?}"
        );
        assert!(
            rows.iter().any(|row| {
                row.starts_with(&format!(" │       └─ {} TSK07", phase_glyph("approved")))
            }),
            "{rows:?}"
        );
        // A task held by an overlay or a claim has no fork parent: its row
        // hangs under the blocked branch itself, and the last of them closes
        // the branch.
        assert!(
            rows.iter().any(|row| {
                row.starts_with(&format!(" │   ├─ {} TSK08", phase_glyph("approved")))
            }),
            "{rows:?}"
        );
        assert!(
            rows.iter().any(|row| {
                row.starts_with(&format!(" │   └─ {} TSK09", phase_glyph("approved")))
            }),
            "{rows:?}"
        );
    }

    #[test]
    fn a_hold_without_a_blocker_hangs_on_the_branch_with_its_icon() {
        // The overlay and the claim fixtures have no fork parent, so they
        // are not under a header: no bar may head nothing.
        let rows = inner(&draw(&mock_work(), 100, 40));
        let blocked = Icon::Blocked.glyph(IconSet::Nerd);
        for (id, reason, connector) in [
            ("TSK08", "blocked", " │   ├─ "),
            ("TSK09", "claim held elsewhere", " │   └─ "),
        ] {
            let row = rows
                .iter()
                .find(|row| row.contains(id))
                .unwrap_or_else(|| panic!("{id} is drawn: {rows:?}"));
            assert!(row.starts_with(connector), "{row}");
            assert!(row.contains(&format!("{blocked} {reason}")), "{row}");
        }
        assert!(
            rows.iter().all(|row| !row.starts_with(" │   │")),
            "a bar heads nothing: {rows:?}"
        );
    }

    #[test]
    fn a_wrapped_row_keeps_the_bars_of_its_branch() {
        // A row under a `├─` is followed by a sibling, so its wrapped lines
        // carry the bar of the branch, and the blank of the marks and id.
        let entry = Entry {
            id: "TSK07".to_string(),
            title: "one two three four five six seven eight".to_string(),
            status: Status::Approved,
            waits_on: Vec::new(),
            hold: None,
            review: None,
        };
        let lines = row(
            " │   ├─ ● ",
            &entry,
            phase_style(&theme(), entry.status),
            24,
            &theme(),
            IconSet::Nerd,
            false,
        );
        let text: Vec<String> = lines.iter().map(text_of_line).collect();
        assert!(text.len() > 2, "the row wraps: {text:?}");
        for line in &text[1..] {
            assert!(line.starts_with(" │   │  "), "{text:?}");
        }
        // The last sibling has no bar under it: its wrapped lines are blank.
        let lines = row(
            " │   └─ ● ",
            &entry,
            phase_style(&theme(), entry.status),
            24,
            &theme(),
            IconSet::Nerd,
            false,
        );
        let text: Vec<String> = lines.iter().map(text_of_line).collect();
        for line in &text[1..] {
            assert!(line.starts_with(" │       "), "{text:?}");
        }
    }

    #[test]
    fn a_wrapped_row_under_the_spine_keeps_the_trunk() {
        // The spine's rows hang on the trunk: the lines under one keep it.
        let entry = Entry {
            id: "TSK04".to_string(),
            title: "one two three four five six seven eight".to_string(),
            status: Status::Groomed,
            waits_on: Vec::new(),
            hold: None,
            review: None,
        };
        let lines = row(
            " ├─ ◔ ",
            &entry,
            phase_style(&theme(), entry.status),
            24,
            &theme(),
            IconSet::Nerd,
            false,
        );
        let text: Vec<String> = lines.iter().map(text_of_line).collect();
        assert!(text.len() > 2, "the row wraps: {text:?}");
        for line in &text[1..] {
            assert!(line.starts_with(" │  "), "{text:?}");
        }
        // The first row of the spine carries the marker of what happens next
        // on the trunk: a bar follows it, so its wrapped lines keep the trunk.
        let next = format!(" {} ", Icon::Next.glyph(IconSet::Nerd));
        let lines = row(
            &next,
            &entry,
            phase_style(&theme(), entry.status),
            24,
            &theme(),
            IconSet::Nerd,
            false,
        );
        let text: Vec<String> = lines.iter().map(text_of_line).collect();
        assert!(text.len() > 2, "the row wraps: {text:?}");
        for line in &text[1..] {
            assert!(line.starts_with(" │ "), "{text:?}");
        }
    }

    #[test]
    fn the_trunk_is_one_column_on_every_row_at_40_and_100() {
        // The spine's marker, its bar, the fork and the branch headers hang on
        // one trunk: each starts in the trunk's column, at every width. A task
        // under a branch hangs on that branch, not on the trunk, so it is not
        // checked here.
        let next = Icon::Next.glyph(IconSet::Nerd);
        let labels = [
            "AWAITING APPROVAL",
            "WAITING",
            "BLOCKED",
            "RUNNING",
            "REVIEW",
            "ESCALATED",
        ];
        for width in [40, 100] {
            let rows = inner(&draw(&mock_work(), width, 40));
            let mut on_trunk = 0;
            for row in &rows {
                // Column 0 is the selection bar's: the first mark after it is the row's.
                let Some((at, glyph)) = row.chars().enumerate().skip(1).find(|(_, c)| *c != ' ')
                else {
                    continue;
                };
                let header = labels.iter().any(|label| row.contains(label));
                let trunk = row.trim() == "│"
                    || row.trim() == "╵"
                    || next.starts_with(glyph)
                    || (header && ['├', '└'].contains(&glyph));
                if trunk {
                    assert_eq!(at, 1, "width {width}: the trunk is in column {at}: {row:?}");
                    on_trunk += 1;
                }
            }
            assert!(
                on_trunk >= 3,
                "width {width}: the trunk shows {on_trunk} rows"
            );
            assert!(
                rows.iter().any(|row| row.starts_with(" ╵")),
                "width {width}: no fork: {rows:?}"
            );
        }
    }

    #[test]
    fn an_empty_spine_draws_one_bar() {
        // Nothing is claimable: the tree shows the branches, and one bar.
        let theme = theme();
        let tree = Tree {
            spine: Vec::new(),
            branches: vec![BranchView {
                branch: Branch::Running,
                count: 1,
                groups: vec![Group {
                    blocker: None,
                    rows: vec![Entry {
                        id: "TSK10".to_string(),
                        title: "a task".to_string(),
                        status: Status::Executing,
                        waits_on: Vec::new(),
                        hold: None,
                        review: None,
                    }],
                }],
            }],
            finished: 0,
        };
        let rows: Vec<String> = lines(&tree, 60, 20, &theme, IconSet::Nerd, None)
            .iter()
            .map(text_of_line)
            .collect();
        let bars = rows.iter().filter(|row| row.trim() == "│").count();
        assert_eq!(bars, 1, "{rows:?}");
    }

    #[test]
    fn the_next_task_is_never_unnamed() {
        // The pane is too short for the tree: the task that happens next is
        // shown, or the trunk is named in the announcement.
        let work = mock_work();
        for width in [40u16, 60, 100] {
            for height in [4u16, 6, 8, 12, 24, 40] {
                let text = text_of(&draw(&work, width, height));
                assert!(
                    text.contains("TSK29") || text.contains("EXECUTION ("),
                    "{width}x{height}: {text}"
                );
            }
        }
    }

    #[test]
    fn the_next_marker_is_the_icon_of_the_set() {
        // The marker of the task that happens next is the icon table's `next`
        // in the set in force: the nerd set draws its own glyph.
        let work = mock_work();
        let text = text_of(&draw(&work, 100, 40));
        assert!(text.contains(Icon::Next.glyph(IconSet::Nerd)), "{text}");
        assert!(!text.contains(Icon::Next.glyph(IconSet::Unicode)), "{text}");
    }

    #[test]
    fn the_summary_sits_in_the_tree_column() {
        // The summary is in the tree's column, like everything else.
        let dropped = vec![
            Dropped {
                name: "RUNNING",
                count: 6,
            },
            Dropped {
                name: "REVIEW",
                count: 3,
            },
        ];
        for row in summary(&dropped, 60, &theme()) {
            let text = text_of_line(&row);
            assert!(text.starts_with(' '), "{text:?}");
        }
        // And on the screen, nothing is said in the margin.
        for row in inner(&draw(&mock_work(), 100, 10)) {
            assert!(!row.starts_with("not shown"), "{row:?}");
        }
    }

    #[test]
    fn a_wide_title_keeps_its_branches() {
        // A title is measured in columns, as it is drawn: a CJK title takes two
        // columns a character. Its row keeps its note, and no branch is dropped.
        let mut work = mock_work();
        for task in work.tasks.iter_mut().filter(|task| task.id == "TSK07") {
            task.title = "数据库迁移任务说明".to_string();
        }
        let rows = inner(&draw(&work, 60, 46));
        let text = text_of(&rows);
        assert!(!text.contains("not shown"), "{text}");
        assert!(text.contains("FINISHED"), "{text}");
        assert!(text.contains("waits on TSK04, TSK05"), "{text}");
        assert!(rows.iter().all(|row| text_width(row) <= 60), "{rows:?}");
    }

    #[test]
    fn no_line_is_longer_than_the_width() {
        // The check is on the lines the tree builds: a line that is too wide
        // would be wrapped by ratatui, and the tree would ask for more rows
        // than the pane has.
        let work = mock_work();
        let tree = tree(&work, now());
        for width in [40usize, 60, 100] {
            for height in [8usize, 12, 24, 40] {
                let rows = lines(&tree, width, height, &theme(), IconSet::Nerd, None);
                assert!(
                    too_wide(&rows, width).is_empty(),
                    "{width}x{height}: {:?}",
                    too_wide(&rows, width)
                );
                assert!(
                    rows.len() <= height,
                    "{width}x{height}: {} rows",
                    rows.len()
                );
            }
        }
    }

    #[test]
    fn the_tree_fits_at_any_size() {
        // Every size: no line is wider than the pane, and the tree asks for
        // no more rows than the pane has.
        let work = mock_work();
        let tree = tree(&work, now());
        for width in 20..=120 {
            for height in 4..=40 {
                let rows = lines(&tree, width, height, &theme(), IconSet::Nerd, None);
                assert!(
                    too_wide(&rows, width).is_empty(),
                    "{width}x{height}: {:?}",
                    too_wide(&rows, width)
                );
                assert!(
                    rows.len() <= height,
                    "{width}x{height}: {} rows",
                    rows.len()
                );
            }
        }
    }

    #[test]
    fn the_width_check_can_fail() {
        // A check that cannot fail is worse than no check: the check is run
        // against a line that is too wide, and it must catch it.
        let wide = vec![Line::from(Span::raw("x".repeat(41)))];
        assert_eq!(too_wide(&wide, 40).len(), 1);
        let exact = vec![Line::from(Span::raw("x".repeat(40)))];
        assert!(too_wide(&exact, 40).is_empty());
    }

    #[test]
    fn the_rows_drawn_are_the_rows_asked_for() {
        // What the tree asks for is what is drawn: nothing is wrapped, and
        // nothing is cut.
        let work = mock_work();
        let tree = tree(&work, now());
        for width in [40u16, 60, 100] {
            for height in [8u16, 12, 24, 40] {
                let asked: Vec<String> = lines(
                    &tree,
                    usize::from(width) - BORDER,
                    usize::from(height) - BORDER,
                    &theme(),
                    IconSet::Nerd,
                    None,
                )
                .iter()
                .map(text_of_line)
                .collect();
                let drawn = inner(&draw(&work, width, height));
                assert_eq!(asked, drawn[..asked.len()], "{width}x{height}");
                assert!(
                    drawn[asked.len()..].iter().all(|row| row.trim().is_empty()),
                    "{width}x{height}"
                );
            }
        }
    }

    #[test]
    fn no_title_is_cut_at_any_width() {
        let work = mock_work();
        let tree = tree(&work, now());
        // Below twenty columns a branch's deepest rows are wider than the
        // pane, and the tree does not draw the branch at all: that is what
        // `row` is spared, and `a_title_keeps_every_letter_at_any_row_width`
        // checks the row on its own.
        for width in (19u16..=22).chain([40, 60, 100]) {
            // A title that does not fit wraps under its own column: no
            // letter of it is lost. The pane is tall enough for the whole
            // tree, so every title is on the screen: at the narrowest of
            // these widths a title wraps to a letter a line. The bars of the
            // tree run beside the wrapped lines, so they are not counted.
            let text: String = inner(&draw(&work, width, 2000))
                .iter()
                .flat_map(|row| row.chars())
                .filter(|ch| !ch.is_whitespace() && *ch != '│')
                .collect();
            for entry in &tree.spine {
                let title: String = entry
                    .title
                    .chars()
                    .filter(|ch| !ch.is_whitespace() && *ch != '│')
                    .collect();
                assert!(text.contains(&title), "{width}: {}", entry.title);
            }
            for view in &tree.branches {
                for group in &view.groups {
                    for entry in &group.rows {
                        let title: String = entry
                            .title
                            .chars()
                            .filter(|ch| !ch.is_whitespace() && *ch != '│')
                            .collect();
                        assert!(text.contains(&title), "{width}: {}", entry.title);
                    }
                }
            }
        }
    }

    #[test]
    fn a_long_word_is_broken_on_a_grapheme_boundary() {
        // A one-word title of joined graphemes: a scalar break would keep the
        // `e` and leave its combining mark to head the next row. The break is
        // the shared helper's, on the boundaries a terminal draws with.
        let word = "e\u{301}".repeat(10);
        for width in 1..=10 {
            let rows = wrap(&word, width);
            assert_eq!(rows.concat(), word, "{width}: a letter was lost");
            for row in &rows {
                assert!(
                    is_grapheme_prefix(row, &word),
                    "{width}: {row:?} cuts a grapheme"
                );
                assert!(
                    !row.starts_with('\u{301}'),
                    "{width}: {row:?} starts with a combining mark"
                );
            }
        }
        assert_eq!(
            wrap(&word, 4),
            vec![
                "e\u{301}".repeat(4),
                "e\u{301}".repeat(4),
                "e\u{301}".repeat(2),
            ]
        );
    }

    #[test]
    fn a_control_character_does_not_shorten_a_cut() {
        // A dependency id is not cleaned on load, so a control character can
        // reach the wrap. The cut must still take exactly the bytes it draws.
        let word = format!("\u{7}{}", "é".repeat(100));
        let rows = wrap(&word, 60);
        assert_eq!(rows.concat(), "é".repeat(100));
        for row in &rows {
            assert!(text_width(row) <= 60, "{row:?} is wider than the row");
        }
    }

    /// Whether `head` is a run of whole graphemes of `text`.
    fn is_grapheme_prefix(head: &str, text: &str) -> bool {
        let mut built = String::new();
        for grapheme in Span::raw(text.to_string()).styled_graphemes(Style::default()) {
            built.push_str(grapheme.symbol);
            if built == head {
                return true;
            }
            if built.len() >= head.len() {
                break;
            }
        }
        built == head
    }

    #[test]
    fn a_count_is_never_shown_without_the_group_it_counts() {
        for width in [40u16, 60, 100] {
            for height in [8u16, 12, 24, 40] {
                let text = text_of(&draw(&mock_work(), width, height));
                for (branch, count) in [
                    (Branch::AwaitingApproval, 3),
                    (Branch::Waiting, 1),
                    (Branch::Blocked, 2),
                    (Branch::Running, 6),
                    (Branch::Review, 4),
                    (Branch::Escalated, 3),
                ] {
                    // The count of a branch is always on a row that names the
                    // branch: either its header, or the line that says the
                    // branch is not shown.
                    let found = text.lines().any(|line| {
                        line.contains(branch.label()) && line.contains(&count.to_string())
                    });
                    assert!(found, "{width}x{height}: {branch:?} has no count");
                }
            }
        }
    }

    #[test]
    fn a_title_keeps_every_letter_at_any_row_width() {
        // An id that leaves no room beside it puts the title under the id,
        // and the first piece of the title is drawn there too.
        let entry = Entry {
            id: "TSK04".to_string(),
            title: "The Needs you row says the review state".to_string(),
            status: Status::Approved,
            waits_on: Vec::new(),
            hold: None,
            review: None,
        };
        for width in 1..=40 {
            let text: String = row(
                " │ ├─ ",
                &entry,
                phase_style(&theme(), entry.status),
                width,
                &theme(),
                IconSet::Nerd,
                false,
            )
            .iter()
            .map(text_of_line)
            .collect::<String>()
            .chars()
            .filter(|ch| !ch.is_whitespace() && *ch != '│')
            .collect();
            let title: String = entry
                .title
                .chars()
                .filter(|ch| !ch.is_whitespace() && *ch != '│')
                .collect();
            assert!(text.contains(&title), "{width}: {text}");
        }
    }

    #[test]
    fn a_branch_that_is_not_shown_is_announced() {
        // The pane is too short for the whole tree: the branches that are not
        // shown are named, with the count of the tasks they hold.
        let text = text_of(&draw(&mock_work(), 100, 16));
        assert!(text.contains("not shown"), "{text}");
        assert!(text.contains("REVIEW (4 hidden)"), "{text}");
    }

    #[test]
    fn a_hidden_task_is_announced() {
        // The pane is too short for the whole tree: what is not shown is
        // said out loud.
        let text = text_of(&draw(&mock_work(), 100, 14));
        assert!(
            text.contains("more task") || text.contains("not shown"),
            "{text}"
        );
    }

    #[test]
    fn the_empty_state_is_not_a_blank_screen() {
        let rows = draw(&Work::load(Path::new("/nowhere/coding-crew/work")), 60, 12);
        let text = text_of(&rows);
        assert!(text.contains("no coding-crew folder found"), "{text}");
        assert!(
            text.contains("looked in /nowhere/coding-crew/work"),
            "{text}"
        );
        assert!(!text.contains("no work folder"), "{text}");
    }

    #[test]
    fn a_project_without_work_says_so_and_names_the_path() {
        let work = Work::load_missing(
            Path::new("/nowhere/project/coding-crew/work"),
            Missing::NoWork,
        );
        let text = text_of(&draw(&work, 100, 10));
        assert!(text.contains("this project has no work folder"), "{text}");
        assert!(
            text.contains("looked in /nowhere/project/coding-crew/work"),
            "{text}"
        );
        assert!(!text.contains("no coding-crew folder found"), "{text}");
    }

    /// Draw the tab and return every cell, with its colour.
    fn draw_cells(work: &Work, width: u16, height: u16) -> Vec<Vec<(char, ratatui::style::Color)>> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        let mut view = View::default();
        terminal
            .draw(|frame| {
                render_view(
                    frame,
                    frame.area(),
                    work,
                    &theme(),
                    IconSet::Nerd,
                    None,
                    &mut view,
                    now(),
                );
            })
            .expect("drawing the path");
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

    /// The colour of a cell of `needle`, `offset` cells into it.
    fn colour_at(
        cells: &[Vec<(char, ratatui::style::Color)>],
        needle: &str,
        offset: usize,
    ) -> Option<ratatui::style::Color> {
        for row in cells {
            let text: String = row.iter().map(|(symbol, _)| *symbol).collect();
            let Some(byte) = text.find(needle) else {
                continue;
            };
            // The index of a string is a byte index; a cell is a character.
            let start = text[..byte].chars().count();
            return row.get(start + offset).map(|(_, colour)| *colour);
        }
        None
    }

    #[test]
    fn the_status_is_the_colour_of_the_row() {
        // The branch says who the next action belongs to; the status is the
        // colour of the row, from the theme's phase mapping.
        let theme = theme();
        for status in [
            Status::Approved,
            Status::Groomed,
            Status::CodeReview,
            Status::NeedsHuman,
            Status::Executing,
            Status::Remediating,
        ] {
            let entry = Entry {
                id: "TSK01".to_string(),
                title: "a task".to_string(),
                status,
                waits_on: Vec::new(),
                hold: None,
                review: None,
            };
            let lines = row(
                " ● ",
                &entry,
                phase_style(&theme, entry.status),
                100,
                &theme,
                IconSet::Nerd,
                false,
            );
            let style = phase_style(&theme, status);
            // The id and the title of the row carry the colour of the
            // phase; the tree around them is dim.
            assert_eq!(lines[0].spans[3].style, style, "{status:?}");
            assert_eq!(lines[0].spans[5].style, style, "{status:?}");
            assert_eq!(lines[0].spans[1].style, theme.text.dim, "{status:?}");
        }
    }

    #[test]
    fn a_selected_row_takes_the_selection_slot_and_the_others_keep_their_phase() {
        let theme = theme();
        let selection = theme.text.selected_bg;
        let style = phase_style(&theme, Status::Approved);
        let entry = Entry {
            id: "TSK01".to_string(),
            title: "a task".to_string(),
            status: Status::Approved,
            waits_on: Vec::new(),
            hold: None,
            review: None,
        };
        // A row that is not the cursor's keeps the slot of its phase.
        let plain = row(
            " ● ",
            &entry,
            phase_style(&theme, entry.status),
            60,
            &theme,
            IconSet::Nerd,
            false,
        );
        assert_eq!(plain[0].spans[3].style, style, "the id");
        assert_eq!(plain[0].spans[5].style, style, "the title");
        // The cursor's row takes the selection's pair on every cell, and the
        // bar runs to the edge of the pane.
        let selected = row(
            " ● ",
            &entry,
            phase_style(&theme, entry.status),
            60,
            &theme,
            IconSet::Nerd,
            true,
        );
        assert_eq!(selected.len(), 1, "a short row is one line");
        assert_eq!(selected[0].width(), 60, "the selection bar stops short");
        assert_eq!(
            selected[0].spans[0].style, theme.chrome.border_focus,
            "the bar"
        );
        for span in &selected[0].spans[1..] {
            assert_eq!(
                span.style.bg, selection.bg,
                "{:?} is not the selection",
                span
            );
        }
        // A wrapped row is painted whole: every line of it, note included.
        let mut wrapped = entry.clone();
        wrapped.title = "a title that does not fit the pane at all, not at any width".to_string();
        wrapped.waits_on = vec!["TSK02".to_string()];
        let selected = row(
            " ● ",
            &wrapped,
            phase_style(&theme, wrapped.status),
            30,
            &theme,
            IconSet::Nerd,
            true,
        );
        assert!(selected.len() > 1, "the fixture wraps: {selected:?}");
        for line in &selected {
            assert_eq!(line.width(), 30, "a line of the bar stops short");
            assert_eq!(line.spans[0].style, theme.chrome.border_focus, "the bar");
            for span in &line.spans[1..] {
                assert_eq!(
                    span.style.bg, selection.bg,
                    "{:?} is not the selection",
                    span
                );
            }
        }
    }

    #[test]
    fn the_branches_are_painted_with_the_phase_they_name() {
        let theme = theme();
        for (branch, phase, count) in [
            (Branch::AwaitingApproval, Status::Groomed, 2),
            (Branch::Waiting, Status::Approved, 1),
            (Branch::Blocked, Status::Approved, 3),
            (Branch::Running, Status::Executing, 6),
            (Branch::Review, Status::CodeReview, 3),
            (Branch::Escalated, Status::NeedsHuman, 3),
        ] {
            let view = BranchView {
                branch,
                count,
                groups: Vec::new(),
            };
            let header = branch_header(&view, false, 100, IconSet::Nerd, &theme).expect("a header");
            // The name of the branch takes the slot of the phase it names,
            // and the count beside it is a count.
            assert_eq!(
                header.spans[2].style,
                phase_style(&theme, phase),
                "{branch:?}"
            );
            assert_eq!(header.spans[4].style, theme.text.strong, "{branch:?}");
        }
    }

    #[test]
    fn a_branch_header_leads_with_its_phase_icon() {
        let theme = theme();
        let view = BranchView {
            branch: Branch::Running,
            count: 6,
            groups: Vec::new(),
        };
        let header = branch_header(&view, false, 100, IconSet::Nerd, &theme).expect("a header");
        assert_eq!(
            text_of_line(&header),
            format!(" ├─ {} RUNNING  6", phase_glyph("executing"))
        );
    }

    #[test]
    fn a_branch_header_gives_its_icon_up_before_its_name_is_cut() {
        // The name and the count take fourteen columns; the icon adds two.
        let theme = theme();
        let view = BranchView {
            branch: Branch::Running,
            count: 6,
            groups: Vec::new(),
        };
        let narrow = branch_header(&view, false, 14, IconSet::Nerd, &theme).expect("a header");
        assert_eq!(text_of_line(&narrow), " ├─ RUNNING  6");
        let wide = branch_header(&view, false, 16, IconSet::Nerd, &theme).expect("a header");
        assert!(text_of_line(&wide).contains(phase_glyph("executing")));
    }

    #[test]
    fn a_row_leads_its_id_with_the_icon_of_its_phase() {
        let theme = theme();
        let entry = Entry {
            id: "TSK01".to_string(),
            title: "a task".to_string(),
            status: Status::Approved,
            waits_on: Vec::new(),
            hold: None,
            review: None,
        };
        // The blank column of the prefix is the bar's; the connector, the
        // icon, then the id.
        let lines = row(
            " ├─ ",
            &entry,
            phase_style(&theme, entry.status),
            60,
            &theme,
            IconSet::Nerd,
            false,
        );
        assert_eq!(
            text_of_line(&lines[0]),
            format!(" ├─ {} TSK01   a task", phase_glyph("approved"))
        );
    }

    #[test]
    fn a_row_gives_its_icon_up_before_its_id() {
        // The prefix and the id take eight columns; the icon would take two
        // more, so at nine it is the icon that is left out.
        let theme = theme();
        let entry = Entry {
            id: "TSK01".to_string(),
            title: "a task".to_string(),
            status: Status::Approved,
            waits_on: Vec::new(),
            hold: None,
            review: None,
        };
        let lines = row(
            " ● ",
            &entry,
            phase_style(&theme, entry.status),
            9,
            &theme,
            IconSet::Nerd,
            false,
        );
        let text = text_of_line(&lines[0]);
        assert!(text.contains("TSK01"), "{text:?}");
        assert!(!text.contains(phase_glyph("approved")), "{text:?}");
    }

    #[test]
    fn a_selected_row_is_barred_and_painted_whole_at_every_width() {
        let theme = theme();
        let entry = Entry {
            id: "TSK01".to_string(),
            title: "a task that wraps when the pane is narrow".to_string(),
            status: Status::Approved,
            waits_on: vec!["TSK02".to_string()],
            hold: None,
            review: None,
        };
        for width in 20..=60 {
            for line in row(
                " ● ",
                &entry,
                phase_style(&theme, entry.status),
                width,
                &theme,
                IconSet::Nerd,
                true,
            ) {
                assert_eq!(line.width(), width, "{width}");
                assert_eq!(line.spans[0].content, "▌", "{width}");
                assert_eq!(line.spans[0].style, theme.chrome.border_focus, "{width}");
            }
        }
    }

    #[test]
    fn the_count_of_a_branch_is_a_count() {
        // The count beside a branch is `text.strong`, as every other count
        // on the screen is.
        let theme = theme();
        let cells = draw_cells(&mock_work(), 100, 40);
        let count = colour_at(&cells, "BLOCKED  2", "BLOCKED  ".chars().count());
        assert_eq!(count, theme.text.strong.fg);
    }

    /// The glyph of a phase, in the nerd set.
    fn phase_glyph(status: &str) -> &'static str {
        Icon::for_status(status)
            .expect("a phase")
            .glyph(IconSet::Nerd)
    }

    /// Every entry of the tree, the spine and the branches.
    fn entries(tree: &Tree) -> Vec<Entry> {
        let mut all = tree.spine.clone();
        all.extend(
            tree.branches
                .iter()
                .flat_map(|view| view.groups.iter())
                .flat_map(|group| group.rows.iter().cloned()),
        );
        all
    }

    /// The entry of the tree with the id.
    fn entry_of(tree: &Tree, id: &str) -> Entry {
        entries(tree)
            .into_iter()
            .find(|entry| entry.id == id)
            .unwrap_or_else(|| panic!("no entry for {id}"))
    }

    #[test]
    fn the_tree_carries_the_review_state_from_the_record() {
        let tree = tree(&mock_work(), now());
        assert!(
            entry_of(&tree, "TSK29").review.is_none(),
            "an approved task with no review has no state"
        );
        assert!(
            entry_of(&tree, "TSK04").review.is_none(),
            "a groomed task has no state"
        );
        assert_eq!(
            review_state::text(entry_of(&tree, "TSK21").review.as_deref().expect("a state")),
            "6 open findings (3 high, 2 medium, 1 low) · 6/5 rounds"
        );
    }

    #[test]
    fn a_path_row_says_the_review_state_after_the_title() {
        let rows = inner(&draw(&mock_work(), 100, 40));
        // A row with the room for the whole state says it whole, severities
        // and all.
        // TSK13's state is longer than a hundred columns leave room for, so
        // its whole state is drawn at a hundred and twenty.
        let wide = inner(&draw(&mock_work(), 120, 40));
        let row = wide
            .iter()
            .find(|row| row.contains("TSK13"))
            .unwrap_or_else(|| panic!("no row for TSK13: {wide:?}"));
        assert!(
            row.trim_end()
                .ends_with("2 open findings (1 medium, 1 low) · 1/5 rounds"),
            "TSK13 loses its state: {row}"
        );
        // A long title leaves less room: the state is cut and says so, and
        // the cut keeps the most urgent severity rather than the rounds.
        let row = rows
            .iter()
            .find(|row| row.contains("TSK19"))
            .unwrap_or_else(|| panic!("no row for TSK19: {rows:?}"));
        assert!(row.contains("2 open findings (1 high…"), "{row}");
        assert!(!row.contains("rounds"), "{row}");
    }

    #[test]
    fn a_path_row_without_a_state_is_the_row_it_was() {
        // The pin the unit must not move: a row with no state is the row it
        // was, the note and all.
        let work = mock_work();
        let tree = tree(&work, now());
        let rows = inner(&draw(&work, 100, 40));
        for id in ["TSK04", "TSK07", "TSK29"] {
            let entry = entry_of(&tree, id);
            let row = rows
                .iter()
                .find(|row| row.contains(id))
                .unwrap_or_else(|| panic!("no row for {id}: {rows:?}"));
            let mark = phase_glyph(entry.status.as_str());
            let mut expected = format!("{mark} {id}   {}", entry.title);
            if !entry.waits_on.is_empty() {
                let blocked = Icon::Blocked.glyph(IconSet::Nerd);
                let waits = entry.waits_on.join(", ");
                expected.push_str(&format!("  {blocked} waits on {waits}"));
            }
            assert!(
                row.ends_with(&expected),
                "{id}: {row} does not end in {expected:?}"
            );
            for word in ["rounds", "finding", "open"] {
                assert!(!row.contains(word), "{id} carries {word}: {row}");
            }
        }
    }

    #[test]
    fn the_state_does_not_change_the_row_height() {
        // The suffix trails the last line the row already draws: a row that
        // carries one asks the tree for the same number of lines.
        let tree = tree(&mock_work(), now());
        for width in [40usize, 60, 100] {
            for entry in entries(&tree) {
                let with = row(
                    " ● ",
                    &entry,
                    phase_style(&theme(), entry.status),
                    width,
                    &theme(),
                    IconSet::Nerd,
                    false,
                );
                let mut plain = entry.clone();
                plain.review = None;
                let without = row(
                    " ● ",
                    &plain,
                    phase_style(&theme(), plain.status),
                    width,
                    &theme(),
                    IconSet::Nerd,
                    false,
                );
                assert_eq!(
                    with.len(),
                    without.len(),
                    "{width}: {} grew a line for its state",
                    entry.id
                );
            }
        }
    }

    #[test]
    fn a_cut_path_state_keeps_every_count_whole() {
        // The row's last line leaves less room than the whole state wants:
        // the state gives up whole parts, and the cut is marked.
        let tree = tree(&mock_work(), now());
        let entry = entry_of(&tree, "TSK21");
        let whole = review_state::text(entry.review.as_deref().expect("a state"));
        let rows = inner(&draw(&mock_work(), 100, 40));
        let row = rows
            .iter()
            .find(|row| row.contains("TSK21"))
            .unwrap_or_else(|| panic!("no row for TSK21: {rows:?}"));
        let at = row.find(&entry.title).expect("the title") + entry.title.len();
        // The state leads with the findings icon, which is not part of its text.
        let icon = format!("{} ", Icon::Finding.glyph(IconSet::Nerd));
        let shown = row[at..].trim();
        let shown = shown.strip_prefix(&icon).unwrap_or(shown);
        assert!(shown.ends_with('…'), "{row}");
        let head = shown.strip_suffix('…').expect("a cut");
        assert!(
            whole.starts_with(head),
            "{shown:?} is not a prefix of {whole:?}"
        );
        let last = head.trim_end().chars().next_back().expect("a head");
        assert!(
            !last.is_ascii_digit() && last != '/',
            "a count is cut: {shown:?}"
        );
    }

    #[test]
    fn a_narrow_path_row_gives_the_state_up() {
        // A title that fills every line leaves the state no room: it is not
        // shown, and the row is the row it was.
        let work = mock_work();
        let tree = tree(&work, now());
        let mut entry = entry_of(&tree, "TSK19");
        entry.review = review_state::state(work.task("TSK21").expect("the task"));
        for width in [40usize, 60, 100] {
            // A one-word title, cut into lines that fill the pane: the last
            // line leaves no column for a state.
            let available = width - (" ● ".chars().count() + 2 + 5 + GAP);
            entry.title = "x".repeat(available * 2);
            let lines = row(
                " ● ",
                &entry,
                phase_style(&theme(), entry.status),
                width,
                &theme(),
                IconSet::Nerd,
                false,
            );
            for line in &lines {
                assert!(line.width() <= width, "{width}: {line:?}");
                assert!(
                    !text_of_line(line).contains("rounds"),
                    "{width}: the state took the title's room: {line:?}"
                );
            }
        }
    }

    #[test]
    fn the_state_counts_are_strong_and_its_words_dim() {
        let theme = theme();
        let strong = theme.text.strong.fg.expect("the strong colour");
        let dim = theme.text.dim.fg.expect("the dim colour");
        // A hundred and four columns leave the state its rounds: the finding
        // icon takes the two columns the rounds gave up.
        let cells = draw_cells(&mock_work(), 104, 40);
        // The count, then the word after it, on the same state.
        assert_eq!(colour_at(&cells, "1/5 rounds", 0), Some(strong), "a count");
        assert_eq!(colour_at(&cells, "1/5 rounds", 4), Some(dim), "a word");
    }

    #[test]
    fn the_state_trails_the_note_and_the_row_still_fits() {
        // A row that names a hold and carries a state says both, and neither
        // grows past the pane.
        let work = mock_work();
        let tree = tree(&work, now());
        let mut entry = entry_of(&tree, "TSK07");
        entry.review = review_state::state(work.task("TSK21").expect("the task"));
        for width in [40usize, 60, 100] {
            let lines = row(
                " ● ",
                &entry,
                phase_style(&theme(), entry.status),
                width,
                &theme(),
                IconSet::Nerd,
                false,
            );
            for line in &lines {
                assert!(
                    line.width() <= width,
                    "{width}: a line is {} wide: {line:?}",
                    line.width()
                );
            }
            let text = lines
                .iter()
                .map(text_of_line)
                .collect::<Vec<String>>()
                .join(" ");
            if let (Some(note), Some(state)) =
                (text.find("waits on TSK04, TSK05"), text.find("rounds"))
            {
                assert!(
                    note < state,
                    "{width}: the state is before the note: {text}"
                );
            }
        }
    }

    #[test]
    fn a_selected_row_takes_the_selection_paint_over_its_state() {
        let tree = tree(&mock_work(), now());
        let entry = entry_of(&tree, "TSK21");
        let theme = theme();
        let plain = row(
            " ● ",
            &entry,
            phase_style(&theme, entry.status),
            100,
            &theme,
            IconSet::Nerd,
            false,
        );
        assert!(
            plain
                .iter()
                .any(|line| line.spans.iter().any(|span| span.content.contains("high"))),
            "the row carries no state: {plain:?}"
        );
        let selected = row(
            " ● ",
            &entry,
            phase_style(&theme, entry.status),
            100,
            &theme,
            IconSet::Nerd,
            true,
        );
        for line in &selected {
            assert_eq!(line.width(), 100, "the selection bar stops short");
            assert_eq!(line.spans[0].style, theme.chrome.border_focus, "the bar");
            for span in &line.spans[1..] {
                assert_eq!(span.style.bg, theme.text.selected_bg.bg, "{:?}", span);
            }
        }
    }
}
