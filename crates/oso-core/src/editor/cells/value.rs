//! A table's field in a buffer of its own, `*Field: NAME COLUMN (LINE)*` (`C-c '`, ADR 0384, step 6): its value,
//! without the quotes around it; written back as a field when asked, or dropped.
//!
//! Must not depend on: `command` or `keymap`; the commands call this.
//!
//! - Which buffer edits which field, and giving it back, `parts` has.
//! - **The quotes are put right:** a value that did not change leaves the field byte for byte; any other gets
//!   quotes where it needs them, or where the field had them.
//! - **Line breaks stay as they are** both ways. The buffer's own, which typing puts in, are as the field's first, or as
//!   the file's for a field with none.
//! - **The buffer's name has the column's,** which is the file's text, but where that is withheld from agents, who
//!   are told every buffer's name: there it has the column's number.
//! - **Back in the table** the cursor is where it was in the value. A field that is cut is open if what was
//!   written changed it, as typing in it opens it, or if it was open before.

use std::fmt;

use super::super::parts::{PartError, PartKind};
use crate::buffer::{Buffer, BufferId, EditError};
use crate::csv::{place_in_field, read_value, write_value};
use crate::decode::LineEnding;
use crate::editor::Editor;

/// The most characters of a column's name in the buffer's.
const NAME_CHARS: usize = 24;

/// Why no field was opened, written back or dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldError {
    /// The cursor is in no field of a text that is read in columns.
    NotInField,
    /// There are several cursors.
    SeveralCursors,
    /// Its quote is never closed.
    Unclosed,
    /// It holds bytes that are no text.
    NotText,
    /// The selected buffer is no field's edit buffer.
    NotLinked,
    /// The source's field is not what was read.
    Changed,
    /// The agent channel may not change the source.
    NotForAgent,
    /// The edit failed.
    Edit(EditError),
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotInField => "Not in a field of a table",
            Self::SeveralCursors => "A field opens with one cursor only",
            Self::Unclosed => "The field's quote is never closed",
            Self::NotText => "The field holds bytes that are no text",
            Self::NotLinked => "Not a field's buffer",
            Self::Changed => "The field changed in its buffer; not written back",
            Self::NotForAgent => "The field's buffer is not the agent's to change",
            Self::Edit(error) => return error.fmt(f),
        })
    }
}

impl From<PartError> for FieldError {
    fn from(error: PartError) -> Self {
        match error {
            PartError::NotLinked => Self::NotLinked,
            PartError::Changed => Self::Changed,
            PartError::NotForAgent => Self::NotForAgent,
            PartError::Edit(error) => Self::Edit(error),
        }
    }
}

impl Editor {
    /// Opens the value of the field at the cursor in a buffer of its own, or goes to the one it is open in.
    ///
    /// # Errors
    ///
    /// Nothing opens, and why.
    pub fn edit_field(&mut self) -> Result<(), FieldError> {
        let (window, buffer) = self.current();
        let (source, at) = (window.buffer(), window.selections.primary().cursor);
        let several = window.selections.len() > 1;
        if buffer.is_internal() || buffer.columns().is_none() {
            return Err(FieldError::NotInField);
        }
        if several {
            return Err(FieldError::SeveralCursors);
        }
        if self.show_open_part(source, at) {
            return Ok(());
        }
        let (window, buffer) = self.current();
        let range = buffer.field_at(at).ok_or(FieldError::NotInField)?;
        if buffer.invalid_bytes().range(range.clone()).next().is_some() {
            return Err(FieldError::NotText);
        }
        let text: String = buffer.text().chunks_in_range(range.clone()).collect();
        let (value, cursor) = read_value(&text, at - range.start).ok_or(FieldError::Unclosed)?;
        let line = buffer.text().offset_to_point(range.start).row + 1;
        let column = match buffer.column_here(at) {
            // Agents are told the names of buffers whose text they may not read.
            Some(column) => {
                let name = (column.name.as_deref()).filter(|_| !buffer.withheld_from_agents());
                column_name(name, column.number)
            }
            None => String::new(),
        };
        let name = format!("*Field: {}{column} ({line})*", buffer.name());
        let ending = match value.split_once('\n') {
            Some((before, _)) if before.ends_with('\r') => LineEnding::Crlf,
            Some(_) => LineEnding::Lf,
            None => buffer.file_info().line_ending,
        };
        let open = window.open_field().start.is_some();
        let mut edit = Buffer::from_text(self.unique_name(&name), &value);
        edit.set_line_ending(ending);
        self.open_part(PartKind::Field { open }, (range, text), (edit, cursor));
        let id = self.current().0.buffer();
        self.set_wraps(id, true);
        Ok(())
    }

