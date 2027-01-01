//! A buffer in CSV mode shown as a table (ADR 0384, step 3): how wide each column is, which columns are
//! numbers, and the padding that lines the fields of some of its lines up.
//!
//! Must not depend on: `window`, `editor` or `command`, or threads: a measure of the whole text is asked
//! for here and made elsewhere.
//!
//! - The padding is in the drawn view alone ([`Buffer::drawn`]). The text, and all that reads it, has none.
//! - A column is as wide as its widest field, and no wider than [`MOST_CELLS`]: a wider field is cut there,
//!   and while it holds a cursor it is whole and pushes the rest of its own row along ([`cuts`]).
//! - **Columns do not jump.** Until the whole text is measured they have the widths of the lines that were
//!   lined up, which a few milliseconds end. From then on a column only grows, when a line to line up has a
//!   wider field, and a column of numbers stays one. Only a text read anew, another way to read it or the
//!   table shown again measure it afresh.

mod cuts;

use std::ops::Range;

use self::cuts::{Cut, Long, cut_between, cut_on};
use super::Buffer;
use crate::csv::{Cell, Form, GUESS_BYTES, Place, Separator, is_number};
use crate::display_map::{Clusters, DisplaySnapshot, MAX_HINT_BYTES, Pad, TabPoint, TabWidth};
use crate::rope::Rope;
use crate::selection::OffsetEdit;
use crate::syntax::MAX_CSV_BYTES;

/// The widest a column is, in cells.
pub const MOST_CELLS: usize = 40;

/// The most columns that are lined up. The fields past them follow as they are.
const MOST_COLUMNS: usize = 256;

/// The most text read to line up what windows show. Past it, the lines after show as written.
const MOST_READ: usize = 1 << 20;

/// The most lines that stay lined up while others join them.
const MOST_HELD: usize = 1000;

/// The longest field read for whether it is a number.
const LONGEST_NUMBER: usize = 64;

/// What is known of a column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Column {
    /// Its widest field, the name among them, at most [`MOST_CELLS`].
    cells: usize,
    /// Whether it has a field that is a number, and one that is none, its name left out.
    number: bool,
    other: bool,
}

impl Column {
    /// Whether its fields are at the right, as numbers are.
    fn is_numbers(self) -> bool {
        self.number && !self.other
    }

    /// Takes in a field of `cells` cells, which is a number if `number`, or neither where none is said.
    fn take(&mut self, cells: usize, number: Option<bool>) {
        self.cells = self.cells.max(cells.min(MOST_CELLS));
        self.number |= number == Some(true);
        self.other |= number == Some(false);
    }
}

/// A text to measure, and how it is read.
#[derive(Clone, Debug)]
pub struct Unmeasured {
    text: Rope,
    form: Form,
}

/// What is known of a buffer's table.
#[derive(Clone, Debug, Default)]
pub(super) struct Table {
    /// The person wants the text as written.
    as_written: bool,
    /// How the text was read for what follows.
    form: Option<Form>,
    columns: Vec<Column>,
    /// Whether the whole text was measured, and whether that was asked for.
    measured: bool,
    asked: bool,
    /// The lines that are lined up, in order and apart, at the revision they were, and where each column
    /// ended then.
    lines: Vec<Range<usize>>,
    revision: u64,
    layout: Vec<Laid>,
    /// Where the cursors are, in order, the fields on those lines that are too wide, and which of them hold a
    /// cursor.
    cursors: Vec<usize>,
    long: Vec<Long>,
    open: Vec<Long>,
}

/// Where a column ends, and whether its fields are at the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Laid {
    end: usize,
    right: bool,
}

/// A field, and the cells it takes on its first line and on its last, as it shows.
#[derive(Clone, Debug)]
struct Sized {
    cell: Cell,
    first: usize,
    last: usize,
    /// Whether it has more than one line.
    lines: bool,
    /// What is hidden of it, a line each.
    cuts: Vec<Cut>,
}

impl Buffer {
    /// Whether it shows as a table: read in columns, its lines not wrapped, and not wanted as written.
    pub fn shows_table(&self) -> bool {
        !self.table.as_written && self.can_show_table()
    }

