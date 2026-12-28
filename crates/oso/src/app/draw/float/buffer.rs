//! A float that shows a buffer (ADR 0193): a completion float's panel, framed, filled with the
//! text's background and padded by a column at each side, and the buffer's rows in it, with
//! their highlights and the window's cursor, as the selected window's. The floating terminal
//! (ADR 0202) has the same panel, and its terminal's grid in it, as a tiled window draws one;
//! its copy, the text with its region, isearch's matches and a jump's labels, as a tiled window
//! draws them (ADR 0268).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! It shares the floats' layers with a prompt's, which hides it, as do isearch and a menu; one on
//! its own first row (ADR 0253, as amended on 2026-12-28) is drawn there, and its rows below.

use std::ops::Range;

use crate::app::draw::edges::EdgeFrame;
use oso_core::buffer::Mode;
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::window::Screen;
use oso_render::{
    Bands, CursorStyle, FloatFill, GridCell, Layer, Lift, Pane, PaneContent, PaneId, PaneImage,
    PaneRows, Panel, Rules, Span, Sprites, TextMarks, TextView,
};

use crate::app::draw::LIST_ICON_CELLS;
use crate::app::draw::picture_cells;
use crate::app::draw::tiled::{Behind, Grids, grid};
use crate::app::sessions::NativeSessions;

/// What the floating terminal's copy draws behind its glyphs, its jump's labels and its looks,
/// while the float shows it (ADR 0268); a drag's region in another buffer of text (ADR 0269);
/// empty otherwise.
pub(in crate::app::draw) type CopyDrawn<'a> = (
    &'a Behind<'a>,
    &'a [(CellRect, Span<'a>)],
    &'a [(CellRect, GridCell)],
);

/// The base of its panes, a range of its own past the description's at point.
const BUFFER_FLOAT_PANES: u32 = 1 << 25;

/// The pane of what its buffer shows.
pub(in crate::app::draw) const CONTENT: PaneId = PaneId(BUFFER_FLOAT_PANES + 1);

/// The first of the picture viewer's side buttons' panes.
pub(super) const SIDES: u32 = BUFFER_FLOAT_PANES + 3;

