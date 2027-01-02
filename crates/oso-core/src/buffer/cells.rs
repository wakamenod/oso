//! The fields of a buffer in CSV mode (ADR 0384, step 2): the one an offset is in, those around it, what
//! the first row calls its column, and a column's values.
//!
//! Must not depend on: `window`, `editor` or `command`.
//!
//! - A row is found from the text's start, or past [`GUESS_BYTES`] from its line's, as a quoted field may
//!   hold line breaks. Past there, a line that starts inside one is read as a row of its own.
//! - What one command may read is bounded, whatever the text: a quote that is never closed makes the rest
//!   of it one field.

use std::ops::Range;

use super::Buffer;
use crate::csv::{Cell, Cells, GUESS_BYTES, named_separator, value, without_break};
use crate::display_map::cell::is_invisible;
use crate::rope::Rope;

/// The most text one command reads to find fields, across all its cursors.
pub(crate) const MOST_READ: usize = 4 << 20;

/// Of a column's name, the most characters that the header is given.
const NAME_CHARS: usize = 64;

/// The most read for the field at a cursor.
const MOST_OF_FIELD: usize = 1 << 20;

/// What a command read so far.
#[derive(Debug)]
pub(crate) struct Reading {
    /// The start of a row that was read, from which the next cursor's is found.
    row: usize,
    /// How much may still be read.
    left: usize,
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            row: 0,
            left: MOST_READ,
        }
    }
}

/// Where a field is, for the header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ColumnHere {
    /// What the first row calls it, if that names the columns and it has one.
    pub(crate) name: Option<String>,
    /// Counted from 1.
    pub(crate) number: usize,
    /// How many the first row has.
    pub(crate) of: usize,
}

impl Buffer {
    /// The fields from the row's start `from` on, as far as `most` bytes go: the last may be cut there.
    pub(super) fn cells(&self, from: usize, most: usize) -> Option<impl Iterator<Item = Cell>> {
        let separator = self.columns()?.separator;
        let end = from.saturating_add(most).min(self.text.len());
        let chunks = self.text.chunks_in_range(from..end);
        Some(Cells::new(chunks.flat_map(str::bytes), from, separator))
    }

    /// Where the first row of `text` may start: after a line that names the separator.
    pub(crate) fn first_row_of(text: &Rope) -> usize {
        first_row_of(text)
    }

    /// Where the first row may start: after a line that names the separator.
    pub(super) fn first_row(&self) -> usize {
        first_row_of(&self.text)
    }

    /// The start of the row that holds `offset`, or of one before it; of the first one from a line that
    /// names the separator.
    pub(super) fn row_before(&self, offset: usize) -> usize {
        if offset <= GUESS_BYTES {
            return self.first_row();
        }
        self.text.line_start(self.text.offset_to_point(offset).row)
    }

    /// The field at `offset`, if it is in one, with the one before it and where the reading goes on.
    fn around(&self, offset: usize, reading: &mut Reading) -> Option<(Option<Cell>, Option<Cell>)> {
        let near = reading.row <= offset && offset - reading.row <= GUESS_BYTES;
        let from = if near && reading.row > 0 {
            reading.row
        } else {
            self.row_before(offset)
        };
        let (mut before, mut here) = (None, None);
        let mut read = from;
        for cell in self.cells(from, reading.left)? {
            read = cell.range.end;
            if cell.range.end >= offset {
                here = Some(cell).filter(|cell| cell.range.start <= offset);
                break;
            }
            before = Some(cell);
        }
        reading.left = reading.left.saturating_sub(read - from);
        // The row before stays in reach of the next cursor, which may be at the start of its own.
        reading.row = before.as_ref().map_or(from, |cell: &Cell| cell.row);
        Some((before, here))
    }

    /// Where the cursor goes in the field after the one at `offset`, `n` times on: inside its quotes, if it
    /// has any. None if there is none, or it is too far to read.
    pub(crate) fn field_after(
        &self,
        offset: usize,
        n: usize,
        reading: &mut Reading,
    ) -> Option<usize> {
        let (_, here) = self.around(offset, reading)?;
        let from = match &here {
            Some(cell) => cell.row,
            None => reading.row,
        };
        let most = reading.left;
        let next = (self.cells(from, most)?)
            .filter(|cell| cell.range.start > offset && here.as_ref() != Some(cell))
            .nth(n.checked_sub(1)?)?;
        reading.left = most.saturating_sub(next.range.end - from);
        Some(self.inside(&next.range))
    }

    /// As [`Self::field_after`], back.
    pub(crate) fn field_before(
        &self,
        offset: usize,
        n: usize,
        reading: &mut Reading,
    ) -> Option<usize> {
        let mut at = offset;
        let mut found = None;
        for _ in 0..n {
            let cell = self.one_before(at, reading)?;
            at = cell.range.start;
            found = Some(self.inside(&cell.range));
        }
        found
    }

