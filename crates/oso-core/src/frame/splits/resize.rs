//! Resizing tiled windows (ADR 0112): a window made larger or smaller by keys, taking from
//! and giving to its run, and the edge after a window moved by a drag in a gap or on a divider
//! (ADR 0298), between it and the unit after it alone.
//!
//! Must not depend on: `editor`, or pixels; a drag's pixels are cells by the time they come.

use super::{Child, Node, Run, Splits, Way};
use crate::frame::FrameLayout;
use crate::window::WindowId;

impl Splits {
    /// Makes `window` `cells` larger along `way`, or smaller when negative, as `layout` lays
    /// it out. It grows into the windows after it in the nearest run of that way, then those
    /// before it, and shrinks into the one after it, or before it when it is the last. None
    /// goes below the smallest a split leaves. Returns how many cells it grew, negative for
    /// how many it shrank.
    pub(crate) fn resize(
        &mut self,
        window: WindowId,
        way: Way,
        cells: isize,
        layout: &FrameLayout,
    ) -> isize {
        self.root
            .resize(window, way, cells, (layout, self.gutter))
            .unwrap_or(0)
    }

    /// Moves the edge after `window` along `way` by `cells`, later when positive, as `layout`
    /// lays the tree out: in the innermost run of that way where the unit holding `window` has
    /// another after it, between those two, so no other edge moves. Neither goes below the
    /// smallest a split leaves. Returns how many cells it moved, negative for earlier; 0 where
    /// the tree has no such edge, as after its last window, or between a pair's two windows,
    /// which move as one (ADR 0122).
    pub(crate) fn move_edge(
        &mut self,
        window: WindowId,
        way: Way,
        cells: isize,
        layout: &FrameLayout,
    ) -> isize {
        if cells == 0 {
            return 0;
        }
        let gutter = self.gutter;
        (self.root)
            .move_edge(window, way, cells, (layout, gutter))
            .unwrap_or(0)
    }

    /// Whether an edge follows `window` along `way` that [`Splits::move_edge`] would move: one
    /// the pointer over the gap after it shows (ADR 0298).
    pub(crate) fn has_edge(&self, window: WindowId, way: Way) -> bool {
        self.root.has_edge(window, way)
    }
}

impl Node {
    fn resize(
        &mut self,
        window: WindowId,
        way: Way,
        cells: isize,
        (layout, gutter): (&FrameLayout, usize),
    ) -> Option<isize> {
        // A pair resizes as one in the run around it, its windows kept the same (ADR 0122).
        let Self::Run(run) = self else {
            return None;
        };
        if run.pair {
            return None;
        }
        let index = run.children.iter().position(|c| c.node.contains(window))?;
        let inner = (layout, gutter);
        if let Some(moved) = run.children[index].node.resize(window, way, cells, inner) {
            return Some(moved);
        }
        (run.way == way).then(|| run.resize(index, cells, inner))
    }

    /// As [`Splits::move_edge`]: how many cells the edge moved, or None where this node holds
    /// no edge after `window` along `way`.
    fn move_edge(
        &mut self,
        window: WindowId,
        way: Way,
        cells: isize,
        inner: (&FrameLayout, usize),
    ) -> Option<isize> {
        let Self::Run(run) = self else {
            return None;
        };
        let index = run.children.iter().position(|c| c.node.contains(window))?;
        if let Some(moved) = run.children[index]
            .node
            .move_edge(window, way, cells, inner)
        {
            return Some(moved);
        }
        let edge = run.way == way && !run.pair && index + 1 < run.children.len();
        edge.then(|| run.move_edge(index, cells, inner))
    }

    /// As [`Splits::has_edge`], in this node.
    fn has_edge(&self, window: WindowId, way: Way) -> bool {
        let Self::Run(run) = self else {
            return false;
        };
        let Some(index) = run.children.iter().position(|c| c.node.contains(window)) else {
            return false;
        };
        run.children[index].node.has_edge(window, way)
            || (run.way == way && !run.pair && index + 1 < run.children.len())
    }
}

impl Run {
    fn resize(
        &mut self,
        index: usize,
        cells: isize,
        (layout, gutter): (&FrameLayout, usize),
    ) -> isize {
        self.reset(layout);
        let least: Vec<usize> = self
            .children
            .iter()
            .map(|c| c.node.least(self.way, layout, gutter))
            .collect();
        let spare = |child: &Child, least: usize| child.weight.saturating_sub(least);
        if cells >= 0 {
            let mut wanted = cells.unsigned_abs();
            let order = (index + 1..self.children.len()).chain((0..index).rev());
            for other in order {
                let given = wanted.min(spare(&self.children[other], least[other]));
                self.children[other].weight -= given;
                wanted -= given;
            }
            let grown = cells.unsigned_abs() - wanted;
            self.children[index].weight += grown;
            grown as isize
        } else {
            let Some(into) = (index + 1 < self.children.len())
                .then_some(index + 1)
                .or_else(|| index.checked_sub(1))
            else {
                return 0;
            };
            let given = cells
                .unsigned_abs()
                .min(spare(&self.children[index], least[index]));
            self.children[index].weight -= given;
            self.children[into].weight += given;
            -(given as isize)
        }
    }

