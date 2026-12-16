//! The fold of closed work, shared by the tabs that fold it.
//!
//! Closed work is folded by default. A tab keeps one [`Fold`] for the session:
//! the key that shows its closed rows and the header that opens a folded group
//! are that one state, so opening either shows the other. A group the fold can
//! fold draws its header with the fold's glyph — `▸` folded, `▾` open — and the
//! count of its rows; closed rows the fold hides with no header to count them
//! are counted by [`hidden`], the row a pane draws at its foot.
//!
//! The Backlog folds its settled rows the same way (TSK168).

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use coding_crew_theme::Theme;
use coding_crew_theme::chrome;
use coding_crew_theme::text::{cut_to, text_width};

use crate::tabs::Tab;

/// The glyph of a header whose rows are folded away.
pub const FOLDED: &str = "▸";
/// The glyph of a header whose rows are shown.
pub const OPEN: &str = "▾";

/// The marker that leads a fold header's cursor row id. A header lives apart
/// from the records' id space, so a key press follows the row's kind and not
/// the text of an id: a record whose id reads `DONE` is still its own row.
const HEADER_MARK: &str = "\u{0}";

/// The cursor row id of a fold header for `label`. The tabs that fold their
/// groups, the Backlog included, build their headers with this.
pub fn header_id(label: &str) -> String {
    format!("{HEADER_MARK}{label}")
}

/// Whether a cursor row id names a fold header rather than a record's row.
pub fn is_header(row: &str) -> bool {
    row.starts_with(HEADER_MARK)
}

/// The label a fold header's cursor row id carries, when it names one.
#[cfg(test)]
pub fn header_label(row: &str) -> Option<&str> {
    row.strip_prefix(HEADER_MARK)
}

/// A tab's fold of its closed work. It starts folded, and lives for the
/// session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fold(bool);

impl Fold {
    /// Whether the tab shows its closed work.
    pub fn is_open(self) -> bool {
        self.0
    }

    /// Show the closed work, or fold it away again.
    pub fn toggle(&mut self) {
        self.0 = !self.0;
    }
}

/// The fold of every tab's closed work: one state each, for the session. A tab
/// that folds nothing yet reads its state and shows nothing for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Folds([Fold; Tab::ALL.len()]);

impl Folds {
    /// The fold of a tab.
    pub fn of(&self, tab: Tab) -> Fold {
        self.0[tab.index()]
    }

    /// Show a tab's closed work, or fold it away again.
    pub fn toggle(&mut self, tab: Tab) {
        self.0[tab.index()].toggle();
    }
}

/// What a pane could not say, and the footer carries in its place: the rows
/// its window does not show, and the closed rows the fold hides. The pane and
/// the footer never say the same count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Unsaid {
    /// The rows the window leaves out.
    pub rows: Option<usize>,
    /// The closed rows the fold hides.
    pub closed: Option<usize>,
}

impl Unsaid {
    /// What a pane that folds nothing could not say.
    pub fn rows(rows: Option<usize>) -> Self {
        Unsaid { rows, closed: None }
    }
}

/// The header of a group the fold can fold: the fold's glyph, the label in
/// capitals and the count of its rows as a badge.
///
/// The count is never cut. When the pane is too narrow for the whole header
/// the label gives way first, then the glyph; the label alone is what is left
/// when neither fits, as on a heading the fold cannot fold.
pub fn header(
    label: &str,
    count: usize,
    open: bool,
    width: usize,
    style: Style,
    theme: &Theme,
) -> Line<'static> {
    let lead = format!("{} ", if open { OPEN } else { FOLDED });
    let digits = count.to_string();
    let separator = "  ";
    let fixed = text_width(&lead) + text_width(separator) + text_width(&digits);
    if width >= text_width(label) + fixed {
        return Line::from(vec![
            Span::styled(lead, theme.text.dim),
            Span::styled(label.to_string(), style),
            Span::raw(separator),
            chrome::badge(count, theme),
        ]);
    }
    if width > fixed {
        return Line::from(vec![
            Span::styled(lead, theme.text.dim),
            Span::styled(cut_to(label, width - fixed), style),
            Span::raw(separator),
            chrome::badge(count, theme),
        ]);
    }
    if width >= text_width(&lead) + text_width(&digits) {
        return Line::from(vec![
            Span::styled(lead, theme.text.dim),
            chrome::badge(count, theme),
        ]);
    }
    if width >= text_width(&digits) {
        return Line::from(chrome::badge(count, theme));
    }
    Line::from(Span::styled(cut_to(label, width), style))
}