    /// Whether it could show as one.
    pub fn can_show_table(&self) -> bool {
        !self.wraps && !self.is_internal() && self.columns().is_some()
    }

    /// The line of the row that names the columns of a table: the first that is no blank line, past one that
    /// names the separator. None where the first row is one of the others.
    pub(crate) fn names_line(&self) -> Option<usize> {
        let header = self.shows_table() && self.columns().is_some_and(|form| form.header);
        let first = header.then(|| self.cells(self.first_row(), GUESS_BYTES)?.next())??;
        Some(self.text.offset_to_point(first.row).row)
    }

    /// Shows it as a table, its columns measured afresh, or as written.
    pub fn show_as_table(&mut self, table: bool) {
        self.table = Table {
            as_written: !table,
            ..Table::default()
        };
    }

    /// Forgets what was measured, for a text that was read anew.
    pub(super) fn forget_columns(&mut self) {
        self.show_as_table(!self.table.as_written);
    }

    /// The text to measure, once for each way it is read: of a table, loaded whole and no larger than what
    /// is coloured. [`measure`] reads it, and [`Buffer::take_measured`] takes the answer.
    pub fn take_unmeasured(&mut self) -> Option<Unmeasured> {
        let form = self.columns().filter(|_| self.shows_table())?;
        self.read_as(form);
        let wanted =
            !self.table.asked && self.loading.is_none() && self.text.len() <= MAX_CSV_BYTES;
        wanted.then(|| {
            self.table.asked = true;
            Unmeasured {
                text: self.text.clone(),
                form,
            }
        })
    }

    /// Takes the columns of `text`, unless the buffer is read in another way by now. A text edited since
    /// keeps them, and each column that an edit made wider. Whether it took them.
    pub fn take_measured(&mut self, text: &Unmeasured, columns: Vec<Column>) -> bool {
        let wanted = self.table.form == Some(text.form) && self.table.asked && !self.table.measured;
        if wanted {
            self.table.columns = columns;
            self.table.measured = true;
            self.table.lines.clear();
        }
        wanted
    }

    /// Starts again if the text is read as another form than it was.
    fn read_as(&mut self, form: Form) {
        if self.table.form != Some(form) {
            self.table = Table {
                form: Some(form),
                ..Table::default()
            };
        }
    }

    /// Lines the fields of `lines` up, buffer lines in order and apart, or shows none lined up if it is no
    /// table. Whether what shows changed. Only the lines that are not lined up yet are read, unless one of
    /// them makes a column wider. A field too wide for a column is cut, unless one of `cursors`, those whose
    /// fields are open, is in it.
    pub(crate) fn line_up(&mut self, lines: &[Range<usize>], cursors: &[usize]) -> bool {
        let Some(form) = self.columns().filter(|_| self.shows_table()) else {
            self.table.lines.clear();
            return self.display.has_padding() && self.display.set_padding(0..usize::MAX, &[]);
        };
        self.read_as(form);
        if self.table.revision != self.revision {
            self.table.revision = self.revision;
            self.table.lines.clear();
            self.table.long.clear();
        }
        self.table.set_cursors(&self.text, cursors);
        let new = without(lines, &self.table.lines);
        if new.is_empty() {
            return false;
        }
        let display = self.display.snapshot();
        let rows = self.take_in(&display, form, &new);
        let layout = layout(&self.table.columns, form, self.tab_width());
        // A field that goes on past the lines read has others of its row on those around them.
        let alone = new
            .iter()
            .zip(&rows)
            .all(|(lines, cells)| self.holds(lines, cells));
        let held: usize = self.table.lines.iter().map(ExactSizeIterator::len).sum();
        let few = alone && layout == self.table.layout && (1..MOST_HELD).contains(&held);
        if few {
            let mut changed = false;
            for (lines, cells) in new.iter().zip(&rows) {
                let pads = self.padding(form, &layout, std::slice::from_ref(cells));
                changed |= self.display.set_padding(lines.clone(), &pads);
            }
            self.table.lines.extend(new);
            self.table.lines.sort_by_key(|lines| lines.start);
            return changed;
        }
        // The lines already lined up are read again, and may make a column wider still.
        let rows = match new == lines {
            true => rows,
            false => self.take_in(&display, form, lines),
        };
        self.table.keep_long(lines);
        self.table.layout = self::layout(&self.table.columns, form, self.tab_width());
        let pads = self.padding(form, &self.table.layout, &rows);
        self.table.lines = lines.to_vec();
        self.display.set_padding(0..usize::MAX, &pads)
    }

