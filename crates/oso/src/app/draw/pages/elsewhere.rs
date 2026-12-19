//! The chip over a page's picture, in a window that shows the page while another has its view
//! (ADR 0313, as amended): what the page's own chip would say there, drawn by oso, as that
//! window has no view for a native chip to be over.
//!
//! Must not depend on: the browser, CEF or the window layer; a frame only reads the editor's
//! state.
//!
//! - It is on the window's first row, a column in from its side, and looks as a header's pill
//!   does. The line that says where the page is shown goes on the second, and the picture below
//!   both, so that neither hides any of it.
//! - It shows over the page's text too, until the first picture comes.

use oso_core::editor::{Editor, Status};
use oso_core::frame::CellRect;
use oso_core::window::WindowId;
use oso_render::{Bands, Face, Layer, Pane, PaneContent, PaneRows, Rules, Span};

use super::super::tiled::{Part, pane_id};
use super::{PageDrawn, PageShows};

/// The chip's fill, over the picture's line, and its text. Both are under every float.
const FILL: Layer = Layer(Layer::EDGE.0 + 1);
const TEXT: Layer = Layer(FILL.0 + 1);

/// A picture's chip: its window, the cells it covers, and what it says.
pub(super) struct PictureChip {
    window: WindowId,
    cells: CellRect,
    said: Vec<(String, Face)>,
}

/// The chips of the `pages` whose windows show a picture, of `statuses`, the frame's.
pub(super) fn chips(
    editor: &Editor,
    statuses: &[(WindowId, Status)],
    pages: &[PageDrawn],
) -> Vec<PictureChip> {
    // Not where `C-x b` previews another buffer behind its float (ADR 0232).
    let behind = editor.window_behind();
    (pages.iter())
        .filter(|page| matches!(page.shows, PageShows::Elsewhere(_)))
        .filter(|page| Some(page.window) != behind)
        .filter_map(|page| {
            let (_, status) = statuses.iter().find(|(id, _)| *id == page.window)?;
            let (at_right, said) = said(editor, page.window, status)?;
            let text = editor.frame().regions(page.window)?.text;
            let columns = said
                .iter()
                .map(|(text, _)| oso_core::minibuffer::cells_of(text));
            let columns = columns.sum::<usize>() + 2;
            let spare = text
                .columns
                .checked_sub(columns + 1)
                .filter(|_| text.rows > 0)?;
            Some(PictureChip {
                window: page.window,
                cells: CellRect {
                    row: text.row,
                    column: text.column + if at_right { spare } else { 1 },
                    rows: 1,
                    columns,
                },
                said,
            })
        })
        .collect()
}

/// Each of `chips`' text, as spans.
pub(super) fn spans(chips: &[PictureChip]) -> Vec<Vec<Span<'_>>> {
    (chips.iter())
        .map(|chip| {
            (chip.said.iter())
                .map(|(text, face)| Span { text, face: *face })
                .collect()
        })
        .collect()
}

/// Adds the panes of `chips`, whose text `lines` have, to `list`.
pub(super) fn panes<'a>(
    chips: &[PictureChip],
    lines: &'a [[&'a [Span<'a>]; 1]],
    list: &mut Vec<Pane<'a>>,
) {
    for (chip, line) in chips.iter().zip(lines) {
        let pane = |part, region, layer, content| Pane {
            id: pane_id(chip.window, part),
            region,
            layer,
            origin: None,
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content,
            dim: 0.0,
        };
        let inner = CellRect {
            column: chip.cells.column + 1,
            columns: chip.cells.columns - 2,
            ..chip.cells
        };
        let fill = PaneContent::Pill(Face::Float);
        list.push(pane(Part::Chip, chip.cells, FILL, fill));
        list.push(pane(Part::ChipText, inner, TEXT, PaneContent::Lines(line)));
    }
}

/// What window `window`'s page's chip says, of its `status`, and whether it is at the right.
#[cfg(any(
    test,
    all(feature = "browser", target_os = "macos", target_arch = "aarch64")
))]
fn said(editor: &Editor, window: WindowId, status: &Status) -> Option<(bool, Vec<(String, Face)>)> {
    let (corner, said) = super::dress::page_chip(editor, (window, status))?;
    Some((corner == super::dress::Corner::TopRight, said))
}

#[cfg(any(
    test,
    all(feature = "browser", target_os = "macos", target_arch = "aarch64")
))]
pub(super) use super::dress::wears_chip;

/// No page shows in a build without the browser.
#[cfg(not(any(
    test,
    all(feature = "browser", target_os = "macos", target_arch = "aarch64")
)))]
fn said(_: &Editor, _: WindowId, _: &Status) -> Option<(bool, Vec<(String, Face)>)> {
    None
}

#[cfg(not(any(
    test,
    all(feature = "browser", target_os = "macos", target_arch = "aarch64")
)))]
pub(super) fn wears_chip(_: &Editor, _: WindowId) -> bool {
    false
}

#[cfg(test)]
mod tests;
