//! A window aside an area of the tree (ADR 0122, step 6b): a review's files pane, split at the
//! left of a window or of a whole pair, a given number of columns wide, and given back to the
//! area at its right when it goes; a pull request's commit list (ADR 0167), split above a
//! window or a whole pair, a given number of rows tall, and given back to the area below it;
//! the floating terminal's window (ADR 0202), below the whole tree, a share of its rows; and a
//! question's pop-up window (ADR 0228, step 6), split below a window or a whole pair, as tall as
//! what it lists, and the run of two windows alone that one shown in place is evened with.
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type.

use super::{Child, FrameLayout, Node, Run, SPLIT_COLUMNS, SPLIT_ROWS, Splits, TooSmall, Way};
use crate::frame::Percent;
use crate::window::WindowId;

impl Splits {
    /// Splits the window `at`, or the pair it is in, `way`, `new` before it, at its left
    /// across or above it down, taking `cells` of its columns or rows, a divider or a modeline
    /// included, or fewer as the rest keeps its smallest. Refused, as [`Splits::split`]
    /// refuses, when either would keep less than its smallest.
    pub(crate) fn split_aside(
        &mut self,
        at: WindowId,
        new: WindowId,
        way: Way,
        cells: usize,
        layout: &FrameLayout,
    ) -> Result<(), TooSmall> {
        let unit = self.root.unit(at).ok_or(TooSmall)?;
        if self.contains(new) {
            return Err(TooSmall);
        }
        let other = match way {
            Way::Across => Way::Down,
            Way::Down => Way::Across,
        };
        let total = unit.extent(way, layout);
        // Across, the new window always has a divider at its right; the area keeps its own.
        let new_least = match way {
            Way::Across => self.gutter + SPLIT_COLUMNS + 1,
            Way::Down => SPLIT_ROWS + 1,
        };
        let rest_least = unit.least(way, layout, self.gutter);
        let first = cells.min(total.saturating_sub(rest_least));
        let other_ok = unit.extent(other, layout) >= unit.least(other, layout, self.gutter);
        if first < new_least || !other_ok {
            return Err(TooSmall);
        }
        self.root
            .split(at, way, new, [first, total - first], true, layout);
        Ok(())
    }

    /// Splits the window `at`, or the pair it is in, `new` below it, taking `cells` of its rows,
    /// a modeline included, but never fewer than a split leaves, nor more than the rest leaves
    /// as it keeps its smallest: a question's pop-up window, fitted to what it lists as Emacs's
    /// `fit-window-to-buffer` fits `dired-mark-pop-up`'s (ADR 0228, step 6). No other window
    /// changes. Refused, as [`Splits::split`] refuses, when either would keep less than its
    /// smallest.
    pub(crate) fn split_below(
        &mut self,
        at: WindowId,
        new: WindowId,
        cells: usize,
        layout: &FrameLayout,
    ) -> Result<(), TooSmall> {
        let unit = self.root.unit(at).ok_or(TooSmall)?;
        if self.contains(new) {
            return Err(TooSmall);
        }
        let total = unit.extent(Way::Down, layout);
        let new_least = SPLIT_ROWS + 1;
        let rest_least = unit.least(Way::Down, layout, self.gutter);
        let second = cells.max(new_least).min(total.saturating_sub(rest_least));
        let across_ok =
            unit.extent(Way::Across, layout) >= unit.least(Way::Across, layout, self.gutter);
        if second < new_least || !across_ok {
            return Err(TooSmall);
        }
        self.root
            .split(at, Way::Down, new, [total - second, second], false, layout);
        Ok(())
    }

