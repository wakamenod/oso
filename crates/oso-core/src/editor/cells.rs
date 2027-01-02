//! Moving the cursors from field to field in CSV mode, and copying the column at the cursor (ADR 0384,
//! step 2); and lining up the fields that windows show ([`tables`]).
//!
//! Must not depend on: `command` or `keymap`; the commands call this.

mod list;
mod open;
pub(super) mod tables;
mod value;

pub(super) use list::TableLists;
pub use list::{ListAsk, ListFailed, TableRows};
pub use open::FieldBox;
pub use value::FieldError;

use super::Editor;
use crate::buffer::{MOST_READ, Reading};

/// Why no column was copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoColumn {
    /// The cursor is in no field, or the buffer is not read in columns.
    NoField,
    /// The text is larger than one command reads.
    TooLarge,
    /// Its column has no values under its name.
    Empty,
}

impl Editor {
    /// Moves every cursor of the selected window `n` fields on, or back with a negative `n`, over the
    /// rows' ends; a cursor with fewer fields to go stays. It goes to where the field's text starts, inside
    /// its quotes if it has any. Whether each cursor had as many, or none if the buffer is not read in
    /// columns.
    pub fn move_by_fields(&mut self, n: isize) -> Option<bool> {
        let (window, buffer) = self.current_mut();
        buffer.columns()?;
        let mut reading = Reading::default();
        let steps = n.unsigned_abs();
        let update = window.selections.update(|selection| {
            let to = if n < 0 {
                buffer.field_before(selection.cursor, steps, &mut reading)
            } else {
                buffer.field_after(selection.cursor, steps, &mut reading)
            };
            selection.move_to(to.ok_or(())?);
            Ok::<(), ()>(())
        });
        Some(n == 0 || update.error.is_none())
    }

    /// Puts the values of the column at the cursor in the kill ring and on the clipboard, a line each,
    /// without the quotes around them, and without its name. How many there are, and its number from 1.
    ///
    /// # Errors
    ///
    /// Nothing was copied, and why.
    pub fn copy_column(&mut self) -> Result<(usize, usize), NoColumn> {
        let (window, buffer) = self.current();
        if buffer.columns().is_some() && buffer.text().len() > MOST_READ {
            return Err(NoColumn::TooLarge);
        }
        let cursor = window.selections.primary().cursor;
        let (number, values) = buffer.column_values(cursor).ok_or(NoColumn::NoField)?;
        if values.is_empty() {
            return Err(NoColumn::Empty);
        }
        let secret = buffer.is_secret();
        let mut text = values.join("\n");
        text.push('\n');
        self.kill_new(&text, secret);
        Ok((values.len(), number))
    }
}
