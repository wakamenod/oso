//! Where the mouse goes (ADR 0120, step 4b-2; ADR 0183): presses by what holds input, the
//! window, the program's reports and Shift; and how a drag ends.
//!
//! Must not depend on: a window or a terminal; the routing is pure.

use oso_core::editor::Editor;
use oso_platform::window::MouseButton;

use oso_core::frame::{CellRect, PixelGrid};
use oso_platform::window::Position;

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
