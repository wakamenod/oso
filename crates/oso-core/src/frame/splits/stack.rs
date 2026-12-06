//! The browser area's windows (ADR 0234): one above another, a new one at the bottom, the
//! rows shared evenly among them, as Emacs's side window slots share theirs.
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type.

use super::{Child, Node, Run, SPLIT_ROWS, Splits, Way};
use crate::window::WindowId;

impl Splits {
    /// Whether `count` windows stacked have room in `rows`: each the text rows a split leaves,
    /// and its modeline.
    pub(crate) fn stack_fits(count: usize, rows: usize) -> bool {
        count.saturating_mul(SPLIT_ROWS + 1) <= rows
    }

    /// Adds `new` below every window, and gives every window the same rows.
    pub(crate) fn push_below(&mut self, new: WindowId) {
        let child = |node| Child {
            weight: 1,
            node,
            below: false,
        };
        match &mut self.root {
            Node::Run(run) if run.way == Way::Down && !run.pair => {
                run.children.push(child(Node::Window(new)));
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
        self.balance();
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
    fn a_stack_fits_three_rows_a_window() {
        assert!(Splits::stack_fits(3, 9));
        assert!(!Splits::stack_fits(4, 11));
        assert!(Splits::stack_fits(0, 0));
    }
}