/// Adds the buffer float's panes to `list`, if it shows and `menu_shown` is false: its panel
/// over the tiled panes, and its window's rows as `screen` holds them, or a terminal's grid
/// from `grids`; a list's bar on its point's row, unless `no_row` says it has none, and one on the
/// rows `marked` of a call's questions; a terminal's copy with what `copy` draws behind and over it; an agent's
/// questions with `boxes` as images (ADR 0310, as amended).
pub(in crate::app::draw) fn buffer_float_panes<'a>(
    editor: &'a Editor,
    (screen, grids, (menu_shown, no_row, frame, marked)): (
        &'a Screen,
        &Grids<'a>,
        (bool, bool, EdgeFrame<'a>, Range<usize>),
    ),
    (icons, boxes, copy): (&'a [Option<PaneImage>], &'a [usize], CopyDrawn<'a>),
    list: &mut Vec<Pane<'a>>,
) {
    // A menu hides it, as a prompt does (ADR 0193).
    if menu_shown {
        return;
    }
    let Some((window, buffer, regions)) = editor.buffer_float_shown() else {
        return;
    };
    let listed = is_list(buffer.mode());
    let bar = (listed && !no_row)
        .then(|| point_bar(window, buffer, screen, &regions))
        .flatten();
    let asked = buffer.mode() == Mode::Questions;
    let bar = bar.or_else(|| rows_bar(marked, screen, &regions).filter(|_| asked));
    list.push(panel_pane(editor, (&regions, asked), bar, frame));
    if buffer.is_terminal() {
        list.push(content_pane(
            regions.inner,
            grid(editor, (window, true), grids),
        ));
        return;
    }
    let display = buffer.drawn();
    let cursor = window.cursor_point(&display);
    // A terminal's copy draws as a tiled window does (ADR 0268), and another buffer's text
    // the region a drag selected in it (ADR 0269): `copy_float::fill` keeps to each.
    let (fills, labels, looks) = (&copy.0.fills[..], copy.1, copy.2);
    // A picture goes between the sides its buttons are on (ADR 0325).
    let region = match buffer.is_image() {
        true => picture_cells(regions.inner),
        false => regions.inner,
    };
    let view = TextView {
        display,
        buffer: window.buffer(),
        revision: buffer.revision(),
        screen,
        cursor,
        cursor_style: cursor_style(buffer.mode(), boxes),
        others: &[],
        preedit: None,
        fills,
        labels,
        whitespace: false,
        flash: None,
        highlights: buffer.highlights(),
        styled: false,
        bold: false,
        marks: TextMarks::NONE,
        sprites: Sprites {
            boxes,
            ..Sprites::default()
        },
        pictures: &[],
        secret: buffer.is_secret(),
        looks,
    };
    list.push(content_pane(region, PaneContent::Text(view)));
    if buffer.mode() == Mode::PageList {
        icon_pane(
            &regions,
            icons.get(screen.top()..).unwrap_or_default(),
            list,
        );
    }
}

/// The pane of what the buffer float shows, `content` in `region`.
fn content_pane(region: CellRect, content: PaneContent<'_>) -> Pane<'_> {
    Pane {
        id: CONTENT,
        region,
        layer: Layer::FLOAT_CONTENT,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content,
        dim: 0.0,
        lift: Lift::NONE,
    }
}

/// The boxes of an agent's questions the buffer float draws as images, and the arrow before the
/// chosen one, into `boxes`, while it shows them and marks are not drawn `as_text` (ADR 0310, as
/// amended; ADR 0353).
pub(in crate::app::draw) fn question_boxes(
    editor: &Editor,
    natives: Option<&NativeSessions>,
    as_text: bool,
    boxes: &mut Vec<usize>,
) {
    boxes.clear();
    let Some(natives) = natives.filter(|_| !as_text) else {
        return;
    };
    if editor.buffer_float_layout().is_some() {
        boxes.extend_from_slice(natives.question_boxes(editor.window().buffer()));
    }
}

/// The float's panel over the tiled panes, with `bar` on a list's chosen row; `asked` if it shows a
/// call's questions.
fn panel_pane<'a>(
    editor: &Editor,
    (regions, asked): (&oso_core::frame::FloatRegions, bool),
    bar: Option<CellRect>,
    (chips, edge, keys): EdgeFrame<'a>,
) -> Pane<'a> {
    Pane {
        id: PaneId(BUFFER_FLOAT_PANES),
        region: editor.float_anchor(editor.buffer_float_family()),
        layer: Layer::FLOAT,
        origin: None,
        background: None,
        panel: Some(Panel {
            cells: regions.outer,
            field: None,
            field_room: regions.outer,
            keys,
            selected: bar,
            marked: None,
            // Its rows are a buffer's, on the text's background (ADR 0299).
            fill: FloatFill::Content,
            edge,
            chips,
            inside: super::inside::of_view(regions, asked),
        }),
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content: PaneContent::Lines(&[]),
        dim: 0.0,
        lift: Lift::NONE,
    }
}

/// The layer of a list's icons: over the float's text, whose first cells they cover, as panes
/// in one layer must not overlap.
const OVER_CONTENT: Layer = Layer(Layer::FLOAT_CONTENT.0 + 1);

/// The pane of a list's `icons`, from its top line shown, over the first cells of each line
/// (ADR 0206). None without one.
fn icon_pane<'a>(
    regions: &oso_core::frame::FloatRegions,
    icons: &'a [Option<PaneImage>],
    list: &mut Vec<Pane<'a>>,
) {
    if icons.iter().all(Option::is_none) {
        return;
    }
    let inner = regions.inner;
    list.push(Pane {
        id: PaneId(BUFFER_FLOAT_PANES + 2),
        region: CellRect {
            columns: LIST_ICON_CELLS.min(inner.columns),
            ..inner
        },
        layer: OVER_CONTENT,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content: PaneContent::Icons(icons),
        dim: 0.0,
        lift: Lift::NONE,
    });
}

