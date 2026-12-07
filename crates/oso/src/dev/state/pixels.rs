//! Where `get-state`'s rows are in pixels (ADR 0246): each entry's top and height, so that an
//! e2e flow can read them and click on them, and where the frame's cells are on the surface.
//!
//! Must not depend on: `app`, winit or sockets.

use oso_core::frame::PixelGrid;
use oso_core::window::Screen;
use serde_json::{Value, json};

/// Adds `tops` and `heights` to `text`, one for each of its first `entries` rows, as `screen`
/// places them: a block's rows, one entry, its first row's top and its rows' heights summed;
/// and `vscroll`, the pixels of the first row above the window's top (ADR 0246), so that a row
/// is at its top less it.
pub(super) fn add_places(text: &mut Value, screen: &Screen, entries: usize) {
    let mut places: Vec<(u32, u32)> = Vec::with_capacity(entries);
    for row in screen.rows() {
        match (row.block, places.last_mut()) {
            (Some(block), Some(last)) if block.row > 0 => {
                last.1 = last.1.saturating_add(row.height)
            }
            _ => places.push((row.top, row.height)),
        }
    }
    places.truncate(entries);
    text["tops"] = json!(places.iter().map(|place| place.0).collect::<Vec<_>>());
    text["heights"] = json!(places.iter().map(|place| place.1).collect::<Vec<_>>());
    text["vscroll"] = json!(screen.vscroll());
}

/// Where the frame's cells are on the surface, in physical pixels: the first cell's top-left
/// corner and a cell's size, or null before the window opens.
pub fn grid_state(grid: Option<PixelGrid>) -> Value {
    grid.map_or(Value::Null, |grid| {
        let ([x, y], [right, bottom]) = (grid.cell(0, 0), grid.cell(1, 1));
        json!({ "origin": [x, y], "cell": [right - x, bottom - y] })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_is_its_first_cells_corner_and_a_cells_size() {
        let grid = PixelGrid::new(9.0, 18.0);
        let expected = json!({ "origin": [8.0, 8.0], "cell": [9.0, 18.0] });
        assert_eq!(grid_state(Some(grid)), expected);
        assert_eq!(grid_state(None), Value::Null);
    }
}
