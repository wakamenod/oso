//! The backgrounds of a review window's rows in view (ADR 0122, "The views"): added and
//! removed lines, changed lines paired across the sides (ADR 0199), the words refinement marked
//! in them, headers, cards and a pane's filler rows,
//! as cells for a frame; and the refined words of a git status's rows in view, from its highlights (ADR 0127,
//! step 1c).
//!
//! Must not depend on: `command` or `keymap`, or the renderer; this says which cells, and the
//! renderer fills them.
//!
//! - What a row is comes from the review's rows, never from its text.
//! - Only the rows in view are looked at, so a frame costs the same whatever the review's size.

use std::ops::Range;

use crate::editor::Editor;
use crate::frame::{self, CellRect};
use crate::review::{RowKind, Side};
use crate::sum_tree::Bias;
use crate::syntax::Highlight;
use crate::window::{Screen, WindowId};

/// The backgrounds a review window's rows in view take, for a frame, kept from frame to frame
/// so that a frame allocates nothing once they have grown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReviewCells {
    /// Lines only the new side has.
    pub added: Vec<CellRect>,
    /// Lines only the old side has.
    pub removed: Vec<CellRect>,
    /// Changed lines paired with a line of the other side, of either side (ADR 0199).
    pub changed: Vec<CellRect>,
    /// In a review's two panes, the current hunk's added, removed and changed lines, in
    /// stronger bands; its rows are in these and not in `added`, `removed` and `changed`, and
    /// only its words are marked (ADR 0201). Empty in the unified stream.
    pub current_added: Vec<CellRect>,
    pub current_removed: Vec<CellRect>,
    pub current_changed: Vec<CellRect>,
    pub refine_added: Vec<CellRect>,
    pub refine_removed: Vec<CellRect>,
    pub headers: Vec<CellRect>,
    pub cards: Vec<CellRect>,
    /// A pane's filler rows, which line it up with the other pane.
    pub fillers: Vec<CellRect>,
    /// Room for the byte spans of a row's refined words.
    spans: Vec<Range<usize>>,
}

impl ReviewCells {
    /// Empties every list, keeping their room.
    pub fn clear(&mut self) {
        self.added.clear();
        self.removed.clear();
        self.changed.clear();
        self.current_added.clear();
        self.current_removed.clear();
        self.current_changed.clear();
        self.refine_added.clear();
        self.refine_removed.clear();
        self.headers.clear();
        self.cards.clear();
        self.fillers.clear();
        self.spans.clear();
    }
}

