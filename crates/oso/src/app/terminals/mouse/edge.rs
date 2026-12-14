//! A drag in the gap after a card, or on a divider, moves that window's edge (ADR 0298): a
//! left press there begins it, the pointer moves the edge by the whole cells it went since the
//! press, and the release ends it. No window is selected, and no point moves.
//!
//! Must not depend on: how a frame is drawn, beyond the size of a cell.

use oso_core::frame::Way;
use oso_core::window::WindowId;
use oso_platform::window::{MouseButton, PointerArea, PointerShape, Position};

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

impl App {
    /// Gives the window the areas the pointer takes the resize shape over, when they changed
    /// (ADR 0298): the gaps, or dividers, a drag moves an edge from; and while an edge's drag
    /// goes on, the whole drawable, in its way's shape, so that the pointer keeps it as it
    /// runs ahead of the gap.
    pub(in crate::app) fn show_edge_pointer(&mut self) {
        let Some(view) = self.view.as_ref() else {
            return;
        };
        let areas = if let Some((_, Drag::Edge(drag))) = self.terminals.pointer.pressed {
            let (width, height) = view.window.inner_size();
            #[expect(
                clippy::cast_precision_loss,
                reason = "a surface's pixels are far below f32's whole numbers"
            )]
            let (width, height) = (width as f32, height as f32);
            let shape = shape(drag.way);
            vec![PointerArea {
                x: 0.0,
                y: 0.0,
                width,
                height,
                shape,
            }]
        } else {
            let grid = view.render_state.pixel_grid();
            let areas = self.editor.edge_areas(grid).into_iter();
            areas
                .map(|(r, way)| PointerArea {
                    x: r.x,
                    y: r.y,
                    width: r.width,
                    height: r.height,
                    shape: shape(way),
                })
                .collect()
        };
        if areas != self.terminals.pointer.areas {
            view.window.set_pointer_areas(areas.clone());
            self.terminals.pointer.areas = areas;
        }
    }
}

impl App {
    /// The areas the window was last given for the resize pointer, for the dev state: each
    /// one's pixels and its shape, `across` or `down`.
    #[cfg(feature = "dev")]
    pub(in crate::app) fn pointer_areas_state(&self) -> serde_json::Value {
        let areas = self.terminals.pointer.areas.iter().map(|area| {
            let shape = match area.shape {
                PointerShape::ResizeAcross => "across",
                PointerShape::ResizeDown => "down",
            };
            let (x, y, width, height) = (area.x, area.y, area.width, area.height);
            serde_json::json!({ "x": x, "y": y, "width": width, "height": height, "shape": shape })
        });
        serde_json::Value::from(areas.collect::<Vec<_>>())
    }
}

/// The pointer's shape over what moves an edge along `way`.
fn shape(way: Way) -> PointerShape {
    match way {
        Way::Across => PointerShape::ResizeAcross,
        Way::Down => PointerShape::ResizeDown,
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
