//! The light that runs once round a panel's edge as a composer is shown (ADR 0299, "The composer's
//! light"): a box with an edge alone, which `rounded.wgsl` lights a part of.
//!
//! Must not depend on: `capture`, `paint` or a font backend.

use crate::shape::Rounded;

/// How much of the edge's length the light and its tail take.
const TAIL: f32 = 0.27;

/// The light on the edge of `panel`, its front in `front` and the rest of its tail in `tail`, `along`
/// its way from 0 to 1: it starts at the top left, goes clockwise, and is gone once its tail has left.
/// How far it is counts in edge lengths, so on a panel that got another size it goes on from the same
/// part of its way.
///
/// A box that has no shadow says a light by a sigma below 0: how far the light's head is, with its
/// tail's length in the offset's place, and its tail's colour in the shadow's, which is drawn as none.
pub(super) fn round(panel: &Rounded, front: [f32; 4], tail: [f32; 4], along: f32) -> Rounded {
    let [red, green, blue, _] = tail;
    let head = along.clamp(0.0, 1.0) * (1.0 + TAIL);
    Rounded {
        fill: [0.0; 4],
        outline: front,
        shadow: [red, green, blue, 0.0],
        // A pixel wider than the edge it is on, so that it is seen beside an edge as bright.
        params: [panel.params[0] + 1.0, TAIL, -head.max(f32::EPSILON), 0.0],
        ..*panel
    }
}
