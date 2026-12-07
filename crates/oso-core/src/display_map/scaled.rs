//! Lines drawn at a scale (ADR 0246): a display line whose first buffer line is a level-1
//! heading, while a mode scales them, as Org does its level 1 at 1.2. A scaled line's rows are
//! taller and its cells wider; which scale, and how many pixels, the frame's grid says.
//!
//! Must not depend on: the WrapMap, windows or the renderer, which read which lines are scaled.
//!
//! - A scale is per display line, read from its start, so that a folded heading keeps its
//!   scale on the display line the fold joins it into.
//! - It follows each edit as the heading index does: typing a heading's stars scales its line in
//!   the same edit.

use super::{DisplayMap, DisplayPoint, DisplaySnapshot};
use crate::rope::Rope;
use crate::sum_tree::Bias;

impl DisplayMap {
    /// Draws `buffer`'s level-1 headings at the scale, or no longer. O(n) where the heading
    /// index starts to be held, else O(1). Whether it changed, which the windows wrap again.
    pub(crate) fn set_scaled(&mut self, buffer: &Rope, on: bool) -> bool {
        self.prefixes.set_scaled(buffer, on)
    }
}

impl DisplaySnapshot {
    /// Whether any line is drawn at a scale (ADR 0246). O(1).
    pub fn has_scaled_lines(&self) -> bool {
        self.prefixes.scaled_count() > 0
    }

    /// Whether display line `line` is drawn at the scale: its first buffer line is a level-1
    /// heading the mode scales. O(1) with none, else O(log n).
    pub(crate) fn line_scaled(&self, line: usize) -> bool {
        if !self.has_scaled_lines() || line >= self.row_count() {
            return false;
        }
        let start = self.display_point_to_offset(DisplayPoint::new(line, 0), Bias::Left);
        self.line_scaled_at(start)
    }

    /// [`DisplaySnapshot::line_scaled`] of the display line that starts at `start`.
    pub(crate) fn line_scaled_at(&self, start: usize) -> bool {
        self.prefixes.scaled_at(start)
    }

    /// The display lines drawn at the scale whose starts are at `at` or after it, in order.
    /// O(log n) each, a level-1 heading a fold hides among them.
    pub(crate) fn scaled_lines_from(&self, at: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.prefixes.scaled_from(at).filter_map(|start| {
            let point = self.offset_to_display_point(start);
            let shown = self.display_point_to_offset(point, Bias::Left) == start;
            (point.column == 0 && shown).then_some((point.row, start))
        })
    }
}