/// Whether a buffer in `mode` is a list whose bar marks its point's row.
fn is_list(mode: Mode) -> bool {
    matches!(mode, Mode::PageList | Mode::SpacePulls)
}

/// The text cursor of a float in `mode`: none in a list, nor in a call's questions while `boxes`, its
/// boxes and its arrow, are drawn as images. As text the arrow is a thin `›`, which needs the cursor
/// (ADR 0353).
fn cursor_style(mode: Mode, boxes: &[usize]) -> CursorStyle {
    match is_list(mode) || (mode == Mode::Questions && !boxes.is_empty()) {
        true => CursorStyle::None,
        false => CursorStyle::Box,
    }
}

/// The bar on the row of the float's point, as a completion's chosen candidate's, across the
/// panel: a list whose point marks its row draws it so, and no cursor, as the open web pages'
/// (ADR 0206). None while that row is out of view.
fn point_bar(
    window: &oso_core::window::Window,
    buffer: &oso_core::buffer::Buffer,
    screen: &Screen,
    regions: &oso_core::frame::FloatRegions,
) -> Option<CellRect> {
    let row = window.cursor_point(&buffer.drawn()).row;
    rows_bar(row..row + 1, screen, regions)
}

/// The bar on `rows` of the float's text, those of them in view, across the panel; none where none is.
fn rows_bar(
    rows: Range<usize>,
    screen: &Screen,
    regions: &oso_core::frame::FloatRegions,
) -> Option<CellRect> {
    let (top, inner) = (screen.top(), regions.inner);
    let (start, end) = (rows.start.max(top), rows.end.min(top + inner.rows));
    (start < end).then(|| CellRect {
        row: inner.row + start - top,
        rows: end - start,
        column: regions.outer.column,
        columns: regions.outer.columns,
    })
}

#[cfg(test)]
mod tests {
    use std::ops::Range;
    use std::sync::Arc;

    use oso_core::buffer::{Buffer, BufferId, Mode};
    use oso_core::editor::Editor;
    use oso_core::frame::{CellRect, FloatFamily, FloatPlace, FrameSize, Way};
    use oso_core::window::Screen;
    use oso_render::{CursorStyle, Face, FloatFill, Layer, PaneContent, PaneImage};

    use super::{cursor_style, rows_bar};
    use crate::app::draw::{Cells, with_panes};

    /// An editor whose buffer float shows three lines in `mode`.
    fn float_in(mode: Mode) -> (Editor, BufferId) {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", ""));
        editor.set_frame_size(FrameSize {
            rows: 42,
            columns: 200,
        });
        let id = editor.add_internal_buffer("*Pages*", mode);
        editor.set_internal_text(id, "one\ntwo\nthree");
        let place = FloatPlace::CompletionPlace { rows: 20 };
        editor.open_buffer_float(id, place).unwrap();
        (editor, id)
    }

    fn icon() -> Option<PaneImage> {
        Some(PaneImage {
            id: 1,
            version: 1,
            keep: false,
            width: 1,
            height: 1,
            pixels: Arc::from(vec![0, 0, 0, 255]),
        })
    }

    /// The region and the count of the icon pane, and the bar's cells, as drawn with `icons`.
    fn drawn(
        editor: &Editor,
        icons: Vec<Option<PaneImage>>,
    ) -> (Option<(CellRect, usize)>, Option<CellRect>) {
        let mut cells = Cells::default();
        cells.beneath.icons = icons;
        with_panes(editor, &[], &mut cells, |panes| {
            let icons = panes.iter().find_map(|pane| match pane.content {
                PaneContent::Icons(icons) => {
                    assert!(pane.layer > Layer::FLOAT_CONTENT, "over the text it covers");
                    Some((pane.region, icons.len()))
                }
                _ => None,
            });
            let bar = panes
                .iter()
                .find_map(|pane| {
                    pane.panel
                        .as_ref()
                        .filter(|panel| panel.fill == FloatFill::Content)
                })
                .and_then(|panel| panel.selected);
            (icons, bar)
        })
    }