    /// The field before the one at `offset`, on a line before if it is its row's first.
    fn one_before(&self, offset: usize, reading: &mut Reading) -> Option<Cell> {
        let (before, here) = self.around(offset, reading)?;
        if before.is_some() {
            return before;
        }
        let mut at = here.map_or(offset, |cell| cell.row);
        let first = self.first_row();
        while at > first && reading.left > 0 {
            reading.row = 0;
            reading.left = reading.left.saturating_sub(1);
            let (before, here) = self.around(at - 1, reading)?;
            if let Some(cell) = here.or(before) {
                return Some(cell);
            }
            at = self.text.line_start(self.text.offset_to_point(at - 1).row);
        }
        None
    }

    /// Where a cursor goes in a field at `range`: past the quote that opens it.
    fn inside(&self, range: &Range<usize>) -> usize {
        range.start + usize::from(!range.is_empty() && self.text.byte_at(range.start) == Some(b'"'))
    }

    /// Where the field that holds a cursor at `offset` is, its end in it.
    pub(crate) fn field_at(&self, offset: usize) -> Option<Range<usize>> {
        Some(self.cell_at(offset)?.range)
    }

    /// The field that holds a cursor at `offset`, its end in it.
    pub(crate) fn cell_at(&self, offset: usize) -> Option<Cell> {
        let mut reading = Reading {
            row: 0,
            left: MOST_OF_FIELD,
        };
        self.around(offset, &mut reading)?.1
    }

    /// The column of the field at `offset`, for the header: none outside a field, in a first row too long
    /// to read, and in a buffer that may hold secrets.
    pub(crate) fn column_here(&self, offset: usize) -> Option<ColumnHere> {
        let header = self.columns()?.header;
        let mut reading = Reading {
            row: 0,
            left: 2 * GUESS_BYTES,
        };
        let here = self.around(offset, &mut reading)?.1?;
        let first = self.first_row();
        let mut cells = self.cells(first, GUESS_BYTES)?;
        let (mut of, mut named, mut row) = (0, None, None);
        let whole = loop {
            let Some(cell) = cells.next() else {
                break first + GUESS_BYTES >= self.text.len();
            };
            if *row.get_or_insert(cell.row) != cell.row {
                break true;
            }
            of += 1;
            if cell.column == here.column {
                named = Some(cell.range);
            }
        };
        whole.then(|| ColumnHere {
            name: named.filter(|_| header).map(|range| self.name_at(range)),
            number: here.column + 1,
            of,
        })
    }

    /// What the first row calls `column`, from 0, if it names the columns and has one that is not empty.
    pub(crate) fn column_name(&self, column: usize) -> Option<String> {
        let header = self.columns()?.header;
        let mut cells = self
            .cells(self.first_row(), GUESS_BYTES)?
            .filter(|_| header);
        let first = cells.next()?;
        let row = first.row;
        let name = (std::iter::once(first).chain(cells))
            .take_while(|cell| cell.row == row)
            .find(|cell| cell.column == column)?;
        Some(self.name_at(name.range)).filter(|name| !name.is_empty())
    }

    /// The name in the field at `range` of the first row, in one line and with nothing that draws as no
    /// character of its own.
    fn name_at(&self, range: Range<usize>) -> String {
        let end = self.text.clip_offset(
            range.end.min(range.start + 8 * NAME_CHARS),
            crate::sum_tree::Bias::Left,
        );
        let field: String = self.text.chunks_in_range(range.start..end).collect();
        let shown = |c: char| {
            if c.is_control() || is_invisible(c) {
                ' '
            } else {
                c
            }
        };
        let name: String = value(&field).chars().map(shown).take(NAME_CHARS).collect();
        name.trim().to_owned()
    }

    /// The values of the column of the field at `offset`, in the rows' order, without the quotes around
    /// them: not its name, and none for a row that does not reach it. With its number, from 1. None
    /// outside a field.
    pub(crate) fn column_values(&self, offset: usize) -> Option<(usize, Vec<String>)> {
        let header = self.columns()?.header;
        let column = self.around(offset, &mut Reading::default())?.1?.column;
        let first = self.first_row();
        let mut named = None;
        let values = (self.cells(first, self.text.len())?)
            .filter(|cell| {
                let first = *named.get_or_insert(cell.row);
                cell.column == column && !(header && cell.row == first)
            })
            .map(|cell| {
                let field: String = self.text.chunks_in_range(cell.range).collect();
                value(&field)
            })
            .collect();
        Some((column + 1, values))
    }
}

/// Where the first row of `text` may start: after a line that names the separator.
pub(super) fn first_row_of(text: &Rope) -> usize {
    let first = text.line_start(1);
    // `sep=;` and a line break.
    let names = (1..=7).contains(&first) && {
        let line: String = text.chunks_in_range(0..first).collect();
        named_separator(without_break(&line)).is_some()
    };
    if names { first } else { 0 }
}

#[cfg(test)]
mod tests;
