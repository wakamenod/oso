//! The frame around what an agent acted on (ADR 0357, step 8): four orange bars over a device's picture
//! and the word `agent` in a box above them.
//!
//! Must not depend on: `text_pane` or `grid_pane`, `paint`, or what the agent did.

use oso_core::frame::PixelRect;
use oso_platform::text::TextSystem;

use super::letters::{Colours, box_height, draw_box};
use super::{BLACK, RING, colour};
use crate::scene::{Draws, GlyphSource};
use crate::shape::Rect;
use crate::text::Layout;

const WORD: &str = "agent";

/// Draws the frame around `place`, a left, top, width and height from the pane's corner, within the
/// `screen`. The word goes above it, or into it at the screen's top.
pub(super) fn draw_agent<G: GlyphSource>(
    draws: &mut Draws,
    place: [u32; 4],
    (screen, pane): (PixelRect, PixelRect),
    layout: &Layout,
    glyphs: (&mut dyn TextSystem, &mut G),
) {
    if draws.rects.len() + draws.over.rects.len() + draws.held + 4 > draws.limits.rects {
        return;
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "a place in a pane fits an f32's mantissa"
    )]
    let [left, top, width, height] = place.map(|side| side as f32);
    let bar = (layout.metrics().width / 4.0).round().max(2.0);
    let (x, y) = (pane.x + left, pane.y + top);
    // Around it where the screen has room.
    let from = [(x - bar).max(screen.x), (y - bar).max(screen.y)];
    let to = [
        (x + width + bar).min(screen.x + screen.width),
        (y + height + bar).min(screen.y + screen.height),
    ];
    let size = [(to[0] - from[0]).max(bar), (to[1] - from[1]).max(bar)];
    for (position, size) in [
        (from, [size[0], bar]),
        ([from[0], from[1] + size[1] - bar], [size[0], bar]),
        (from, [bar, size[1]]),
        ([from[0] + size[0] - bar, from[1]], [bar, size[1]]),
    ] {
        draws.over.rects.push(Rect {
            position,
            size,
            color: colour(RING),
        });
    }
    let colours = Colours {
        ground: RING,
        edge: RING,
        ink: BLACK,
    };
    let at = [from[0] - pane.x, from[1] - pane.y - box_height(layout)];
    draw_box(draws, (at, WORD), colours, (screen, pane), layout, glyphs);
}

#[cfg(test)]
mod tests;
