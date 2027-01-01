//! The cells of a window's text area that its cursor boxes, its regions and isearch's
//! matches take (ADR 0071, ADR 0082, ADR 0091), read from the rows a frame shows
//! ([`Screen`], ADR 0104), so that the renderer only fills them.
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type.
//!
//! Each screen row is part of a logical line. A range that goes on past a row that continues
//! fills to the row's text width, the cell before the mark's, and takes the mark's column too
//! when a space that hangs there is in it. A range that goes on past a line's last row fills to
//! the area's edge, as Emacs's region face with `:extend`.

use std::ops::Range;

use super::CellRect;
use crate::display_map::{DisplayPoint, DisplaySnapshot, Points};
use crate::motion;
use crate::selection::{Selection, SelectionSet};
use crate::sum_tree::Bias;
use crate::window::{Screen, ScreenRow};

/// The cells of a cursor at `point`, whose cluster takes `cells` cells, in a window with this
/// `text` area showing `screen`. `point`'s column counts a preedit's cells on its line, as the
/// screen's rows do. A cluster that an edge of the area cuts keeps the part in view, and
/// `None` means none of it is.
pub fn cursor_rect(
    text: CellRect,
    screen: &Screen,
    point: DisplayPoint,
    cells: usize,
) -> Option<CellRect> {
    let index = (screen.row_of(point)).filter(|&index| index < screen.in_view(text.rows).len())?;
    let row = &screen.rows()[index];
    let (origin, lead) = (screen.origin(row), screen.lead(row));
    let start = point.column.max(origin);
    let end = point
        .column
        .saturating_add(cells.max(1))
        .min(screen.shown_end(row));
    (start < end).then(|| CellRect {
        row: text.row + index,
        column: text.column + lead + (start - origin),
        rows: 1,
        columns: end - start,
    })
}

/// `point` with a preedit on `screen` counted: what follows the preedit on its line moves
/// right by its cells, less those a preview hides (ADR 0238).
fn pushed(screen: &Screen, point: DisplayPoint, at_preedit: bool) -> DisplayPoint {
    screen.shown(point, at_preedit)
}

/// The cells of the boxes of the cursors of `selections` but the primary, in a window with
/// this `text` area showing `screen`, into `out`, which is emptied first: each over the
/// cluster it is on, as the primary's box, and cut by the area's edges (ADR 0091). A preedit at
/// the primary pushes what follows it on its line. Only the cursors in the columns shown of
/// each row are looked at, found by a binary search, so a frame costs two conversions for each
/// one shown, however many are out of view, also on a long line that does not wrap.
pub fn other_cursor_cells(
    text: CellRect,
    screen: &Screen,
    display: &DisplaySnapshot,
    selections: &SelectionSet,
    out: &mut Vec<CellRect>,
) {
    out.clear();
    if selections.len() < 2 || text.rows == 0 {
        return;
    }
    let all = selections.as_slice();
    for row in screen.in_view(text.rows) {
        let (low, high) = shown_offsets((screen, display), row);
        // The buffer's end is on its last line's last row, where a cursor can be.
        let last = !row.continues && row.block.is_none() && row.line + 1 == display.row_count();
        let high = if last { high + 1 } else { high };
        let first = all.partition_point(|selection| selection.cursor < low);
        for (index, selection) in all.iter().enumerate().skip(first) {
            if selection.cursor >= high {
                break;
            }
            if index == selections.primary_index() {
                continue;
            }
            let point = display.offset_to_cursor_point(selection.cursor);
            let (point, cells) = motion::cursor_box(display, point, None);
            let point = pushed(screen, point, true);
            out.extend(cursor_rect(text, screen, point, cells));
        }
    }
}

/// The offsets of `row`'s clusters a range or a cursor shows in: the row's own on a row that
/// continues; on a line's last row only those in its columns in view, as a long one that does
/// not wrap may hold many out of view, and its line break, past its last column.
fn shown_offsets(
    (screen, display): (&Screen, &DisplaySnapshot),
    row: &ScreenRow,
) -> (usize, usize) {
    debug_assert!(display.is_drawn(), "cells are read with the drawn view");
    if row.continues {
        return (row.start, row.end);
    }
    let origin = screen.origin(row);
    let pushed = screen.preedit_on(row).map_or(0, |cells| cells.len());
    let offset = |column| {
        let point = DisplayPoint::new(row.line, column);
        display.display_point_to_offset(point, Bias::Left)
    };
    let low = offset(origin.saturating_sub(pushed)).max(row.start);
    // A preview shorter than the word it hides shows more of the line.
    let right = screen.shown_end(row).saturating_add(screen.hides());
    let high = offset(right).saturating_add(1);
    (low, high.min(row.end))
}

