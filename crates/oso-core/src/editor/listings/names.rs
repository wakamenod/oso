//! Editing a listing's names (ADR 0134, "Editing names"), as Emacs's wdired: `C-x C-q` makes the
//! names the host says may change the only text that takes typing, `C-c C-k` gives them back.
//! What the names became is the host's to act on; the editor renames nothing.
//!
//! Must not depend on: `command` or `keymap`, or the host's files.
//!
//! - Each name is a field of its row's line (`buffer::Fields`): typing, yanking, deleting and
//!   undo change names only, never a mark, a detail or a line break, so every line stays the row
//!   the host knows by number.
//! - The host's text for the listing waits while it is edited: a new listing would undo what
//!   the person typed.

use super::{Editor, is_listing};
use crate::buffer::{BufferId, Fields, Replacement};

/// A row whose name may be edited: its line, and the bytes its name takes there, which end
/// where the row's link target, if any, begins; and the bytes of that target, after ` -> `, if
/// it may be edited too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameField {
    pub line: usize,
    pub len: usize,
    pub target: Option<usize>,
}

/// A row whose name or link target was edited: its line, and what each is now, if it changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditedName {
    pub line: usize,
    pub name: Option<String>,
    pub target: Option<String>,
}

impl Editor {
    /// Makes the names at `fields` of the listing `id` the only text that takes typing
    /// (`C-x C-q`), with an undo history of their own. `false`, and nothing changes, for a
    /// buffer that is no listing or is being edited already.
    pub fn edit_listing_names(&mut self, id: BufferId, fields: &[NameField]) -> bool {
        let Some(column) = self
            .listings
            .records
            .get(&id)
            .map(|record| record.name_column)
        else {
            return false;
        };
        let Some(buffer) = self.buffer_mut(id) else {
            return false;
        };
        if !is_listing(buffer) || buffer.has_fields() {
            return false;
        }
        let lines = (fields.iter()).map(|field| (field.line, field.len, field.target));
        let fields = Fields::new(buffer.text(), column, lines);
        buffer.set_fields(Some(fields));
        true
    }

    /// Whether the listing `id`'s names are being edited.
    pub fn listing_names_editing(&self, id: BufferId) -> bool {
        self.buffer(id)
            .is_some_and(|buffer| is_listing(buffer) && buffer.has_fields())
    }

    /// Each row of the listing `id` whose name or link target is not what it was when its
    /// editing began, by its line, with their text now; none for a listing not being edited.
    pub fn listing_names_edited(&self, id: BufferId) -> Vec<EditedName> {
        let Some(buffer) = self.buffer(id).filter(|buffer| is_listing(buffer)) else {
            return Vec::new();
        };
        let changed =
            (buffer.fields()).map_or_else(Vec::new, |fields| fields.changed(buffer.text()));
        (changed.into_iter())
            .map(|changed| EditedName {
                line: changed.line,
                name: changed.name,
                target: changed.target,
            })
            .collect()
    }

    /// Ends the editing of the listing `id`'s names, giving each changed one its text back first
    /// if `restore` (`C-c C-k`). Its keys are dired's again, and its undo history is gone, as
    /// Emacs's after wdired.
    pub fn end_listing_names(&mut self, id: BufferId, restore: bool) {
        let Some(buffer) = self.buffer(id).filter(|buffer| is_listing(buffer)) else {
            return;
        };
        let Some(fields) = buffer.fields() else {
            return;
        };
        if restore {
            let restoring = fields.restoring(buffer.text());
            let edits: Vec<Replacement<'_>> = (restoring.iter())
                .map(|(range, text)| Replacement {
                    range: range.clone(),
                    text,
                })
                .collect();
            // Inside the fields, so it is applied whole.
            let _ = self.apply_edits(id, &edits);
        }
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_fields(None);
        }
    }
}

#[cfg(test)]
mod tests;
