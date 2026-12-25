//! A web page's window in a frame (ADR 0206, B3c, B3d): where a page's view is hidden for a
//! float over it, its window's text shows the page's snapshot, or its background until one
//! comes; a window that shows the page while another has its view shows the snapshot dimmed,
//! under "Shown in another window."; and which page windows a float covers, which the host
//! learns after the frame: a float's panel covers what its cells and its shadow reach, not the
//! whole of its pane.
//!
//! Must not depend on: the browser or CEF; a frame only reads what the host gives it.

use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::window::WindowId;
use oso_render::{
    Bands, Face, ImageView, Layer, Lift, Pane, PaneContent, PaneImage, PaneRows, Placement, Rules,
    Span,
};

use super::super::motion::Motion;
use super::tiled::{self, Part, pane_id};

#[cfg(any(
    test,
    all(feature = "browser", target_os = "macos", target_arch = "aarch64")
))]
mod ask;
#[cfg(any(
    test,
    all(feature = "browser", target_os = "macos", target_arch = "aarch64")
))]
mod dress;
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub(in crate::app) use ask::PageAsk;
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub(in crate::app) use dress::{PageTell, page_dress};

/// A window whose text a page's view covers.
pub(in crate::app) struct PageDrawn {
    pub(in crate::app) window: WindowId,
    pub(in crate::app) shows: PageShows,
}

/// What a page's window shows of it.
#[cfg_attr(
    not(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    )),
    expect(dead_code, reason = "only a build with the browser has pages")
)]
pub(in crate::app) enum PageShows {
    /// The page's own view, over the window's text: oso draws nothing there.
    Live,
    /// Its view is hidden for a float over it: the snapshot, or the background until one
    /// comes.
    Shot(Option<PaneImage>),
    /// Another window has its view: the snapshot, dimmed, under a line that says so, or the
    /// buffer's text until one comes (B3d).
    Elsewhere(Option<PaneImage>),
}

/// The line over a dimmed snapshot of a page shown in another window (the author's Q4), on its
/// window's first row.
const ELSEWHERE: &[&[Span<'static>]] = &[&[Span {
    text: "Shown in another window.",
    face: Face::SyntaxComment,
}]];

/// The tiled windows' panes, into `list`, those of windows not in use dimmed (ADR 0298), each
/// hidden page's snapshot in place of its window's text, and a page's dimmed snapshot where
/// another window has its view.
pub(super) fn tiled_panes<'a>(
    editor: &'a Editor,
    drawn: &tiled::Drawn<'a>,
    pages: &'a [PageDrawn],
    list: &mut Vec<Pane<'a>>,
) {
    let from = list.len();
    tiled::panes(editor, drawn, list);
    let dim = drawn.looks.inactive_dim;
    tiled::in_use::dim_not_in_use(editor, dim, &mut list[from..]);
    tiled::edges::push_edges(editor, drawn.looks, list);
    show_shots(editor, pages, list);
}

