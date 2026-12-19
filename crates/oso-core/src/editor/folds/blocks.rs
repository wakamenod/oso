//! Blocks below a buffer's lines (ADR 0250): rows that hold no text, each as tall as its block
//! (ADR 0246), set by a mode, which every window on the buffer shows after the line's last row.
//!
//! Must not depend on: `command` or `keymap`.
//!
//! - Blocks are the buffer's, in its `DisplayMap`, as folds are: every window on it shows the
//!   same ones. They are not saved and not undone.
//! - Setting them changes no byte and no revision of the buffer. Each window on the buffer
//!   follows in the same call, as a splice over the lines, as for a fold (ADR 0229, 7); a window
//!   whose buffer does not wrap holds rows that do not wrap while the buffer has blocks.
//! - A window that follows a native session's transcript goes on showing its end (ADR 0165): a
//!   picture's height comes after its rows, with perhaps no row to follow it.

use std::ops::Range;

use crate::buffer::{Buffer, BufferId};
use crate::display_map::Block;
use crate::editor::Editor;

impl Editor {
    /// Puts `blocks` below buffer lines `lines` of buffer `id` in place of the blocks they had
    /// (ADR 0250), as a mode shows its pictures: one a line, the last of several on one line,
    /// each on a line among `lines`, at most
    /// [`MAX_BLOCK_HEIGHT`](crate::display_map::MAX_BLOCK_HEIGHT) physical pixels tall and none
    /// of no pixels left out. The
    /// windows on the buffer follow in one splice over the lines, and one that follows a
    /// transcript's end shows it still. Whether the blocks changed;
    /// false for a buffer that is gone.
    pub fn set_blocks(&mut self, id: BufferId, lines: Range<usize>, blocks: &[Block]) -> bool {
        let Some(before) = self.buffer(id).map(Buffer::display) else {
            return false;
        };
        let following = self.following_rows(id);
        let Some(range) = self
            .buffer_mut(id)
            .and_then(|buffer| buffer.set_blocks(lines, blocks))
        else {
            return false;
        };
        self.folds_changed(id, before, range);
        for index in 0..self.windows.len() {
            if self.windows[index].buffer() == id {
                self.sync_wrap(index);
            }
        }
        for index in following {
            self.follow_window(index);
        }
        true
    }
}

#[cfg(test)]
mod tests;
