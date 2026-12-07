//! The browser area's windows (ADR 0234): a new page's window below them all, across the
//! area's width, the area's top rows shared evenly, as Emacs's side window slots share theirs.
//! The person splits them further as the tree's (2026-12-07).
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type.

use super::{Child, FrameLayout, Node, Run, SPLIT_ROWS, Splits, Way};
use crate::window::WindowId;

impl Splits {
    /// Whether one more window below them all has room in `rows`: each window the text rows a
    /// split leaves, and its modeline.
    pub(crate) fn fits_below(&self, rows: usize) -> bool {
        self.root.least_rows().saturating_add(SPLIT_ROWS + 1) <= rows
    }

    /// Adds `new` below every window, across their width, and gives the top run's rows to
    /// each of its children evenly, the splits inside them kept.
    pub(crate) fn push_below(&mut self, new: WindowId) {
        let child = |node| Child {
            weight: 1,
            node,
            below: false,
        };
        match &mut self.root {
            Node::Run(run) if run.way == Way::Down && !run.pair => {
                run.children.push(child(Node::Window(new)));
                run.children.iter_mut().for_each(|c| c.weight = 1);
            }
            root => {
                let old = std::mem::replace(root, Node::Window(new));
                *root = Node::Run(Run {
                    way: Way::Down,
                    children: vec![child(old), child(Node::Window(new))],
                    pair: false,
                });
            }
        }
    }

    /// Whether `window` is in a run laid out `way`, which a resize that way moves it within.
    pub(crate) fn in_run(&self, window: WindowId, way: Way) -> bool {
        self.root.in_run(window, way)
    }

    /// The fewest columns the windows take side by side, as `layout` lays them out, each the
    /// narrowest a split leaves.
    pub(crate) fn least_across(&self, layout: &FrameLayout) -> usize {
        self.root.least(Way::Across, layout, self.gutter)
    }
}

impl Node {
    /// The fewest rows it takes, each window the text rows a split leaves and its modeline.
    fn least_rows(&self) -> usize {
        match self {
            Self::Window(_) => SPLIT_ROWS + 1,
            Self::Run(run) => {
                let each = run.children.iter().map(|c| c.node.least_rows());
                match run.way {
                    Way::Down => each.sum(),
                    Way::Across => each.max().unwrap_or(0),
                }
            }
        }
    }

    fn in_run(&self, window: WindowId, way: Way) -> bool {
        match self {
            Self::Window(_) => false,
            Self::Run(run) => {
                (run.children.iter()).any(|c| c.node.contains(window))
                    && (run.way == way || (run.children.iter()).any(|c| c.node.in_run(window, way)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u64) -> WindowId {
        WindowId::new(n)
    }

    #[test]
    fn pushed_windows_go_below_in_order() {
        let mut splits = Splits::new(id(1));
        splits.push_below(id(2));
        splits.push_below(id(3));
        assert_eq!(splits.iter().collect::<Vec<_>>(), [id(1), id(2), id(3)]);
        let Node::Run(run) = &splits.root else {
            panic!("a run");
        };
        assert_eq!(run.way, Way::Down);
        assert!(run.children.iter().all(|child| child.weight == 1));
    }

    #[test]
    fn a_window_pushed_below_columns_goes_under_them_all_and_keeps_their_weights() {
        let mut splits = Splits::side_by_side(id(1), id(2));
        if let Node::Run(run) = &mut splits.root {
            run.children[0].weight = 30;
            run.children[1].weight = 10;
        }
        splits.push_below(id(3));
        let Node::Run(run) = &splits.root else {
            panic!("a run");
        };
        assert_eq!(run.way, Way::Down);
        assert_eq!(run.children.len(), 2);
        assert!(run.children.iter().all(|child| child.weight == 1));
        let Node::Run(columns) = &run.children[0].node else {
            panic!("the columns, kept");
        };
        let weights: Vec<usize> = columns.children.iter().map(|c| c.weight).collect();
        assert_eq!(weights, [30, 10]);
        splits.push_below(id(4));
        assert_eq!(splits.iter().collect::<Vec<_>>(), [1, 2, 3, 4].map(id));
    }

    #[test]
    fn room_below_counts_rows_down_and_the_tallest_across() {
        let mut splits = Splits::new(id(1));
        assert!(splits.fits_below(6));
        assert!(!splits.fits_below(5));
        splits.push_below(id(2));
        splits.push_below(id(3));
        assert!(splits.fits_below(12));
        assert!(!splits.fits_below(11));
        // Columns side by side take the rows of the tallest.
        let mut columns = Splits::side_by_side(id(1), id(2));
        assert!(columns.fits_below(6));
        columns.push_below(id(3));
        assert!(columns.fits_below(9));
        assert!(!columns.fits_below(8));
    }

    #[test]
    fn a_window_is_in_a_run_of_a_way_at_any_depth() {
        let mut splits = Splits::side_by_side(id(1), id(2));
        splits.push_below(id(3));
        assert!(splits.in_run(id(1), Way::Across));
        assert!(splits.in_run(id(1), Way::Down));
        assert!(!splits.in_run(id(3), Way::Across));
        assert!(splits.in_run(id(3), Way::Down));
        assert!(!Splits::new(id(1)).in_run(id(1), Way::Down));
    }
}
