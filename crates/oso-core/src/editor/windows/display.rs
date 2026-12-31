//! Showing a buffer where the author's Emacs's `display-buffer` would (ADR 0247), for the help
//! buffers: the window that shows it, else a window whose buffer the caller reuses (Emacs's
//! `display-buffer-reuse-mode-window`), else a window that showed it before, else a new
//! window split off as `split-window-sensibly` splits one under the author's settings, else
//! the window used least recently. Each records the display for `q` (ADR 0245).
//!
//! Must not depend on: `command`, `keymap` or the host's window.
//!
//! - **The author's settings:** `split-height-threshold` nil and `split-width-threshold` 160:
//!   a window 160 columns wide or more is split at its right; a lone window is split below
//!   whatever its size; any other is not split.
//! - **Windows it takes** are the tree's, in no pair, neither the side window nor docked, with
//!   cells (ADR 0121, ADR 0122, ADR 0170), as the tangle pop-up's (ADR 0228).

use super::super::Editor;
use super::pop_up::SPLIT_WIDTH_THRESHOLD;
use crate::buffer::BufferId;
use crate::frame::{Splits, TooSmall, Way, WindowRegions};
use crate::window::{Window, WindowId};

/// Where [`Editor::display_buffer`] shows a buffer.
enum Shown {
    /// A window there already.
    In(WindowId),
    /// A new window, split off the window `from` by `splits`.
    Split { splits: Splits, from: WindowId },
}

impl Editor {
    /// Shows `buffer` as the author's Emacs's `display-buffer` would (ADR 0247), in the first
    /// of:
    ///
    /// 1. a window that shows it, the selected one first (`display-buffer-reuse-window`);
    /// 2. a window whose buffer `reuse` accepts, the last of them in `C-x o`'s order from the
    ///    selected one, which comes last (`display-buffer-reuse-mode-window`);
    /// 3. a window that showed it before, the first in the tree's order, the selected one
    ///    only if no other did (`display-buffer-in-previous-window`);
    /// 4. a new window split off the largest window, or else the one used least recently, at
    ///    its right if it is at least 160 columns wide, else below it if it is the tree's only
    ///    window (`display-buffer-pop-up-window`, `split-window-sensibly`);
    /// 5. the window used least recently, not the selected one (`display-buffer-use-some-window`).
    ///
    /// The window keeps a record of the display, made or reused, for `q` (ADR 0245). It is
    /// selected if `select`, as `pop-to-buffer` selects it, else the selection stays. Returns
    /// it.
    ///
    /// # Errors
    ///
    /// [`TooSmall`] when `buffer` does not exist, or no window may show it. Nothing changes.
    pub fn display_buffer(
        &mut self,
        buffer: BufferId,
        reuse: impl Fn(&Self, &Window) -> bool,
        select: bool,
    ) -> Result<WindowId, TooSmall> {
        self.display(buffer, reuse, select, true)
    }

    /// Shows `buffer` as [`Editor::display_buffer`] does, not selected, but never in place of what the selected window
    /// shows: for what comes by itself while the person types there. Where it takes the place of a failed run's
    /// output, the headers say that failure again.
    ///
    /// # Errors
    ///
    /// [`TooSmall`] when `buffer` does not exist, or no other window may show it. Nothing changes.
    pub fn display_buffer_beside(
        &mut self,
        buffer: BufferId,
        reuse: impl Fn(&Self, &Window) -> bool,
    ) -> Result<WindowId, TooSmall> {
        let before: Vec<(WindowId, BufferId)> = (self.windows.iter())
            .map(|window| (window.id(), window.buffer()))
            .collect();
        let window = self.display(buffer, reuse, false, false)?;
        if let Some((_, covered)) = before.into_iter().find(|(id, _)| *id == window) {
            self.run_covered(covered);
        }
        Ok(window)
    }

    /// [`Editor::display_buffer`], the selected window taken only if `here_too`, or if it shows `buffer` already.
    fn display(
        &mut self,
        buffer: BufferId,
        reuse: impl Fn(&Self, &Window) -> bool,
        select: bool,
        here_too: bool,
    ) -> Result<WindowId, TooSmall> {
        if self.buffer(buffer).is_none() {
            return Err(TooSmall);
        }
        let here = self.tiled_id();
        // Each gives the selected one only if no other will do.
        let me = self.tree_id();
        let may = |id: &WindowId| here_too || *id != me;
        let shown = (self.window_showing(buffer))
            .or_else(|| self.window_reused(&reuse).filter(may))
            .or_else(|| self.window_shown_before(buffer).filter(may))
            .map(Shown::In)
            .or_else(|| self.split_for_display())
            .or_else(|| self.least_recent_other().map(Shown::In))
            .ok_or(TooSmall)?;
        let (window, made) = match shown {
            Shown::In(window) => (window, false),
            Shown::Split { splits, from } => {
                let window = WindowId::new(self.next_window);
                let at = self.window_index(from).ok_or(TooSmall)?;
                self.take_split(splits, at, window, false);
                (window, true)
            }
        };
        self.note_display_by(window, made, here);
        self.show_in(window, buffer);
        if select {
            self.select_window(window);
        } else if self.tiled_id() != here {
            // A split from a docked window or the side window selects the tree's.
            self.select_window(here);
        }
        Ok(window)
    }

