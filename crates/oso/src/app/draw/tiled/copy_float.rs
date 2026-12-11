//! What the buffer float draws behind and over its text while it shows the floating terminal's
//! copy (ADR 0268): as a tiled window, its region, isearch's matches, a jump's matches and
//! labels, worked out by the same code from the float's window.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::buffer::Mode;
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_render::Span;

use super::{Behind, WindowCells, labels_of};
use crate::sessions::list::SpaceBands;

/// Fills in what the buffer float's window draws into `cells` while it shows a terminal's
/// copy, and empties them otherwise.
pub(in crate::app::draw) fn fill(editor: &Editor, bands: &SpaceBands, cells: &mut WindowCells) {
    let (window, buffer) = editor.current();
    if editor.buffer_float_layout().is_none() || buffer.mode() != Mode::TerminalCopy {
        if !cells.screen.rows().is_empty() {
            *cells = WindowCells::default();
        }
        return;
    }
    cells.fill(editor, bands, window.id());
}

/// What the float's copy draws behind its glyphs, as [`fill`] filled `cells`, and its jump's
/// labels into `labels`.
pub(in crate::app::draw) fn drawn<'a>(
    cells: &'a WindowCells,
    labels: &mut Vec<(CellRect, Span<'a>)>,
) -> Behind<'a> {
    labels.clear();
    labels_of(cells, labels);
    Behind::of(cells)
}
