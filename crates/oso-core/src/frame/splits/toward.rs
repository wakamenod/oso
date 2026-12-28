//! The windows of the tree that touch one of them on a side, by the tree alone: under cards the
//! cells of two windows side by side are not on one grid (ADR 0298).
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type.

use super::{Node, Run, Side, Splits, Way};
use crate::window::WindowId;

impl Side {
    /// The way windows that touch on it are laid out.
    pub(in crate::frame) fn way(self) -> Way {
        match self {
            Self::Left | Self::Right => Way::Across,
            Self::Up | Self::Down => Way::Down,
        }
    }

    fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
        }
    }
}

impl Splits {
    /// The windows `shown` that touch `window` on `side`, in the tree's order: none at the
    /// tree's edge. A window not shown takes no room, so what is past it touches.
    pub(crate) fn toward(
        &self,
        window: WindowId,
        side: Side,
        shown: &dyn Fn(WindowId) -> bool,
    ) -> Vec<WindowId> {
        self.root.toward(window, side, shown)
    }

    /// The windows `shown` at the tree's edge on `side`, in its order.
    pub(crate) fn at_edge(&self, side: Side, shown: &dyn Fn(WindowId) -> bool) -> Vec<WindowId> {
        self.root.at_edge(side, shown)
    }
}

impl Node {
    fn toward(
        &self,
        window: WindowId,
        side: Side,
        shown: &dyn Fn(WindowId) -> bool,
    ) -> Vec<WindowId> {
        let Self::Run(run) = self else {
            return Vec::new();
        };
        let Some(index) = run.children.iter().position(|c| c.node.contains(window)) else {
            return Vec::new();
        };
        let inside = run.children[index].node.toward(window, side, shown);
        if !inside.is_empty() || run.way != side.way() {
            return inside;
        }
        let past = match side {
            Side::Left | Side::Up => 0..index,
            Side::Right | Side::Down => index + 1..run.children.len(),
        };
        run.nearest(past, side.opposite(), shown)
    }

    fn at_edge(&self, side: Side, shown: &dyn Fn(WindowId) -> bool) -> Vec<WindowId> {
        match self {
            Self::Window(id) => Vec::from_iter(shown(*id).then_some(*id)),
            Self::Run(run) if run.way == side.way() => {
                run.nearest(0..run.children.len(), side, shown)
            }
            Self::Run(run) => (run.children.iter())
                .flat_map(|c| c.node.at_edge(side, shown))
                .collect(),
        }
    }
}

impl Run {
    /// The windows at the edge on `side` of the outermost of the children `among` that shows
    /// any there.
    fn nearest(
        &self,
        among: std::ops::Range<usize>,
        side: Side,
        shown: &dyn Fn(WindowId) -> bool,
    ) -> Vec<WindowId> {
        let mut each = self.children[among]
            .iter()
            .map(|c| c.node.at_edge(side, shown))
            .filter(|windows| !windows.is_empty());
        match side {
            Side::Left | Side::Up => each.next(),
            Side::Right | Side::Down => each.next_back(),
        }
        .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{FrameSize, layout};
    use super::*;

    const fn id(n: u64) -> WindowId {
        WindowId::new(n)
    }

    /// Three side by side: `0`, a column of `1` and `2` side by side over `3`, and `4`. Each of
    /// `made` is a window, the way it is split and the new one.
    fn tree() -> Splits {
        let mut splits = Splits::new(id(0));
        let size = FrameSize {
            rows: 100,
            columns: 400,
        };
        let made = [
            (0, Way::Across, 1),
            (1, Way::Across, 4),
            (1, Way::Down, 3),
            (1, Way::Across, 2),
        ];
        for (at, way, new) in made {
            let frame = layout(size, &splits, id(0), |_| 0);
            splits.split(id(at), way, id(new), &frame).unwrap();
        }
        splits
    }

    #[test]
    fn the_windows_past_an_edge_are_those_that_touch_it() {
        let splits = tree();
        let toward = |from, side| splits.toward(id(from), side, &|_| true);
        assert_eq!(toward(0, Side::Right), [id(1), id(3)]);
        assert_eq!(toward(1, Side::Right), [id(2)]);
        assert_eq!(toward(2, Side::Right), [id(4)]);
        assert_eq!(toward(4, Side::Left), [id(2), id(3)]);
        assert_eq!(toward(3, Side::Up), [id(1), id(2)]);
        assert_eq!(toward(2, Side::Down), [id(3)]);
        assert_eq!(toward(3, Side::Left), [id(0)]);
        for (from, side) in [(0, Side::Left), (4, Side::Right), (0, Side::Down)] {
            assert!(toward(from, side).is_empty(), "{from} {side:?}");
        }
        assert_eq!(splits.at_edge(Side::Up, &|_| true), [0, 1, 2, 4].map(id));
    }

    #[test]
    fn a_window_with_no_cells_is_passed_over() {
        let splits = tree();
        let toward = |from, side, hidden: &[u64]| {
            splits.toward(id(from), side, &|window| !hidden.contains(&window.get()))
        };
        assert_eq!(toward(1, Side::Right, &[2]), [id(4)]);
        assert_eq!(toward(0, Side::Right, &[1, 2, 3]), [id(4)]);
        assert_eq!(toward(4, Side::Left, &[2]), [id(1), id(3)]);
    }
}
