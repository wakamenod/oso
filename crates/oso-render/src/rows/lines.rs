//! The rows that are no buffer's, shaped through the same cache.
//!
//! Must not depend on: the GPU or `text`.

use oso_platform::text::TextSystem;

use super::{Rows, ShapedRow};
use crate::pane::Span;

impl Rows {
    /// [`Self::line_in`] in the base font.
    pub(crate) fn line(
        &mut self,
        row: usize,
        line: (&[Span<'_>], &[(usize, usize)]),
        end: usize,
        system: &mut dyn TextSystem,
    ) -> &ShapedRow {
        self.line_in(row, line, end, (system, false))
    }

    /// The shaped columns of `spans` up to `end`, as row `row`, shaping them if
    /// the cache has none for that text and those marks. `marks` are the row's of a
    /// [`MarkedLines`](crate::MarkedLines): each its row and the index of a span whose first
    /// character draws as an image, if it is a mark (ADR 0231). `system` is the scaled one if so
    /// said (ADR 0301).
    pub(crate) fn line_in(
        &mut self,
        row: usize,
        (spans, marks): (&[Span<'_>], &[(usize, usize)]),
        end: usize,
        system: (&mut dyn TextSystem, bool),
    ) -> &ShapedRow {
        self.read_line(spans, marks, end);
        self.put_line_styles();
        self.keep((row, 0), 0..end, system, (true, None))
    }
}
