//! Where the mouse goes (ADR 0120, step 4b-2; ADR 0183): presses by what holds input, the
//! window, the program's reports and Shift; and how a drag ends.
//!
//! Must not depend on: a window or a terminal; the routing is pure.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::frame::{Bound, Cards, CellRect, FloatPlace, FrameSize, Percent, PixelGrid, Way};
use oso_platform::window::MouseButton;
use oso_platform::window::Position;

use crate::app::cards::text_grid;

use super::place::{text_place, whole};
use super::{Drag, Pointing, PressGoes, route_press};

#[test]
fn the_press_routing_table() {
    use PressGoes::{Dropped, Nothing, Point, Report, SelectWindow, Selection};
    // (holding, selected, terminal, in_text, reports, shift, left) → where it goes.
    let table = [
        ((true, true, true, true, true, false, true), Dropped),
        ((true, false, true, true, false, false, true), Dropped),
        ((true, true, false, true, false, false, true), Dropped),
        ((false, false, true, true, true, false, true), SelectWindow),
        ((false, false, true, true, false, true, true), SelectWindow),
        // A left press on a text buffer's text moves point there, selected or not (ADR 0183).
        ((false, false, false, true, false, false, true), Point),
        ((false, true, false, true, false, false, true), Point),
        // Not with Shift, which is left for later, nor off its text, nor another button.
        ((false, true, false, true, false, true, true), Nothing),
        ((false, false, false, true, false, true, true), SelectWindow),
        (
            (false, false, false, false, false, false, true),
            SelectWindow,
        ),
        ((false, true, false, false, false, false, true), Nothing),
        (
            (false, false, false, true, false, false, false),
            SelectWindow,
        ),
        ((false, true, false, true, false, false, false), Nothing),
        ((false, true, true, false, true, false, true), Nothing),
        ((false, true, true, true, true, false, true), Report),
        ((false, true, true, true, true, false, false), Report),
        ((false, true, true, true, true, true, true), Selection),
        ((false, true, true, true, false, false, true), Selection),
        ((false, true, true, true, false, true, true), Selection),
        ((false, true, true, true, false, false, false), Nothing),
        ((false, true, true, true, true, true, false), Nothing),
    ];
    for ((holding, selected, terminal, in_text, reports, shift, left), goes) in table {
        assert_eq!(
            route_press(holding, selected, terminal, in_text, reports, shift, left),
            goes,
            "holding {holding}, selected {selected}, terminal {terminal}, in text {in_text}, \
             reports {reports}, shift {shift}, left {left}"
        );
    }
}

#[test]
fn a_place_rounds_down_and_never_below_zero() {
    assert_eq!(whole(3.9), 3);
    assert_eq!(whole(-0.5), 0);
    assert_eq!(whole(f64::NAN), 0);
    assert_eq!(whole(f64::INFINITY), 0);
}

#[test]
fn a_drag_ended_early_leaves_its_release_nothing_to_copy() {
    let editor = Editor::default();
    let (window, buffer) = (editor.tiled().0.id(), editor.tiled().0.buffer());
    let mut pointing = Pointing::default();
    // A press begins a selection; the window loses the focus before the release.
    pointing.begin(MouseButton::Left, Drag::Select { window, buffer });
    assert_eq!(
        pointing.take_drag(),
        Some((MouseButton::Left, Drag::Select { window, buffer }))
    );
    assert_eq!(
        pointing.released(MouseButton::Left),
        None,
        "nothing to copy"
    );
    // The next press selects only the window; its release copies nothing either.
    pointing.begin(MouseButton::Left, Drag::Nothing);
    assert_eq!(
        pointing.released(MouseButton::Right),
        None,
        "another button"
    );
    assert_eq!(pointing.released(MouseButton::Left), Some(Drag::Nothing));
}

#[test]
fn a_press_on_a_text_area_is_its_pixel_down_and_its_cells_column_across() {
    // Cells 10 x 20 from the 8-pixel margins; a text area from row 2, column 3.
    let grid = PixelGrid::new(10.0, 20.0);
    let text = CellRect {
        row: 2,
        column: 3,
        rows: 4,
        columns: 20,
    };
    let at = |x, y| text_place(grid, text, Position { x, y });
    assert_eq!(at(38.0, 48.0), Some((0, 0)), "its first pixel");
    assert_eq!(at(47.9, 67.9), Some((19, 9)), "its first cell's last pixel");
    assert_eq!(at(65.0, 105.5), Some((57, 27)));
    assert_eq!(at(38.0, 500.0), Some((452, 0)), "below it, past its rows");
    assert_eq!(at(38.0, 47.9), None, "above it");
    assert_eq!(at(37.9, 48.0), None, "left of it");
    assert_eq!(at(2.0, 2.0), None, "in the margin");
}

/// An editor under cards whose selected window is past another along `way`, with a call's
/// questions' float of six rows open about it, as a session's (ADR 0298, ADR 0310).
fn questions_past_a_window(way: Way) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("*claude: s*", "one\ntwo\n"));
    editor.set_frame_size(FrameSize {
        rows: 60,
        columns: 160,
    });
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    editor.set_cards(Some(Cards {
        gap: 12,
        padding: 8,
        sides: 8,
    }));
    editor.set_surface(1600, 1200);
    editor.split_window(way, false).unwrap();
    editor.other_window(1);
    let id = editor.add_internal_buffer("*questions: s*", Mode::Questions);
    editor.set_internal_text(id, "0\n1\n2\n3\n4\n5");
    let bound = |max| Bound {
        max,
        share: Percent::new(100),
        least: 1,
    };
    let place = FloatPlace::Centred {
        columns: bound(40),
        rows: bound(6),
    };
    editor.open_request_float(id, place).unwrap();
    editor
}

#[test]
fn a_press_on_a_calls_questions_float_goes_to_the_row_drawn_under_it() {
    for way in [Way::Down, Way::Across] {
        let mut editor = questions_past_a_window(way);
        let host = PixelGrid::new(10.0, 20.0);
        let text = editor.buffer_float_layout().unwrap().inner;
        let window = editor.window().id();
        // The grid a frame draws it on.
        let drawn = host.with_origin(editor.float_origin(editor.buffer_float_family()));
        for row in 0..6_usize {
            let cell = CellRect {
                row: text.row + row,
                column: text.column,
                rows: 1,
                columns: 1,
            };
            let pixels = drawn.rect(cell);
            for (x, y) in [(0.0, 0.0), (9.0, 19.0)] {
                let at = Position {
                    x: f64::from(pixels.x + x),
                    y: f64::from(pixels.y + y),
                };
                let grid = text_grid(&editor, host, (window, text));
                let place = text_place(grid, text, at);
                let expected = (row * 20 + whole(f64::from(y)), whole(f64::from(x)));
                let read = place.map(|(y, x)| (y as usize, x as usize));
                assert_eq!(read, Some(expected), "{way:?}, row {row}");
                let (y, x) = place.unwrap();
                assert!(editor.click_point(window, y, x));
                let point = editor.window().selections.primary().cursor;
                let line = editor.current().1.text().offset_to_point(point).row;
                assert_eq!(line, row, "{way:?}: the row under the press");
            }
        }
    }
}
