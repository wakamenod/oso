//! Where a pane is on the surface: on its cells, some pixels off them, or in a box of its own
//! (ADR 0246, ADR 0301).
//!
//! Must not depend on: what a pane shows.

use oso_core::frame::{PixelGrid, PixelRect};
use oso_core::window::ViewTop;
use oso_platform::text::CellMetrics;

use crate::pane::{Pane, PaneRows};
use crate::text::Layout;

/// How far below its cells of the base font's `metrics` `pane` is drawn, in pixels, beside a row in
/// `scaled` cells.
pub(super) fn down(pane: &Pane<'_>, (metrics, scaled): (CellMetrics, CellMetrics)) -> f32 {
    if let PaneRows::OnBaseline(up) = pane.rows {
        return scaled.ascent - metrics.ascent - up as f32;
    }
    let cells = (metrics.height, metrics.point());
    pane.rows.down(pane.region.row, cells)
}

/// The layout of `pane` in the base cells `metrics`, not scrolled, and whether it is in a box of its
/// own, in `scaled` cells; the frame's cell `(0, 0)` is at `origin` under cards.
pub(super) fn layout_of(
    pane: &Pane<'_>,
    (metrics, scaled): (CellMetrics, CellMetrics),
    origin: Option<[u32; 2]>,
) -> (Layout, bool) {
    if let Some(rect) = in_box(pane, metrics, origin) {
        return (Layout::boxed(scaled, rect), true);
    }
    // A float at point off the grid, its panel and content with it (ADR 0246).
    let layout = Layout::new(metrics, pane.region, ViewTop::default())
        .at(origin)
        .moved(down(pane, (metrics, scaled)));
    (layout, false)
}

/// The box `pane` is in on the surface, if it is off its cells in one, the frame's cell `(0, 0)`
/// at `origin` under cards.
pub(super) fn in_box(
    pane: &Pane<'_>,
    metrics: CellMetrics,
    origin: Option<[u32; 2]>,
) -> Option<PixelRect> {
    let rect = pane.rows.boxed()?;
    let grid = PixelGrid::new(metrics.width, metrics.height);
    let [x, y] = origin
        .map_or(grid, |origin| grid.with_origin(origin))
        .cell(0, 0);
    Some(PixelRect {
        x: rect.x + x,
        y: rect.y + y,
        ..rect
    })
}
