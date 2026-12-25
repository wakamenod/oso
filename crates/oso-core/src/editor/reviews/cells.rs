//! The backgrounds of a review window's rows in view (ADR 0122, "The views"): added and
//! removed lines, changed lines paired across the sides (ADR 0199), the words refinement marked
//! in them, headers, cards and a pane's filler rows,
//! as cells for a frame; the bands and refined words of a git status's rows in view, from its
//! highlights (ADR 0127, steps 1c and 1d); an annotation's rows by their commit's age (ADR
//! 0209); and the sides and markers of the conflicts in view of a buffer in smerge-mode (ADR
//! 0335); and the chosen row of a list of previews (ADR 0360).
//!
//! Must not depend on: `command` or `keymap`, or the renderer; this says which cells, and the
//! renderer fills them.
//!
//! - What a row is comes from the review's rows, never from its text.
//! - Only the rows in view are looked at, so a frame costs the same whatever the review's size.

use std::ops::Range;

use crate::buffer::{BufferId, Mode};
use crate::conflict;
use crate::editor::Editor;
use crate::editor::previews::is_previews;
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
    /// An annotation's rows by their commit's age, the newest first, then those no commit has
    /// (ADR 0209), which a light theme fills and a dark one leaves as the background.
    pub ages: [Vec<CellRect>; AGES],
    /// The rows of conflict markers in view, whose text is faded (ADR 0335); their band is in
    /// `headers`.
    pub markers: Vec<CellRect>,
    /// The chosen row of a list of previews (ADR 0360).
    pub chosen: Vec<CellRect>,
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
        for ages in &mut self.ages {
            ages.clear();
        }
        self.markers.clear();
        self.chosen.clear();
        self.spans.clear();
    }
}

/// How many ages an annotation's rows tell apart, and the one past them that no commit has.
const AGES: usize = 19;

