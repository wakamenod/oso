//! A part of a change's bar as a rounded box (ADR 0355).
//!
//! Must not depend on: `paint`, `capture` or a font backend.

use oso_core::frame::PixelRect;

use super::{corners, whole};
use crate::shape::Rounded;

/// How wide a hollow part's line is, in points.
const LINE: f32 = 1.0;

/// A part of a change's bar over `rect`, its ends round: filled with `colour`, or `hollow`, a line
/// of it inside `rect`, for a point of `pt` pixels, cut to `clip`.
pub(in crate::scene) fn change(
    rect: PixelRect,
    (colour, hollow): ([f32; 4], bool),
    (pt, clip): (f32, PixelRect),
) -> Option<Rounded> {
    // A box's outline is drawn outside it, so a hollow part's box is inside its line.
    let line = if hollow { whole(LINE, pt) } else { 0.0 };
    let inner = PixelRect {
        x: rect.x + line,
        y: rect.y + line,
        width: (rect.width - 2.0 * line).max(0.0),
        height: (rect.height - 2.0 * line).max(0.0),
    };
    let clear = [0.0; 4];
    Rounded {
        rect: corners(inner),
        radii: [inner.width.min(inner.height) / 2.0; 4],
        fill: if hollow { clear } else { colour },
        outline: if hollow { colour } else { clear },
        shadow: clear,
        params: [line, 0.0, 0.0, 0.0],
        bounds: clear,
    }
    .cut(line + 1.0, 0.0, clip)
}
