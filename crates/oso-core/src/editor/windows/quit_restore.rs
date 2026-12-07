//! The records a display leaves on the window it shows a buffer in, for `q` (ADR 0245): the
//! window made for it or reused, the buffer it showed before, and the window selected then,
//! as Emacs's `display-buffer-record-window` keeps them. `q` itself is in `editor/walk.rs`.
//!
//! Must not depend on: `command`, `keymap` or the host's window.

use super::super::Editor;
use crate::window::WindowId;

impl Editor {
    /// Notes that a display picked the tree's window `window` to show a buffer in, `made` for
    /// it by a split or reused, while the window selected now was: `q` there deletes a made
    /// window, or shows a reused one's buffer before again, and selects that window again
    /// (ADR 0245). The record names the buffer the window shows next, or, as the next command
    /// begins, the one it shows then. Does nothing for the side window, a docked one or the
    /// browser area's, which keep their own rules (ADR 0121, ADR 0170, ADR 0234).
    ///
    /// [`Editor::other_or_split_below`] notes its own; this is for a host that picks or splits
    /// a window itself.
    pub fn note_display(&mut self, window: WindowId, made: bool) {
        let selected = self.tiled_id();
        self.note_display_by(window, made, selected);
    }

    /// [`Editor::note_display`], with the window that was `selected` when the display began.
    pub(super) fn note_display_by(&mut self, window: WindowId, made: bool, selected: WindowId) {
        if !self.splits.contains(window) {
            return;
        }
        if let Some(index) = self.window_index(window) {
            self.windows[index].note_display(made, selected);
        }
    }

    /// Settles the records that still wait for a buffer as a command begins (ADR 0245).
    pub(in crate::editor) fn settle_displays(&mut self) {
        for window in &mut self.windows {
            window.settle_display();
        }
    }

    /// The window `q` selects again after it deletes a window or shows a buffer before again:
    /// `selected`, if it is still a window with cells that a person's command may select,
    /// never the side window (ADR 0121).
    pub(in crate::editor) fn quit_selects(&self, selected: WindowId) -> Option<WindowId> {
        let has_cells = (self.frame.regions(selected)).is_some_and(|regions| regions.has_cells());
        let side = self.side_window() == Some(selected);
        (has_cells && !side && self.is_tiled_id(selected)).then_some(selected)
    }
}

#[cfg(test)]
#[path = "quit_restore_tests.rs"]
mod tests;
