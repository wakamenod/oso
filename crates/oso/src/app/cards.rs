//! Tiled windows as cards with pixel gaps between them (ADR 0298, "Pixel gaps"): the editor lays
//! them out on the surface's pixels, and the renderer draws each window's panes at its own origin.
//! Both take the same cards, from `[ui] pane_cards` and `pane_gap` at the display's scale.
//!
//! Must not depend on: key presses or commands; this only carries settings and sizes over.

use oso_core::editor::Editor;
use oso_core::frame::{Cards, CellRect, PixelGrid};
use oso_core::window::WindowId;

use super::App;

/// The padding inside a card's edge above and below its cells, and at their sides, in points
/// (ADR 0298, as amended): not a setting.
const PADDING: f64 = 4.0;
const SIDES: f64 = 8.0;

impl App {
    /// Gives the editor and the renderer the cards in force, and the editor the surface's size
    /// they are laid out on. Called when the window opens or is resized, its scale changes, and a
    /// look applies the settings. A change lays the frame out again and asks for a frame. Does
    /// nothing before the window is open.
    pub(super) fn sync_cards(&mut self) {
        let Some(view) = &mut self.view else {
            return;
        };
        let scale = view.window.scale_factor();
        let gap = self.configuration.pane_gap();
        let cards = (self.configuration.pane_cards()).then(|| cards_at(gap, scale));
        let (width, height) = view.render_state.surface_size();
        self.editor.set_surface(width, height);
        self.editor.set_cards(cards);
        let redraw = view.render_state.set_cards(cards);
        view.redraw_if(redraw);
    }
}

/// The host's `grid` as `editor` places the buffer float's cells on it, as the renderer draws
/// them: under cards the grid of its family's anchor, a request's for a call's questions' float
/// and a view's for the others (ADR 0298, ADR 0315).
pub(in crate::app) fn buffer_float_grid(editor: &Editor, grid: PixelGrid) -> PixelGrid {
    on(
        editor,
        grid,
        editor.float_origin(editor.buffer_float_family()),
    )
}

/// The host's `grid` as `editor` places a float at point on it, the completion popup or a
/// description, and the innermost prompt's float: under cards on the grid of the selected
/// window's region (ADR 0298, ADR 0315).
pub(in crate::app) fn point_grid(editor: &Editor, grid: PixelGrid) -> PixelGrid {
    on(editor, grid, editor.selected_origin())
}

/// `grid` with the frame's cell `(0, 0)` at `origin` under cards, as it is without them.
fn on(editor: &Editor, grid: PixelGrid, origin: [u32; 2]) -> PixelGrid {
    match editor.frame().cards() {
        Some(_) => grid.with_origin(origin),
        None => grid,
    }
}

/// The host's `grid` as `editor` places `window`'s `text` on it: under cards a tiled window's
/// own grid, and the buffer float's, as the floating terminal's, [`buffer_float_grid`]'s
/// (ADR 0298, ADR 0315).
pub(in crate::app) fn text_grid(
    editor: &Editor,
    grid: PixelGrid,
    (window, text): (WindowId, CellRect),
) -> PixelGrid {
    if editor.frame().regions(window).is_some() {
        editor.frame().grid_of(grid, text)
    } else {
        buffer_float_grid(editor, grid)
    }
}

/// Cards `gap` points apart at the display's `scale`, in whole physical pixels.
fn cards_at(gap: u8, scale: f64) -> Cards {
    let pixels = |points: f64| {
        let pixels = (points * scale).round();
        // `[ui] pane_gap` is at most 16 points, and a scale is a few times 1.
        if pixels.is_finite() && pixels > 0.0 {
            pixels as u32
        } else {
            0
        }
    };
    Cards {
        gap: pixels(f64::from(gap)),
        padding: pixels(PADDING),
        sides: pixels(SIDES),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_are_whole_pixels_at_the_scale() {
        assert_eq!(
            cards_at(6, 2.0),
            Cards {
                gap: 12,
                padding: 8,
                sides: 16,
            }
        );
        assert_eq!(
            cards_at(5, 1.5),
            Cards {
                gap: 8,
                padding: 6,
                sides: 12
            }
        );
        assert_eq!(cards_at(0, 1.0).gap, 0);
        assert_eq!(cards_at(6, f64::NAN), Cards::default());
    }
}
