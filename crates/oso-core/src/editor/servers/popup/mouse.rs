//! The completion popup under the mouse (ADR 0269, step 2), as Corfu's: a click on a row
//! inserts it, and the wheel over the popup scrolls its rows.
//!
//! Must not depend on: `command`, `keymap` or the host; the host says which row was pressed
//! and how far the wheel turned.
//!
//! - A click selects its row and inserts it as `TAB` does, as one undo step of its own, with its
//!   resolve asked for after if it was not asked yet, as a preview's commit does (ADR 0238).
//! - The wheel moves the rows shown, never past the first or the last, and the selection stays
//!   among them, as point stays in a window's view; the preview follows the selection.

use crate::buffer::EditError;

use super::super::super::Editor;
use super::COMPLETION_POPUP_ROWS;
use super::insert::Part;

impl Editor {
    /// Inserts the `row`th row the completion popup shows, counted from its first in view, as
    /// `TAB` would with that row selected, and closes the popup (ADR 0269).
    ///
    /// # Errors
    ///
    /// The edit's [`EditError`], or `None` with no popup open or no such row.
    pub fn completion_popup_click(&mut self, row: usize) -> Result<(), Option<EditError>> {
        let popup = self.servers.popup.as_mut().ok_or(None)?;
        let place = popup.matched.top() + row;
        if row >= COMPLETION_POPUP_ROWS || place >= popup.matched.len() {
            return Err(None);
        }
        popup.matched.select(place);
        // The row goes in itself, not the one previewed before.
        self.servers.preview = None;
        self.begin_undo_group();
        let inserted = self.insert_then_resolve(Part::Whole);
        self.end_undo_group();
        inserted
    }

    /// Scrolls the completion popup's rows by `rows`, down the list for a positive `rows`, the
    /// selection kept among those shown (ADR 0269). False with no popup open, or none moved.
    pub fn scroll_completion_popup(&mut self, rows: isize) -> bool {
        let revision = self.current().1.revision();
        let Some(popup) = self.servers.popup.as_mut() else {
            return false;
        };
        let selected = popup.matched.selected();
        let moved = popup.matched.scroll(rows, COMPLETION_POPUP_ROWS);
        if popup.matched.selected() != selected {
            popup.moved = Some(revision);
        }
        if moved {
            self.fit_completion_preview();
        }
        moved
    }
}

#[cfg(test)]
mod tests;
