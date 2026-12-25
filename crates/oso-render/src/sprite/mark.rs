//! A mark's bitmap in the cells it has: how large it is and where it goes (ADR 0231).
//!
//! Must not depend on: anything else in this crate but the marks and their painter.

use oso_platform::text::{CellMetrics, GlyphBitmap, GlyphFormat};

use super::{Painter, Sprite};

/// `sprite`'s bitmap, drawn by `painter`: as large a square as fits `cells` cells and the row's
/// height, centred there, the cells being its own and any space it spills into (ADR 0231), placed
/// from the pen at the cells' left and from the baseline up to its top. Over more than one cell
/// it keeps a fifth of a cell clear at each side, so it never meets the next character. `None`
/// for cells too small to draw in.
pub(crate) fn sprite_bitmap(
    painter: &mut Painter,
    metrics: CellMetrics,
    sprite: Sprite,
    cells: u32,
) -> Option<GlyphBitmap> {
    let width = metrics.width * cells.max(1) as f32;
    let clear = if cells > 1 { 0.4 * metrics.width } else { 0.0 };
    let mut side = (width - clear).min(metrics.height).floor();
    // An error's circle is as tall as its line, whatever its cells keep clear (ADR 0301).
    if sprite == Sprite::Error {
        side = width.min(0.9 * metrics.height).floor();
    }
    // An icon's grid is of an even number of units, so an even side keeps its middle sharp.
    if sprite.keeps_grid() {
        side = (side / 2.0).floor() * 2.0;
    }
    if side < 1.0 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a cell's side is a few hundred pixels at most, and at least one here"
    )]
    let pixels = side as u32;
    let data = painter.coverage(sprite, pixels)?;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a cell's offsets are a few hundred pixels at most"
    )]
    Some(GlyphBitmap {
        width: pixels,
        height: pixels,
        left: ((width - side) / 2.0).round() as i32,
        top: (metrics.ascent - (metrics.height - side) / 2.0).round() as i32,
        format: GlyphFormat::Coverage,
        data,
    })
}
