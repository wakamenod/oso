//! What is drawn over a web page's view (ADR 0313, ADR 0323): the dim of a page in a window not
//! in use, and under `[ui] messages = "toast"` the selected page's message or tell, and its
//! one-row ask. The host turns them into the window layer's overlay. What a page's header says is
//! in its header, not over the page (ADR 0328).
//!
//! Must not depend on: the browser, CEF or the window layer; a frame only reads the editor's
//! state.
//!
//! - A page in a window not in use is dimmed by `[ui] inactive_dim`, as the other windows'
//!   panes are (ADR 0298), under either layout.
//! - A message or a tell shows in a toast's chip, at the cells its toast takes in the page's
//!   window, and a one-row ask on the ask line's (ADR 0323).

use oso_core::editor::{Editor, Status};
use oso_core::frame::CellRect;
use oso_core::window::WindowId;
use oso_render::Face;

use super::super::Cells;
use super::super::toast::Toast;
use super::ask::{PageAsk, page_ask};

use super::super::tiled::in_use::is_in_use;

/// What is drawn over the page a tiled window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct PageDress {
    pub(in crate::app) window: WindowId,
    /// Dimmed as a window not in use (ADR 0298).
    pub(in crate::app) dimmed: bool,
    /// A toast's chip, the selected page's under toasts (ADR 0323).
    pub(in crate::app) tell: Option<PageTell>,
    /// The ask line, the selected page's while a one-row ask reads there (ADR 0323).
    pub(in crate::app) ask: Option<PageAsk>,
}

/// A toast over a selected page, as its chip draws it (ADR 0323).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct PageTell {
    /// The cells its panel takes, from the top left of the page's text, which its view covers.
    pub(in crate::app) cells: CellRect,
    /// Its rows, each in its faces.
    pub(in crate::app) rows: Vec<Vec<(String, Face)>>,
    /// It says something failed: its edge is in the error face.
    pub(in crate::app) error: bool,
}

/// The toast over the selected page `status` is about, as a chip, while one shows.
fn page_tell(editor: &Editor, status: &Status) -> Option<PageTell> {
    let toast = Toast::on_page(editor, status)?;
    let text = editor.tiled_regions().text;
    let (outer, error) = (toast.outer(), toast.error());
    let spans = toast.spans(&status.echo);
    Some(PageTell {
        cells: CellRect {
            row: outer.row - text.row,
            column: outer.column - text.column,
            ..outer
        },
        rows: spans.chip_rows(),
        error,
    })
}

#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
impl super::super::View {
    /// What the last frame kept, for what is drawn over its pages.
    pub(in crate::app) fn frame_cells(&self) -> &Cells {
        &self.cells
    }
}

/// What is drawn over each tiled window's page, of `statuses` and `cells`, the frame's, into
/// `out`; a page in a window not in use is dimmed while `dim` is over 0.
pub(in crate::app) fn page_dresses(
    editor: &Editor,
    (statuses, cells): (&[(WindowId, Status)], &Cells),
    dim: f32,
    out: &mut Vec<PageDress>,
) {
    out.clear();
    let windows = editor.frame().windows();
    let undocked = (windows.iter())
        .filter(|(id, _)| (editor.window_by_id(*id)).is_some_and(|w| w.docked().is_none()))
        .count();
    let in_use = editor.tiled().0;
    for (id, status) in statuses {
        if !shows_page(editor, *id) {
            continue;
        }
        let selected = editor.tiled().0.id() == *id;
        out.push(PageDress {
            window: *id,
            dimmed: dim > 0.0 && undocked >= 2 && !is_in_use(editor, in_use, *id),
            tell: selected.then(|| page_tell(editor, status)).flatten(),
            ask: selected.then(|| page_ask(editor, status, cells)).flatten(),
        });
    }
}

/// Whether tiled window `id` shows a page.
fn shows_page(editor: &Editor, id: WindowId) -> bool {
    let buffer = (editor.window_by_id(id)).and_then(|window| editor.buffer(window.buffer()));
    buffer.is_some_and(oso_core::buffer::Buffer::is_page)
}

#[cfg(test)]
mod tests;
