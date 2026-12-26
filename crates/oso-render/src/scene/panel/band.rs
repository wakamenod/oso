//! The rounded band behind a panel's selected row, and the bar down the left of a box: of a panel
//! that waits for the person (ADR 0353), and of a list's selected row (ADR 0076).
//!
//! Must not depend on: `paint`, `capture` or a font backend.

use oso_core::frame::{CellRect, PixelGrid, PixelRect};

use super::super::bars::WIDTH;
use super::{corners, cut, whole};
use crate::pane::{Face, InFloat, Panel};
use crate::shape::Rounded;
use crate::theme::Theme;

/// How a selected row's band sits across its cells.
#[derive(Clone, Copy)]
pub(super) enum Band {
    /// On its cells, which its caller makes as wide as it goes, kept a little inside the fill
    /// (ADR 0299); a `barred` one starts a bar's width further left, so that the bar at its left is
    /// not on the row's text (ADR 0076).
    Inside { barred: bool },
    /// A little past its cells, which hold only a menu's head (ADR 0117).
    Past,
}

/// The band of `panel`'s selected row, if it has one, and the bar at its left, if its row has that
/// (ADR 0076).
pub(super) fn selected_row(
    panel: &Panel<'_>,
    (grid, pt): (&PixelGrid, f32),
    theme: &Theme,
    (fill, clip): (PixelRect, PixelRect),
) -> impl Iterator<Item = Rounded> + use<> {
    let barred = panel.inside.selected_bar;
    let band = panel.selected.and_then(|row| {
        // Below a list's input row the rows are lower than their cells.
        let lower = panel.inside.line.is_some_and(|line| row.row > line);
        let by = if lower {
            (InFloat::List.points() * pt).round()
        } else {
            0.0
        };
        let band = Band::Inside { barred };
        selected_box(row, band, &grid.moved(by), pt, theme, fill, clip)
    });
    let bar = band.filter(|_| barred).and_then(|band| {
        let [x, y, width, height] = band.rect;
        let rect = PixelRect {
            x,
            y,
            width,
            height,
        };
        let colour = theme.foreground(Face::SessionPointBar);
        left_bar(colour, (rect, band.radii), pt, clip)
    });
    band.into_iter().chain(bar)
}

/// The selected candidate's `row` as a rounded band, placed across as `band` says, kept inside
/// the panel's `fill` and cut to `clip`.
pub(super) fn selected_box(
    row: CellRect,
    band: Band,
    grid: &PixelGrid,
    pt: f32,
    theme: &Theme,
    fill: PixelRect,
    clip: PixelRect,
) -> Option<Rounded> {
    let style = theme.panel();
    if row.rows == 0 || row.columns == 0 {
        return None;
    }
    let reach = (style.selected_reach * pt).round();
    let cells = grid.rect(row);
    let (across, within) = match band {
        Band::Inside { .. } => (
            0.0,
            PixelRect {
                x: fill.x + reach,
                width: (fill.width - 2.0 * reach).max(0.0),
                ..fill
            },
        ),
        Band::Past => (reach, fill),
    };
    let wide = cut(
        PixelRect {
            x: cells.x - across,
            width: cells.width + 2.0 * across,
            ..cells
        },
        within,
    )?;
    let out = match band {
        Band::Inside { barred: true } => whole(WIDTH, pt),
        _ => 0.0,
    };
    let wide = PixelRect {
        x: wide.x - out,
        width: wide.width + out,
        ..wide
    };
    Rounded {
        rect: corners(wide),
        radii: [style.selected_radius * pt; 4],
        fill: theme.background(Face::CompletionSelected),
        outline: [0.0; 4],
        shadow: [0.0; 4],
        params: [0.0; 4],
        bounds: [0.0; 4],
    }
    .cut(1.0, 0.0, clip)
}

/// The bar down the left of a box `rect`, whose corners have `radii`, in `colour`: a panel's
/// (ADR 0353), or a list's selected row's (ADR 0076). It is the box itself, so that its corners are
/// the box's, cut to its left and to `clip`.
pub(super) fn left_bar(
    colour: [f32; 4],
    (rect, radii): (PixelRect, [f32; 4]),
    pt: f32,
    clip: PixelRect,
) -> Option<Rounded> {
    let left = PixelRect {
        width: whole(WIDTH, pt).min(rect.width),
        ..rect
    };
    Rounded {
        rect: corners(rect),
        radii,
        fill: colour,
        outline: [0.0; 4],
        shadow: [0.0; 4],
        params: [0.0; 4],
        bounds: [0.0; 4],
    }
    .cut(0.0, 0.0, cut(left, clip)?)
}
