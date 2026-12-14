//! Where the frame's cells are on the surface (ADR 0298, "Pixel gaps"): the frame's size and
//! the surface's pixels given to the editor on a resize, the origins lent to the renderer beside
//! the panes, each float's on its panes, and the frame laid out again for a surface it was not
//! laid out for.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::editor::Editor;
use oso_core::frame::FrameSize;
use oso_render::{Origins, Pane};

use super::Cells;
use crate::app::App;

impl Cells {
    /// Runs `draw` with these cells and where `editor` places the frame's cells under cards, for
    /// the renderer beside the panes (ADR 0298), in room kept from frame to frame.
    pub(super) fn with_origins<R>(
        &mut self,
        editor: &Editor,
        draw: impl FnOnce(&mut Self, Origins<'_>) -> R,
    ) -> R {
        let mut cells = std::mem::take(&mut self.origins);
        cells.clear();
        cells.extend(editor.frame().origins());
        let origins = Origins { cells: &cells };
        let drawn = draw(self, origins);
        self.origins = cells;
        drawn
    }
}

/// Calls `add` to add a float's panes to `list`, and puts each pane it adds on the grid whose
/// cell `(0, 0)` is at `origin` under cards: its anchor's (ADR 0298, ADR 0315).
pub(super) fn on_grid<'a>(
    list: &mut Vec<Pane<'a>>,
    origin: [u32; 2],
    add: impl FnOnce(&mut Vec<Pane<'a>>),
) {
    let start = list.len();
    add(list);
    for pane in &mut list[start..] {
        pane.origin = Some(origin);
    }
}

/// Lays `editor`'s frame out again if it was not for the surface the renderer has, of `size`
/// cells and `surface` pixels: one recovered from an error can be configured before `Resized`
/// says so. Under cards it takes the pixels (ADR 0298). Returns whether it had to.
pub(super) fn catch_up(editor: &mut Editor, size: FrameSize, surface: (u32, u32)) -> bool {
    if editor.frame().fits(size, surface) {
        return false;
    }
    editor.set_surface(surface.0, surface.1);
    if editor.frame().cards().is_none() {
        editor.set_frame_size(size);
    }
    true
}

impl App {
    /// Tells the editor how many whole cells the window holds, and where they are: under cards,
    /// the surface's pixels they are laid out on (ADR 0298).
    pub(in crate::app) fn update_frame_size(&mut self) {
        let Some(view) = &self.view else {
            return;
        };
        self.editor.set_pixel_grid(view.render_state.pixel_grid());
        let size = view.render_state.frame_size();
        self.sync_cards();
        if self.editor.frame().cards().is_none() {
            self.editor.set_frame_size(size);
        }
    }
}
