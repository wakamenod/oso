//! Where the pictures of a grid go in its block (ADR 0325): tiles in rows of one height, from left
//! to right in the order they came. A row is [`LINES`] text lines tall, and one that holds them all
//! grows until it is as wide as the window's text, or [`GROWN`] lines tall.
//!
//! Must not depend on: the transcript's rows, files or how a frame is drawn; plain functions of
//! the pictures' sizes and the window's room.
//!
//! - A tile is as wide as its picture needs at the row's height, but from [`NARROWEST`] to
//!   [`WIDEST`] times as wide as it is tall, and no wider than the room. The picture is whole in
//!   it.
//! - No picture is larger than a pixel to a logical pixel, and no row taller than its tallest
//!   picture then, nor than the window's text but two lines.
//! - Around and between the tiles is room for the mark of the one at point.

use oso_core::buffer::PictureTile;
use oso_core::display_map::MAX_BLOCK_HEIGHT;

use super::thumbs::LINES_LEFT;
use crate::app::draw::Room;

/// The text lines a row of tiles is tall.
const LINES: f32 = 6.0;

/// The text lines the one row that holds every picture grows to at most.
const GROWN: f32 = 14.0;

/// How wide a tile is at least and at most, over its height.
const NARROWEST: f32 = 0.5;
const WIDEST: f32 = 2.2;

/// The points between two tiles, and below the last row.
const GAP: f32 = 10.0;

/// The points around the tiles that the mark takes: 3, and one to spare.
const EDGE: f32 = 4.0;

/// Where each picture goes, and the size it shows at, as shown: `None` of one whose size could
/// not be read.
pub(super) type Arranged = Vec<(PictureTile, Option<(u32, u32)>)>;

/// The tiles of the pictures `sizes`, each its thumbnail's serial and its size as shown if it
/// could be read, from `column` in `room`, and the height in physical pixels of their block.
/// `None` where no size could be read, or no pixel fits.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a picture's sides, a column and a window's pixels fit an f32, and the results are \
              whole, positive and at most the room's sides, or a block's tallest"
)]
pub(super) fn arranged(
    sizes: &[(u64, Option<(u32, u32)>)],
    column: usize,
    room: Room,
) -> Option<(Arranged, u32)> {
    let (gap, edge) = ((GAP * room.scale).round(), (EDGE * room.scale).round());
    let width = room.width - (column + 1) as f32 * room.cell - 2.0 * edge;
    let text = room.height - LINES_LEFT * room.line;
    // A picture's pixel to a logical pixel.
    let own = |(w, h): (u32, u32)| (w as f32 * room.scale, h as f32 * room.scale);
    let tallest = (sizes.iter())
        .filter_map(|(_, size)| Some(own((*size)?).1))
        .reduce(f32::max)?;
    if width < 1.0 || text < 1.0 {
        return None;
    }
    let aspect = |size: Option<(u32, u32)>| {
        size.map_or(1.0, |(w, h)| w.max(1) as f32 / h.max(1) as f32)
            .clamp(NARROWEST, WIDEST)
    };
    let aspects: f32 = sizes.iter().map(|(_, size)| aspect(*size)).sum();
    // As tall as one row of them all is as wide as the room.
    let fills = (width - gap * sizes.len().saturating_sub(1) as f32) / aspects;
    let tall = (LINES * room.line).max(fills.min(GROWN * room.line));
    let tall = tall.min(tallest).min(text).floor().max(1.0);

    let (mut x, mut y) = (0.0, edge);
    let mut tiles = Vec::with_capacity(sizes.len());
    for (serial, size) in sizes {
        let wide = (tall * aspect(*size)).floor().min(width).max(1.0);
        if x > 0.0 && x + wide > width {
            (x, y) = (0.0, y + tall + gap);
        }
        let shown = size.map(|size| {
            let (w, h) = own(size);
            let by = (wide / w.max(1.0)).min(tall / h.max(1.0)).min(1.0);
            let side = |side: f32, most: f32| (side * by).round().clamp(1.0, most) as u32;
            (side(w, wide), side(h, tall))
        });
        let tile = PictureTile {
            picture: size.map(|_| *serial),
            left: (x + edge) as u32,
            top: y as u32,
            width: wide as u32,
            height: tall as u32,
        };
        tiles.push((tile, shown));
        x += wide + gap;
    }
    let block = (y + tall + gap).min(MAX_BLOCK_HEIGHT as f32);
    Some((tiles, block as u32))
}

#[cfg(test)]
mod tests;
