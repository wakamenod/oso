//! Where the pointer is in a window's text, in pixels from the text area's top left, by which
//! a click or a drag finds its row and its cell (ADR 0183, ADR 0246, ADR 0269).
//!
//! Must not depend on: the app or the editor; it reads only the frame's pixel grid.

use oso_core::frame::{CellRect, PixelGrid};
use oso_platform::window::Position;

/// Where the pointer `at` is in a window's text area `text` on `grid`: its pixel down from the
/// area's top, by which a click finds its row, and across from its left, by which it finds its
/// cell, a scaled line's wider (ADR 0246). `None` above the area, left of it, or in the frame's
/// margins.
pub(super) fn text_place(grid: PixelGrid, text: CellRect, at: Position) -> Option<(u32, u32)> {
    let (row, column) = grid.cell_at(at.x, at.y)?;
    row.checked_sub(text.row)?;
    column.checked_sub(text.column)?;
    let [left, top] = grid.cell(
        i64::try_from(text.row).ok()?,
        i64::try_from(text.column).ok()?,
    );
    let px = |value: f64| u32::try_from(whole(value)).unwrap_or(u32::MAX);
    Some((px(at.y - f64::from(top)), px(at.x - f64::from(left))))
}

/// `value` rounded down to a whole number, 0 for one below 0 or not finite.
pub(super) fn whole(value: f64) -> usize {
    if value.is_finite() && value >= 0.0 {
        // In range by the check, and whole by `floor`: the cast saturates past `usize`.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked above"
        )]
        let whole = value.floor() as usize;
        whole
    } else {
        0
    }
}

/// Where the pointer `at` is in a window's text area `text` on `grid` during a drag: its pixel
/// down from the area's top and across from its left, as [`text_place`] gives them, but kept
/// inside the area, so that a drag past an edge goes on along it.
pub(super) fn drag_place(grid: PixelGrid, text: CellRect, at: Position) -> Option<(u32, u32)> {
    let corner = |row: usize, column: usize| {
        Some(grid.cell(i64::try_from(row).ok()?, i64::try_from(column).ok()?))
    };
    let [left, top] = corner(text.row, text.column)?;
    let [right, bottom] = corner(text.row + text.rows, text.column + text.columns)?;
    let within = |value: f64, from: f32, to: f32| {
        let last = (f64::from(to) - f64::from(from) - 1.0).max(0.0);
        let pixel = (value - f64::from(from)).clamp(0.0, last);
        u32::try_from(whole(pixel)).unwrap_or(u32::MAX)
    };
    Some((within(at.y, top, bottom), within(at.x, left, right)))
}

#[cfg(test)]
mod tests {
    use super::drag_place;
    use oso_core::frame::{CellRect, PixelGrid};
    use oso_platform::window::Position;

    #[test]
    fn a_drag_past_an_edge_of_the_text_keeps_to_it() {
        let grid = PixelGrid::new(10.0, 20.0);
        let text = CellRect {
            row: 2,
            column: 3,
            rows: 4,
            columns: 5,
        };
        let [left, top] = grid.cell(2, 3);
        let at = |x: f32, y: f32| Position {
            x: f64::from(left + x),
            y: f64::from(top + y),
        };
        assert_eq!(drag_place(grid, text, at(12.0, 25.0)), Some((25, 12)));
        // Above and left of it: its first row and column.
        assert_eq!(drag_place(grid, text, at(-30.0, -50.0)), Some((0, 0)));
        // Below and right of it: its last pixels, inside its last row and column.
        assert_eq!(drag_place(grid, text, at(500.0, 900.0)), Some((79, 49)));
    }
}