/// The cells of the regions of `selections`, in a window with this `text` area showing
/// `screen`, into `out`: one rectangle for each row of a region in view, and none while the
/// regions are hidden (ADR 0071). A preedit at the primary pushes what follows it on its line,
/// so a region from its point starts after it.
///
/// Each row looks only at the regions in it, found by a binary search on the selections, so a
/// frame costs two conversions for each region a row shows, however long the rows and however
/// many regions are out of view.
pub fn region_cells(
    text: CellRect,
    screen: &Screen,
    display: &DisplaySnapshot,
    selections: &SelectionSet,
    out: &mut Vec<CellRect>,
) {
    out.clear();
    if !selections.mark_active().is_active() {
        return;
    }
    // While the regions show, none overlap, so their ends are in order too.
    let (rows, all) = (0..screen.rows().len(), selections.as_slice());
    let mut points = Points::new(display);
    let ends = |item: &Selection| converted(display, &mut points, item.range());
    range_cells(
        (text, screen, display),
        rows,
        all,
        (Selection::range, ends),
        out,
    );
}

/// The cells of `ranges`, which are in order and do not overlap, in a window as
/// [`region_cells`] takes it, into `out`, after what it holds: as a region's. For isearch's
/// matches (ADR 0082) and trailing whitespace (ADR 0097).
pub fn match_cells(
    text: CellRect,
    screen: &Screen,
    display: &DisplaySnapshot,
    ranges: &[Range<usize>],
    out: &mut Vec<CellRect>,
) {
    let rows = 0..screen.rows().len();
    let mut points = Points::new(display);
    let ends = |range: &Range<usize>| converted(display, &mut points, range.clone());
    range_cells(
        (text, screen, display),
        rows,
        ranges,
        (Range::clone, ends),
        out,
    );
}

/// The cells of `stops`, a snippet's (ADR 0379), in order and apart, as [`match_cells`] gives
/// them, and of each empty one a cell where its text would start, with no columns, as many further on
/// as `indented` says for one on a line that gets its indentation once the cursor comes.
pub(crate) fn stop_cells(
    text: CellRect,
    screen: &Screen,
    display: &DisplaySnapshot,
    stops: &[Range<usize>],
    indented: impl Fn(usize) -> usize,
    out: &mut Vec<CellRect>,
) {
    match_cells(text, screen, display, stops, out);
    for stop in stops.iter().filter(|stop| stop.is_empty()) {
        let mut point = pushed(screen, display.offset_to_display_point(stop.start), true);
        point.column += indented(stop.start);
        let cell = cursor_rect(text, screen, point, 1);
        out.extend(cell.map(|cell| CellRect { columns: 0, ..cell }));
    }
}

/// [`match_cells`] for ranges whose ends' display points are known already, as a jump's
/// matches keep them: a frame converts none.
pub(crate) fn match_cells_at(
    text: CellRect,
    screen: &Screen,
    display: &DisplaySnapshot,
    ranges: &[(Range<usize>, DisplayPoint, DisplayPoint)],
    out: &mut Vec<CellRect>,
) {
    let rows = 0..screen.rows().len();
    let range = |item: &(Range<usize>, _, _)| item.0.clone();
    let ends = |&(_, start, end): &(_, DisplayPoint, DisplayPoint)| (start, end);
    range_cells((text, screen, display), rows, ranges, (range, ends), out);
}

