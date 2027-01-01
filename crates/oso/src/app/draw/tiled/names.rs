//! The row with the names of a table's columns, which stays over a window's text once its view is past it
//! (ADR 0384, step 4).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! - It is that row of the buffer, lined up, coloured and scrolled sideways as the text under it, with its
//!   number in the gutter and no cursor.
//! - Its band is behind it in the text too, so that nothing changes as it begins to stay.

use oso_core::display_map::DisplayPoint;
use oso_core::editor::{Editor, Gutter};
use oso_core::frame::CellRect;
use oso_core::window::{Screen, WindowId};
use oso_render::{
    Bands, CursorStyle, Face, Lift, Pane, PaneContent, PaneRows, Rules, TextMarks, TextView,
};

use super::Drawn;
use super::composer::layers_of;
use super::ids::{Part, pane_id};
use super::numbers;

/// The face of its band: a header's ground.
pub(super) const BAND: Face = Face::SessionHeader;

/// What it draws in one window.
#[derive(Default)]
pub(super) struct Names {
    screen: Screen,
    pub(super) gutter: Gutter,
    /// Its line, while it stays over the text.
    line: Option<usize>,
    /// Its band, while it is in the text.
    pub(super) band: Vec<CellRect>,
}

impl Names {
    /// Fills in what the window `id` draws, whose text is laid out as `screen`.
    pub(super) fn fill(&mut self, editor: &Editor, (id, screen): (WindowId, &Screen)) {
        self.band.clear();
        self.band.extend(editor.names_cells(id, screen));
        self.line = editor.names_screen(id, &mut self.screen);
        if self.line.is_some() {
            editor.gutter_into(id, &self.screen, &mut self.gutter);
        } else {
            self.gutter = Gutter::default();
        }
    }
}

/// Pushes the row of every window that has one onto `list`: its text and its number, which are after all of
/// the texts' in the gutters' rows, in the windows' order.
pub(super) fn panes<'a>(editor: &'a Editor, drawn: &Drawn<'a>, list: &mut Vec<Pane<'a>>) {
    let texts = drawn.cells.iter().map(|cells| cells.gutter.rows().count());
    let gutters = drawn.gutters.get(texts.sum::<usize>()..);
    let mut gutters = gutters.unwrap_or_default().iter();
    for ((id, regions), cells) in editor.frame().windows().iter().zip(drawn.cells) {
        let number = match cells.names.gutter.rows().count() {
            0 => None,
            _ => gutters.next(),
        };
        let (Some(line), Some((window, buffer))) = (
            cells.names.line,
            (editor.window_by_id(*id)).and_then(|it| Some((it, editor.buffer(it.buffer())?))),
        ) else {
            continue;
        };
        let pane = |part, region, background, content| Pane {
            id: pane_id(*id, part),
            region,
            layer: layers_of(editor, *id)[0],
            origin: None,
            background,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content,
            dim: 0.0,
            lift: Lift::NONE,
        };
        let row = regions.names;
        let (gutter, text) = (regions.gutter.columns, regions.text.columns);
        let content = PaneContent::Text(TextView {
            display: buffer.drawn(),
            buffer: window.buffer(),
            revision: buffer.revision(),
            screen: &cells.names.screen,
            cursor: DisplayPoint::new(line, 0),
            cursor_style: CursorStyle::None,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: cells.pane.faces(buffer),
            styled: super::super::transcript::styled(buffer),
            bold: false,
            marks: TextMarks::default(),
            sprites: Default::default(),
            pictures: &[],
            secret: buffer.is_secret(),
            looks: &[],
        });
        let at = CellRect {
            column: row.column + gutter,
            columns: text,
            ..row
        };
        list.push(pane(Part::Names, at, Some(BAND), content));
        if let Some(number) = number.filter(|_| gutter > 0) {
            let at = CellRect {
                columns: gutter,
                ..row
            };
            let (_, at) = numbers::split_gutter(at, !cells.signs.is_empty());
            let lines = PaneContent::Lines(std::slice::from_ref(number));
            // No band there, as at the current line's.
            list.push(pane(Part::NamesNumber, at, None, lines));
        }
    }
}
