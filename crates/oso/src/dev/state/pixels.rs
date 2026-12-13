//! Where `get-state`'s rows are in pixels (ADR 0246): each entry's top and height, so that an
//! e2e flow can read them and click on them, and where the frame's cells are on the surface.
//!
//! Must not depend on: `app`, winit or sockets.

use oso_core::editor::Editor;
use oso_core::frame::{FloatRegions, PixelGrid, PixelRect};
use oso_core::window::Screen;
use serde_json::{Value, json};

/// Adds `tops` and `heights` to `text`, one for each of its first `entries` rows, as `screen`
/// places them, a block's row as tall as the block; and `vscroll`, the pixels of the first row
/// above the window's top (ADR 0246), so that a row is at its top less it.
pub(super) fn add_places(text: &mut Value, screen: &Screen, entries: usize) {
    let places: Vec<(u32, u32)> = (screen.rows().iter())
        .take(entries)
        .map(|row| (row.top, row.height))
        .collect();
    text["tops"] = json!(places.iter().map(|place| place.0).collect::<Vec<_>>());
    text["heights"] = json!(places.iter().map(|place| place.1).collect::<Vec<_>>());
    text["vscroll"] = json!(screen.vscroll());
}

/// Where the frame's cells are on the surface, in physical pixels: the first cell's top-left
/// corner, a cell's size and a scaled line's cell's (ADR 0246), or null before the window
/// opens.
pub fn grid_state(grid: Option<PixelGrid>) -> Value {
    grid.map_or(Value::Null, |grid| {
        let ([x, y], [right, bottom]) = (grid.cell(0, 0), grid.cell(1, 1));
        json!({
            "origin": [x, y],
            "cell": [right - x, bottom - y],
            "scaled": grid.scaled_cell(),
        })
    })
}

/// Adds where the selected window's cursor and the floats at its row are on the surface, in
/// physical pixels, each `[x, y, width, height]` (ADR 0246): `cursor.px`, the place the input
/// method is given ([`Editor::cursor_area`]), null while the cursor's row is out of view, and
/// `popup.px` and `hover.px`, the completion popup's and the description's panels, shifted to
/// the row's pixel edge. Nothing before the window opens, nor while a buffer that may hold
/// secrets shows, as the cursor is left out then.
///
/// `grid` is the floats' grid: under cards that of the window they are about (ADR 0298).
pub fn add_pixels(editor: &Editor, grid: Option<PixelGrid>, state: &mut Value) {
    let Some(grid) = grid.filter(|_| !editor.shows_secret()) else {
        return;
    };
    let px = |rect: Option<PixelRect>| {
        rect.map_or(Value::Null, |rect| {
            json!([rect.x, rect.y, rect.width, rect.height])
        })
    };
    let float = |regions: Option<FloatRegions>| {
        px(regions.map(|regions| grid.moved(regions.shift as f32).rect(regions.outer)))
    };
    if state["cursor"].is_object() {
        state["cursor"]["px"] = px(editor.cursor_area(grid));
    }
    if state["popup"].is_object() {
        let mut screen = Screen::default();
        editor.screen(&mut screen);
        state["popup"]["px"] = float(editor.completion_popup_regions(&screen));
    }
    if state["hover"].is_object() {
        state["hover"]["px"] = float(editor.hover_layout());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_is_its_first_cells_corner_and_a_cells_size() {
        let grid = PixelGrid::new(9.0, 18.0).with_scaled(11.0, 22.0);
        let expected = json!({
            "origin": [8.0, 8.0],
            "cell": [9.0, 18.0],
            "scaled": [11.0, 22.0],
        });
        assert_eq!(grid_state(Some(grid)), expected);
        assert_eq!(grid_state(None), Value::Null);
    }

    /// The cursor's place for the input method, and null for floats that do not show; nothing
    /// before the window opens.
    #[test]
    fn the_cursor_is_given_in_pixels_where_the_input_method_gets_it() {
        use oso_core::buffer::Buffer;
        use oso_core::frame::FrameSize;

        let mut editor = Editor::with_buffer(Buffer::from_text("t", "ab\ncd"));
        editor.set_frame_size(FrameSize {
            rows: 10,
            columns: 40,
        });
        let grid = PixelGrid::new(9.0, 18.0);
        editor.set_pixel_grid(grid);
        let mut state = json!({ "cursor": { "offset": 0 }, "popup": null, "hover": null });
        add_pixels(&editor, None, &mut state);
        assert_eq!(state["cursor"].get("px"), None, "no window yet");
        add_pixels(&editor, Some(grid), &mut state);
        let area = editor.cursor_area(grid).unwrap();
        let expected = json!([area.x, area.y, area.width, area.height]);
        assert_eq!(state["cursor"]["px"], expected);
        assert_eq!(
            (&state["popup"], &state["hover"]),
            (&Value::Null, &Value::Null)
        );
    }
}