    /// The way the run lays out `a` and `b` when they are its only two children, each a window,
    /// as Emacs's `window--even-window-sizes` asks of a window shown in place and the selected
    /// one (ADR 0228, step 6). None otherwise, and for a pair, which keeps its halves even.
    pub(crate) fn only_two(&self, a: WindowId, b: WindowId) -> Option<Way> {
        fn find(node: &Node, a: WindowId, b: WindowId) -> Option<Way> {
            let Node::Run(run) = node else {
                return None;
            };
            let window = |child: &Child| match child.node {
                Node::Window(id) => Some(id),
                Node::Run(_) => None,
            };
            if let [one, two] = &run.children[..]
                && !run.pair
            {
                let pair = (window(one), window(two));
                if pair == (Some(a), Some(b)) || pair == (Some(b), Some(a)) {
                    return Some(run.way);
                }
            }
            run.children
                .iter()
                .find_map(|child| find(&child.node, a, b))
        }
        find(&self.root, a, b)
    }

    /// Puts `new` below the whole tree, across its whole width, taking `share` of its rows, a
    /// modeline included, or fewer as the rest keeps its smallest (ADR 0202). The windows above
    /// keep their proportions. Refused, as [`Splits::split`] refuses, when the new window would
    /// keep less than its smallest.
    pub(crate) fn split_below_all(
        &mut self,
        new: WindowId,
        share: Percent,
        layout: &FrameLayout,
    ) -> Result<(), TooSmall> {
        if self.contains(new) {
            return Err(TooSmall);
        }
        let total = self.root.extent(Way::Down, layout);
        let wanted = total * usize::from(share.get()) / 100;
        let rest_least = self.root.least(Way::Down, layout, self.gutter);
        let second = wanted.min(total.saturating_sub(rest_least));
        if second < SPLIT_ROWS + 1 {
            return Err(TooSmall);
        }
        let first = total - second;
        let below = Child {
            weight: second,
            node: Node::Window(new),
            below: true,
        };
        match &mut self.root {
            // A run down the frame takes it as one more child, so that no run holds a run of
            // its own way; its children's weights, their cells now, make `first` between them.
            Node::Run(run) if run.way == Way::Down && !run.pair => {
                run.reset(layout);
                let above: usize = run.children.iter().map(|child| child.weight).sum();
                let weight = (second * above).div_ceil(first.max(1)).max(1);
                run.children.push(Child { weight, ..below });
            }
            root => {
                let above = std::mem::replace(root, Node::Window(new));
                *root = Node::Run(Run {
                    way: Way::Down,
                    children: vec![
                        Child {
                            weight: first,
                            node: above,
                            below: false,
                        },
                        below,
                    ],
                    pair: false,
                });
            }
        }
        Ok(())
    }

    /// Whether `window` is the one [`Splits::split_below_all`] made, still the last of the run
    /// down the frame and still a window: once split, or moved, it goes as any window does.
    pub(super) fn is_below_all(&self, window: WindowId) -> bool {
        let Node::Run(run) = &self.root else {
            return false;
        };
        run.way == Way::Down
            && !run.pair
            && (run.children.last())
                .is_some_and(|child| child.below && child.node.is_unit_of(window))
    }

    /// Takes the window [`Splits::split_below_all`] made, which [`Splits::is_below_all`] says
    /// `window` is, out of the tree, its rows going back to the windows above in proportion, as
    /// they were before it.
    pub(super) fn remove_below_all(&mut self, window: WindowId, layout: &FrameLayout) -> bool {
        let Node::Run(run) = &mut self.root else {
            return false;
        };
        debug_assert!(
            run.children
                .last()
                .is_some_and(|child| child.node.is_unit_of(window))
        );
        // Their weights, their cells now, share the whole height again.
        run.reset(layout);
        run.children.pop();
        if run.children.len() == 1
            && let Some(child) = run.children.pop()
        {
            self.root = child.node;
        }
        true
    }

    /// Takes `window` out of the tree as [`Splits::remove`] does, its cells going to the window
    /// or run after it, as a window split at the left or above gives them back.
    pub(crate) fn remove_toward_next(&mut self, window: WindowId, layout: &FrameLayout) -> bool {
        self.remove_giving(window, layout, true)
    }
}
