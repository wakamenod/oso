//! The size of a change, drawn as a slim bar over a row's blanks (ADR 0355): the part added is
//! filled and the part removed is an outline, so the two are told apart without their colours.
//!
//! Must not depend on: `text_pane` or `grid_pane`; how long a part is, is the view's to say.
//!
//! - A part is a rounded box in the foreground of a diff's added or removed text, as dim as text
//!   in that face is in a window not in use.
//! - The boxes have room of their own ([`MAX_PARTS`]), so that however many rows have a bar, a
//!   panel drawn after them has its boxes. Past it, a row has its numbers alone.

use oso_core::frame::{CellRect, PixelRect};
use oso_core::window::Screen;

use super::{Draws, panel};
use crate::image::MAX_IMAGES;
use crate::pane::Face;
use crate::shape::MAX_ROUNDED;
use crate::text::Layout;

/// How high a bar is, in points: about a third of a row.
const HEIGHT: f32 = 5.0;

/// The most parts of bars in one frame: both parts of 128 rows' bars.
const MAX_PARTS: usize = 256;

/// Room for panels, pills, cards' edges and tiles beside the bars (`tiles`).
const _: () = assert!(MAX_ROUNDED >= 64 + 2 * MAX_IMAGES + MAX_PARTS);

/// Draws the bars `changes` in `layout`, each in its cells as `screen` places their row: its added
/// and its removed part, as long as they say in eighths of a cell, an eighth between them.
pub(super) fn draw_changes(
    draws: &mut Draws,
    changes: &[(CellRect, [u16; 2])],
    (layout, screen): (&Layout, &Screen),
) {
    let pt = layout.metrics().point();
    for (cells, [added, removed]) in changes {
        let Some(row) = layout.cells_px(Some(screen), *cells) else {
            continue;
        };
        #[expect(
            clippy::cast_precision_loss,
            reason = "a bar is a few cells wide at most"
        )]
        let eighth = row.width / (cells.columns.max(1) * 8) as f32;
        let height = panel::whole(HEIGHT, pt).min(row.height);
        let bar = PixelRect {
            y: row.y + ((row.height - height) / 2.0).round(),
            height,
            ..row
        };
        let part = |from: u16, long: u16| PixelRect {
            x: (bar.x + f32::from(from) * eighth).round(),
            width: (f32::from(long) * eighth).round(),
            ..bar
        };
        let gap = u16::from(*added > 0);
        let parts = [
            (part(0, *added), Face::DiffAdded, false),
            (
                part(added.saturating_add(gap), *removed),
                Face::DiffRemoved,
                true,
            ),
        ];
        for (rect, face, hollow) in parts {
            if rect.width <= 0.0 {
                continue;
            }
            if draws.change_parts >= MAX_PARTS || draws.rounded.len() >= MAX_ROUNDED {
                return;
            }
            draws.change_parts += 1;
            let colour = draws.dimmed_foreground(face);
            draws
                .rounded
                .extend(panel::change(rect, (colour, hollow), (pt, row)));
        }
    }
}

#[cfg(test)]
mod tests;