    /// Moves the edge between the children at `index` and after it by `cells`, the one that
    /// gives keeping its smallest. Returns how many cells it moved.
    fn move_edge(
        &mut self,
        index: usize,
        cells: isize,
        (layout, gutter): (&FrameLayout, usize),
    ) -> isize {
        self.reset(layout);
        let (from, to) = if cells > 0 {
            (index + 1, index)
        } else {
            (index, index + 1)
        };
        let least = self.children[from].node.least(self.way, layout, gutter);
        let spare = self.children[from].weight.saturating_sub(least);
        let given = cells.unsigned_abs().min(spare);
        self.children[from].weight -= given;
        self.children[to].weight += given;
        let given = isize::try_from(given).unwrap_or(isize::MAX);
        if cells > 0 { given } else { -given }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{FrameSize, WindowRegions, layout};

    const A: WindowId = WindowId::new(0);
    const B: WindowId = WindowId::new(1);
    const C: WindowId = WindowId::new(2);

    /// `splits` laid out in a frame of `rows` and `columns`.
    fn laid(splits: &Splits, rows: usize, columns: usize) -> FrameLayout {
        layout(FrameSize { rows, columns }, splits, A, |_| 0)
    }

    fn columns(frame: &FrameLayout, id: WindowId) -> usize {
        frame
            .regions(id)
            .map_or(0, |r| WindowRegions::outer(r).columns)
    }

    fn rows(frame: &FrameLayout, id: WindowId) -> usize {
        frame
            .regions(id)
            .map_or(0, |r| WindowRegions::outer(r).rows)
    }

    /// `first` with `second` split off it `way`, laid out.
    fn two(first: WindowId, way: Way, second: WindowId, size: [usize; 2]) -> Splits {
        let mut splits = Splits::new(first);
        let frame = laid(&splits, size[0], size[1]);
        splits.split(first, way, second, &frame).unwrap();
        splits
    }

    #[test]
    fn the_edge_after_a_window_moves_and_no_other() {
        // A | B | C.
        let mut splits = two(A, Way::Across, B, [20, 90]);
        let frame = laid(&splits, 20, 90);
        splits.split(B, Way::Across, C, &frame).unwrap();
        let frame = laid(&splits, 20, 90);
        let (a, b, c) = (columns(&frame, A), columns(&frame, B), columns(&frame, C));
        assert_eq!(splits.move_edge(A, Way::Across, 4, &frame), 4);
        let frame = laid(&splits, 20, 90);
        assert_eq!(
            (columns(&frame, A), columns(&frame, B), columns(&frame, C)),
            (a + 4, b - 4, c),
            "only A's right edge moved"
        );
        assert_eq!(splits.move_edge(B, Way::Across, -3, &frame), -3);
        let frame = laid(&splits, 20, 90);
        assert_eq!(
            (columns(&frame, A), columns(&frame, B), columns(&frame, C)),
            (a + 4, b - 7, c + 3)
        );
    }

    #[test]
    fn an_edge_stops_where_a_window_has_its_smallest() {
        let mut splits = two(A, Way::Across, B, [20, 60]);
        let frame = laid(&splits, 20, 60);
        let b = columns(&frame, B);
        let moved = splits.move_edge(A, Way::Across, 1000, &frame);
        assert!(moved > 0 && moved.unsigned_abs() < b, "{moved} of {b}");
        let frame = laid(&splits, 20, 60);
        assert!(columns(&frame, B) > 0);
        assert_eq!(
            splits.move_edge(A, Way::Across, 1, &frame),
            0,
            "B at its smallest"
        );
    }

    #[test]
    fn no_edge_follows_the_last_window_or_one_not_in_the_tree() {
        let mut splits = two(A, Way::Across, B, [20, 60]);
        let frame = laid(&splits, 20, 60);
        assert!(splits.has_edge(A, Way::Across));
        assert!(!splits.has_edge(B, Way::Across) && !splits.has_edge(A, Way::Down));
        assert!(!splits.has_edge(C, Way::Across));
        assert_eq!(splits.move_edge(B, Way::Across, 2, &frame), 0, "B is last");
        assert_eq!(splits.move_edge(A, Way::Down, 2, &frame), 0, "no stack");
        assert_eq!(
            splits.move_edge(C, Way::Across, 2, &frame),
            0,
            "not in the tree"
        );
        assert_eq!(splits.move_edge(A, Way::Across, 0, &frame), 0);
    }

    #[test]
    fn stacked_windows_move_their_edge_up_and_down() {
        let mut splits = two(A, Way::Down, B, [30, 60]);
        let frame = laid(&splits, 30, 60);
        let (a, b) = (rows(&frame, A), rows(&frame, B));
        assert_eq!(splits.move_edge(A, Way::Down, -2, &frame), -2);
        let frame = laid(&splits, 30, 60);
        assert_eq!((rows(&frame, A), rows(&frame, B)), (a - 2, b + 2));
    }

    /// The edge after a window that ends its own run is its run's: A over B, beside C, and B's
    /// right edge is the stack's.
    #[test]
    fn a_window_at_the_end_of_its_run_moves_its_run_s_edge() {
        let mut splits = two(A, Way::Across, C, [30, 80]);
        let frame = laid(&splits, 30, 80);
        splits.split(A, Way::Down, B, &frame).unwrap();
        let frame = laid(&splits, 30, 80);
        let (a, c) = (columns(&frame, A), columns(&frame, C));
        assert!(splits.has_edge(B, Way::Across) && splits.has_edge(A, Way::Down));
        assert!(!splits.has_edge(B, Way::Down) && !splits.has_edge(C, Way::Across));
        assert_eq!(splits.move_edge(B, Way::Across, 5, &frame), 5);
        let frame = laid(&splits, 30, 80);
        assert_eq!(
            (columns(&frame, A), columns(&frame, B), columns(&frame, C)),
            (a + 5, a + 5, c - 5)
        );
    }
}
