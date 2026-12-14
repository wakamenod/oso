//! A drag in the gap after a card, or on a divider, moves that window's edge (ADR 0298): a
//! left press there begins it, the pointer moves the edge by the whole cells it went since the
//! press, and the release ends it. No window is selected, and no point moves.
//!
//! Must not depend on: how a frame is drawn, beyond the size of a cell.

use oso_core::frame::Way;
use oso_core::window::WindowId;
use oso_platform::window::{MouseButton, Position};

use super::super::super::App;
use super::Drag;

/// A drag that moves the edge after `window` along `way`: the pointer's whole pixel along it
/// at the press, `from`, and the cells the edge has moved so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct EdgeDrag {
    window: WindowId,
    way: Way,
    from: i64,
    moved: isize,
}

impl App {
    /// The drag a left press at `at` begins in the gap after a tiled window or on its divider,
    /// if it is in one: one that moves that window's edge.
    pub(super) fn edge_pressed(&self, at: Position) -> Option<Drag> {
        let grid = self.view.as_ref()?.render_state.pixel_grid();
        let (window, way) = self.editor.frame().gap_at(grid, at.x, at.y)?;
        Some(Drag::Edge(EdgeDrag {
            window,
            way,
            from: along(at, way),
            moved: 0,
        }))
    }

    /// Moves the edge of `drag`, held by `button`, by the whole cells the pointer at `at` went
    /// along its way since the press, less what it moved already: as far as its windows let
    /// it. Returns whether the frame changed.
    pub(super) fn drag_edge(&mut self, button: MouseButton, drag: EdgeDrag, at: Position) -> bool {
        let Some(view) = self.view.as_ref() else {
            return false;
        };
        let grid = view.render_state.pixel_grid();
        let ([left, top], [right, bottom]) = (grid.cell(0, 0), grid.cell(1, 1));
        let cell = f64::from(match drag.way {
            Way::Across => right - left,
            Way::Down => bottom - top,
        });
        if cell <= 0.0 {
            return false;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            reason = "a pointer's pixels over a cell's are a few hundred cells at most"
        )]
        let wanted = ((along(at, drag.way) - drag.from) as f64 / cell).round() as isize;
        let step = (self.editor).move_split(drag.window, drag.way, wanted - drag.moved);
        let moved = drag.moved + step;
        let drag = Drag::Edge(EdgeDrag { moved, ..drag });
        self.terminals.pointer.pressed = Some((button, drag));
        if step != 0 {
            self.request_redraw();
        }
        step != 0
    }
}

/// The pointer's whole pixel along `way`: its x across, its y down.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a pointer is on the surface, whose pixels fit"
)]
fn along(at: Position, way: Way) -> i64 {
    match way {
        Way::Across => at.x.round() as i64,
        Way::Down => at.y.round() as i64,
    }
}