    /// Keeps the lines that an edit leaves lined up: all but those it wrote in, if it neither put nor took a
    /// line break, if the lines after are read as before, and if it is not in the first line, which may say
    /// how all are. `old` is the text before.
    pub(super) fn follow_table(&mut self, edits: &[OffsetEdit], old: &Rope) {
        if self.table.lines.is_empty() || self.table.revision + 1 != self.revision {
            return;
        }
        let Some(form) = self.table.form else {
            return;
        };
        let (mut taken, mut put) = (0, 0);
        let mut touched = Vec::with_capacity(edits.len());
        for edit in edits {
            let start = edit.start - taken + put;
            taken += edit.old_len;
            put += edit.new_len;
            let row = self.text.offset_to_point(start).row;
            let breaks = has_break(old, edit.start..edit.start + edit.old_len)
                || has_break(&self.text, start..start + edit.new_len);
            // Each line is the same one in both texts, as no line break came or went.
            if row == 0 || breaks || !leaves_alike(old, &self.text, row, form.separator) {
                return;
            }
            touched.push(row..row + 1);
        }
        // A long field that goes on in other lines may be cut anew in all.
        for lines in self.table.forget_long(&touched) {
            self.table.lines = without(&self.table.lines, &[lines]);
        }
        self.table.revision = self.revision;
    }

    /// Whether the fields of `cells` are on `lines` alone.
    fn holds(&self, lines: &Range<usize>, cells: &[Sized]) -> bool {
        let line = |offset| self.text.offset_to_point(offset).row;
        cells.iter().filter(|sized| sized.lines).all(|sized| {
            lines.start <= line(sized.cell.row) && line(sized.cell.range.end) < lines.end
        })
    }

    /// The fields on each of `lines`, with their widths, which the columns take in.
    fn take_in(
        &mut self,
        display: &DisplaySnapshot,
        form: Form,
        lines: &[Range<usize>],
    ) -> Vec<Vec<Sized>> {
        let rows: Vec<Vec<Sized>> = (lines.iter())
            .map(|lines| self.sized(display, form, (self.cells_on(lines), lines)))
            .collect();
        // The row that names the columns: the first that is no blank line. Once all was measured a value
        // turns no column.
        let names = (form.header && !self.table.measured)
            .then(|| self.cells(self.first_row(), GUESS_BYTES)?.next())
            .flatten()
            .map(|cell| cell.row);
        let mut long = Vec::new();
        for Sized {
            cell, first, cuts, ..
        } in rows.iter().flatten()
        {
            if !cuts.is_empty() {
                long.push(Long::of(&self.text, &cell.range));
            }
            if cell.column >= MOST_COLUMNS {
                continue;
            }
            let value = !self.table.measured && names != Some(cell.row) && !cell.range.is_empty();
            let number = value.then(|| self.is_number_at(&cell.range, form.separator));
            let columns = &mut self.table.columns;
            if columns.len() <= cell.column {
                columns.resize(cell.column + 1, Column::default());
            }
            columns[cell.column].take(*first, number);
        }
        self.table.set_long(&self.text, lines, long);
        rows
    }

    /// The fields of the rows on `lines`, as far as they are read.
    fn cells_on(&self, lines: &Range<usize>) -> Vec<Cell> {
        let count = self.text.line_count();
        let start = self.text.line_start(lines.start.min(count - 1));
        let end = match lines.end < count {
            true => self.text.line_start(lines.end),
            false => self.text.len() + 1,
        };
        let from = self.row_before(start);
        let most = start.saturating_sub(from) + MOST_READ;
        let cells = self.cells(from, most).into_iter().flatten();
        cells
            .skip_while(|cell| cell.range.end < start)
            .take_while(|cell| cell.range.start < end && cell.range.len() < MOST_READ)
            .collect()
    }

