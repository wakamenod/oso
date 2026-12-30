//! The selected window trading places with the window beside it, as Emacs's
//! `windmove-swap-states-left` and the others do (ADR 0235).
//!
//! Must not depend on: `command`, `keymap` or the host's window. This trades two windows'
//! places in the tree; the frame is laid out again after.

use super::super::Editor;
use super::NoWindow;
use crate::frame::Side;
use crate::window::WindowId;

impl Editor {
    /// Swaps the selected tiled window with the window next to it on `side`, as Emacs's
    /// `windmove-swap-states-left` and the others do: each takes the other's place in the tree,
    /// with its buffer, cursors, view, places and history, and the selected one stays selected, so
    /// the selection goes with its buffer. The places keep their sizes, as Emacs leaves them. From a
    /// docked window it is the window it is docked in that is swapped, and what is docked goes with it
    /// (ADR 0170, ADR 0308).
    ///
    /// # Errors
    ///
    /// [`NoWindow`] with no window there, and when either window is the side window
    /// (ADR 0121) or one of a pair (ADR 0122), or one is the browser
    /// area's and the other the tree's: two of the area's trade places in it (ADR 0234,
    /// 2026-12-07). Nothing changes.
    pub fn windmove_swap_states(&mut self, side: Side) -> Result<(), NoWindow> {
        let id = self.tiled_id();
        let id = self.dock_host(id).unwrap_or(id);
        let other = self.window_toward(side)?;
        let swapped = if self.in_area(id) || self.in_area(other) {
            self.in_area(id) && self.in_area(other) && self.swap_in_area(id, other)
        } else {
            self.swaps(id) && self.swaps(other) && self.splits.swap(id, other)
        };
        if !swapped {
            return Err(NoWindow(side));
        }
        self.lay_out(self.frame.size());
        Ok(())
    }

    /// Whether window `id` may trade places: one of the tree's, and of no pair.
    fn swaps(&self, id: WindowId) -> bool {
        self.splits.contains(id) && self.splits.pair_of(id).is_none()
    }
}