/// Draws the frame's `list` with `draw`, after noting into `covered` the page windows of `pages`
/// a float covers part of; a float that would begin to open over a page whose view still shows is
/// held by `motion` (ADR 0299). Gives `list`'s room back, emptied.
pub(super) fn then_draw<R>(
    editor: &Editor,
    (pages, covered_now, motion): (&[PageDrawn], &mut Vec<WindowId>, &mut Motion),
    mut list: Vec<Pane<'_>>,
    draw: impl FnOnce(&[Pane<'_>]) -> R,
) -> (R, Vec<Pane<'static>>) {
    covered(editor, pages, &list, covered_now);
    let live = |page: &&PageDrawn| matches!(page.shows, PageShows::Live);
    if (pages.iter().filter(live)).any(|page| covered_now.contains(&page.window)) {
        motion.hold(&mut list);
    }
    (draw(&list), super::reuse(list))
}

/// Puts each hidden page's snapshot, or nothing, in place of its window's text, and each page's
/// dimmed snapshot, under its line, where another window has its view.
pub(super) fn show_shots<'a>(editor: &Editor, pages: &'a [PageDrawn], list: &mut Vec<Pane<'a>>) {
    // Not where `C-x b` previews another buffer behind its float (ADR 0232).
    let behind = editor.window_behind();
    for page in pages.iter().filter(|page| Some(page.window) != behind) {
        let (content, line) = match &page.shows {
            PageShows::Live | PageShows::Elsewhere(None) => continue,
            PageShows::Shot(Some(image)) => (
                PaneContent::Image(ImageView {
                    image,
                    dim: false,
                    placement: Placement::Width,
                    marks: &[],
                    recolour: None,
                }),
                false,
            ),
            PageShows::Shot(None) => (PaneContent::Lines(&[]), false),
            PageShows::Elsewhere(Some(image)) => (
                PaneContent::Image(ImageView {
                    image,
                    dim: true,
                    placement: Placement::Width,
                    marks: &[],
                    recolour: None,
                }),
                true,
            ),
        };
        let id = pane_id(page.window, Part::Text);
        let Some(pane) = list.iter_mut().find(|pane| pane.id == id) else {
            continue;
        };
        let region = pane.region;
        pane.content = content;
        // A page is not dimmed, in use or not, and its snapshot under a float neither (ADR 0328);
        // one shown in another window is dimmed already.
        pane.dim = 0.0;
        if line && region.rows > 0 {
            // The picture starts under the line, so that it loses no row.
            pane.region.row += ELSEWHERE.len();
            pane.region.rows -= ELSEWHERE.len();
            list.push(Pane {
                id: pane_id(page.window, Part::PageLine),
                region: CellRect {
                    rows: ELSEWHERE.len(),
                    ..region
                },
                layer: Layer(1),
                origin: None,
                background: Some(Face::Text),
                panel: None,
                bands: Bands::NONE,
                rules: Rules::NONE,
                rows: PaneRows::Grid,
                content: PaneContent::Lines(ELSEWHERE),
                dim: 0.0,
                lift: Lift::NONE,
            });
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
    // Where `C-x b` previews another buffer behind its float, the page's view hides, as for a
    // float over it, wherever the float is (ADR 0232).
    let behind = editor.window_behind();
    if let Some(window) = behind.filter(|window| pages.iter().any(|page| page.window == *window)) {
        covered.push(window);
    }
    for page in pages
        .iter()
        .filter(|page| Some(page.window) != behind)
        .filter(|page| !matches!(page.shows, PageShows::Elsewhere(_)))
    {
        let Some(text) = editor
            .frame()
            .regions(page.window)
            .map(|regions| regions.text)
        else {
            continue;
        };
        // A toast over the page, and an ask on its ask line, are under chips, which show them
        // over the live page (ADR 0323).
        let ask = super::toast::ask_line(editor).map(super::float::ask_panel);
        let under_the_ask =
            |pane: &Pane<'_>| ask.is_some_and(|ask| within(pane.region, ask) == pane.region);
        let floats = (list.iter())
            .filter(|pane| pane.layer >= Layer::FLOAT && !super::toast::under_a_chip(pane.id))
            .filter(|pane| !under_the_ask(pane));
        if floats
            .into_iter()
            .any(|pane| overlap(drawn_over(pane), text))
        {
            covered.push(page.window);
        }
    }
}

/// The rows a panel's shadow reaches below its cells, and above them, and the columns it
/// reaches beside them: oso-render draws it 10 points down with a sigma of 14, which fades
/// out 3 sigmas away, and a point is a sixteenth of a cell's height (ADR 0075). The columns
/// hold for a cell at least half as wide as it is tall.
const SHADOW_BELOW: usize = 4;
const SHADOW_ABOVE: usize = 2;
const SHADOW_BESIDE: usize = 6;

/// The cells a float's pane draws over: a panel's cells and its shadow's reach, cut to its
/// pane's region, as oso-render cuts them, which is the float's anchor (ADR 0315); other
/// panes their region.
fn drawn_over(pane: &Pane<'_>) -> CellRect {
    let Some(panel) = &pane.panel else {
        return pane.region;
    };
    let cells = panel.cells;
    if cells.rows == 0 || cells.columns == 0 {
        return cells;
    }
    let row = cells.row.saturating_sub(SHADOW_ABOVE);
    let column = cells.column.saturating_sub(SHADOW_BESIDE);
    let reach = CellRect {
        row,
        column,
        rows: cells.row - row + cells.rows + SHADOW_BELOW,
        columns: cells.column - column + cells.columns + SHADOW_BESIDE,
    };
    within(reach, pane.region)
}

/// The cells `a` and `b` share; an empty rectangle when they share none.
fn within(a: CellRect, b: CellRect) -> CellRect {
    let row = a.row.max(b.row);
    let column = a.column.max(b.column);
    let end_row = (a.row + a.rows).min(b.row + b.rows);
    let end_column = (a.column + a.columns).min(b.column + b.columns);
    CellRect {
        row,
        column,
        rows: end_row.saturating_sub(row),
        columns: end_column.saturating_sub(column),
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
    use oso_render::{Bands, Layer, Lift, Pane, PaneContent, PaneId, PaneImage, PaneRows, Rules};

    use oso_core::frame::Way;
    use oso_render::{Face, FloatFill, Panel};

    use super::{PageDrawn, PageShows, SHADOW_BESIDE, covered, show_shots};
    use crate::app::draw::tiled::{Part, pane_id, statuses_into};
    use crate::app::draw::{Cells, with_panes};

    fn pane(id: PaneId, region: CellRect, layer: Layer) -> Pane<'static> {
        Pane {
            id,
            region,
            layer,
            origin: None,
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::Lines(&[]),
            dim: 0.0,
            lift: Lift::NONE,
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
            keep: false,
            width: 2,
            height: 1,
            pixels: Arc::from(vec![0u8; 8]),
        };
        let pages = [PageDrawn {
            window,
            shows: PageShows::Shot(Some(image)),
        }];
        let text_id = pane_id(window, Part::Text);
        // As a window not in use's text would be (ADR 0298): its page's snapshot is not, as its
        // page is not (ADR 0328).
        let dimmed = Pane {
            dim: 0.12,
            ..pane(text_id, text, Layer::TILED)
        };
        let mut list = vec![dimmed];
        show_shots(&editor, &pages, &mut list);
        assert!(matches!(list[0].content, PaneContent::Image(_)));
        assert!(list[0].dim.abs() < f32::EPSILON);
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
        // A toast over a page is under the chip that shows it live (ADR 0323).
        list.pop();
        let toast = PaneId(super::super::toast::PAGE_TOAST_PANES);
        assert!(super::super::toast::under_a_chip(toast));
        list.push(pane(toast, over, Layer::FLOAT));
        covered(&editor, &pages, &list, &mut found);
        assert!(found.is_empty(), "the page stays live");
    }

    #[test]
    fn a_floats_panel_covers_a_page_only_where_its_cells_and_shadow_reach() {
        let mut editor = Editor::default();
        editor.set_frame_size(oso_core::frame::FrameSize {
            rows: 40,
            columns: 160,
        });
        let left = editor.window().id();
        let right = editor.split_window(Way::Across, false).unwrap();
        let frame = editor.frame();
        let page = frame.regions(right).unwrap().text;
        let pages = [PageDrawn {
            window: right,
            shows: PageShows::Shot(None),
        }];
        // A float's panel with the whole tiled area as its pane's region.
        let panel = |cells: CellRect| Pane {
            rows: PaneRows::Grid,
            panel: Some(Panel {
                cells,
                field: None,
                field_room: CellRect {
                    row: 0,
                    column: 0,
                    rows: 0,
                    columns: 0,
                },
                keys: &[],
                marked: None,
                selected: None,
                fill: FloatFill::Prompt,
                edge: Face::FloatEdge,
                chips: &[],
                inside: oso_render::Inside::NONE,
            }),
            ..pane(PaneId(1), frame.tiled(), Layer::FLOAT)
        };
        let mut found = Vec::new();
        // Over the left window only, with its shadow's reach short of the page.
        let cells = CellRect {
            row: 8,
            column: 4,
            rows: 5,
            columns: page.column - 4 - 2 * SHADOW_BESIDE,
        };
        covered(&editor, &pages, &[panel(cells)], &mut found);
        assert!(found.is_empty(), "{left:?} only: {found:?}");
        // Its cells short of the page, but its shadow reaching onto it.
        let near = CellRect {
            columns: page.column - 4 - SHADOW_BESIDE / 2,
            ..cells
        };
        covered(&editor, &pages, &[panel(near)], &mut found);
        assert_eq!(found, [right], "the shadow reaches the page");
        // The same, its pane's region ending at the page, as oso-render cuts the shadow there
        // for a float anchored left of the browser area (ADR 0315).
        let cut = Pane {
            region: CellRect {
                columns: page.column,
                ..frame.tiled()
            },
            ..panel(near)
        };
        covered(&editor, &pages, &[cut], &mut found);
        assert!(
            found.is_empty(),
            "the shadow is cut short of the page: {found:?}"
        );
        // Across both windows, as a prompt's float centred on the frame is.
        let across = CellRect {
            columns: page.column + 10 - 4,
            ..cells
        };
        covered(&editor, &pages, &[panel(across)], &mut found);
        assert_eq!(found, [right]);
    }

    /// A prompt's float or a buffer float leaves a page in the browser area live: it is
    /// anchored left of the area, its shadow cut there (ADR 0315, step 2).
    #[test]
    fn a_float_left_of_the_browser_area_covers_none_of_its_pages() {
        use oso_core::buffer::Buffer;
        use oso_core::frame::{Bound, FloatPlace, Percent};
        use oso_core::minibuffer::Kind;
        let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", "fn main() {}\n"));
        editor.set_frame_size(oso_core::frame::FrameSize {
            rows: 42,
            columns: 200,
        });
        let page = editor.add_page_buffer("*web: example.com*");
        let window = editor.place_page(page).unwrap().window();
        let pages = [PageDrawn {
            window,
            shows: PageShows::Shot(None),
        }];
        let covers = |editor: &Editor| {
            let mut statuses = Vec::new();
            statuses_into(editor, &mut statuses);
            let mut found = Vec::new();
            with_panes(editor, &statuses, &mut Cells::default(), |list| {
                assert!(list.iter().any(|pane| pane.layer == Layer::FLOAT));
                covered(editor, &pages, list, &mut found);
            });
            found
        };
        editor
            .open_prompt("Ask: ", Kind::Text { history: None })
            .unwrap();
        assert_eq!(covers(&editor), [], "a prompt");
        editor.quit();
        let id = editor.add_terminal_buffer("*float-terminal*");
        let wide = Bound {
            max: usize::MAX,
            share: Percent::new(90),
            least: 100,
        };
        let place = FloatPlace::Centred {
            columns: wide,
            rows: wide,
        };
        editor.open_terminal_float(id, place).unwrap();
        assert_eq!(covers(&editor), [], "a wide floating terminal");
    }

    /// A list asked on a page in the browser area goes beside the area and covers nothing
    /// (ADR 0315, as amended), and an ask of one row reads on the echo row (Q7). What the page
    /// itself asks goes on it, and covers it until floats can be drawn over a live page.
    #[test]
    fn nothing_the_person_asks_on_a_selected_page_covers_it_and_what_the_page_asks_does() {
        use oso_core::buffer::Buffer;
        use oso_core::minibuffer::Kind;
        let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", "fn main() {}\n"));
        editor.set_frame_size(oso_core::frame::FrameSize {
            rows: 42,
            columns: 200,
        });
        let tree = editor.window().id();
        let page = editor.add_page_buffer("*web: example.com*");
        let window = editor.place_page(page).unwrap().window();
        let pages = [PageDrawn {
            window,
            shows: PageShows::Live,
        }];
        let covers = |editor: &Editor| {
            let mut statuses = Vec::new();
            statuses_into(editor, &mut statuses);
            let mut found = Vec::new();
            with_panes(editor, &statuses, &mut Cells::default(), |list| {
                covered(editor, &pages, list, &mut found);
            });
            found
        };
        editor.select_window(window);
        let list = Kind::Complete { history: "x" };
        editor.open_prompt("Open: ", list).unwrap();
        assert_eq!(covers(&editor), [], "a list, beside the page");
        editor.quit();
        editor
            .open_prompt("Ask: ", Kind::Text { history: None })
            .unwrap();
        assert!(editor.prompt_on_echo_row());
        assert_eq!(covers(&editor), [], "an ask on the echo row");
        // Nor on the page's ask line, under its chip, a message's chip over it or not
        // (ADR 0323); nor a list.
        editor.set_toasts(true);
        assert!(editor.prompt_on_ask_line());
        assert_eq!(covers(&editor), [], "an ask on the ask line");
        editor.message("Zoom 125%");
        assert_eq!(covers(&editor), [], "and a message");
        editor.quit();
        editor.open_prompt("Open: ", list).unwrap();
        assert_eq!(covers(&editor), [], "a list, under toasts");
        editor.set_toasts(false);
        editor.quit();
        let text = Kind::Text { history: None };
        let asked = editor.open_prompt("Page x.test asks: ", text).unwrap();
        editor.set_prompt_source(asked, "Page x.test", "Page x.test asks: ");
        assert_eq!(covers(&editor), [window], "the page's own question");
        editor.quit();
        editor.select_window(tree);
        editor
            .open_prompt("Ask: ", Kind::Text { history: None })
            .unwrap();
        assert_eq!(covers(&editor), [], "beside it");
    }

    #[test]
    fn another_window_shows_the_snapshot_dimmed_under_its_line_and_no_float_covers_it() {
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
            keep: false,
            width: 2,
            height: 1,
            pixels: Arc::from(vec![0u8; 8]),
        };
        let mut list = vec![pane(pane_id(window, Part::Text), text, Layer::TILED)];
        // No snapshot yet: the buffer's text stays.
        let waiting = [PageDrawn {
            window,
            shows: PageShows::Elsewhere(None),
        }];
        show_shots(&editor, &waiting, &mut list);
        assert!(matches!(list[0].content, PaneContent::Lines(_)));
        assert_eq!(list.len(), 1);
        let pages = [PageDrawn {
            window,
            shows: PageShows::Elsewhere(Some(image)),
        }];
        show_shots(&editor, &pages, &mut list);
        assert!(matches!(list[0].content, PaneContent::Image(ref view) if view.dim));
        let line = &list[1];
        assert_eq!(line.id, pane_id(window, Part::PageLine));
        assert_eq!((line.region.row, line.region.rows), (text.row, 1));
        // The picture starts under the line, which hides none of it (ADR 0328).
        let picture = list[0].region;
        assert_eq!((picture.row, picture.rows), (text.row + 1, text.rows - 1));
        assert!(line.layer > Layer::TILED && line.layer < Layer::FLOAT);
        let PaneContent::Lines(rows) = line.content else {
            panic!("the line is text");
        };
        assert_eq!(rows[0][0].text, "Shown in another window.");
        // Its window has no view of the page for a float to cover.
        list.push(pane(PaneId(1), text, Layer::FLOAT));
        let mut found = Vec::new();
        covered(&editor, &pages, &list, &mut found);
        assert!(found.is_empty());
    }

    #[test]
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    fn a_page_s_float_covers_the_page_beneath_never_its_own() {
        let mut editor = Editor::default();
        editor.set_frame_size(oso_core::frame::FrameSize {
            rows: 40,
            columns: 200,
        });
        let beneath = editor.add_page_buffer("*web: example.com*");
        editor.show(beneath);
        let tiled = editor.window().id();
        let text = editor.frame().regions(tiled).unwrap().text;
        let calendar = editor.add_page_buffer("*web: calendar.example*");
        let centre = oso_core::frame::Bound {
            max: usize::MAX,
            share: oso_core::frame::Percent::new(62),
            least: 0,
        };
        let place = oso_core::frame::FloatPlace::Centred {
            columns: centre,
            rows: centre,
        };
        editor.open_page_float(calendar, place).unwrap();
        let float = editor.window().id();
        let inner = editor.buffer_float_layout().unwrap().inner;
        let pages = [
            PageDrawn {
                window: tiled,
                shows: PageShows::Shot(None),
            },
            PageDrawn {
                window: float,
                shows: PageShows::Live,
            },
        ];
        let mut list = vec![
            pane(pane_id(tiled, Part::Text), text, Layer::TILED),
            pane(PaneId(1), inner, Layer::FLOAT),
        ];
        show_shots(&editor, &pages, &mut list);
        let mut found = Vec::new();
        covered(&editor, &pages, &list, &mut found);
        assert_eq!(found, [tiled], "the float's own page keeps its view");
    }
}