    /// The windows a display may take, in the tree's order from the selected one, which is
    /// first if it may.
    fn display_order(&self) -> Vec<WindowId> {
        let order: Vec<WindowId> = self.splits.iter().collect();
        let me = self.tree_id();
        let at = order.iter().position(|id| *id == me).unwrap_or(0);
        (order.iter().cycle().skip(at).take(order.len()))
            .copied()
            .filter(|id| self.pop_up_takes(*id))
            .collect()
    }

    /// Step 1: the selected window if it shows `buffer`, else the first that does.
    fn window_showing(&self, buffer: BufferId) -> Option<WindowId> {
        let shows = |id: &WindowId| self.window_by_id(*id).is_some_and(|w| w.buffer() == buffer);
        self.display_order().into_iter().find(shows)
    }

    /// Step 2: the last window in the order from the selected one whose buffer `reuse`
    /// accepts, as Emacs's `display-buffer-reuse-mode-window` takes the last it pushed.
    fn window_reused(&self, reuse: &impl Fn(&Self, &Window) -> bool) -> Option<WindowId> {
        let takes = |id: &WindowId| self.window_by_id(*id).is_some_and(|w| reuse(self, w));
        self.display_order().into_iter().rev().find(takes)
    }

    /// Step 3: the first window in the tree's order that showed `buffer` before, not the
    /// selected one; else the selected one if it did.
    fn window_shown_before(&self, buffer: BufferId) -> Option<WindowId> {
        let me = self.tree_id();
        let showed = |id: &WindowId| {
            (self.window_by_id(*id)).is_some_and(|w| w.places().any(|(id, _)| id == buffer))
        };
        let order: Vec<WindowId> = (self.splits.iter())
            .filter(|id| self.pop_up_takes(*id))
            .collect();
        (order.iter().find(|id| **id != me && showed(id)))
            .or_else(|| order.iter().find(|id| **id == me && showed(id)))
            .copied()
    }

    /// Step 4: the tree with a new window split off the largest window, or else off the one
    /// used least recently, as `split-window-sensibly` splits it under the author's settings.
    fn split_for_display(&self) -> Option<Shown> {
        let largest = self.pop_up_largest();
        let least = self.least_recent(true);
        [largest, least].into_iter().flatten().find_map(|from| {
            let splits = self.split_sensibly_for_display(from)?;
            Some(Shown::Split { splits, from })
        })
    }

    /// The tree with the next new window split off `at`: at its right if it is at least 160
    /// columns wide, else below it if it is the tree's only window. None when neither may be.
    fn split_sensibly_for_display(&self, at: WindowId) -> Option<Splits> {
        if !self.pop_up_takes(at) {
            return None;
        }
        let new = WindowId::new(self.next_window);
        let columns = self.frame.regions(at).map(WindowRegions::area)?.columns;
        let split = |way| {
            let mut splits = self.splits.clone();
            splits
                .split(at, way, new, &self.frame)
                .ok()
                .map(|()| splits)
        };
        let right = (columns >= SPLIT_WIDTH_THRESHOLD)
            .then(|| split(Way::Across))
            .flatten();
        let alone = self.splits.iter().nth(1).is_none();
        right.or_else(|| alone.then(|| split(Way::Down)).flatten())
    }

    /// Step 5: the window used least recently, not the selected one.
    fn least_recent_other(&self) -> Option<WindowId> {
        self.least_recent(false)
    }

    /// The window used least recently, as Emacs's `get-lru-window` picks it: one as wide as the
    /// tree if there is one, else any; the selected one only if `selected` and it is the last.
    fn least_recent(&self, selected: bool) -> Option<WindowId> {
        let me = self.tree_id();
        let mut second = None;
        for id in self.recent.iter().rev().copied() {
            if !self.pop_up_takes(id) || (id == me && !selected) {
                continue;
            }
            if id != me && self.full_width(id) {
                return Some(id);
            }
            second = second.or(Some(id));
        }
        second
    }
}

#[cfg(test)]
#[path = "display_tests.rs"]
mod tests;
