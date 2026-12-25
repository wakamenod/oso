//! What is drawn over a selected web page's view under `[ui] messages = "toast"` (ADR 0313, ADR
//! 0323): its message or tell, and its one-row ask. The host turns them into the window layer's
//! overlay. What a page's header says is in its header, not over the page, and a page is dimmed
//! nowhere (ADR 0328).
//!
//! Must not depend on: the browser, CEF or the window layer; a frame only reads the editor's
//! state.
//!
//! - A message or a tell shows in a toast's chip, at the cells its toast takes in the page's
//!   window, and a one-row ask on the ask line's (ADR 0323).

use oso_core::editor::{Editor, Status};
use oso_core::frame::CellRect;
use oso_core::window::WindowId;
use oso_render::{Face, Lift};

use super::super::Cells;
use super::super::echo;
use super::super::toast::Toast;
use super::ask::{PageAsk, page_ask};

/// What is drawn over the page the selected window shows.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) struct PageDress {
    pub(in crate::app) window: WindowId,
    /// A toast's chip (ADR 0323).
    pub(in crate::app) tell: Option<PageTell>,
    /// How the frame draws the chip of a message and that of the keys tell, one that fades too;
    /// none for one that does not show (ADR 0299).
    pub(in crate::app) lifts: [Option<Lift>; 2],
    /// The ask line, while a one-row ask reads there (ADR 0323).
    pub(in crate::app) ask: Option<PageAsk>,
}

/// A toast over a selected page, as its chip draws it (ADR 0323).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct PageTell {
    /// The cells its panel takes, from the top left of the page's text, which its view covers.
    pub(in crate::app) cells: CellRect,
    /// Its panel and its text in the scaled font, each its left, top, width and height in pixels
    /// from the same place, where it is in a box of its own (ADR 0301, as amended).
    pub(in crate::app) boxed: Option<[[u32; 4]; 2]>,
    /// Its rows, each in its faces.
    pub(in crate::app) rows: Vec<Vec<(String, Face)>>,
    /// It says something failed: its edge is in the error face.
    pub(in crate::app) error: bool,
    /// It is the keys tell's, not a message's.
    pub(in crate::app) keys: bool,
}

/// The toast over the selected page `status` is about, as a chip, while one shows.
fn page_tell(editor: &Editor, status: &Status, cells: &Cells) -> Option<PageTell> {
    let about = echo::about(editor, status, &cells.prefix_words);
    let toast = Toast::on_page(editor, status)?.with_about(&about);
    let text = editor.tiled_regions().text;
    let (outer, error, keys) = (toast.outer(), toast.error(), toast.tell());
    let from_page = editor.frame().cell_sizes().map(|([width, height], _)| {
        let px = |cells: usize, cell: u32| (cells as u32).saturating_mul(cell);
        [px(text.column, width), px(text.row, height)]
    });
    let boxed = toast.boxed().zip(from_page).map(|(boxed, [left, top])| {
        [boxed.panel, boxed.text].map(|[x, y, width, height]| {
            [x.saturating_sub(left), y.saturating_sub(top), width, height]
        })
    });
    let spans = toast.spans(&status.echo, &about);
    Some(PageTell {
        cells: CellRect {
            row: outer.row - text.row,
            column: outer.column - text.column,
            ..outer
        },
        boxed,
        rows: spans.chip_rows(),
        error,
        keys,
    })
}

#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
impl super::super::View {
    /// What the last frame kept, for what is drawn over its pages.
    pub(in crate::app) fn frame_cells(&self) -> &Cells {
        &self.cells
    }
}

/// What is drawn over the page the selected tiled window shows, if it shows one, of `statuses`
/// and `cells`, the frame's.
pub(in crate::app) fn page_dress(
    editor: &Editor,
    (statuses, cells): (&[(WindowId, Status)], &Cells),
) -> Option<PageDress> {
    let (window, buffer) = editor.tiled();
    let (_, status) = statuses.iter().find(|(id, _)| *id == window.id())?;
    buffer.is_page().then(|| PageDress {
        window: window.id(),
        tell: page_tell(editor, status, cells),
        lifts: cells.leaving.chips(),
        ask: page_ask(editor, status, cells),
    })
}

#[cfg(test)]
mod tests;
