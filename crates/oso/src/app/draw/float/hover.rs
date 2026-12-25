//! A server's description at point (ADR 0138, Hover, step 10): a float's panel right below the
//! cursor's row, or above it, and the description's buffer in it, highlighted and wrapped as
//! the editor lays it out, with no cursor, and its first row, the server's name, faded.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::display_map::DisplayPoint;
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::window::Screen;
use oso_render::{
    Bands, CursorStyle, Face, FloatFill, Layer, Lift, Pane, PaneContent, PaneId, PaneRows, Panel,
    Rules, TextMarks, TextView,
};

/// The base of the description's panes, a range of its own past the menus' and the
/// completion popup's.
const HOVER_PANES: u32 = 1 << 23;

/// The cells of the server's name, and the fills behind the text.
type Marks<'a> = (&'a [CellRect], &'a [(Face, &'a [CellRect])]);

/// Adds the description's panes to `list`, if one shows: its panel over the tiled panes, and
/// its text as `screen` holds it, bold and italic as a conversation's, with `named`, the cells of
/// the server's name, faded, and `fills` behind it.
pub(in crate::app::draw) fn hover_panes<'a>(
    editor: &'a Editor,
    (screen, (named, fills)): (&'a Screen, Marks<'a>),
    list: &mut Vec<Pane<'a>>,
) {
    let (Some(regions), Some(shown)) = (editor.hover_layout(), editor.hover()) else {
        return;
    };
    let Some(buffer) = editor.buffer(shown.buffer()) else {
        return;
    };
    // At the cursor's row's pixel edge, off the grid where the row is (ADR 0246).
    let shifted = PaneRows::Shifted(regions.shift);
    list.push(Pane {
        id: PaneId(HOVER_PANES),
        region: editor.frame().tiled(),
        layer: Layer::FLOAT,
        origin: None,
        background: None,
        panel: Some(Panel {
            cells: regions.outer,
            field: None,
            field_room: regions.outer,
            keys: &[],
            selected: None,
            marked: None,
            fill: FloatFill::Surface,
            edge: Face::FloatEdge,
            chips: &[],
            inside: oso_render::Inside::NONE,
        }),
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: shifted,
        content: PaneContent::Lines(&[]),
        dim: 0.0,
        lift: Lift::NONE,
    });
    let view = TextView {
        display: buffer.display(),
        buffer: shown.buffer(),
        revision: buffer.revision(),
        screen,
        cursor: DisplayPoint::new(0, 0),
        cursor_style: CursorStyle::None,
        others: &[],
        preedit: None,
        fills,
        labels: &[],
        whitespace: false,
        flash: None,
        highlights: buffer.highlights(),
        styled: true,
        bold: false,
        marks: TextMarks {
            faded: named,
            ..TextMarks::NONE
        },
        sprites: Default::default(),
        pictures: &[],
        secret: buffer.is_secret(),
        looks: &[],
    };
    list.push(Pane {
        id: PaneId(HOVER_PANES + 1),
        region: regions.inner,
        layer: Layer::FLOAT_CONTENT,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: shifted,
        content: PaneContent::Text(view),
        dim: 0.0,
        lift: Lift::NONE,
    });
}