/// The age an annotation's row in `highlight` takes in [`ReviewCells::ages`].
fn age(highlight: Highlight) -> Option<usize> {
    let age = match highlight {
        Highlight::GitAge0 => 0,
        Highlight::GitAge1 => 1,
        Highlight::GitAge2 => 2,
        Highlight::GitAge3 => 3,
        Highlight::GitAge4 => 4,
        Highlight::GitAge5 => 5,
        Highlight::GitAge6 => 6,
        Highlight::GitAge7 => 7,
        Highlight::GitAge8 => 8,
        Highlight::GitAge9 => 9,
        Highlight::GitAge10 => 10,
        Highlight::GitAge11 => 11,
        Highlight::GitAge12 => 12,
        Highlight::GitAge13 => 13,
        Highlight::GitAge14 => 14,
        Highlight::GitAge15 => 15,
        Highlight::GitAge16 => 16,
        Highlight::GitAge17 => 17,
        Highlight::GitUncommitted => 18,
        _ => return None,
    };
    Some(age)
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

/// Adds the screen row `at` of `area` to `list`, growing its last rectangle if it ends there.
fn push_row(list: &mut Vec<CellRect>, area: CellRect, at: usize) {
    match list.last_mut() {
        Some(last) if last.row + last.rows == at => last.rows += 1,
        _ => list.push(CellRect {
            row: at,
            column: area.column,
            rows: 1,
            columns: area.columns,
        }),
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
        // The hunk looked up last, and whether it is done: its lines come together.
        let mut looked = None;
        let mut spans = std::mem::take(&mut out.spans);
        for (index, screen_row) in screen.rows().iter().enumerate().take(area.rows) {
            // A block's row is no line's (ADR 0250).
            if screen_row.block.is_some() {
                continue;
            }
            // The review's rows are buffer lines; `screen_row.line` counts display lines
            // (ADR 0229).
            let line = display.buffer_point(screen_row.start).row;
            let Some(row) = rows.at(line) else {
                continue;
            };
            let kind = band(row.kind);
            // A filler row is written empty; one that shows text, were the rows ever to miss
            // the text, keeps it in view: the shade drawn over a filler would hide it (ADR 0199).
            if kind == Band::Filler && text.line_start(line) != text.line_end(line) {
                continue;
            }
            let now = current.as_ref().is_some_and(|lines| lines.contains(&line));
            // A done hunk has no bands, so that what is left to do is what has colour behind it;
            // in the two panes the current one keeps its own (ADR 0122, step 5, as amended).
            if let RowKind::Lines { hunk, .. } = row.kind
                && !now
                && self.review_hunk_done(shown_window.buffer(), (row.path, hunk), &mut looked)
            {
                continue;
            }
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
            push_row(list, area, area.row + index);
            if pane && !now {
                continue;
            }
            let refined = rows.refined(line);
            let side = match row.kind {
                RowKind::Lines { side, .. } => side,
                _ => continue,
            };
            if refined.is_empty() {
                continue;
            }
            let start = text.line_start(line);
            let end = text.line_end(line);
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

    /// Whether the hunk `of` a path in the review `buffer` shows is decided or viewed, as
    /// `looked` says when it was the last looked up, and else looked up and put there.
    fn review_hunk_done<'a>(
        &self,
        buffer: BufferId,
        of: (&'a [u8], usize),
        looked: &mut Option<((&'a [u8], usize), bool)>,
    ) -> bool {
        if let Some((last, done)) = *looked
            && last == of
        {
            return done;
        }
        let (path, hunk) = of;
        let done = self.reviews.holding(buffer).is_some_and(|open| {
            open.review.decision(path, hunk).is_some() || open.review.viewed(path, hunk)
        });
        *looked = Some((of, done));
        done
    }

    /// The chosen row of the list of previews the window `id` shows, known by its face.
    fn chosen_preview_cells(&self, id: WindowId, screen: &Screen, out: &mut ReviewCells) {
        let Some((_, shown, regions)) = self.window_in_tree(id) else {
            return;
        };
        let Some(highlights) = shown.highlights() else {
            return;
        };
        let area = regions.text;
        for (index, row) in screen.rows().iter().enumerate().take(area.rows) {
            if highlights.at(row.start) == Some(Highlight::EnghiCurrent) {
                push_row(&mut out.chosen, area, area.row + index);
            }
        }
    }

    /// The bands and the words refinement marked in the rows in view of a git status the
    /// window `id` shows, from its highlights, into `out`'s lists: a hunk's header and its added
    /// and removed lines take a review's bands, known by their first character's face, which
    /// only those lines start with (ADR 0127, step 1d), and the words their refined bands
    /// (step 1c), the text keeping its colours over them.
    fn git_refined_cells(&self, window: WindowId, screen: &Screen, out: &mut ReviewCells) {
        let Some((shown_window, shown, regions)) = self.window_in_tree(window) else {
            return;
        };
        if self.git_blame_of(shown_window.buffer()).is_some() {
            return self.blame_cells(window, screen, out);
        }
        if shown.smerge() {
            return self.conflict_cells(window, screen, out);
        }
        if is_previews(shown) {
            return self.chosen_preview_cells(window, screen, out);
        }
        // A diff's file (ADR 0334) is banded as a status's hunks are.
        if self.git_status_of(shown_window.buffer()).is_none() && shown.mode() != Mode::Diff {
            return;
        }
        let Some(highlights) = shown.highlights() else {
            return;
        };
        let (area, display, text) = (regions.text, shown.display(), shown.text());
        // Each row's own part of its line only, in order, then one pass for each list.
        let (mut added, mut removed) = (Vec::new(), Vec::new());
        for (index, screen_row) in screen.rows().iter().enumerate().take(area.rows) {
            if screen_row.block.is_none() {
                let line = display.buffer_point(screen_row.start).row;
                let list = match highlights.at(text.line_start(line)) {
                    Some(Highlight::DiffAdded) => Some(&mut out.added),
                    Some(Highlight::DiffRemoved) => Some(&mut out.removed),
                    Some(Highlight::DiffHunkHeader | Highlight::DiffFileHeader) => {
                        Some(&mut out.headers)
                    }
                    _ => None,
                };
                if let Some(list) = list {
                    push_row(list, area, area.row + index);
                }
            }
            for (run, highlight) in highlights.runs(screen_row.start..screen_row.end) {
                let run = run.start.max(screen_row.start)..run.end.min(screen_row.end);
                match highlight {
                    Some(Highlight::DiffRefineAdded | Highlight::DiffRefineAddedIn(_))
                        if !run.is_empty() =>
                    {
                        push_joined(&mut added, run);
                    }
                    Some(Highlight::DiffRefineRemoved | Highlight::DiffRefineRemovedIn(_))
                        if !run.is_empty() =>
                    {
                        push_joined(&mut removed, run);
                    }
                    _ => {}
                }
            }
        }
        frame::match_cells(area, screen, &display, &added, &mut out.refine_added);
        frame::match_cells(area, screen, &display, &removed, &mut out.refine_removed);
    }

    /// The bands of the conflicts in view of a buffer in smerge-mode the window `id` shows
    /// (ADR 0335), into `out`: the upper side's lines on the removed band, the base's on the
    /// changed band, the lower side's on the added band, and the markers' on the headers' band
    /// and in `markers`, as Emacs's smerge-mode colours them. Only the conflicts that reach the
    /// view and still hold are looked at, found in the buffer's list by a search.
    fn conflict_cells(&self, window: WindowId, screen: &Screen, out: &mut ReviewCells) {
        let Some((_, shown, regions)) = self.window_in_tree(window) else {
            return;
        };
        let (area, display, text) = (regions.text, shown.display(), shown.text());
        let rows = &screen.rows()[..screen.rows().len().min(area.rows)];
        let mut lines = rows
            .iter()
            .filter(|row| row.block.is_none())
            .map(|row| display.buffer_point(row.start).row);
        let Some(top) = lines.next() else {
            return;
        };
        let bottom = lines.next_back().unwrap_or(top).max(top);
        let list = shown.conflicts();
        let top_start = text.line_start(top);
        let first = list.partition_point(|found| found.lower < top_start);
        // Each band's first and last line, in order.
        let mut spans: Vec<(usize, usize, Band)> = Vec::new();
        for found in &list[first..] {
            let upper = text.offset_to_point(found.upper).row;
            if upper > bottom {
                break;
            }
            if !conflict::holds(text, found) {
                continue;
            }
            let row = |offset: usize| text.offset_to_point(offset).row;
            let (middle, lower) = (row(found.middle), row(found.lower));
            let base = found.base.map(row);
            spans.push((upper, upper, Band::Header));
            spans.push((upper + 1, base.unwrap_or(middle), Band::Removed));
            if let Some(base) = base {
                spans.push((base, base, Band::Header));
                spans.push((base + 1, middle, Band::Changed));
            }
            spans.push((middle, middle, Band::Header));
            spans.push((middle + 1, lower, Band::Added));
            spans.push((lower, lower, Band::Header));
        }
        // A side's span ends before the marker that follows it.
        let band_of = |line: usize| {
            let after = spans.partition_point(|&(start, ..)| start <= line);
            let (start, end, band) = *spans.get(after.checked_sub(1)?)?;
            let end = if band == Band::Header {
                end
            } else {
                end.checked_sub(1)?
            };
            (start <= line && line <= end).then_some(band)
        };
        for (index, screen_row) in rows.iter().enumerate() {
            if screen_row.block.is_some() {
                continue;
            }
            let at = area.row + index;
            let line = display.buffer_point(screen_row.start).row;
            let list = match band_of(line) {
                Some(Band::Header) => {
                    push_row(&mut out.markers, area, at);
                    &mut out.headers
                }
                Some(Band::Removed) => &mut out.removed,
                Some(Band::Changed) => &mut out.changed,
                Some(Band::Added) => &mut out.added,
                _ => continue,
            };
            push_row(list, area, at);
        }
    }

    /// The text in view of an annotation the window `id` shows (ADR 0209), by the age it is
    /// highlighted in, into `out`'s ages: as Emacs's `vc-annotate` fills the backgrounds of a
    /// line's own text in a light theme, not its columns or past its end.
    fn blame_cells(&self, window: WindowId, screen: &Screen, out: &mut ReviewCells) {
        let Some((_, shown, regions)) = self.window_in_tree(window) else {
            return;
        };
        let Some(highlights) = shown.highlights() else {
            return;
        };
        let (area, display) = (regions.text, shown.display());
        for (index, screen_row) in screen.rows().iter().enumerate().take(area.rows) {
            for (run, highlight) in highlights.runs(screen_row.start..screen_row.end) {
                let run = run.start.max(screen_row.start)..run.end.min(screen_row.end);
                let Some(age) = highlight.and_then(age) else {
                    continue;
                };
                if !run.is_empty() {
                    let list = &mut out.ages[age];
                    frame::match_cells_on_row(area, (screen, index), &display, &run, list);
                }
            }
        }
    }
}

/// Adds `run` to `runs`, as more of the last where it goes on from it: a word whose looks change
/// inside it is one word.
fn push_joined(runs: &mut Vec<Range<usize>>, run: Range<usize>) {
    match runs.last_mut() {
        Some(last) if last.end == run.start => last.end = run.end,
        _ => runs.push(run),
    }
}
