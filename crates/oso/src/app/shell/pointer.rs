//! Where the pointer is over winit's window, and the shape it takes there (ADR 0298): the
//! areas the app gave, looked up as winit reports each move, so that the shell changes the
//! pointer only when its shape does.
//!
//! Must not depend on: winit, which only the shell names, or what an area is for.

use std::cell::{Cell, RefCell};

use oso_platform::window::{PointerArea, PointerShape, Position};

/// Where the pointer is over the window, and where it last was, kept after it left.
#[derive(Default)]
pub(super) struct Place {
    /// None once it left, so the wheel scrolls nothing.
    pub(super) over: Cell<Option<Position>>,
    /// Where a release outside the window is placed, so a drag always gets its end.
    pub(super) last: Cell<Option<Position>>,
}

/// The areas the pointer takes a shape over, and the shape it was last given.
#[derive(Default)]
pub(super) struct Shapes {
    areas: RefCell<Vec<PointerArea>>,
    shown: Cell<Option<PointerShape>>,
}

impl Shapes {
    pub(super) fn set(&self, areas: Vec<PointerArea>) {
        *self.areas.borrow_mut() = areas;
    }

    /// The shape the pointer at `at` takes, or none for the usual pointer, when it is not the
    /// one shown; None while it stays.
    pub(super) fn changed(&self, at: Option<Position>) -> Option<Option<PointerShape>> {
        let over = |area: &&PointerArea, at: Position| {
            let (x, y) = (at.x as f32, at.y as f32);
            (area.x..area.x + area.width).contains(&x)
                && (area.y..area.y + area.height).contains(&y)
        };
        let shape = at.and_then(|at| {
            let areas = self.areas.borrow();
            areas
                .iter()
                .find(|area| over(area, at))
                .map(|area| area.shape)
        });
        (shape != self.shown.replace(shape)).then_some(shape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shape_changes_only_as_the_pointer_enters_or_leaves_an_area() {
        let shapes = Shapes::default();
        let at = |x: f64| Some(Position { x, y: 5.0 });
        assert_eq!(
            shapes.changed(at(15.0)),
            None,
            "the usual pointer, as shown"
        );
        shapes.set(vec![PointerArea {
            x: 10.0,
            y: 0.0,
            width: 8.0,
            height: 100.0,
            shape: PointerShape::ResizeAcross,
        }]);
        assert_eq!(
            shapes.changed(at(15.0)),
            Some(Some(PointerShape::ResizeAcross))
        );
        assert_eq!(shapes.changed(at(12.0)), None, "still over it");
        assert_eq!(
            shapes.changed(at(18.0)),
            Some(None),
            "its right end is outside"
        );
        assert_eq!(shapes.changed(None), None, "outside the window, as before");
    }
}