    /// The list of pages draws its icons over the first two cells of its lines, and a bar on its
    /// point's row; another buffer float neither (ADR 0206).
    #[test]
    fn the_list_of_pages_has_its_icons_and_its_bar() {
        let (mut editor, _) = float_in(Mode::PageList);
        let regions = editor.buffer_float_layout().unwrap();
        let inner = regions.inner;
        let (icons, bar) = drawn(&editor, vec![icon(), None, icon()]);
        let column = CellRect {
            columns: 2,
            ..inner
        };
        assert_eq!(icons, Some((column, 3)));
        let row = |row| CellRect {
            row,
            rows: 1,
            column: regions.outer.column,
            columns: regions.outer.columns,
        };
        assert_eq!(bar, Some(row(inner.row)));
        editor.current_mut().0.selections = oso_core::selection::SelectionSet::new(4);
        assert_eq!(
            drawn(&editor, vec![None, None]),
            (None, Some(row(inner.row + 1)))
        );
        let (other, _) = float_in(Mode::Fundamental);
        assert_eq!(drawn(&other, vec![icon()]), (None, None));
    }

    /// Under the prompt that narrows it, the list has its bar and its icons a row lower, in the one
    /// panel there is, and no bar while no page matches (ADR 0253, as amended on 2026-12-28).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn a_narrowed_list_is_drawn_below_what_is_typed_in_one_panel() {
        use oso_core::minibuffer::Kind;
        let (mut editor, id) = float_in(Mode::PageList);
        let inner = editor.buffer_float_layout().unwrap().inner;
        let prompt = (editor.open_prompt("/ ", Kind::Text { history: None })).unwrap();
        editor.set_prompt_in_float(prompt);
        editor.set_buffer_float_cursor(id, 4);
        let (icons, bar) = drawn(&editor, vec![icon(), icon()]);
        assert_eq!(icons.map(|(region, _)| region.row), Some(inner.row + 1));
        assert_eq!(bar.map(|bar| bar.row), Some(inner.row + 2));
        let panels = |cells: &mut Cells| {
            with_panes(&editor, &[], cells, |panes| {
                let panels = panes.iter().filter_map(|pane| pane.panel.as_ref());
                (panels.map(|panel| panel.selected.is_some())).collect::<Vec<_>>()
            })
        };
        let mut cells = Cells::default();
        assert_eq!(panels(&mut cells), [true]);
        cells.take_list_count("0 of 36 rows", true);
        assert_eq!(panels(&mut cells), [false]);
    }

    /// A space's list of pull requests has a bar on its point's row and no icons, and no bar
    /// while it has none to choose (ADR 0243).
    #[test]
    fn the_list_of_pull_requests_has_its_bar_while_one_is_chosen() {
        let (editor, _) = float_in(Mode::SpacePulls);
        let inner = editor.buffer_float_layout().unwrap().inner;
        let (icons, bar) = drawn(&editor, vec![icon()]);
        assert_eq!(icons, None);
        assert_eq!(bar.map(|bar| bar.row), Some(inner.row));
        let mut cells = Cells::default();
        cells.take_pulls(Some(crate::app::draw::edges::PullsShown {
            all: false,
            on_one: false,
        }));
        let bar = with_panes(&editor, &[], &mut cells, |panes| {
            (panes.iter())
                .any(|pane| (pane.panel.as_ref()).is_some_and(|panel| panel.selected.is_some()))
        });
        assert!(!bar);
    }

    /// A call's questions have a list's band behind every row of the mark's spot that is in view, across
    /// the panel, and a bar at the left; the band is cut where the view ends, and none of it is out of
    /// view. Another float has neither (ADR 0353).
    #[test]
    fn a_calls_questions_have_a_band_behind_the_marks_rows_and_a_bar() {
        let (mut editor, id) = float_in(Mode::Questions);
        let text: Vec<String> = (0..30).map(|row| row.to_string()).collect();
        editor.set_internal_text(id, &text.join("\n"));
        editor
            .open_request_float(id, FloatPlace::CompletionPlace { rows: 5 })
            .unwrap();
        let regions = editor.buffer_float_layout().unwrap();
        let (rows, first) = (regions.inner.rows, regions.inner.row);
        let look = |editor: &Editor, marked: Range<usize>| {
            let mut screen = Screen::default();
            editor.buffer_float_screen(&mut screen);
            rows_bar(marked, &screen, &regions).map(|bar| {
                assert_eq!(bar.columns, regions.outer.columns);
                (bar.row - first, bar.rows)
            })
        };
        assert_eq!(look(&editor, 1..3), Some((1, 2)));
        assert_eq!(
            look(&editor, rows - 1..rows + 1),
            Some((rows - 1, 1)),
            "its last row below"
        );
        assert_eq!(look(&editor, rows..rows + 2), None);
        assert_eq!(look(&editor, 0..0), None);
        editor.scroll_buffer_float(2);
        assert_eq!(look(&editor, 1..3), Some((0, 1)), "its first row above");
        assert_eq!(look(&editor, 0..2), None);
        let panel = |editor: &Editor| {
            with_panes(editor, &[], &mut Cells::default(), |panes| {
                let mut panels = panes.iter().filter_map(|pane| pane.panel.as_ref());
                let panel = panels
                    .find(|panel| panel.fill == FloatFill::Content)
                    .unwrap();
                (panel.inside.bar, panel.inside.first)
            })
        };
        assert_eq!(panel(&editor), (Some(Face::RequestTitle), Some(first - 1)));
        assert_eq!(panel(&float_in(Mode::Fundamental).0), (None, None));
    }

    /// A call's questions have no text cursor where their arrow is drawn as an image, and keep it
    /// where marks are text, as a thin `›` is all there is then; another float keeps it (ADR 0353).
    #[test]
    fn a_calls_questions_have_a_text_cursor_only_where_marks_are_text() {
        assert_eq!(cursor_style(Mode::Questions, &[0]), CursorStyle::None);
        assert_eq!(cursor_style(Mode::Questions, &[]), CursorStyle::Box);
        assert_eq!(cursor_style(Mode::Fundamental, &[]), CursorStyle::Box);
        assert_eq!(cursor_style(Mode::PageList, &[]), CursorStyle::None);
    }

    /// The panel's pane, which its shadow is cut to, is the anchor the float was placed in: the
    /// window a call's questions are about, not a view's editing area (ADR 0310, ADR 0315).
    #[test]
    fn a_calls_questions_panel_is_cut_to_the_window_it_is_about() {
        let (mut editor, id) = float_in(Mode::Questions);
        let region = |editor: &Editor| {
            with_panes(editor, &[], &mut Cells::default(), |panes| {
                let panel = panes.iter().find(|pane| {
                    let fill = pane.panel.as_ref().map(|panel| panel.fill);
                    fill == Some(FloatFill::Content)
                });
                panel.map(|pane| pane.region)
            })
        };
        let view = editor.float_anchor(FloatFamily::View);
        assert_eq!(region(&editor), Some(view));
        editor.close_buffer_float();
        editor.split_window(Way::Across, false).unwrap();
        editor.other_window(1);
        let place = FloatPlace::CompletionPlace { rows: 20 };
        editor.open_request_float(id, place).unwrap();
        let request = editor.float_anchor(FloatFamily::Request);
        assert_ne!(request, editor.float_anchor(FloatFamily::View));
        assert_eq!(region(&editor), Some(request));
    }
}
