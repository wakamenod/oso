//! The field of a table that a window shows whole, though it is wider than a column may be (ADR 0384, step 5):
//! which it is, where it is drawn, and what is at a place in it.
//!
//! Must not depend on: `command` or `keymap`.
//!
//! - A field too wide for its column is cut until it is opened: by [`Editor::toggle_field`], by what is
//!   written in it, or by a search that finds something in what is hidden. Each window has one open at most,
//!   and closes it as its first cursor leaves it.
//! - The table's row has it cut still. It is drawn over that, and over the rows its further lines add.

use std::ops::Range;

use crate::buffer::{BufferId, MOST_CELLS};
use crate::display_map::wrap_map::MIN_COLUMNS;
use crate::display_map::{DisplayPoint, DisplaySnapshot};
use crate::editor::{Editor, MatchCells};
use crate::frame::{self, CellRect};
use crate::selection::OffsetEdit;
use crate::sum_tree::Bias;
use crate::window::{OpenField, OpenLines, Screen, WindowId};

/// The fewest cells across it has, in a window narrower than that too: as rows break.
const FEWEST_CELLS: usize = MIN_COLUMNS;

/// Where an open field is drawn over the text area of its window.
pub struct FieldBox {
    /// Its cells in view: a row for each of its lines there.
    pub area: CellRect,
    /// Its text, with a blank for the rest of its line: what its [`Screen`] is a view of.
    pub text: DisplaySnapshot,
}

impl Editor {
    /// Opens the field at the selected window's cursor if it is too wide for its column, so that the window
    /// shows all of it, or closes it. Whether there was one to open or close: not with several cursors. One too
    /// long to open stays cut, and it says so.
    pub fn toggle_field(&mut self) -> bool {
        let (window, buffer) = self.current_mut();
        let cursor = window.selections.primary().cursor;
        let one = window.selections.len() == 1;
        let Some(field) = one.then(|| buffer.long_line(cursor)).flatten() else {
            return false;
        };
        let open = window.open_field_mut();
        open.start = match open.start {
            Some(_) => None,
            None => Some(field.start),
        };
        if open.start.is_some() {
            self.line_up_tables();
            if self.window().open_field().start.is_none() {
                self.echo("This field is too long to open; M-x csv-toggle-table shows the text as written");
            }
        }
        true
    }

    /// Opens the field at the selected window's cursor if it is cut.
    pub(super) fn open_field_here(&mut self) {
        let (window, buffer) = self.current_mut();
        let field = buffer.long_line(window.selections.primary().cursor);
        window.open_field_mut().start = field.map(|field| field.start);
    }

    /// Opens the field that `found`, a match in the selected window that its cursor went to, is in, if that
    /// is cut before the match's end.
    pub(in crate::editor) fn open_field_for(&mut self, found: &Range<usize>) {
        let (window, buffer) = self.current_mut();
        if buffer.is_cut_off(found) {
            let field = buffer.long_line(window.selections.primary().cursor);
            window.open_field_mut().start = field.map(|field| field.start);
        }
    }

    pub(in crate::editor) fn open_fields_follow(
        &mut self,
        id: BufferId,
        steps: &[Vec<OffsetEdit>],
    ) {
        for window in self.windows.iter_mut().filter(|it| it.buffer() == id) {
            for edits in steps {
                window.open_field_mut().follow(edits);
            }
        }
    }

    /// Closes each window's open field that its cursor left, opens the one the selected window's cursor is in
    /// if something was written there, and breaks them into lines. Whether what shows changed.
    pub(super) fn lay_out_open_fields(&mut self) -> bool {
        let mut changed = false;
        for index in 0..self.windows.len() {
            let window = &self.windows[index];
            let was = window.open_field();
            if *was == OpenField::default() {
                continue;
            }
            let cursor = window.selections.primary().cursor;
            let buffer = self.buffer(window.buffer());
            let field = buffer.and_then(|buffer| buffer.long_line(cursor));
            let written = (was.written.clone()).filter(|_| index == self.selected);
            // With several cursors the others would be hidden under it.
            let one = window.selections.len() == 1;
            let open = field.filter(|field| {
                let wrote =
                    written.is_some_and(|at| at.start <= field.end && field.start <= at.end);
                one && (wrote || was.start == Some(field.start))
            });
            let preedit = (self.inline_preedit()).filter(|_| self.shows_preedit(window.id()));
            let width = MOST_CELLS.min(window.size().columns.max(FEWEST_CELLS));
            let lines = open.zip(buffer).and_then(|(field, buffer)| {
                let preedit = preedit.map(|preedit| (cursor, preedit));
                OpenLines::lay_out(&buffer.drawn(), field, width, preedit)
            });
            let now = OpenField {
                start: lines.as_ref().map(OpenLines::from),
                written: None,
                lines,
            };
            changed |= now.lines != was.lines;
            *self.windows[index].open_field_mut() = now;
        }
        changed
    }

