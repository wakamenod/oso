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
    /// that `take` accepts, wrapping around, the selected one never, nor one of the browser
    /// area's (ADR 0234); from the side window or the area, the tree's window selected last
    /// first, as `C-x o` goes to it from the side window; from a docked window, the
    /// window after its host, never the host, as the tree's commands act on the host (ADR
    /// 0170). With none, a new window split below the tree's ([`Editor::split_window`]). The
    /// window either way, selected if `select`, else the selection stays. The window keeps a
    /// record of the display, made or reused, for `q` ([`Editor::note_display`], ADR 0245).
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
        let here = self.tiled_id();
        match self.window_beside(take) {
            Some(id) => {
                self.note_display_by(id, false, here);
                if select {
                    self.select_window(id);
                }
                Ok(id)
            }
            None => {
                let below = self.split_window(Way::Down, select)?;
                self.note_display_by(below, true, here);
                // A split from a docked window or the side window selects the tree's.
                if !select && self.tiled_id() != here {
                    self.select_window(here);
                }
                Ok(below)
            }
        }
    }

    /// The window [`Editor::other_or_split_below`] takes, if there is one, with no window split
    /// off and the selection unchanged: the first after the selected one in `C-x o`'s order that
    /// `take` accepts, the selected one never, nor the host of a docked one selected.
    pub fn window_beside(&self, take: impl Fn(&Self, &Window) -> bool) -> Option<WindowId> {
        let me = self.tiled_id();
        let takes = |id: WindowId| {
            self.window_by_id(id)
                .is_some_and(|window| take(self, window))
        };
        let tree = self.tree_id();
        // The browser area shows pages only, and stands for the tree as the side window does
        // (ADR 0234).
        let aside = self.side_selected() || self.area_selected();
        if aside && takes(tree) {
            return Some(tree);
        }
        // A docked window stands for its host, which shows what is beside it (ADR 0170).
        let host = self.dock_selected().then_some(tree);
        let from = if aside || host.is_some() { tree } else { me };
        let side = self.side_window();
        let order: Vec<WindowId> = (self.frame.windows().iter())
            .filter(|(id, regions)| regions.has_cells() && Some(*id) != side && !self.in_area(*id))
            .map(|(id, _)| *id)
            .collect();
        let at = order.iter().position(|id| *id == from)?;
        (order.iter().cycle().skip(at + 1).take(order.len()))
            .copied()
            .filter(|id| *id != me && Some(*id) != host)
            .find(|id| takes(*id))
    }
}

#[cfg(test)]
#[path = "beside_tests.rs"]
mod tests;