    /// The buffer whose field `buffer` edits, if it is a field's edit buffer.
    pub fn field_source(&self, buffer: BufferId) -> Option<BufferId> {
        self.part_source(buffer, PartKind::is_field)
    }

    /// Writes the selected edit buffer's value back into its field, and with `close`, goes back to the table
    /// at the cursor's place and kills the edit buffer.
    ///
    /// # Errors
    ///
    /// Nothing changes: no field's edit buffer, a field changed in the source since it was read, a read-only
    /// source, or for the agent channel, a source it may not change.
    pub fn write_back_field(&mut self, close: bool) -> Result<(), FieldError> {
        let held = self.part_to_write(PartKind::is_field)?;
        let (window, edit) = self.current();
        let (id, at) = (window.buffer(), window.selections.primary().cursor);
        let source = self.field_source(id).ok_or(FieldError::NotLinked)?;
        let form = (self.buffer(source).and_then(Buffer::columns)).ok_or(FieldError::NotInField)?;
        let value: String = edit.text().chunks().collect();
        let changed = read_value(held, 0).is_none_or(|(was, _)| was != value);
        let written = if changed {
            // A row of one empty field would be a blank line, which is no row.
            let quoted =
                held.starts_with('"') || (value.is_empty() && self.is_alone_in_its_row(id));
            write_value(&value, at, (form.separator, quoted))
        } else {
            (held.to_owned(), place_in_field(held, at))
        };
        let open = self.part_kind(id) == Some(PartKind::Field { open: true });
        self.write_part(written, close)?;
        if close && (changed || open) {
            self.open_field_here();
        }
        Ok(())
    }

    /// Kills the selected edit buffer and goes back to its table, writing nothing back.
    ///
    /// # Errors
    ///
    /// [`FieldError::NotLinked`] if it is no field's edit buffer.
    pub fn drop_field(&mut self) -> Result<(), FieldError> {
        let open =
            self.part_kind(self.current().0.buffer()) == Some(PartKind::Field { open: true });
        self.drop_part(PartKind::is_field)?;
        if open {
            self.open_field_here();
        }
        Ok(())
    }

    /// Whether the field that `edit` edits is the whole of its row.
    fn is_alone_in_its_row(&self, edit: BufferId) -> bool {
        let Some((source, range)) = self.part_range(edit) else {
            return false;
        };
        self.buffer(source).is_some_and(|buffer| {
            let text = buffer.text();
            let row = text.offset_to_point(range.start).row;
            range.start == text.line_start(row)
                && range.end == text.line_end(text.offset_to_point(range.end).row)
        })
    }
}

/// How the buffer's name says which column: by its name, or its number from 1.
fn column_name(name: Option<&str>, number: usize) -> String {
    match name.filter(|name| !name.is_empty()) {
        Some(name) if name.chars().count() > NAME_CHARS => {
            let cut: String = name.chars().take(NAME_CHARS).collect();
            format!(" {cut}…")
        }
        Some(name) => format!(" {name}"),
        None => format!(" column {number}"),
    }
}

#[cfg(test)]
mod tests;
