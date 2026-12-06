//! Editing a listing's names (ADR 0134, "Editing names"), as Emacs's wdired: which names may
//! change, and the listing kept as typed while they are edited.
//!
//! Must not depend on: winit or the GPU; the editor keeps what was typed, and this renames
//! nothing.
//!
//! - A name may change if its row shows it exactly: valid UTF-8 with no line break, carriage
//!   return or backslash, which a row writes escaped. `.` and `..` never change.
//! - While the names are edited, a listing asked for again, by the watcher, an operation or a
//!   command, waits; the newest is asked for once the editing ends.

use oso_core::buffer::BufferId;
use oso_core::editor::NameField;

use super::super::App;
use crate::dired::Row;

impl App {
    /// `C-x C-q`: the names that may change become the only text of `buffer` that takes typing,
    /// once its whole listing is in.
    pub(super) fn edit_listed_names(&mut self, buffer: BufferId) {
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        if !listing.whole || listing.rows_of != listing.directory {
            return self.editor.message("Listing not read yet");
        }
        let fields = name_fields(listing.header_lines, &listing.rows);
        if fields.is_empty() {
            return self.editor.message("No file names to edit");
        }
        if self.editor.edit_listing_names(buffer, &fields) {
            self.editor
                .message("Editing names: C-c C-k or C-c ESC aborts");
        }
    }

    /// Ends the editing of `buffer`'s names, giving each back first if `restore`
    /// (`C-c C-k`), and lists it again if that was asked meanwhile.
    pub(super) fn end_listed_names(&mut self, buffer: BufferId, restore: bool) {
        if !self.editor.listing_names_editing(buffer) {
            return;
        }
        self.editor.end_listing_names(buffer, restore);
        self.editor.message(if restore {
            "Changes aborted"
        } else {
            "(No changes need to be saved)"
        });
        let waited = self.dired.waiting.remove(&buffer);
        let asked = (self.dired.by_buffer.get_mut(&buffer))
            .is_some_and(|listing| std::mem::take(&mut listing.listed_after_editing));
        if waited.is_some() || asked {
            self.freer.free(waited);
            self.list_again(buffer);
        }
    }
}

/// The fields of the rows of a listing whose first row is on line `header`: each name a row
/// shows exactly, `.` and `..` left out.
pub(super) fn name_fields(header: usize, rows: &[Row]) -> Vec<NameField> {
    (rows.iter().enumerate())
        .filter(|(_, row)| row.name != "." && row.name != "..")
        .filter_map(|(index, row)| {
            let name = row.name.to_str()?;
            let exact = !name.contains(['\n', '\r', '\\']) && name.len() == row.name_len;
            exact.then_some(NameField {
                line: header + index,
                len: row.name_len,
            })
        })
        .collect()
}
