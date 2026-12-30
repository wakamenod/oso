//! A pane drawn fainter and lower than it is, while its float opens or a toast goes (ADR 0299,
//! "Motion, as amended"): what the pane added to the frame is moved and faded once it is all
//! there, so nothing is shaped, rasterized or laid out for it.
//!
//! Must not depend on: `capture`, `paint` or a font backend.
//!
//! - What is moved was cut to the pane's region before, so the cut moves with it.
//! - A rounded box, a colour glyph and a picture carry how far they are faded in their
//!   instances, for the shaders: a box is faded whole, its shadow with its fill, as a shadow
//!   under a fill of half its strength would show through it. Everything else has a colour of
//!   its own, whose alpha is lowered.
//! - A pane in its place costs one comparison.
//! - The light round a panel's edge is one rounded box more, over the panel's own.

use super::Draws;
use crate::pane::{Face, Lift};
use crate::shape::{MAX_ROUNDED, Rounded};

mod light;

/// The bits of a glyph's `kind` that hold how far a colour glyph is faded, in 255ths
/// (`text.wgsl`).
const FADE_SHIFT: u32 = 16;

/// Where a pane's part of the frame starts.
pub(super) struct Start {
    rects: usize,
    rounded: usize,
    waves: usize,
    images: usize,
    quads: usize,
    over: [usize; 2],
}

impl Draws {
    /// Where what the next pane draws starts, for [`Self::lift`].
    pub(super) fn start(&self) -> Start {
        Start {
            rects: self.rects.len(),
            rounded: self.rounded.len(),
            waves: self.waves.len(),
            images: self.images.len(),
            quads: self.quads.len(),
            over: [self.over.rects.len(), self.over.quads.len()],
        }
    }

    /// Draws what was added since `start` as `lift` says, for a point of `pt` pixels.
    pub(super) fn lift(&mut self, start: &Start, lift: Lift, pt: f32) {
        if lift == Lift::NONE {
            return;
        }
        if let Some(along) = lift.light {
            self.light(start, along);
        }
        let opacity = lift.opacity.clamp(0.0, 1.0);
        let down = (lift.down * pt).round();
        let rects = self.rects[start.rects..].iter_mut();
        for rect in rects.chain(&mut self.over.rects[start.over[0]..]) {
            rect.position[1] += down;
            rect.color[3] *= opacity;
        }
        for rounded in &mut self.rounded[start.rounded..] {
            move_down(rounded, down);
            rounded.params[3] = 1.0 - opacity;
        }
        for wave in &mut self.waves[start.waves..] {
            wave.rect[1] += down;
            wave.color[3] *= opacity;
        }
        for draw in &mut self.images[start.images..] {
            draw.instance.rect[1] += down;
            // One that is faded already gets fainter.
            draw.instance.back[3] = 1.0 - opacity * (1.0 - draw.instance.back[3]);
        }
        let faded = ((1.0 - opacity) * 255.0).round() as u32;
        let quads = self.quads[start.quads..].iter_mut();
        for quad in quads.chain(&mut self.over.quads[start.over[1]..]) {
            quad.move_by([0.0, down]);
            quad.color[3] *= opacity;
            quad.kind |= faded << FADE_SHIFT;
        }
    }

    /// Adds the light that is `along` its way round the edge of the first box since `start` that has
    /// one, a panel's own, if there is room for a box more.
    fn light(&mut self, start: &Start, along: f32) {
        let edged = self.rounded[start.rounded..].iter();
        let panel = edged.copied().find(|rounded| rounded.params[0] > 0.0);
        if let Some(panel) = panel.filter(|_| self.rounded.len() < MAX_ROUNDED) {
            let colour = self.theme.foreground(Face::Text);
            self.rounded.push(light::round(&panel, colour, along));
        }
    }
}

/// Moves `rounded` `down` pixels; one that hangs from the surface's top edge stays there and
/// grows, so that no gap opens over it (ADR 0075).
fn move_down(rounded: &mut Rounded, down: f32) {
    if rounded.rect[1] > 0.0 {
        rounded.rect[1] += down;
    } else {
        rounded.rect[3] += down;
    }
    if rounded.bounds[1] > 0.0 {
        rounded.bounds[1] += down;
    }
    rounded.bounds[3] += down;
}

#[cfg(test)]
mod tests;
