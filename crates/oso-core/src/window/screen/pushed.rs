//! How a screen's rows are added (ADR 0100, ADR 0104): the wrap's rows from a top, each with
//! its indent, and the rows of the preedit's line laid out with it in, each followed by the
//! block below its line if any (ADR 0250) and drawn at its line's scale (ADR 0246).
//!
//! Must not depend on: `editor`, `command` or anything that draws.

use std::ops::Range;

use super::blocks::text_row;
use super::{Screen, ScreenRow};
use crate::display_map::wrap_map::{SplicedRow, WrapSnapshot};
use crate::display_map::{DisplayPoint, DisplaySnapshot, LinePrefix};
use crate::motion;
use crate::window::{OpenLines, Rows};

/// Where the line after `line` starts, or the buffer's end.
pub(super) fn next_line_start(display: &DisplaySnapshot, line: usize) -> usize {
    if line + 1 < display.row_count() {
        motion::line_start(display, line + 1)
    } else {
        display.len()
    }
}

/// The [origin](Screen::origin) and [lead](Screen::lead) of a row that starts at `column` of
/// its line, indented by `indent`, in a window scrolled `left` columns sideways.
pub(super) fn origin_lead(column: usize, left: usize, indent: usize) -> (usize, usize) {
    let at = column.saturating_add(left);
    (at.saturating_sub(indent), indent.saturating_sub(at))
}

/// The cells a row that starts at `start` is indented by, as [`indent_of`] has it.
pub(super) fn indent_at(
    wrap: &WrapSnapshot,
    display: &DisplaySnapshot,
    start: DisplayPoint,
) -> usize {
    indent_of(start.column, || wrap.prefix(display, start.row))
}

/// The cells a row that starts at `column` of a line with prefixes `prefix` is indented by: the
/// first on its line's first, and otherwise the rest, never more than its column, which a row
/// of an edit not yet wrapped again may start before.
pub(super) fn indent_of(column: usize, prefix: impl FnOnce() -> LinePrefix) -> usize {
    match column {
        0 => prefix().first,
        column => prefix().rest.min(column),
    }
}

/// Adds the lines of `display` from `out`'s top on, a row each, until it holds `wanted`, with the rows of blocks
/// and of an open field among them: those of a window whose rows do not wrap.
pub(super) fn push_lines(
    out: &mut Screen,
    (rows, display): (Rows<'_>, &DisplaySnapshot),
    wanted: usize,
) {
    // The rows of blocks below lines, if any (ADR 0250); unwrapped, the wrap's rows are lines.
    let blocks = rows.wrap().filter(|wrap| wrap.block_rows() > 0);
    let (first, mut within) = match blocks {
        Some(wrap) => (text_row(wrap, out.top), 0),
        None => rows.line_at(out.top),
    };
    // Each line's start is the one before's end: one seek a row.
    let mut start = motion::line_start(display, first);
    for line in first..display.row_count() {
        if out.full(wanted) {
            break;
        }
        let next = next_line_start(display, line);
        let row = ScreenRow {
            line,
            column: 0,
            end_column: usize::MAX,
            continues: false,
            start,
            end: next,
            indent: display.line_prefix(line).first,
            block: None,
            top: 0,
            height: 0,
            scaled: display.line_scaled(line),
        };
        // The top may be one of the rows of an open field.
        if within == 0 {
            out.push(row);
        }
        let added = (rows.open().filter(|open| open.line() == line)).map_or(0, OpenLines::added);
        for _ in within.max(1)..=added {
            if out.full(wanted) {
                break;
            }
            out.push_of_field((line, next));
        }
        within = 0;
        if blocks.is_some() {
            out.push_block(display, (line, next), wanted);
        }
        start = next;
    }
}

/// Adds the wrap's rows `rows` to `out` until it holds `wanted`.
pub(super) fn push_rows(
    out: &mut Screen,
    (wrap, display): (&WrapSnapshot, &DisplaySnapshot),
    rows: Range<usize>,
    wanted: usize,
) {
    let end = rows.end.min(wrap.row_count());
    // A line's prefixes and scale are read once for its rows in view.
    let mut known = (usize::MAX, LinePrefix::default(), false);
    for row in rows.start..end {
        if out.full(wanted) {
            return;
        }
        let (start, end, continues) = wrap.row_span(display, row);
        let point = wrap.start_point(display, row);
        if known.0 != point.row {
            let prefix = wrap.prefix(display, point.row);
            known = (point.row, prefix, display.line_scaled(point.row));
        }
        let indent = indent_of(point.column, || known.1);
        out.push(ScreenRow {
            line: point.row,
            column: point.column,
            end_column: usize::MAX,
            continues,
            start,
            end,
            indent,
            block: None,
            top: 0,
            height: 0,
            scaled: known.2,
        });
        if !continues {
            out.push_block(display, (point.row, end), wanted);
        } else if out.full(wanted) {
            // No row after it says where it ends, which may be before its end's hint (ADR 0369).
            out.end_at(wrap.start_point(display, row + 1).column);
        }
    }
}

/// The first of the preedit's line's rows, laid out from the window's row `first`, that a
/// window whose top is its wrap's row `top` shows: the one that holds the top's start, or the first
/// if the top is above them.
pub(super) fn spliced_from(
    spliced: &[SplicedRow],
    top: usize,
    first: usize,
    wrap: &WrapSnapshot,
    display: &DisplaySnapshot,
) -> usize {
    if top <= first {
        return 0;
    }
    // The top's start is before the cursor, where columns are as the buffer has them.
    let column = wrap.start_point(display, top).column;
    spliced
        .partition_point(|row| row.column <= column)
        .saturating_sub(1)
}

/// Adds the rows of line `line` laid out with the preedit in it to `out`, until it holds
/// `wanted`.
pub(super) fn push_spliced(
    out: &mut Screen,
    (wrap, display): (&WrapSnapshot, &DisplaySnapshot),
    (spliced, line): (&[SplicedRow], usize),
    wanted: usize,
) {
    let (prefix, scaled) = (wrap.prefix(display, line), display.line_scaled(line));
    for (index, row) in spliced.iter().enumerate() {
        if out.full(wanted) {
            return;
        }
        let end_column = match spliced.get(index + 1) {
            Some(next) if row.continues => next.column,
            _ => usize::MAX,
        };
        out.push(ScreenRow {
            line,
            column: row.column,
            end_column,
            continues: row.continues,
            start: row.start,
            end: row.end,
            indent: indent_of(row.column, || prefix),
            block: None,
            top: 0,
            height: 0,
            scaled,
        });
        if end_column == usize::MAX && !row.continues {
            out.push_block(display, (line, row.end), wanted);
        }
    }
}
