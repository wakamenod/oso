//! What the buffer float draws behind and over its text while it shows the floating terminal's
//! copy (ADR 0268): as a tiled window, its region, isearch's matches, a jump's matches and
//! labels, worked out by the same code from the float's window. While it shows another buffer
//! of text, the region a drag selected in it, and nothing more (ADR 0269).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::buffer::Mode;
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_render::Span;

use super::{Behind, WindowCells, labels_of};
use crate::sessions::list::SpaceBands;
use crate::terminal::hosted::Terminals;

/// Fills in what the buffer float's window draws into `cells` while it shows a terminal's
/// copy, or its region alone while it shows another buffer of text, and empties them
/// otherwise: for a terminal or a page, which draw their own.
pub(in crate::app::draw) fn fill(
    editor: &Editor,
    hosted: (&SpaceBands, &Terminals),
    cells: &mut WindowCells,
) {
    let (window, buffer) = editor.current();
    if editor.buffer_float_layout().is_none() || buffer.is_terminal() || buffer.is_page() {
        if !cells.screen.rows().is_empty() || !cells.region.is_empty() {
            *cells = WindowCells::default();
        }
        return;
    }
    if buffer.mode() == Mode::TerminalCopy {
        cells.fill(editor, hosted, window.id());
        return;
    }
    // A drag's region (ADR 0269), from the rows the float shows.
    let mut screen = std::mem::take(&mut cells.screen);
    let mut region = std::mem::take(&mut cells.region);
    editor.buffer_float_screen(&mut screen);
    editor.region_cells(window.id(), &screen, &mut region);
    *cells = WindowCells {
        screen,
        region,
        ..WindowCells::default()
    };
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
