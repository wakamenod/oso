//! The tiles of a grid of pictures in a block (ADR 0325): each a rounded box in a float's fill
//! with a thin edge, under its picture, which is centred in it; and a thick line around the one
//! point is on.
//!
//! Must not depend on: `text_pane` or `grid_pane`; a tile has no text, and where the tiles go is
//! their caller's.

use oso_core::frame::PixelRect;

use super::{Draws, panel};
use crate::image::MAX_IMAGES;
use crate::pane::{Face, RowTile, Shown};
use crate::shape::MAX_ROUNDED;

/// Room for panels, pills and cards' edges beside a tile and its mark for every picture.
const _: () = assert!(MAX_ROUNDED >= 64 + 2 * MAX_IMAGES);

/// Adds `tile`'s box, and its mark where it has one, for a point of `pt` pixels: from `rect`,
/// its block's part in view past the picture's column, whose first `above` pixels the view's top
/// cuts; cut to `row`, the whole row's part in view, while there is room for them.
pub(super) fn draw_tile(
    draws: &mut Draws,
    tile: RowTile,
    (rect, row, above): (PixelRect, PixelRect, u32),
    pt: f32,
) {
    let room = MAX_ROUNDED.saturating_sub(draws.rounded.len());
    #[expect(
        clippy::cast_precision_loss,
        reason = "a tile within a block and what a view cuts of it fit an f32's mantissa"
    )]
    let tile_rect = PixelRect {
        x: rect.x + tile.left as f32,
        y: rect.y + tile.top as f32 - above as f32,
        width: tile.width as f32,
        height: tile.height as f32,
    };
    let body = panel::tile(
        tile_rect,
        draws.theme.background(Face::Float),
        draws.theme.foreground(Face::FloatEdge),
        (pt, row),
    );
    let mark = (tile.marked)
        .then(|| {
            let colour = draws.theme.foreground(Face::SessionPointBar);
            panel::tile_mark(tile_rect, colour, (pt, row))
        })
        .flatten();
    draws
        .rounded
        .extend(body.into_iter().chain(mark).take(room));
}

/// `shown`, a picture from its block's top left, scrolled by what the view's top cuts, centred
/// in `tile` instead.
pub(super) fn in_tile(shown: Shown, tile: RowTile) -> Shown {
    let left = tile.left + tile.width.saturating_sub(shown.width) / 2;
    let top = tile.top + tile.height.saturating_sub(shown.height) / 2;
    let above = shown.scroll.1;
    Shown {
        scroll: (0, above.saturating_sub(top)),
        inset: (left, top.saturating_sub(above)),
        ..shown
    }
}

#[cfg(test)]
mod tests;
