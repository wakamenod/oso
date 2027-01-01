//! Where a table's long fields are cut (ADR 0384, step 5).
//!
//! Must not depend on: `window`, `editor` or `command`.
//!
//! - A field is cut on each of its lines by itself, where that line of it is wider than [`MOST_CELLS`]: its
//!   last cell shows `…` for the rest.
//! - What is cut stays so in the buffer's drawn view. A window that shows all of one draws it over that view.

use std::ops::Range;

use super::MOST_CELLS;
use crate::buffer::Buffer;
use crate::display_map::{DisplaySnapshot, Pad, TabPoint};
use crate::rope::Rope;
use crate::sum_tree::Bias;

/// What is hidden of a field on one of its lines: from `offset` on.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cut {
    offset: usize,
    hides: usize,
    /// The cells its line then takes, with that of the `…`.
    pub(super) cells: usize,
}

impl Cut {
    pub(super) fn pad(self) -> Pad {
        Pad::cut(self.offset, self.hides)
    }
}

/// The part of `field` on the line `row` that is hidden, if it is too wide there.
pub(super) fn cut_on(
    (text, display): (&Rope, &DisplaySnapshot),
    field: &Range<usize>,
    row: usize,
) -> Option<Cut> {
    let start = field.start.max(text.line_start(row));
    let end = field.end.min(text.line_end(row));
    let column = |offset| display.buffer_point(offset).column;
    let from = TabPoint::new(row, column(start));
    cut_between(display, start..end, from, column(end))
}

/// The part of `line`, a line of a field that starts at `from` and ends at the column `to`, that is hidden.
pub(super) fn cut_between(
    display: &DisplaySnapshot,
    line: Range<usize>,
    from: TabPoint,
    to: usize,
) -> Option<Cut> {
    if to.saturating_sub(from.column) <= MOST_CELLS {
        return None;
    }
    let last = TabPoint::new(from.row, from.column + MOST_CELLS - 1);
    let offset = display
        .buffer_point_to_offset(last, Bias::Left)
        .max(line.start);
    Some(Cut {
        offset,
        hides: line.end - offset,
        cells: display.buffer_point(offset).column - from.column + 1,
    })
}

impl Buffer {
    /// The part of the field that holds a cursor at `offset`, its end in it, that is on that line, if it is
    /// shown in a table and is cut.
    pub(crate) fn long_line(&self, offset: usize) -> Option<Range<usize>> {
        let field = self
            .shows_table()
            .then(|| self.field_at(offset))
            .flatten()?;
        let row = self.text.offset_to_point(offset).row;
        cut_on((&self.text, &self.display.snapshot()), &field, row)?;
        Some(field.start.max(self.text.line_start(row))..field.end.min(self.text.line_end(row)))
    }

    /// Whether any of `range` is hidden in its field.
    pub(crate) fn is_cut_off(&self, range: &Range<usize>) -> bool {
        let row = self.text.offset_to_point(range.start).row;
        let field = self.shows_table().then(|| self.field_at(range.start));
        (field.flatten())
            .and_then(|field| cut_on((&self.text, &self.display.snapshot()), &field, row))
            .is_some_and(|cut| cut.offset < range.end)
    }
}
