//! A tiled window not in use, dimmed (ADR 0298): its glyphs and pictures go part of the way
//! toward their paper, as an unfocused frame's do (ADR 0260), which adds to it.
//!
//! Must not depend on: `capture`, `paint` or a font backend.
//!
//! - A coverage glyph's colour is mixed here, in sRGB as the shader mixes the unfocused dim, so
//!   the two together go `1 - (1 - D)(1 - u)` of the way. A colour glyph's ink is in the
//!   atlas, so its dim rides in its instance for the shader to mix.
//! - Each face goes no further than [`Theme::inactive_cap`](crate::theme::Theme) allows.
//! - A pane with no dim costs nothing: its glyphs are pushed as they are.
//! - A row's glyphs mostly share a colour, so the last one mixed is kept.

use super::Draws;
use crate::pane::Face;
use crate::text::GlyphInstance;
use crate::theme::unfocused_ink;

/// The bits of a glyph's `kind` under its dim (`text.wgsl`).
const KIND: u32 = 0xff;

/// How far the pane being drawn is dimmed, and the last colour mixed for it.
#[derive(Default)]
pub(super) struct Dim {
    pub(super) amount: f32,
    last: Option<Mixed>,
}

/// A colour on a paper, how far it was dimmed and what it became.
#[derive(Clone, Copy)]
struct Mixed {
    color: [f32; 4],
    paper: [f32; 3],
    dim: f32,
    to: [f32; 4],
}

impl Draws {
    /// Starts a pane `amount` of the way dimmed, from 0 for none. Returns where its pictures
    /// start, for [`Self::dim_pictures`].
    pub(super) fn begin_dim(&mut self, amount: f32) -> usize {
        self.dim.amount = amount.clamp(0.0, 1.0);
        self.images.len()
    }

    /// Adds `quad`, a glyph in `face`, as dimmed as its pane is and its face may be.
    pub(super) fn push_quad(&mut self, quad: GlyphInstance, face: Face) {
        let quad = self.dimmed(quad, face);
        self.quads.push(quad);
    }

    /// `face`'s foreground over the text's background, as dimmed as its text is in the pane being drawn.
    pub(super) fn dimmed_foreground(&self, face: Face) -> [f32; 4] {
        let ink = self.theme.foreground(face);
        let dim = self.dim.amount.min(self.theme.inactive_cap(face));
        if dim <= 0.0 {
            return ink;
        }
        unfocused_ink(ink, self.theme.background(Face::Text), dim)
    }

    fn dimmed(&mut self, mut quad: GlyphInstance, face: Face) -> GlyphInstance {
        let amount = self.dim.amount;
        if amount <= 0.0 {
            return quad;
        }
        if quad.kind & KIND != 0 {
            // A colour glyph, such as an emoji, has no face's floor to keep.
            let own = (amount * 255.0).round() as u32;
            quad.kind = (quad.kind & KIND) | (own << 8);
            return quad;
        }
        let dim = amount.min(self.theme.inactive_cap(face));
        if dim <= 0.0 {
            return quad;
        }
        let (color, paper) = (quad.color, quad.paper);
        let color = match self.dim.last {
            Some(last)
                if last.color == color
                    && last.paper == paper
                    && last.dim.to_bits() == dim.to_bits() =>
            {
                last.to
            }
            _ => {
                let to = unfocused_ink(color, [paper[0], paper[1], paper[2], 1.0], dim);
                self.dim.last = Some(Mixed {
                    color,
                    paper,
                    dim,
                    to,
                });
                to
            }
        };
        quad.color = color;
        quad
    }

    /// Dims the pane's pictures, those from `from` on, as far as the pane is. A picture already
    /// dimmed goes further, as the two together; a mark's dark parts go toward its paper.
    pub(super) fn dim_pictures(&mut self, from: usize) {
        let amount = self.dim.amount;
        if amount <= 0.0 {
            return;
        }
        let [r, g, b, _] = self.theme.background(Face::Text);
        for draw in &mut self.images[from..] {
            let instance = &mut draw.instance;
            if instance.ink[3] > 0.0 {
                instance.ink = unfocused_ink(instance.ink, instance.dim, amount);
            } else if instance.dim[3] > 0.0 {
                instance.dim[3] = 1.0 - (1.0 - instance.dim[3]) * (1.0 - amount);
            } else {
                instance.dim = [r, g, b, amount];
            }
        }
    }
}
