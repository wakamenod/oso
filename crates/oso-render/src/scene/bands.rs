//! A review's bands carried across rows that are no buffer's, a gutter's (ADR 0201):
//! a span in a band's face fills its cells with the face's background, so that a changed line's
//! band runs from one pane through the gutter to the other.
//!
//! Must not depend on: `capture`, `paint` or a font backend.

use super::{Draws, Layout, ShapedRow};
use crate::pane::Face;

/// Whether a span in `face` fills its cells with the face's background in rows that are no
/// buffer's: a review's bands, which go across the gutter beside its rows (ADR 0201).
/// Other spans draw on the pane's background.
pub(super) fn fills_cells(face: Face) -> bool {
    matches!(
        face,
        Face::DiffAdded
            | Face::DiffRemoved
            | Face::DiffChanged
            | Face::DiffAddedCurrent
            | Face::DiffRemovedCurrent
            | Face::DiffChangedCurrent
            | Face::DiffFiller
    )
}

/// Fills the cells of row `row`'s spans whose faces [`fills_cells`], a run of one face at a
/// time, before their glyphs.
pub(super) fn fill_bands(draws: &mut Draws, layout: &Layout, row: usize, shaped: &ShapedRow) {
    let mut run: Option<(usize, usize, Face)> = None;
    let flush = |draws: &mut Draws, run: Option<(usize, usize, Face)>| {
        if let Some((start, end, face)) = run {
            draws.fill(layout.display_cells(row, start, end - start), face);
        }
    };
    for grapheme in shaped.graphemes() {
        let cells = grapheme.cells as usize;
        if !fills_cells(grapheme.face) {
            flush(draws, run.take());
            continue;
        }
        match &mut run {
            Some((_, end, face)) if *face == grapheme.face && *end == grapheme.column => {
                *end += cells;
            }
            _ => {
                flush(draws, run.take());
                run = Some((grapheme.column, grapheme.column + cells, grapheme.face));
            }
        }
    }
    flush(draws, run);
}
