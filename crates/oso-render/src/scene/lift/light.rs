//! The light that runs once round a panel's edge as a composer is shown (ADR 0299, "The composer's
//! light"): a box with an edge alone, which `rounded.wgsl` lights a part of.
//!
//! Must not depend on: `capture`, `paint` or a font backend.

use crate::shape::Rounded;

/// How much of the edge's length the light and its tail take.
const TAIL: f32 = 0.3;

/// The light in `colour` on the edge of `panel`, `along` its way from 0 to 1: it starts at the top
/// left, goes clockwise, and is gone once its tail has left. A box that has no shadow says it by a
/// sigma below 0: how far the light's head is, in edge lengths, with its tail in the offset's place.
pub(super) fn round(panel: &Rounded, colour: [f32; 4], along: f32) -> Rounded {
    let head = along.clamp(0.0, 1.0) * (1.0 + TAIL);
    Rounded {
        fill: [0.0; 4],
        outline: colour,
        shadow: [0.0; 4],
        // A pixel wider than the edge it is on, so that it is seen beside an edge as bright.
        params: [panel.params[0] + 1.0, TAIL, -head.max(f32::EPSILON), 0.0],
        ..*panel
    }
}
