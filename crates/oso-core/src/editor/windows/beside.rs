//! The window beside the selected one that something is shown in: the next one in `C-x o`'s
//! order that the caller takes, else a new one split below, as a link's page, dired's `o`, a
//! transcript's path and a review's jump each want one.
//!
//! Must not depend on: the host's window; this only picks a window, or splits one off.

use super::super::Editor;
use crate::frame::{TooSmall, Way};
use crate::window::{Window, WindowId};

impl Editor {
    /// The first window after the selected one in `C-x o`'s order ([`Editor::other_window`])
    /// that `take` accepts, wrapping around, the selected one never; from the side window, the
    /// tree's window selected last first, as `C-x o` goes to it. With none, a new window split
    /// below the tree's ([`Editor::split_window`]). The window either way, selected if `select`,
    /// else the selection stays.
    ///
    /// # Errors
    ///
    /// [`TooSmall`] when no window is taken and there is no room to split one below. Nothing
    /// changes.
    pub fn other_or_split_below(
        &mut self,
        take: impl Fn(&Self, &Window) -> bool,
        select: bool,
    ) -> Result<WindowId, TooSmall> {
        match self.window_beside(take) {
            Some(id) => {
                if select {
                    self.select_window(id);
                }
                Ok(id)
            }
            None => self.split_window(Way::Down, select),
        }
    }

    /// The window [`Editor::other_or_split_below`] takes, if there is one.
    fn window_beside(&self, take: impl Fn(&Self, &Window) -> bool) -> Option<WindowId> {
        let me = self.tiled_id();
        let takes = |id: WindowId| {
            self.window_by_id(id)
                .is_some_and(|window| take(self, window))
        };
        let from = if self.side_selected() {
            let tree = self.tree_id();
            if takes(tree) {
                return Some(tree);
            }
            tree
        } else {
            me
        };
        let side = self.side_window();
        let order: Vec<WindowId> = (self.frame.windows().iter())
            .filter(|(id, regions)| regions.has_cells() && Some(*id) != side)
            .map(|(id, _)| *id)
            .collect();
        let at = order.iter().position(|id| *id == from)?;
        (order.iter().cycle().skip(at + 1).take(order.len()))
            .copied()
            .filter(|id| *id != me)
            .find(|id| takes(*id))
    }
}

#[cfg(test)]
#[path = "beside_tests.rs"]
mod tests;