/// The display points of `range`'s ends. An end inside folded text goes past the
/// placeholder, so that a range that holds some of a fold's text marks all its cells
/// (ADR 0229), and so for a table's field that is cut, whose `…` stands for what it hides (ADR 0384). A
/// hint at its end is not in it (ADR 0369).
fn converted(
    display: &DisplaySnapshot,
    points: &mut Points<'_>,
    range: Range<usize>,
) -> (DisplayPoint, DisplayPoint) {
    let mut end = range.end;
    while end > range.start && display.is_folded(end) && display.is_folded(end - 1) {
        match display.folds_in(end..end).next() {
            Some(fold) if fold.range.end > end => end = fold.range.end,
            _ => break,
        }
    }
    if let Some(cut) = (end > range.start)
        .then(|| display.cut_at(end - 1))
        .flatten()
    {
        end = cut.end;
    }
    (points.of(range.start, false), points.of(end, true))
}

/// [`match_cells`] on the screen's row `row` alone, for a range known to end there, as a line's
/// trailing whitespace: a row's cost, not a screen's.
pub(crate) fn match_cells_on_row(
    text: CellRect,
    (screen, row): (&Screen, usize),
    display: &DisplaySnapshot,
    range: &Range<usize>,
    out: &mut Vec<CellRect>,
) {
    let one = std::slice::from_ref(range);
    let mut points = Points::new(display);
    let ends = |range: &Range<usize>| converted(display, &mut points, range.clone());
    range_cells(
        (text, screen, display),
        row..row + 1,
        one,
        (Range::clone, ends),
        out,
    );
}

/// The cells of `items`' ranges, in order and none overlapping, on the screen's rows `rows`,
/// into `out`, as [`region_cells`] says. A range's ends' display points, from `ends_of`, are
/// asked for once, however many rows it spans.
fn range_cells<T>(
    (text, screen, display): (CellRect, &Screen, &DisplaySnapshot),
    rows: Range<usize>,
    all: &[T],
    (range_of, mut ends_of): (
        impl Fn(&T) -> Range<usize>,
        impl FnMut(&T) -> (DisplayPoint, DisplayPoint),
    ),
    out: &mut Vec<CellRect>,
) {
    let mut first = 0;
    let mut ends: Option<(usize, DisplayPoint, DisplayPoint)> = None;
    let shown = screen.in_view(text.rows).iter().enumerate();
    for (index, row) in shown.skip(rows.start).take(rows.len()) {
        let (origin, lead, edge) = (screen.origin(row), screen.lead(row), screen.shown_end(row));
        let (low, high) = shown_offsets((screen, display), row);
        first += all[first..].partition_point(|item| range_of(item).end <= low);
        for (at, item) in all.iter().enumerate().skip(first) {
            let range = range_of(item);
            if range.start >= high {
                break;
            }
            if range.is_empty() {
                continue;
            }
            let (start, end) = match ends {
                Some((cached, start, end)) if cached == at => (start, end),
                _ => {
                    let (start, end) = ends_of(item);
                    let (start, end) = (pushed(screen, start, true), pushed(screen, end, false));
                    ends = Some((at, start, end));
                    (start, end)
                }
            };
            let columns = row_columns(screen, row, (start, end));
            let from = columns.start.max(origin);
            let to = columns.end.min(edge);
            if from < to {
                out.push(CellRect {
                    row: text.row + index,
                    column: text.column + lead + (from - origin),
                    rows: 1,
                    columns: to - from,
                });
            }
        }
    }
}

/// The columns of `row`'s line that a range from `start` to `end` takes on it: from its start
/// on this row, or the row's; to its end on this row, or past it to the row's text width and
/// the mark's column if a hanging space there is in it, or to the edge past a line's last row.
fn row_columns(
    screen: &Screen,
    row: &ScreenRow,
    (start, end): (DisplayPoint, DisplayPoint),
) -> Range<usize> {
    let from = if start.row == row.line {
        start.column.max(row.column)
    } else {
        row.column
    };
    if end.row == row.line && end.column <= row.end_column {
        return from..end.column;
    }
    // Past a line's last row, or a row with no mark, which draws to the edge.
    let Some(width) = screen.mark(row) else {
        return from..usize::MAX;
    };
    let mark = (screen.origin(row).saturating_add(width)).saturating_sub(screen.lead(row));
    // The next row starts past the mark's column when a space hangs in it.
    let hanging = row.end_column > mark && from <= mark;
    from..mark + usize::from(hanging)
}

#[cfg(test)]
mod tests;