    /// `cells`, which follow one another and are on `on`, with the cells each takes.
    fn sized(
        &self,
        display: &DisplaySnapshot,
        form: Form,
        (cells, on): (Vec<Cell>, &Range<usize>),
    ) -> Vec<Sized> {
        // Where the field before ends, and the row it is in: the next starts past what parts them.
        let mut before: Option<(usize, usize, usize)> = None;
        (cells.into_iter())
            .map(|cell| {
                let end = display.buffer_point(cell.range.end);
                let start = match before {
                    Some((row, line, column)) if row == cell.row => match form.separator {
                        Separator::Tab => (line, self.tab_width().next_stop(column)),
                        _ => (line, column + 1),
                    },
                    _ => {
                        let start = display.buffer_point(cell.range.start);
                        (start.row, start.column)
                    }
                };
                before = Some((cell.row, end.row, end.column));
                let lines = start.0 != end.row;
                let (first, last) = if lines {
                    let line_end = display.buffer_point(self.text.line_end(start.0));
                    (line_end.column.saturating_sub(start.1), end.column)
                } else {
                    let cells = end.column.saturating_sub(start.1);
                    (cells, cells)
                };
                let cuts = if lines {
                    let rows = start.0.max(on.start)..(end.row + 1).min(on.end);
                    rows.filter_map(|row| cut_on((&self.text, display), &cell.range, row))
                        .collect()
                } else {
                    let from = TabPoint::new(start.0, start.1);
                    (cut_between(display, cell.range.clone(), from, end.column).into_iter())
                        .collect()
                };
                Sized {
                    cell,
                    first,
                    last,
                    lines,
                    cuts,
                }
            })
            .collect()
    }

    fn is_number_at(&self, range: &Range<usize>, separator: Separator) -> bool {
        if range.len() > LONGEST_NUMBER {
            return false;
        }
        let field: String = self.text.chunks_in_range(range.clone()).collect();
        !field.contains('\n') && is_number(field.as_bytes(), separator)
    }

    /// The padding of `rows`, whose columns are laid out as `layout` says.
    fn padding(&self, form: Form, layout: &[Laid], rows: &[Vec<Sized>]) -> Vec<Pad> {
        let mut pads = Vec::new();
        let separator = form.separator.byte();
        for cells in rows {
            let mut column = 0;
            for (index, sized) in cells.iter().enumerate() {
                let Sized { cell, last, .. } = sized;
                let cuts = match self.table.is_open(&cell.range) {
                    true => &[][..],
                    false => &sized.cuts[..],
                };
                // Its last line's, if that one is cut.
                let ends = cuts.last().filter(|_| *last > MOST_CELLS);
                let last = ends.map_or(*last, |cut| cut.cells);
                if cell.column == 0 {
                    column = 0;
                }
                // What goes on past a line break starts at the edge.
                let start = if sized.lines { 0 } else { column };
                let laid = layout.get(cell.column);
                let mut end = laid.map_or(0, |laid| laid.end).max(start + last);
                // A tab then takes the one cell up to the next stop.
                if form.separator == Separator::Tab {
                    end = before_stop(end, self.tab_width());
                }
                let blanks = (end - start - last).min(MAX_HINT_BYTES);
                let parted = match cells.get(index + 1) {
                    Some(next) => next.cell.row == cell.row,
                    None => self.text.byte_at(cell.range.end) == Some(separator),
                };
                let right = laid.is_some_and(|laid| laid.right) && !sized.lines;
                let before = right && !cell.range.is_empty();
                if before && blanks > 0 {
                    pads.push(Pad {
                        offset: cell.range.start,
                        cells: blanks,
                        separator: false,
                        hides: 0,
                    });
                }
                pads.extend(cuts.iter().map(|cut| cut.pad()));
                if parted {
                    pads.push(Pad {
                        offset: cell.range.end,
                        cells: if before { 0 } else { blanks },
                        separator: true,
                        hides: 0,
                    });
                }
                column = end + 1;
            }
        }
        pads
    }
}

/// Whether `range` of `text` has a line break.
fn has_break(text: &Rope, range: Range<usize>) -> bool {
    (text.chunks_in_range(range)).any(|text| text.contains(['\n', '\r']))
}

