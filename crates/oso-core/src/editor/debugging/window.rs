//! `*debug: NAME*`, the buffer of a program's calls and variables under the debugger (ADR 0371), and the window it
//! shares with the program's output.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the host writes
//! the text and says what each row is.
//!
//! - It is internal, read-only, of [`Mode::Debug`], and withheld from agents before any text is in it.
//! - It is written whole at each stop. A cursor stays on its row, or on the last one there is.
//! - The buffer and the output take each other's place in a window with the record that `q` puts the
//!   window back by.

use std::ops::Range;
use std::path::Path;

use super::super::Editor;
use super::is_debug_output;
use crate::buffer::{Buffer, BufferId, Mode};
use crate::selection::SelectionSet;
use crate::syntax::Highlight;
use crate::window::WindowId;

/// The most bytes of the text, far more than its bounded rows have.
const MAX_TEXT: usize = 8 * 1024 * 1024;

impl Editor {
    /// Adds the buffer of the calls of the programs debugged in the project at `root`.
    pub fn add_debug_window(&mut self, root: &Path) -> BufferId {
        let id = self.add_buffer_of_run(root, "debug", Mode::Debug);
        // A value can be far longer than the window is wide.
        self.set_wraps(id, false);
        id
    }

    /// Writes `text` as the whole of the buffer `id`, with each of `marks`, bytes of it in order, in its
    /// face. Nothing happens to another buffer.
    pub fn write_debug_window(
        &mut self,
        id: BufferId,
        text: &str,
        marks: &[(Range<usize>, Highlight)],
    ) {
        let Some(buffer) = self.buffer(id).filter(|buffer| is_debug_window(buffer)) else {
            return;
        };
        let row = |cursor| buffer.text().offset_to_point(cursor).row;
        let rows: Vec<_> = (self.windows.iter())
            .filter(|window| window.buffer() == id)
            .map(|window| (window.id(), row(window.selections.primary().cursor)))
            .collect();
        self.set_internal_text(id, "");
        self.append_marked(id, text, MAX_TEXT, marks);
        for (window, row) in rows {
            self.put_on_debug_row(window, row);
        }
    }

    /// Puts the cursor of the window `id` at the start of the line `row` of what it shows, or of the last
    /// line with text.
    pub fn put_on_debug_row(&mut self, id: WindowId, row: usize) {
        let Some(index) = self.window_index(id) else {
            return;
        };
        let Some(buffer) = self.buffer(self.windows[index].buffer()) else {
            return;
        };
        let text = buffer.text();
        let last = text.offset_to_point(text.len().saturating_sub(1)).row;
        let start = text.line_start(row.min(last));
        self.windows[index].selections = SelectionSet::new(start);
        self.in_other_window(index, |editor| editor.follow_jump_at(index, false));
    }

    /// Shows `to` in the window `id` in the place of the other one of a program's two buffers, for `q` to
    /// do what it would have done there. Whether it did.
    pub fn turn_debug_window(&mut self, id: WindowId, to: BufferId) -> bool {
        let of_debugger = |buffer: &Buffer| is_debug_window(buffer) || is_debug_output(buffer);
        let Some(index) = self.window_index(id) else {
            return false;
        };
        let from = self.windows[index].buffer();
        if from == to
            || ![from, to]
                .map(|id| self.buffer(id).is_some_and(of_debugger))
                .iter()
                .all(|is| *is)
        {
            return false;
        }
        let records = self.windows[index].quit_restores_for(from, to);
        self.window_shows_unrecorded(index, to);
        self.windows[index].set_quit_restores(records);
        true
    }
}

fn is_debug_window(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.mode() == Mode::Debug
}

#[cfg(test)]
mod tests;
