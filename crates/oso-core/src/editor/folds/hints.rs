//! Inlay hints in a buffer's lines (ADR 0369): text that is not the buffer's, which every window
//! on the buffer draws, wraps, scrolls and takes clicks over.
//!
//! Must not depend on: `command` or `keymap`.
//!
//! - Hints are the buffer's, in its `DisplayMap`, as folds are. They are not saved and not undone.
//! - Setting them changes no byte and no revision of the buffer. Each window on it follows in the
//!   same call, as a splice over the lines, as for a fold (ADR 0229, 7).

use std::ops::Range;

use crate::buffer::{Buffer, BufferId};
use crate::display_map::Hint;
use crate::editor::Editor;

impl Editor {
    /// Shows `hints` on buffer lines `lines` of buffer `id` instead of the hints they had
    /// (ADR 0369); which are left out, [`DisplayMap::set_hints`] says. The windows on the buffer
    /// follow, each top staying at its text. A line that holds a cursor shows them until a command
    /// ends; [`Editor::set_hints_but_at_cursors`] never does. Whether the hints changed; false for
    /// a buffer that is gone.
    ///
    /// [`DisplayMap::set_hints`]: crate::display_map::DisplayMap::set_hints
    pub fn set_hints(&mut self, id: BufferId, lines: Range<usize>, hints: &[Hint]) -> bool {
        self.change_hints(id, lines.clone(), |buffer| buffer.set_hints(lines, hints))
    }

    /// Changes the hints of lines `lines` of buffer `id` with `change`, which says whether it did,
    /// and brings the windows on it along.
    pub(in crate::editor) fn change_hints(
        &mut self,
        id: BufferId,
        lines: Range<usize>,
        change: impl FnOnce(&mut Buffer) -> bool,
    ) -> bool {
        let Some(before) = self.buffer(id).map(Buffer::drawn) else {
            return false;
        };
        if !self.buffer_mut(id).is_some_and(change) {
            return false;
        }
        let Some(text) = self.buffer(id).map(Buffer::text) else {
            return false;
        };
        let at = |line: usize| match line < text.line_count() {
            true => text.line_start(line),
            false => text.len(),
        };
        let range = at(lines.start)..at(lines.end);
        self.folds_changed(id, before, range);
        true
    }
}

#[cfg(test)]
mod tests;
