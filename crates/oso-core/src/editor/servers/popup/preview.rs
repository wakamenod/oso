//! The completion popup's preview (ADR 0238, (b)), as Corfu's `corfu-preview-current`
//! `insert`: while the selected row is not the first, the text that row would insert is drawn
//! in place of what it replaces, at the primary cursor only, as an input method's preedit is.
//! It is no edit: the buffer's text, its modified flag, its undo list and what an agent reads
//! stay as they are.
//!
//! Must not depend on: `command`, `keymap` or the host; the host says which commands commit it.
//!
//! - It is worked out after the popup opens, moves or follows the word, and is drawn only while
//!   the popup, its selected row, the buffer's revision and the primary cursor are still those
//!   it was worked out for, in the selected window with no prompt or isearch open.
//! - A row whose text replaces more than what is before the cursor on its line, or holds a line
//!   break, shows none: a preview hides only the cells before the cursor.
//! - Of a snippet with stops the name alone shows, and goes in by a key not the popup's own, as the
//!   typing goes on right after it (ADR 0379).
//! - A row that takes in the value it stands on is drawn over the value too. With stops to fill in it, or
//!   a snippet of the person's own (ADR 0383),
//!   shows none, and another key puts in nothing, as its name alone would lose the value.
//! - Committing it inserts what it shows as `TAB` does, as one undo step of its own, with its resolve
//!   asked for after if it was not asked yet. Closing the popup any other way takes it away.

use std::fmt;

use super::super::super::Editor;
use super::insert::{Part, char_at};
use crate::display_map::Preedit;
use crate::window::WindowId;

/// The selected row's text drawn in place of the word, and what it was worked out for.
pub(in crate::editor) struct Preview {
    window: WindowId,
    serial: u64,
    place: usize,
    revision: u64,
    cursor: usize,
    preedit: Preedit,
}

impl fmt::Debug for Preview {
    /// Leaves out the text: it is the buffer's to be (ADR 0028).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Preview")
            .field("place", &self.place)
            .finish_non_exhaustive()
    }
}

impl Editor {
    /// The completion popup's preview, while it shows (ADR 0238): the text its selected row
    /// would insert, drawn at the primary cursor over the word it replaces. None while the
    /// first row is selected.
    pub fn completion_preview(&self) -> Option<&Preedit> {
        let preview = self.servers.preview.as_ref()?;
        let popup = self.servers.popup.as_ref()?;
        let (window, buffer) = self.current();
        let same = window.id() == preview.window
            && popup.window == preview.window
            && popup.serial == preview.serial
            && popup.matched.selected() == Some(preview.place)
            && buffer.revision() == preview.revision
            && window.selections.primary().cursor == preview.cursor
            && self.prompts.is_empty()
            && self.isearch().is_none();
        same.then_some(&preview.preedit)
    }

    /// Inserts the previewed row, as `TAB` would, as one undo step of its own, and closes the
    /// popup: for a command of the person's that is not the popup's own (ADR 0238). Nothing
    /// without a preview.
    pub fn commit_completion_preview(&mut self) {
        if self.completion_preview().is_none() {
            return;
        }
        self.servers.preview = None;
        self.begin_undo_group();
        self.insert_resolving_after(Part::Shown);
        self.end_undo_group();
    }

    /// Works out the preview for the popup as it is now.
    pub(super) fn fit_completion_preview(&mut self) {
        self.servers.preview = self.make_preview();
    }

    fn make_preview(&self) -> Option<Preview> {
        let popup = self.servers.popup.as_ref()?;
        // A choice's list may open at any row, the one that is there already.
        let moved = !popup.choice || popup.moved == Some(self.current().1.revision());
        let place =
            (popup.matched.selected()).filter(|&place| moved && (place > 0 || popup.choice))?;
        let item = popup.matched.item_at(place)?;
        let insert = popup.inserts.get(item)?;
        let (range, own, fills) = (insert.range, insert.own, insert.fills());
        let (window, buffer) = self.current();
        if window.id() != popup.window || !self.prompts.is_empty() || self.isearch().is_some() {
            return None;
        }
        let cursor = window.selections.primary().cursor;
        let at = |place: usize| popup.followed.get(place).copied();
        let (from, to) = match range {
            Some((from, to)) => (at(from)?, at(to)?),
            None => (at(popup.start)?, cursor),
        };
        let value = self.value_start(popup, item, &(from..to.max(cursor)));
        if (value.is_some() || own) && fills {
            return None;
        }
        let from = value.unwrap_or(from);
        let mut shown = insert.shown();
        if !fills && insert.ended_by(char_at(buffer.text(), to.max(cursor))) {
            shown = shown.strip_suffix(';').unwrap_or(shown);
        }
        if from > cursor || to > cursor || shown.contains('\n') {
            return None;
        }
        let display = buffer.drawn();
        let start = display.offset_to_display_point(from);
        let end = display.offset_to_display_point(cursor);
        if start.row != end.row {
            return None;
        }
        Some(Preview {
            window: window.id(),
            serial: popup.serial,
            place,
            revision: buffer.revision(),
            cursor,
            preedit: Preedit::preview(shown.to_string(), end.column - start.column),
        })
    }
}

#[cfg(test)]
mod tests;
