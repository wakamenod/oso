//! A grid of pictures' tiles as rounded boxes, and the line around the one at point (ADR 0325).
//!
//! Must not depend on: `paint`, `capture` or a font backend.

use oso_core::frame::PixelRect;

use super::{EDGE, corners, whole};
use crate::shape::Rounded;

/// A grid's tile's corner's radius, in points (ADR 0325).
const TILE_RADIUS: f32 = 3.0;
/// How wide the line around the tile at point is, and how far from the tile, in points.
const MARK_LINE: f32 = 2.0;
const MARK_GAP: f32 = 1.0;

/// A grid's tile over `rect` (ADR 0325): `fill`, one device pixel of `edge` just outside it,
/// rounded at [`TILE_RADIUS`], for a point of `pt` pixels, cut to `clip`.
pub(in crate::scene) fn tile(
    rect: PixelRect,
    fill: [f32; 4],
    edge: [f32; 4],
    (pt, clip): (f32, PixelRect),
) -> Option<Rounded> {
    Rounded {
        rect: corners(rect),
        radii: [whole(TILE_RADIUS, pt); 4],
        fill,
        outline: edge,
        shadow: [0.0; 4],
        params: [EDGE, 0.0, 0.0, 0.0],
        bounds: [0.0; 4],
    }
    .cut(EDGE + 1.0, 0.0, clip)
}

/// The line around the tile over `rect` that point is on, in `colour`: [`MARK_LINE`] wide,
/// [`MARK_GAP`] past the tile, with no fill, for a point of `pt` pixels, cut to `clip`.
pub(in crate::scene) fn tile_mark(
    rect: PixelRect,
    colour: [f32; 4],
    (pt, clip): (f32, PixelRect),
) -> Option<Rounded> {
    let (gap, line) = (whole(MARK_GAP, pt), whole(MARK_LINE, pt));
    Rounded {
        rect: [
            rect.x - gap,
            rect.y - gap,
            rect.width + 2.0 * gap,
            rect.height + 2.0 * gap,
        ],
        radii: [whole(TILE_RADIUS, pt) + gap; 4],
        fill: [0.0; 4],
        outline: colour,
        shadow: [0.0; 4],
        params: [line, 0.0, 0.0, 0.0],
        bounds: [0.0; 4],
    }
    .cut(line + 1.0, 0.0, clip)
}