/// Which background a row of `kind` takes.
fn band(kind: RowKind) -> Band {
    match kind {
        RowKind::Lines { paired: true, .. } => Band::Changed,
        RowKind::Lines {
            side: Side::Old, ..
        } => Band::Removed,
        RowKind::Lines {
            side: Side::New, ..
        } => Band::Added,
        RowKind::File | RowKind::Hunk { .. } | RowKind::Gap { .. } => Band::Header,
        RowKind::Label { .. } | RowKind::Card { .. } => Band::Card,
        RowKind::Note | RowKind::Message | RowKind::Context { .. } => Band::None,
        RowKind::Filler => Band::Filler,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Band {
    Added,
    Removed,
    Changed,
    Header,
    Card,
    Filler,
    None,
}

impl Editor {
    /// The backgrounds of the review rows the window `id` shows, as `screen` shows it
    /// ([`Editor::screen_of`]), into `out`, emptied first: none for a window that shows no
    /// review buffer. Only the rows in view are looked at.
    pub fn review_cells(&self, window: WindowId, screen: &Screen, out: &mut ReviewCells) {
        out.clear();
        let Some((shown_window, shown, regions)) = self.window_in_tree(window) else {
            return;
        };
        let Some(rows) = self.review_rows_of(shown_window.buffer()) else {
            return self.git_refined_cells(window, screen, out);
        };
        let area = regions.text;
        let display = shown.display();
        let text = shown.text();
        // In two panes, the current hunk in its own colours, and only its words (ADR 0201).
        let pane = self.review_panes_hold(shown_window.buffer());
        let current = self.review_current_in_pane(shown_window.buffer());
        let mut spans = std::mem::take(&mut out.spans);
        for (index, screen_row) in screen.rows().iter().enumerate().take(area.rows) {
            let Some(row) = rows.at(screen_row.line) else {
                continue;
            };
            let kind = band(row.kind);
            // A filler row is written empty; one that shows text, were the rows ever to miss
            // the text, keeps it in view: the shade drawn over a filler would hide it (ADR 0199).
            if kind == Band::Filler
                && text.line_start(screen_row.line) != text.line_end(screen_row.line)
            {
                continue;
            }
            let now = current
                .as_ref()
                .is_some_and(|lines| lines.contains(&screen_row.line));
            let list = match kind {
                Band::Added if now => &mut out.current_added,
                Band::Removed if now => &mut out.current_removed,
                Band::Changed if now => &mut out.current_changed,
                Band::Added => &mut out.added,
                Band::Removed => &mut out.removed,
                Band::Changed => &mut out.changed,
                Band::Header => &mut out.headers,
                Band::Card => &mut out.cards,
                Band::Filler => &mut out.fillers,
                Band::None => continue,
            };
            let at = area.row + index;
            match list.last_mut() {
                Some(last) if last.row + last.rows == at => last.rows += 1,
                _ => list.push(CellRect {
                    row: at,
                    column: area.column,
                    rows: 1,
                    columns: area.columns,
                }),
            }
            if pane && !now {
                continue;
            }
            let refined = rows.refined(screen_row.line);
            let side = match row.kind {
                RowKind::Lines { side, .. } => side,
                _ => continue,
            };
            if refined.is_empty() {
                continue;
            }
            let start = text.line_start(screen_row.line);
            let end = text.line_end(screen_row.line);
            spans.clear();
            spans.extend(refined.iter().filter_map(|bytes| {
                let from = (start + bytes.start as usize).min(end);
                let to = (start + bytes.end as usize).min(end);
                let from = text.clip_offset(from, Bias::Left);
                let to = text.clip_offset(to, Bias::Right);
                (from < to).then_some(from..to)
            }));
            let list = if side == Side::New {
                &mut out.refine_added
            } else {
                &mut out.refine_removed
            };
            for span in &spans {
                frame::match_cells_on_row(area, (screen, index), &display, span, list);
            }
        }
        spans.clear();
        out.spans = spans;
    }

    /// The words refinement marked in the rows in view of a git status the window `id` shows
    /// (ADR 0127, step 1c), from its highlights, into `out`'s refined lists: a status's lines
    /// keep their text's colours and no band, and only the words take a background.
    fn git_refined_cells(&self, window: WindowId, screen: &Screen, out: &mut ReviewCells) {
        let Some((shown_window, shown, regions)) = self.window_in_tree(window) else {
            return;
        };
        if self.git_status_of(shown_window.buffer()).is_none() {
            return;
        }
        let Some(highlights) = shown.highlights() else {
            return;
        };
        let (area, display) = (regions.text, shown.display());
        // Each row's own part of its line only, in order, then one pass for each list.
        let (mut added, mut removed) = (Vec::new(), Vec::new());
        for screen_row in screen.rows().iter().take(area.rows) {
            for (run, highlight) in highlights.runs(screen_row.start..screen_row.end) {
                let run = run.start.max(screen_row.start)..run.end.min(screen_row.end);
                match highlight {
                    Some(Highlight::DiffRefineAdded) if !run.is_empty() => added.push(run),
                    Some(Highlight::DiffRefineRemoved) if !run.is_empty() => removed.push(run),
                    _ => {}
                }
            }
        }
        frame::match_cells(area, screen, &display, &added, &mut out.refine_added);
        frame::match_cells(area, screen, &display, &removed, &mut out.refine_removed);
    }
}
