//! Where a question's list goes when the selected window has no room to split (ADR 0228,
//! step 6), as Emacs's `display-buffer` places `dired-mark-pop-up`'s after
//! `display-buffer-below-selected` fails: the window below the selected one; else a new window
//! split off the largest window, or else the one used least recently, as
//! `split-window-sensibly` splits one; else the window used least recently, shown in place.
//!
//! Must not depend on: `command`, `keymap` or the host's window. This only picks a window or a
//! tree; `pop_up` makes the change and undoes it.

use super::super::super::Editor;
use crate::frame::{Side, Splits, Way, WindowRegions};
use crate::window::WindowId;

/// Emacs's `split-height-threshold`: the fewest rows, its modeline included, a window has for
/// `split-window-sensibly` to split it in two stacked.
const SPLIT_HEIGHT_THRESHOLD: usize = 80;
/// Emacs's `split-width-threshold`: the fewest columns, its gutter included, a window has for
/// `split-window-sensibly` to split it side by side.
pub(in crate::editor::windows) const SPLIT_WIDTH_THRESHOLD: usize = 160;

impl Editor {
    /// Whether the list may go in, or be split off, the window `id`: one with cells, in the tree,
    /// in no pair, neither the side window nor docked (ADR 0121, ADR 0122, ADR 0170).
    pub(in crate::editor) fn pop_up_takes(&self, id: WindowId) -> bool {
        self.splits.contains(id)
            && Some(id) != self.side_window()
            && !self.is_docked(id)
            && self.pair_of(id).is_none()
            && (self.frame.regions(id)).is_some_and(WindowRegions::has_cells)
    }

    /// The window below the selected one at its left column, as Emacs's
    /// `window-in-direction` finds the one `display-buffer-below-selected` reuses.
    pub(super) fn pop_up_window_below(&self) -> Option<WindowId> {
        let me = self.tree_id();
        let regions = self.frame.regions(me)?;
        let below = if self.frame.cards().is_some() {
            self.card_toward(me, Side::Down, self.text_pixel(regions))
        } else {
            self.frame.neighbour(me, Side::Down, regions.text.column)
        };
        below.filter(|id| self.pop_up_takes(*id))
    }

    /// The window used least recently, as Emacs's `get-lru-window` picks it: one as wide as the
    /// tree and not selected if there is one, else the least recent of the others, the selected
    /// one among them.
    pub(super) fn pop_up_least_recent(&self) -> Option<WindowId> {
        let me = self.tree_id();
        let mut second = None;
        for id in self.recent.iter().rev().copied() {
            if !self.pop_up_takes(id) {
                continue;
            }
            if id != me && self.full_width(id) {
                return Some(id);
            }
            second = second.or(Some(id));
        }
        second
    }

    /// The window with the most cells, the first such from the selected one in the tree's order,
    /// as Emacs's `get-largest-window` picks it.
    pub(in crate::editor::windows) fn pop_up_largest(&self) -> Option<WindowId> {
        let order: Vec<WindowId> = self.splits.iter().collect();
        let me = self.tree_id();
        let at = order.iter().position(|id| *id == me).unwrap_or(0);
        let cells = |id: &WindowId| {
            let outer = self.frame.regions(*id).map(WindowRegions::outer);
            outer.map_or(0, |outer| outer.rows * outer.columns)
        };
        let mut best: Option<(WindowId, usize)> = None;
        for id in order.iter().cycle().skip(at).take(order.len()) {
            let size = cells(id);
            if self.pop_up_takes(*id) && best.is_none_or(|(_, most)| size > most) {
                best = Some((*id, size));
            }
        }
        best.map(|(id, _)| id)
    }

    /// The tree with `new` split off `at` as Emacs's `split-window-sensibly` splits it: below it,
    /// `cells` rows tall as `pop_up_below` fits it, if it has 80 rows, or at its right, half its
    /// columns, if it has 160, side by side first on a frame wider than it is tall, a cell
    /// counted half as wide as it is tall. None when neither may be.
    pub(super) fn split_sensibly(
        &self,
        at: WindowId,
        new: WindowId,
        cells: usize,
    ) -> Option<Splits> {
        if !self.pop_up_takes(at) {
            return None;
        }
        let regions = self.frame.regions(at)?;
        let (rows, columns) = (regions.outer().rows, regions.area().columns);
        let size = self.frame.size();
        let landscape = size.columns > 2 * size.rows;
        let below = || {
            let mut splits = self.splits.clone();
            let room = rows >= SPLIT_HEIGHT_THRESHOLD;
            (room && splits.split_below(at, new, cells, &self.frame).is_ok()).then_some(splits)
        };
        let right = || {
            let mut splits = self.splits.clone();
            let room = columns >= SPLIT_WIDTH_THRESHOLD;
            (room && splits.split(at, Way::Across, new, &self.frame).is_ok()).then_some(splits)
        };
        if landscape {
            right().or_else(below)
        } else {
            below().or_else(right)
        }
    }

    /// Whether the window `id` spans the tree's whole width, as Emacs's `window-full-width-p`.
    pub(in crate::editor::windows) fn full_width(&self, id: WindowId) -> bool {
        let span = |id: WindowId| {
            let outer = self.frame.regions(id)?.outer();
            (outer.columns > 0).then_some((outer.column, outer.column + outer.columns))
        };
        let spans = self.splits.iter().filter_map(span);
        let (left, right) = spans.fold((usize::MAX, 0), |(left, right), (from, to)| {
            (left.min(from), right.max(to))
        });
        span(id) == Some((left, right))
    }
}