/// The row that says how many closed rows the fold hides: `92 closed hidden`.
/// The count is never cut; the words give way to it.
pub fn hidden(count: usize, width: usize, theme: &Theme) -> Line<'static> {
    let digits = count.to_string();
    let words = " closed hidden";
    if text_width(&digits) + text_width(words) <= width {
        return Line::from(vec![
            Span::styled(digits, theme.text.strong),
            Span::styled(words.to_string(), theme.text.dim),
        ]);
    }
    Line::from(Span::styled(cut_to(&digits, width), theme.text.strong))
}

#[cfg(test)]
mod tests {
    use super::*;
    use coding_crew_theme::Preset;

    fn theme() -> Theme {
        Theme::preset(Preset::Dark)
    }

    fn text(line: &Line<'_>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.to_string())
            .collect()
    }

    #[test]
    fn a_fold_starts_folded_and_the_toggle_opens_and_folds_it() {
        let mut fold = Fold::default();
        assert!(!fold.is_open(), "closed work starts folded");
        fold.toggle();
        assert!(fold.is_open());
        fold.toggle();
        assert!(!fold.is_open(), "the toggle is its own undo");
    }

    #[test]
    fn every_tab_keeps_its_own_fold() {
        // One state per tab: opening the Tasks tab's fold leaves the Batches
        // tab's folded, and the Backlog's with it.
        let mut folds = Folds::default();
        assert!(!folds.of(Tab::Tasks).is_open());
        folds.toggle(Tab::Tasks);
        assert!(folds.of(Tab::Tasks).is_open());
        assert!(!folds.of(Tab::Batches).is_open());
        assert!(!folds.of(Tab::Backlog).is_open());
        folds.toggle(Tab::Batches);
        assert!(folds.of(Tab::Tasks).is_open(), "the Tasks fold moved");
        assert!(folds.of(Tab::Batches).is_open());
    }

    #[test]
    fn a_header_row_id_is_marked_apart_from_record_ids() {
        let id = header_id("DONE");
        assert!(is_header(&id));
        assert_eq!(header_label(&id), Some("DONE"));
        assert!(!is_header("DONE"));
        assert_eq!(header_label("DONE"), None);
    }

    #[test]
    fn a_folded_header_names_its_label_and_counts_its_rows() {
        let folded = header("DONE", 92, false, 40, theme().text.normal, &theme());
        assert_eq!(text(&folded), "▸ DONE  92");
        let open = header("DONE", 92, true, 40, theme().text.normal, &theme());
        assert_eq!(text(&open), "▾ DONE  92");
        // The glyph is a marker, the count is a count: one column each, on the
        // slots the theme gives a marker and a count.
        assert_eq!(folded.spans[0].style, theme().text.dim);
        assert_eq!(folded.spans[1].style, theme().text.normal);
        assert_eq!(folded.spans[3].style, theme().text.strong);
        // The glyphs take one column each, in both states.
        for glyph in [FOLDED, OPEN] {
            assert_eq!(text_width(glyph), 1, "{glyph}");
        }
    }

    #[test]
    fn a_narrow_header_gives_way_label_first_and_keeps_its_count() {
        for width in 0..=40usize {
            for open in [false, true] {
                let line = header("CANCELLED", 92, open, width, theme().text.normal, &theme());
                let text = text(&line);
                assert!(text_width(&text) <= width, "{width}: {text:?}");
                // The count is whole whenever the pane can hold it.
                if width >= 2 {
                    assert!(
                        text.ends_with("92") || !text.contains('9'),
                        "{width}: {text:?}"
                    );
                }
            }
        }
        // Too narrow for the glyph and the count: the label is what is left.
        assert_eq!(
            text(&header("DONE", 92, false, 1, theme().text.normal, &theme())),
            "…"
        );
    }

    #[test]
    fn the_hidden_row_says_how_many_closed_rows_the_fold_hides() {
        let row = hidden(92, 40, &theme());
        assert_eq!(text(&row), "92 closed hidden");
        assert_eq!(row.spans[0].style, theme().text.strong);
        assert_eq!(row.spans[1].style, theme().text.dim);
        // The words give way to the count, which is never cut.
        for width in 0..=40usize {
            let text = text(&hidden(92, width, &theme()));
            assert!(text_width(&text) <= width, "{width}: {text:?}");
        }
        assert_eq!(text(&hidden(92, 2, &theme())), "92");
    }
}
