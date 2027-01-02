//! A buffer that lists the rows of another one's table, in another order or some of them (ADR 0384, step 7): the
//! lines of the file they are from, and the arrow at the name of the column they are sorted by.
//!
//! Must not depend on: `window`, `editor` or `command`. What is listed, and when, `editor` has.
//!
//! - It is an internal buffer, read-only, in CSV mode and with its colours.
//! - The arrow is in the drawn view alone, as the padding is. A name too wide for it has none.

use std::sync::Arc;

use super::{Column, MOST_CELLS, Sized};
use crate::buffer::{Buffer, Mode};
use crate::csv::{Direction, Form, GUESS_BYTES, Listed};
use crate::display_map::Arrow;
use crate::rope::Rope;

/// The rows a list shows, and the text they are from.
pub(crate) struct ListRows {
    pub(crate) listed: Listed,
    pub(crate) source: Rope,
}

/// How a table's text is read, and how wide its columns are.
pub(crate) struct Widths(Form, Vec<Column>);

/// What is known of a list.
#[derive(Clone, Default)]
pub(super) struct List {
    /// None until the first rows are there.
    rows: Option<Arc<ListRows>>,
    /// By which column, from 0, and which way.
    sorted: Option<(usize, Direction)>,
}

impl std::fmt::Debug for List {
    /// Leaves out the rows.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("List").finish_non_exhaustive()
    }
}

impl ListRows {
    /// The line in its file, from 1, of the list's line `line`, from 0: none past the last row.
    fn line_number(&self, line: usize) -> Option<usize> {
        let text = &self.listed.text;
        let start = text.line_start(line);
        match self.listed.row_at(start) {
            Some((row, from)) => {
                let first = text.offset_to_point(row.start).row;
                Some(self.source.offset_to_point(from).row + line - first + 1)
            }
            // What is before the rows is as the file has it.
            None => (start < self.listed.head()).then_some(line + 1),
        }
    }
}

impl Buffer {
    /// An empty list named `name` for the rows of `table`'s, read as that one is and with its columns' widths.
    pub(crate) fn list_of(name: String, table: &Self, form: Form) -> Self {
        let mut list = Self::review_side(name);
        list.set_internal_mode(Mode::Csv);
        list.wraps = false;
        list.table.list = Some(List::default());
        list.read_list_as(form);
        if let Some(widths) = table.widths() {
            list.take_widths(widths);
        }
        list
    }

    /// How wide the columns of its whole text are, once that was measured.
    pub(crate) fn widths(&self) -> Option<Widths> {
        let table = &self.table;
        let columns = table.measured.then(|| table.columns.clone())?;
        Some(Widths(table.form?, columns))
    }

    /// Gives a list's columns the widths of its table's, so that it has none to measure.
    pub(crate) fn take_widths(&mut self, Widths(form, columns): Widths) {
        let table = &mut self.table;
        (table.form, table.columns) = (Some(form), columns);
        (table.measured, table.asked) = (true, true);
        table.lines.clear();
    }

    /// Says how a list's text is read.
    pub(crate) fn read_list_as(&mut self, form: Form) {
        self.choose_separator(Some(form.separator));
        self.set_column_names(form.header);
    }

    /// Whether it lists the rows of another buffer's table.
    pub fn is_table_list(&self) -> bool {
        self.table.list.is_some()
    }

    /// The rows it shows, if it is a list and they are there.
    pub(crate) fn list_rows(&self) -> Option<&Arc<ListRows>> {
        self.table.list.as_ref()?.rows.as_ref()
    }

    /// Says what a list shows from now on, and by which column it is sorted. The rows before, for the caller to
    /// free.
    pub(crate) fn set_list_rows(
        &mut self,
        rows: Arc<ListRows>,
        sorted: Option<(usize, Direction)>,
    ) -> Option<Arc<ListRows>> {
        self.table.lines.clear();
        let list = self.table.list.as_mut()?;
        list.sorted = sorted;
        list.rows.replace(rows)
    }

    /// The number of its line `line`, from 0, for a person: in a list that of the line in its file, and none past
    /// its last row.
    pub(crate) fn line_number(&self, line: usize) -> Option<usize> {
        match &self.table.list {
            Some(list) => list.rows.as_ref()?.line_number(line),
            None => Some(line + 1),
        }
    }

    /// The most that [`Self::line_number`] says.
    pub(crate) fn most_line_number(&self) -> usize {
        let rows = self.list_rows();
        rows.map_or(&self.text, |rows| &rows.source).line_count()
    }

    /// Puts the arrow after the name of the column that a list is sorted by, if it is among `rows`.
    pub(super) fn put_arrow(&self, rows: &mut [Vec<Sized>]) {
        let Some((column, direction)) = self.table.list.as_ref().and_then(|list| list.sorted)
        else {
            return;
        };
        let header = self.columns().is_some_and(|form| form.header);
        let first = header.then(|| self.cells(self.first_row(), GUESS_BYTES)?.next());
        let Some(names) = first.flatten().map(|cell| cell.row) else {
            return;
        };
        let name = (rows.iter_mut().flatten())
            .find(|sized| sized.cell.row == names && sized.cell.column == column);
        if let Some(name) =
            name.filter(|name| !name.lines && name.last + Arrow::CELLS <= MOST_CELLS)
        {
            name.first += Arrow::CELLS;
            name.last += Arrow::CELLS;
            name.arrow = Some(match direction {
                Direction::Up => Arrow::Up,
                Direction::Down => Arrow::Down,
            });
        }
    }
}