/// Whether line `row` of `old` and of `new` leave the lines after them read alike, wherever the line starts:
/// at a row's start or in a quoted field. A quote opens a field by what is before it, so that an edit can
/// turn one that it does not touch. Not for a line too long to read at a key.
fn leaves_alike(old: &Rope, new: &Rope, row: usize, separator: Separator) -> bool {
    let after = |text: &Rope| {
        let range = text.line_start(row)..text.line_start(row + 1);
        (range.len() <= GUESS_BYTES).then(|| {
            [Place::Start, Place::Quoted].map(|from| {
                let chunks = text.chunks_in_range(range.clone());
                chunks.fold(from, |place, text| {
                    place.past(text.as_bytes(), Some(separator))
                })
            })
        })
    };
    let before = after(old);
    before.is_some() && before == after(new)
}

/// What of `lines` is in none of `others`, each in order and apart.
fn without(lines: &[Range<usize>], others: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut left = Vec::new();
    for lines in lines {
        let mut start = lines.start;
        for other in others {
            if other.end <= start || other.start >= lines.end {
                continue;
            }
            if start < other.start {
                left.push(start..other.start);
            }
            start = other.end;
        }
        if start < lines.end {
            left.push(start..lines.end);
        }
    }
    left
}

/// The last column before a tab stop that is at `column` or past it.
fn before_stop(column: usize, tab_width: TabWidth) -> usize {
    tab_width.next_stop(column) - 1
}

/// Where each of `columns` ends, with one cell for what parts it from the next, and at which side it is.
fn layout(columns: &[Column], form: Form, tab_width: TabWidth) -> Vec<Laid> {
    let mut start = 0;
    (columns.iter())
        .map(|column| {
            let mut end = start + column.cells;
            if form.separator == Separator::Tab {
                end = before_stop(end, tab_width);
            }
            start = end + 1;
            Laid {
                end,
                right: column.is_numbers(),
            }
        })
        .collect()
}

/// The columns of the whole of `text`. It reads each byte once, and runs off the UI thread.
pub fn measure(text: &Unmeasured) -> Vec<Column> {
    let Unmeasured { text, form } = text;
    let separator = form.separator;
    let mut columns: Vec<Column> = Vec::new();
    let (mut place, mut column) = (Place::Start, 0);
    // The field being read, up to its first line break, and whether it is past that.
    let (mut field, mut broken) = (Vec::new(), false);
    // The row that names the columns is the first that is no blank line, past one that names the separator.
    let mut names = form.header;
    let first = super::cells::first_row_of(text);
    let chunks = text.chunks_in_range(first..text.len()).map(str::as_bytes);
    let bytes = chunks.flatten().chain(std::iter::once(&b'\n'));
    for (at, &byte) in (first..).zip(bytes) {
        let quoted = place == Place::Quoted && at < text.len();
        // The text's end is the end of its last field, a quoted one that was never closed too.
        place = match at < text.len() {
            true => place.past(&[byte], Some(separator)),
            false => Place::Start,
        };
        if quoted || place != Place::Start {
            broken |= byte == b'\n';
            if !broken {
                field.push(byte);
            }
            continue;
        }
        let row_ends = byte == b'\n';
        if row_ends && !broken && field.last() == Some(&b'\r') {
            field.pop();
        }
        let blank = row_ends && column == 0 && field.is_empty();
        if !blank && column < MOST_COLUMNS {
            if columns.len() <= column {
                columns.resize(column + 1, Column::default());
            }
            let said = !names && (broken || !field.is_empty());
            let number = said
                .then(|| !broken && field.len() <= LONGEST_NUMBER && is_number(&field, separator));
            columns[column].take(cells_of(&field), number);
        }
        names &= !row_ends || blank;
        column = if row_ends { 0 } else { column + 1 };
        field.clear();
        broken = false;
    }
    columns
}

/// The cells `field` takes.
fn cells_of(field: &[u8]) -> usize {
    if field.iter().all(|byte| (b' '..=b'~').contains(byte)) {
        return field.len();
    }
    let text = String::from_utf8_lossy(field);
    Clusters::new(&text).map(|(_, _, _, cells)| cells).sum()
}

#[cfg(test)]
mod tests;
