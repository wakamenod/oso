//! A table's field that a window shows whole (ADR 0384, step 5): its lines, each as wide as its column, over
//! its line's row and the rows it adds under that.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! - It is the buffer's text, with the window's cursor, region and hits in it. The table's row is cut under it.
//! - In the rows it adds, the lines between the columns go on.

use oso_core::display_map::DisplayPoint;
use oso_core::editor::{Editor, FieldBox, MatchCells};
use oso_core::frame::CellRect;
use oso_core::window::{Screen, ScreenRow, WindowId};
use oso_render::{
    Bands, CursorStyle, Face, Lift, Pane, PaneContent, PaneRows, Rules, Span, TextMarks, TextView,
};

use super::Drawn;
use super::composer::layers_of;
use super::ids::{Part, pane_id};

/// The line between two columns.
const BAR: char = '│';

/// What it draws in one window.
#[derive(Default)]
pub(super) struct Field {
    place: Option<FieldBox>,
    screen: Screen,
    region: Vec<CellRect>,
    matches: MatchCells,
    /// Left and right of it, the cells of the rows it adds that are in view, and what each row shows there.
    beside: [(Option<CellRect>, String); 2],
    /// Whether it is on the band of the cursor's line.
    band: bool,
}

/// The lists of cells it fills behind its text.
pub(super) const FILLS: usize = 3;

impl Field {
    /// Fills in what the window `id` draws, whose text is laid out as `screen` with the band of the cursor's
    /// line at `band`.
    pub(super) fn fill(
        &mut self,
        editor: &Editor,
        (id, screen): (WindowId, &Screen),
        band: &[CellRect],
    ) {
        for (cells, _) in &mut self.beside {
            *cells = None;
        }
        // While something else is previewed in the window its cells are made anew.
        self.place = editor.field_box(id, &mut self.screen);
        let Some(place) = &self.place else {
            return;
        };
        let over = (place, &self.screen);
        editor.field_region_cells(id, over, &mut self.region);
        editor.field_match_cells(id, over, &mut self.matches);
        self.band = !band.is_empty();
        let Some(text) = editor.regions(id).map(|regions| regions.text) else {
            return;
        };
        let of_field = |row: &ScreenRow| row.block.is_some_and(|it| it.of_field);
        let rows = screen.in_view(text.rows);
        let Some(first) = rows.iter().position(of_field) else {
            return;
        };
        let count = rows[first..].iter().take_while(|row| of_field(row)).count();
        let Some(buffer) = (editor.window_by_id(id)).and_then(|it| editor.buffer(it.buffer()))
        else {
            return;
        };
        let (display, left) = (buffer.drawn(), screen.left());
        let from = DisplayPoint::new(rows[first].line, left);
        let end = place.area.column + place.area.columns;
        let sides = [
            text.column..place.area.column,
            end..text.column + text.columns,
        ];
        for ((cells, bars), side) in self.beside.iter_mut().zip(sides) {
            *cells = Some(CellRect {
                row: text.row + first,
                column: side.start,
                rows: count,
                columns: side.len(),
            });
            bars.clear();
        }
        let mut drawn = [text.column, end];
        for cluster in display.clusters(from) {
            let at = text.column + cluster.column.saturating_sub(left);
            if at >= text.column + text.columns {
                break;
            }
            let side = usize::from(at >= end);
            let there = at >= drawn[side] && (side == 1 || at < place.area.column);
            let bars = &mut self.beside[side].1;
            let parts =
                !cluster.kind.adds_cells() && display.separator_at(cluster.offset).is_some();
            if there && parts {
                bars.extend(std::iter::repeat_n(' ', at - drawn[side]));
                bars.push(BAR);
                drawn[side] = at + 1;
            }
        }
    }

    /// Whether it has the window's cursor.
    pub(super) fn is_open(&self) -> bool {
        self.place.is_some()
    }

    /// What is behind its text, from the back.
    pub(super) fn fills(&self) -> [(Face, &[CellRect]); FILLS] {
        let open = |cells| if self.is_open() { cells } else { &[][..] };
        [
            (Face::SearchCurrent, open(&self.matches.current)),
            (Face::SearchMatch, open(&self.matches.others)),
            (Face::Region, open(&self.region)),
        ]
    }

    /// What each row it adds shows at its left, and then at its right.
    pub(super) fn bars(&self) -> impl Iterator<Item = [Span<'_>; 2]> {
        self.beside.iter().flat_map(|(cells, bars)| {
            (0..rows_of(cells)).map(move |_| {
                [(&bars[..], Face::SyntaxMarkup), ("", Face::Text)]
                    .map(|(text, face)| Span { text, face })
            })
        })
    }
}

fn rows_of(cells: &Option<CellRect>) -> usize {
    cells.map_or(0, |cells| cells.rows)
}

/// Pushes the open field of every window that has one onto `list`, with the rows it adds, which are the last
/// of the gutters' rows, in the windows' order.
pub(super) fn panes<'a>(editor: &'a Editor, drawn: &Drawn<'a>, list: &mut Vec<Pane<'a>>) {
    let rows = |cells: &super::WindowCells| -> usize {
        cells
            .field
            .beside
            .iter()
            .map(|(cells, _)| rows_of(cells))
            .sum()
    };
    let all: usize = drawn.cells.iter().map(rows).sum();
    let mut at = drawn.gutters.len().saturating_sub(all);
    let windows = editor.frame().windows().iter().zip(drawn.cells);
    for (index, ((id, _), cells)) in windows.enumerate() {
        let field = &cells.field;
        let pane = |part, region, background, content| Pane {
            id: pane_id(*id, part),
            region,
            layer: layers_of(editor, *id)[1],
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
        for ((cells, _), part) in field.beside.iter().zip([Part::FieldLeft, Part::FieldRight]) {
            let bars = drawn
                .gutters
                .get(at..at + rows_of(cells))
                .unwrap_or_default();
            at += rows_of(cells);
            if let Some(cells) = cells.filter(|cells| cells.columns > 0) {
                list.push(pane(part, cells, None, PaneContent::Lines(bars)));
            }
        }
        let (Some(place), Some((window, buffer))) = (
            &field.place,
            (editor.window_by_id(*id)).and_then(|it| Some((it, editor.buffer(it.buffer())?))),
        ) else {
            continue;
        };
        let cursor = window.selections.primary().cursor;
        let content = PaneContent::Text(TextView {
            display: place.text.clone(),
            buffer: window.buffer(),
            revision: buffer.revision(),
            screen: &field.screen,
            cursor: place.text.offset_to_display_point(cursor),
            cursor_style: match *id == editor.window().id() {
                true => CursorStyle::Box,
                false => CursorStyle::Hollow,
            },
            others: &[],
            preedit: (editor.preedit()).filter(|_| field.screen.preedit().is_some()),
            fills: (drawn.behind.get(index)).map_or(&[][..], |behind| &behind.field[..]),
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
        // Over the table's row, whose text has it cut.
        let ground = if field.band {
            Face::CurrentLine
        } else {
            Face::Text
        };
        list.push(pane(Part::Field, place.area, Some(ground), content));
    }
}
