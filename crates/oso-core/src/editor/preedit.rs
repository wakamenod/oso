//! What an input method is composing (ADR 0069): where it is drawn and where its candidates go,
//! at the selected window's cursor, or in isearch on its line (ADR 0158).
//!
//! Must not depend on: `command`, `keymap`, or the window layer.

use super::Editor;
use crate::display_map::Preedit;
use crate::display_map::wrap_map::RowHeights;
use crate::frame::{PixelGrid, PixelRect};
use crate::minibuffer::Prompt;
use crate::motion;

impl Editor {
    /// Where the selected window's primary cursor is on the surface, in physical
    /// pixels, for the OS's input method to place its candidate window: its cells across, its
    /// row's pixels down, as the window's screen places the row (ADR 0246), cut to the text area
    /// where its top or bottom cuts the row. `None` if it is out of view. In isearch, where its
    /// string goes on, in the search card under toasts or on the echo row (ADR 0158, ADR 0301).
    pub fn cursor_area(&self, grid: PixelGrid) -> Option<PixelRect> {
        if self.isearch().is_some() {
            let (cell, grid, _) = self.search_cell(grid)?;
            return Some(grid.rect(cell));
        }
        let (window, buffer) = self.current();
        let display = buffer.drawn();
        let point = window.cursor_point(&display);
        let cells = motion::cursor_cells(&display, point);
        // With a preedit, its start: the cursor's cell with the preedit laid out (ADR 0104).
        let heights = self.row_heights();
        let place = window.cursor_px((&display, heights), self.preedit.as_ref())?;
        let region = self.selected_region();
        // On the window's own grid under cards, or the floats' (ADR 0298).
        let grid = self.selected_grid(grid);
        // In its row's cells, a scaled line's wider (ADR 0246).
        let (columns, width) = row_cells(grid, region.columns, place.scaled, heights);
        let start = point.column.max(place.origin);
        let shown_end = (place.origin.saturating_add(columns)).saturating_sub(place.lead);
        let end = (point.column.saturating_add(cells.max(1))).min(shown_end);
        if place.row >= region.rows || start >= end {
            return None;
        }
        let area = grid.rect(region);
        let cells = PixelRect {
            x: area.x + (place.lead + start - place.origin) as f32 * width,
            width: (end - start) as f32 * width,
            ..area
        };
        Some(on_row(cells, (place.top, place.height), area))
    }

    /// Where the composition is drawn, for the input method (ADR 0077): the rectangle of its
    /// first cell as the window now scrolls, on its row's pixels (ADR 0246), in physical pixels, and into `out`, emptied
    /// first, the x of each of its characters from that cell's left, then of its end, each
    /// kept inside the text area. `None`, with `out` empty, with no composition, one whose row
    /// is out of view, or one too long to place.
    pub fn preedit_layout(&self, grid: PixelGrid, out: &mut Vec<f32>) -> Option<PixelRect> {
        out.clear();
        let preedit = self.preedit.as_ref()?;
        if self.isearch().is_some() {
            let (cell, grid, line) = self.search_cell(grid)?;
            let first = grid.rect(cell);
            let [right, _] = grid.cell(0, (line.column + line.columns) as i64);
            preedit.char_positions(grid.cell_width(), out);
            for position in out.iter_mut() {
                *position = position.min(right - first.x);
            }
            return (!out.is_empty()).then_some(first);
        }
        let (window, buffer) = self.current();
        let display = buffer.drawn();
        let point = window.cursor_point(&display);
        // Where it starts as its line is laid out with it in (ADR 0104). A preedit that wraps
        // keeps one rectangle, its start's, for now.
        let region = self.selected_region();
        let heights = self.row_heights();
        let place = window
            .cursor_px((&display, heights), Some(preedit))
            .filter(|place| place.row < region.rows)?;
        let grid = self.selected_grid(grid);
        // In its row's cells, a scaled line's wider (ADR 0246).
        let (columns, width) = row_cells(grid, region.columns, place.scaled, heights);
        // Left of the text area when its start is scrolled off; past a line's prefix.
        let column = place.lead as i64 + point.column as i64 - place.origin as i64;
        let area = grid.rect(region);
        let x = area.x + column as f32 * width;
        let row = on_row(PixelRect { x, ..area }, (place.top, place.height), area);
        preedit.char_positions(width, out);
        if out.is_empty() {
            return None;
        }
        let (left, right) = (area.x, area.x + columns as f32 * width);
        for position in out.iter_mut() {
            *position = position.clamp(left - x, right - x);
        }
        // Its first cell, on its row.
        Some(PixelRect { width, ..row })
    }

