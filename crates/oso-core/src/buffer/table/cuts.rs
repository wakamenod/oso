//! Where a table's long fields are cut, and which are open as they hold a cursor (ADR 0384, step 5).
//!
//! Must not depend on: `window`, `editor` or `command`.
//!
//! - A field is cut on each of its lines by itself, where that line of it is wider than [`MOST_CELLS`]: its
//!   last cell shows `…` for the rest.
//! - A field that is open in a window is whole on all of its lines. It is named by a cursor in it, or right
//!   after it.
//! - Long fields are known by line and by the bytes from its start, so that an edit in another line, which
//!   puts no line break, leaves them true.

use std::ops::Range;

use super::{MOST_CELLS, Table, without};
use crate::buffer::Buffer;
use crate::display_map::{DisplaySnapshot, Pad, TabPoint};
use crate::rope::Rope;
use crate::sum_tree::Bias;

/// The most lines of a field looked at for whether one is too wide.
const MOST_LINES: usize = 1000;

/// A place in the text: a line, and the bytes from its start.
type At = (usize, usize);

/// A field that is wider than a column may be, on one of its lines at least: where it starts and ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Long {
    start: At,
    end: At,
}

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

/// Where `offset` is.
fn place(text: &Rope, offset: usize) -> At {
    let row = text.offset_to_point(offset).row;
    (row, offset - text.line_start(row))
}

impl Long {
    pub(super) fn of(text: &Rope, field: &Range<usize>) -> Self {
        Self {
            start: place(text, field.start),
            end: place(text, field.end),
        }
    }

    fn lines(&self) -> Range<usize> {
        self.start.0..self.end.0 + 1
    }

    fn is_on(&self, lines: &[Range<usize>]) -> bool {
        let own = self.lines();
        (lines.iter()).any(|lines| lines.start < own.end && own.start < lines.end)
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
    /// Where the field that holds a cursor at `offset` is, if it is shown in a table and is too wide for its
    /// column on one of its lines.
    pub(crate) fn long_field(&self, offset: usize) -> Option<Range<usize>> {
        let field = self
            .shows_table()
            .then(|| self.field_at(offset))
            .flatten()?;
        let long = |row| self.cut_in(&field, row).is_some();
        let rows =
            self.text.offset_to_point(field.start).row..=self.text.offset_to_point(field.end).row;
        rows.take(MOST_LINES).any(long).then_some(field)
    }

    fn cut_in(&self, field: &Range<usize>, row: usize) -> Option<Cut> {
        cut_on((&self.text, &self.display.snapshot()), field, row)
    }

    /// Whether any of `range` would be hidden in its field, were that cut.
    pub(crate) fn is_cut_off(&self, range: &Range<usize>) -> bool {
        let row = self.text.offset_to_point(range.start).row;
        let field = self.shows_table().then(|| self.field_at(range.start));
        (field.flatten())
            .and_then(|field| self.cut_in(&field, row))
            .is_some_and(|cut| cut.offset < range.end)
    }
}

impl Table {
    /// Takes `cursors`, offsets in `text`, as those whose fields are open. The lines of each long field that
    /// one went into or left are lined up no more.
    pub(super) fn set_cursors(&mut self, text: &Rope, cursors: &[usize]) {
        self.cursors = cursors.to_vec();
        self.cursors.sort_unstable();
        self.cursors.dedup();
        let open = self.open_now(text);
        let turned = |some: &[Long], others: &[Long]| -> Vec<Range<usize>> {
            let turned = some.iter().filter(|long| !others.contains(long));
            turned.map(Long::lines).collect()
        };
        for lines in [turned(&open, &self.open), turned(&self.open, &open)].concat() {
            self.lines = without(&self.lines, &[lines]);
        }
        self.open = open;
    }

    /// Whether a cursor is in `field`, or at its end.
    pub(super) fn is_open(&self, field: &Range<usize>) -> bool {
        let first = self.cursors.partition_point(|&cursor| cursor < field.start);
        (self.cursors.get(first)).is_some_and(|&cursor| cursor <= field.end)
    }

    fn open_now(&self, text: &Rope) -> Vec<Long> {
        let mut open: Vec<Long> = Vec::new();
        if self.long.is_empty() {
            return open;
        }
        for &cursor in &self.cursors {
            let at = place(text, cursor.min(text.len()));
            let found = self.long.iter();
            open.extend(found.filter(|long| long.start <= at && at <= long.end));
        }
        open.dedup();
        open
    }

    /// Takes in the long fields found on `lines`, in place of those known there.
    pub(super) fn set_long(&mut self, text: &Rope, lines: &[Range<usize>], found: Vec<Long>) {
        self.long.retain(|long| !long.is_on(lines));
        self.long.extend(found);
        // One that goes on over several of `lines` was found on each.
        self.long.sort_unstable_by_key(|long| long.start);
        self.long.dedup();
        self.open = self.open_now(text);
    }

    /// Forgets the long fields that are on no line of `lines`.
    pub(super) fn keep_long(&mut self, lines: &[Range<usize>]) {
        self.long.retain(|long| long.is_on(lines));
    }

    /// The lines `touched` by an edit, one range a line, with all the lines of the long fields on them,
    /// which are forgotten.
    pub(super) fn forget_long(&mut self, touched: &[Range<usize>]) -> Vec<Range<usize>> {
        let on = self.long.iter().filter(|long| long.is_on(touched));
        let lines = touched.iter().cloned().chain(on.map(Long::lines)).collect();
        self.long.retain(|long| !long.is_on(touched));
        self.open.retain(|long| !long.is_on(touched));
        lines
    }
}
