//! A web page's window in a frame (ADR 0206, B3c): where a page's view is hidden for a float
//! over it, its window's text shows the page's snapshot, or its background until one comes;
//! and which page windows a float covers, which the host learns after the frame.
//!
//! Must not depend on: the browser or CEF; a frame only reads what the host gives it.

use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::window::WindowId;
use oso_render::{ImageView, Layer, Pane, PaneContent, PaneImage};

use super::tiled::{self, Part, pane_id};

/// A window whose text a page's view covers.
pub(in crate::app) struct PageDrawn {
    pub(in crate::app) window: WindowId,
    pub(in crate::app) shows: PageShows,
}

/// What a page's window shows of it.
#[cfg_attr(
    not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")),
    expect(dead_code, reason = "only a build with the browser has pages")
)]
pub(in crate::app) enum PageShows {
    /// The page's own view, over the window's text: oso draws nothing there.
    Live,
    /// Its view is hidden for a float over it: the snapshot, or the background until one
    /// comes.
    Shot(Option<PaneImage>),
}

/// The tiled windows' panes, into `list`, each hidden page's snapshot in place of its
/// window's text.
pub(super) fn tiled_panes<'a>(
    editor: &'a Editor,
    drawn: &tiled::Drawn<'a>,
    pages: &'a [PageDrawn],
    list: &mut Vec<Pane<'a>>,
) {
    tiled::panes(editor, drawn, list);
    show_shots(pages, list);
}

/// Draws the frame's `list` with `draw`, after noting into `covered` the page windows of
/// `pages` a float covers part of.
pub(super) fn then_draw<R>(
    editor: &Editor,
    (pages, covered_now): (&[PageDrawn], &mut Vec<WindowId>),
    list: &[Pane<'_>],
    draw: impl FnOnce(&[Pane<'_>]) -> R,
) -> R {
    covered(editor, pages, list, covered_now);
    draw(list)
}

/// Puts each hidden page's snapshot, or nothing, in place of its window's text.
pub(super) fn show_shots<'a>(pages: &'a [PageDrawn], list: &mut [Pane<'a>]) {
    for page in pages {
        let PageShows::Shot(shot) = &page.shows else {
            continue;
        };
        let id = pane_id(page.window, Part::Text);
        if let Some(pane) = list.iter_mut().find(|pane| pane.id == id) {
            pane.content = match shot {
                Some(image) => PaneContent::Image(ImageView { image, dim: false }),
                None => PaneContent::Lines(&[]),
            };
        }
    }
}

/// The page windows a float covers part of the text of, into `covered`.
pub(super) fn covered(
    editor: &Editor,
    pages: &[PageDrawn],
    list: &[Pane<'_>],
    covered: &mut Vec<WindowId>,
) {
    covered.clear();
    for page in pages {
        let Some(text) = editor
            .frame()
            .regions(page.window)
            .map(|regions| regions.text)
        else {
            continue;
        };
        let floats = list.iter().filter(|pane| pane.layer >= Layer::FLOAT);
        if floats.into_iter().any(|pane| overlap(pane.region, text)) {
            covered.push(page.window);
        }
    }
}

/// Whether two regions share a cell. An empty region shares none.
fn overlap(a: CellRect, b: CellRect) -> bool {
    let along = |start_a: usize, len_a: usize, start_b: usize, len_b: usize| {
        len_a > 0
            && len_b > 0
            && start_a < start_b.saturating_add(len_b)
            && start_b < start_a.saturating_add(len_a)
    };
    along(a.row, a.rows, b.row, b.rows) && along(a.column, a.columns, b.column, b.columns)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use oso_core::editor::Editor;
    use oso_core::frame::CellRect;
    use oso_render::{Bands, Layer, Pane, PaneContent, PaneId, PaneImage, Rules};

    use super::{PageDrawn, PageShows, covered, show_shots};
    use crate::app::draw::tiled::{Part, pane_id};

    fn pane(id: PaneId, region: CellRect, layer: Layer) -> Pane<'static> {
        Pane {
            id,
            region,
            layer,
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            content: PaneContent::Lines(&[]),
        }
    }

    #[test]
    fn a_float_over_a_page_s_text_covers_it_and_a_hidden_page_shows_its_snapshot() {
        let mut editor = Editor::default();
        editor.set_frame_size(oso_core::frame::FrameSize {
            rows: 24,
            columns: 80,
        });
        let window = editor.window().id();
        let text = editor.frame().regions(window).unwrap().text;
        let image = PaneImage {
            id: 1,
            version: 1,
            width: 2,
            height: 1,
            pixels: Arc::from(vec![0u8; 8]),
        };
        let pages = [PageDrawn {
            window,
            shows: PageShows::Shot(Some(image)),
        }];
        let text_id = pane_id(window, Part::Text);
        let mut list = vec![pane(text_id, text, Layer::TILED)];
        show_shots(&pages, &mut list);
        assert!(matches!(list[0].content, PaneContent::Image(_)));
        let mut found = Vec::new();
        covered(&editor, &pages, &list, &mut found);
        assert!(found.is_empty(), "no float");
        let over = CellRect {
            row: text.row + 2,
            column: text.column + 4,
            rows: 3,
            columns: 10,
        };
        list.push(pane(PaneId(1), over, Layer::FLOAT));
        covered(&editor, &pages, &list, &mut found);
        assert_eq!(found, [window]);
        // A float elsewhere, as below the windows, covers nothing.
        list.pop();
        let below = CellRect {
            row: text.row + text.rows + 5,
            ..over
        };
        list.push(pane(PaneId(1), below, Layer::FLOAT));
        covered(&editor, &pages, &list, &mut found);
        assert!(found.is_empty());
    }
}