    /// The text of the field that the window `id` shows whole.
    pub(in crate::editor) fn open_field_of(&self, id: WindowId) -> Option<Range<usize>> {
        let lines = self.window_by_id(id)?.open_field().lines.as_ref()?;
        Some(lines.text())
    }

    /// Whether what an input method composes shows in the text of the window `id`.
    fn shows_preedit(&self, id: WindowId) -> bool {
        id == self.windows[self.selected].id() && self.prompts.is_empty()
    }

    /// Where the field that the tiled window `id` shows whole is, and its lines in view, into `out`: over the
    /// window's rows, whose text has it cut (ADR 0384). None if it has none open, or none of it is in view.
    pub fn field_box(&self, id: WindowId, out: &mut Screen) -> Option<FieldBox> {
        let (window, buffer, regions) = self.window_in_tree(id)?;
        let (display, heights) = (buffer.drawn(), self.row_heights());
        let rows = window.rows(&display);
        let open = rows.open()?;
        let (top, shown) = window.shown_rows(&display, heights);
        let first = open.line();
        let lines =
            top.saturating_sub(first)..(open.added() + 1).min((top + shown).saturating_sub(first));
        let (columns, left) = (open.columns(), window.scroll().left);
        let skipped = left.saturating_sub(columns.start);
        let column = columns.start.saturating_sub(left);
        let across = (columns.len().saturating_sub(skipped))
            .min(regions.text.columns.saturating_sub(column));
        if lines.is_empty() || across == 0 {
            return None;
        }
        let area = CellRect {
            row: regions.text.row + first + lines.start - top,
            column: regions.text.column + column,
            rows: lines.len(),
            columns: across,
        };
        let text = display.field_alone(open.end());
        let cursor = window.selections.primary().cursor;
        let preedit = self.inline_preedit().filter(|_| self.shows_preedit(id));
        let preedit = preedit.map(|preedit| (cursor, preedit));
        out.fill_field((open, &text), (lines, skipped, across), (preedit, heights));
        Some(FieldBox { area, text })
    }

    /// The offset under column `column` of row `row` of the text area of the window `id`, if its open field is
    /// there.
    pub(in crate::editor) fn field_offset_at(
        &self,
        id: WindowId,
        (row, column): (usize, usize),
    ) -> Option<usize> {
        let mut screen = Screen::default();
        let FieldBox { area, text } = self.field_box(id, &mut screen)?;
        let region = self.regions(id)?.text;
        let row = (region.row + row).checked_sub(area.row)?;
        let column = (region.column + column).checked_sub(area.column)?;
        let shown = screen.rows().get(row).filter(|_| column < area.columns)?;
        let column = (screen.origin(shown) + column).min(shown.end_column.saturating_sub(1));
        let at = text.display_point_to_offset(DisplayPoint::new(shown.line, column), Bias::Left);
        Some(
            at.min(
                self.window_by_id(id)?
                    .rows(&self.shown(self.window_by_id(id)?).drawn())
                    .open()?
                    .end(),
            ),
        )
    }

    /// The cells of a search's hits in the open field of the window `id`, drawn at `place` as `screen` shows it.
    pub fn field_match_cells(
        &self,
        id: WindowId,
        (place, screen): (&FieldBox, &Screen),
        cells: &mut MatchCells,
    ) {
        let over = (place.area, &place.text);
        self.isearch_cells_over(id, screen, Some(over), cells);
        self.replace_cells_over(id, screen, Some(over), cells);
    }

    /// The cells of the region in it.
    pub fn field_region_cells(
        &self,
        id: WindowId,
        (place, screen): (&FieldBox, &Screen),
        out: &mut Vec<CellRect>,
    ) {
        out.clear();
        if let Some((window, ..)) = self.selected_in_tree(id) {
            frame::region_cells(place.area, screen, &place.text, &window.selections, out);
        }
    }
}

#[cfg(test)]
mod tests;
