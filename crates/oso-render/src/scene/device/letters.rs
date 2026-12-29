//! Hint letters over a device's picture (ADR 0357, step 5): each a box with its letters, in the fixed
//! colours of a web page's hints, in front of everything else in the pane's layer.
//!
//! Must not depend on: `text_pane` or `grid_pane`, `paint`, or what the letters are on.

use oso_core::frame::PixelRect;
use oso_platform::text::TextSystem;

use super::colour;
use crate::grid::PlacedGlyph;
use crate::pane::Face;
use crate::scene::{Draws, GlyphSource};
use crate::shape::Rect;
use crate::text::Layout;

/// The colours, in sRGB: the box, its edge and its letters.
const BOX: [u8; 3] = [0xff, 0xd8, 0x4d];
const EDGE: [u8; 3] = [0xb5, 0x8f, 0x00];
const INK: [u8; 3] = [0, 0, 0];

/// Draws `letters` over the `screen` in the `pane`. A box that would reach past the screen's right or
/// lower edge is moved back onto it. One that finds no room is left out with its letters.
pub(super) fn draw_letters<G: GlyphSource>(
    draws: &mut Draws,
    letters: &[([u32; 2], String)],
    (screen, pane): (PixelRect, PixelRect),
    layout: &Layout,
    (system, glyphs): (&mut dyn TextSystem, &mut G),
) {
    let metrics = layout.metrics();
    // A pixel of edge, and as much between it and the letters as a page's have.
    let edge = (metrics.width / 8.0).round().max(1.0);
    let side = edge + (metrics.width / 4.0).round();
    for ([left, top], text) in letters {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a place in a pane and a few letters fit an f32's mantissa"
        )]
        let (left, top, count) = (*left as f32, *top as f32, text.chars().count() as f32);
        let size = [
            count * metrics.width + 2.0 * side,
            metrics.height + 2.0 * edge,
        ];
        let along = |at: f32, from: f32, length: f32, size: f32| {
            at.min(from + length - size).max(from).round()
        };
        let whole = PixelRect {
            x: along(pane.x + left, screen.x, screen.width, size[0]),
            y: along(pane.y + top, screen.y, screen.height, size[1]),
            width: size[0],
            height: size[1],
        };
        let inside = PixelRect {
            x: whole.x + edge,
            y: whole.y + edge,
            width: whole.width - 2.0 * edge,
            height: whole.height - 2.0 * edge,
        };
        // Both or neither.
        if draws.rects.len() + draws.over.rects.len() + draws.held + 2 > draws.limits.rects {
            return;
        }
        for (rect, srgb) in [(whole, EDGE), (inside, BOX)] {
            draws.over.rects.push(Rect {
                position: [rect.x, rect.y],
                size: [rect.width, rect.height],
                color: colour(srgb),
            });
        }
        for (index, key) in text.chars().enumerate() {
            let Some(placed) = draws.keys.get(system, key) else {
                continue;
            };
            for at in placed {
                if !draws.room_for_quad() {
                    return;
                }
                // Placed in the pane's first cell, and moved from there.
                let glyph = PlacedGlyph {
                    column: 0,
                    face: Face::JumpLabel,
                    ..draws.keys.glyph(at)
                };
                let Some(entry) = glyphs.get(system, glyph.key) else {
                    continue;
                };
                let Some(mut quad) = layout.quad(0, &glyph, &entry, &draws.theme) else {
                    continue;
                };
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "one of a few letters fits an f32's mantissa"
                )]
                let across = whole.x + side + index as f32 * metrics.width;
                quad.move_by([across - pane.x, inside.y - pane.y]);
                if let Some(quad) = quad.cut_to(inside) {
                    let quad = quad.inked(colour(INK), colour(BOX));
                    draws.over.quads.push(quad);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