    /// What an input method is composing in the selected window's text: none in isearch, whose
    /// line shows it (ADR 0158).
    pub(super) fn inline_preedit(&self) -> Option<&Preedit> {
        self.preedit.as_ref().filter(|_| self.isearch().is_none())
    }

    /// What the window at `index` follows as drawn in its line, out of the editor while the
    /// window is borrowed: the preedit, which the caller puts back, or else a copy of the
    /// completion popup's preview (ADR 0238). Only in the selected window; no preedit in
    /// isearch, whose line shows it.
    pub(super) fn preedit_out(&mut self, index: usize) -> (Option<Preedit>, Option<Preedit>) {
        if index != self.selected {
            return (None, None);
        }
        let preview = (self.preedit.is_none())
            .then(|| self.completion_preview().cloned())
            .flatten();
        let preedit = (self.isearch().is_none())
            .then(|| self.preedit.take())
            .flatten();
        (preedit, preview)
    }

    /// What an input method is composing, if anything (ADR 0069).
    pub fn preedit(&self) -> Option<&Preedit> {
        self.preedit.as_ref()
    }

    /// Shows `preedit` at the selected window's primary cursor, or none, and follows
    /// it, or in isearch on its line, where the view stays (ADR 0158). A preedit with no text
    /// is none. Returns whether the view moved.
    pub fn set_preedit(&mut self, preedit: Option<Preedit>) -> bool {
        let preedit = preedit.filter(|preedit| !preedit.text().is_empty());
        // The person typing through an input method commits a completion's preview first, so
        // that the composition goes on after it, as typed text does (ADR 0238).
        if preedit.is_some() && self.preedit.is_none() {
            self.commit_completion_preview();
        }
        self.preedit = preedit;
        if self.preedit.is_none() {
            self.preedit_withheld = false;
        } else if self.prompt_in_float() {
            // It is composed over a list that may be withheld from agents.
            self.preedit_withheld |= (self.prompt()).is_some_and(Prompt::around_secret);
        }
        self.note_secret_shown();
        self.answer_composed();
        self.isearch().is_none() && self.follow_cursor()
    }

    /// Whether the composition was open while a buffer that may hold secrets was shown, so the
    /// control socket leaves it out until it ends.
    pub fn preedit_withheld(&self) -> bool {
        self.preedit_withheld
    }
}

/// `cells`, a row's cells on the text `area`'s first row, moved to the row `top` pixels below the
/// area's top and `height` tall (ADR 0246), and kept inside the area: a row the window's top or
/// bottom cuts gives the part that shows.
fn on_row(cells: PixelRect, (top, height): (i64, u32), area: PixelRect) -> PixelRect {
    let y = area.y + top as f32;
    let (start, end) = (y.max(area.y), (y + height as f32).min(area.y + area.height));
    PixelRect {
        y: start.min(end),
        height: (end - start).max(0.0),
        ..cells
    }
}

/// The cells a row of a text area `columns` wide holds, and a cell's width in pixels: a scaled
/// line's if `scaled`, as many as fit the area's pixels (ADR 0246).
fn row_cells(grid: PixelGrid, columns: usize, scaled: bool, heights: RowHeights) -> (usize, f32) {
    match scaled {
        true => (heights.columns(columns).scaled, grid.scaled_cell()[0]),
        false => (columns, grid.cell_width()),
    }
}
