//! A float that shows a buffer (ADR 0193): a completion float's panel, framed, filled with the
//! text's background and padded by a column at each side, and the buffer's rows in it, with
//! their highlights and the window's cursor, as the selected window's. The floating terminal
//! (ADR 0202) has the same panel, and its terminal's grid in it, as a tiled window draws one.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! It shares the floats' layers with a prompt's, which hides it, as do isearch and a menu.

use oso_core::buffer::Mode;
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::window::Screen;
use oso_render::{
    Bands, CursorStyle, Layer, Pane, PaneContent, PaneId, Panel, Rules, TextMarks, TextView,
};

use crate::app::draw::tiled::{Grids, grid};

/// The base of its panes, a range of its own past the description's at point.
const BUFFER_FLOAT_PANES: u32 = 1 << 25;

/// Adds the buffer float's panes to `list`, if it shows and `menu_shown` is false: its panel
/// over the tiled panes, and its window's rows as `screen` holds them, or a terminal's grid
/// from `grids`.
pub(in crate::app::draw) fn buffer_float_panes<'a>(
    editor: &'a Editor,
    (screen, grids, menu_shown): (&'a Screen, &Grids<'a>, bool),
    list: &mut Vec<Pane<'a>>,
) {
    // A menu hides it, as a prompt does (ADR 0193).
    if menu_shown {
        return;
    }
    let Some(regions) = editor.buffer_float_layout() else {
        return;
    };
    // While it shows, its window is the selected one.
    let (window, buffer) = editor.current();
    let listed = buffer.mode() == Mode::PageList;
    let bar = listed
        .then(|| point_bar(window, buffer, screen, &regions))
        .flatten();
    list.push(Pane {
        id: PaneId(BUFFER_FLOAT_PANES),
        region: editor.frame().tiled(),
        layer: Layer::FLOAT,
        background: None,
        panel: Some(Panel {
            cells: regions.outer,
            field: None,
            field_room: regions.outer,
            keys: &[],
            selected: bar,
            marked: None,
            // A completion's float's looks: the text's background, framed, square corners.
            border: true,
        }),
        bands: Bands::NONE,
        rules: Rules::NONE,
        content: PaneContent::Lines(&[]),
    });
    if buffer.is_terminal() {
        list.push(Pane {
            id: PaneId(BUFFER_FLOAT_PANES + 1),
            region: regions.inner,
            layer: Layer::FLOAT_CONTENT,
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            content: grid(editor, (window, true), grids),
        });
        return;
    }
    let display = buffer.display();
    let cursor = window.cursor_point(&display);
    let view = TextView {
        display,
        buffer: window.buffer(),
        revision: buffer.revision(),
        screen,
        cursor,
        cursor_style: if listed {
            CursorStyle::None
        } else {
            CursorStyle::Box
        },
        others: &[],
        preedit: None,
        fills: &[],
        labels: &[],
        whitespace: false,
        flash: None,
        highlights: buffer.highlights(),
        styled: false,
        marks: TextMarks::NONE,
    };
    list.push(Pane {
        id: PaneId(BUFFER_FLOAT_PANES + 1),
        region: regions.inner,
        layer: Layer::FLOAT_CONTENT,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        content: PaneContent::Text(view),
    });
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
    let row = (window.cursor_point(&buffer.display()).row).checked_sub(screen.top())?;
    (row < regions.inner.rows).then(|| CellRect {
        row: regions.inner.row + row,
        rows: 1,
        column: regions.outer.column,
        columns: regions.outer.columns,
    })
}
