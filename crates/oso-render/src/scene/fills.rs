//! What a frame fills: rectangles in a face's background or a colour, and the default
//! background's fills left to a translucent clear (ADR 0257).
//!
//! Must not depend on: `capture`, `paint` or a font backend.

use oso_core::frame::PixelRect;

use super::Draws;
use crate::pane::{Face, Layer};
use crate::rows::ShapedRow;
use crate::shape::Rect;
use crate::text::Layout;

impl Draws {
    /// The rectangle that fills `rect` in `face`'s background.
    pub(super) fn filled(&self, rect: PixelRect, face: Face) -> Rect {
        Rect {
            position: [rect.x, rect.y],
            size: [rect.width, rect.height],
            color: self.theme.background(face),
        }
    }

    /// Fills `rect`, if it shows and there is room.
    pub(super) fn fill(&mut self, rect: Option<PixelRect>, face: Face) {
        if let Some(rect) = rect.filter(|_| self.room_for_rect()) {
            self.rects.push(self.filled(rect, face));
        }
    }

    /// Fills `rect` in `face`'s background, but leaves it to the clear in the default
    /// background, `Face::Text`'s, in the tiled layer while it is translucent (ADR 0257): the
    /// clear under it is then what it stands for, and blended over the clear, the fill would add
    /// its alpha to the clear's.
    pub(super) fn fill_unless_clear(&mut self, rect: Option<PixelRect>, face: Face, layer: Layer) {
        if face != Face::Text || layer != Layer::TILED || self.default_alpha >= 1.0 {
            self.fill(rect, face);
        }
    }

    /// Fills `rect` in `color`, linear, if it shows and there is room.
    pub(super) fn fill_color(&mut self, rect: Option<PixelRect>, color: [f32; 4]) {
        if let Some(rect) = rect.filter(|_| self.room_for_rect()) {
            self.rects.push(Rect {
                position: [rect.x, rect.y],
                size: [rect.width, rect.height],
                color,
            });
        }
    }

    /// Fills `rect` in `face`'s background at `strength`, from 1 down to 0, over what is
    /// behind it, if it shows and there is room.
    pub(super) fn fill_faded(&mut self, rect: Option<PixelRect>, face: Face, strength: f32) {
        let start = self.rects.len();
        self.fill(rect, face);
        if let Some(rect) = self.rects.get_mut(start) {
            rect.color[3] *= strength.clamp(0.0, 1.0);
        }
    }

    /// Fills the boxes of `row`, such as a control character's, under its glyphs.
    pub(super) fn row_boxes(&mut self, layout: &Layout, row: usize, shaped: &ShapedRow) {
        for (i, &(column, cells)) in shaped.boxes.iter().enumerate() {
            // A box followed by another ends a pixel short, so two never read as one
            // (ADR 0051, ADR 0089).
            let joined = shaped
                .boxes
                .get(i + 1)
                .is_some_and(|&(next, _)| next == column + cells);
            let rect = layout
                .display_cells(row, column, cells)
                .map(|rect| PixelRect {
                    width: rect.width - if joined { 1.0 } else { 0.0 },
                    ..rect
                });
            self.fill(rect.filter(|rect| rect.width > 0.0), Face::Boxed);
        }
    }
}
