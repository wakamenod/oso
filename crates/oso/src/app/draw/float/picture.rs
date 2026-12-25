//! The picture viewer's float (ADR 0325): the cells its picture takes, and at each side of them a
//! button, `‹` or `›`, that turns to the picture before or after, left out where there is none.
//!
//! Must not depend on: key presses or commands, or how a picture is decoded.
//!
//! - The buttons have columns of their own, so that they never cover a picture. A press anywhere in
//!   those columns is the button's, as the button itself is small.

use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_render::{Bands, Face, Layer, Lift, Pane, PaneContent, PaneId, PaneRows, Rules, Span};

use super::buffer::SIDES;
use crate::app::draw::edges::EdgeKeys;

/// The columns of the float's text each side takes, beside its column of padding.
const SIDE: usize = 2;

/// The columns a button is wide: a side's and its padding.
const BUTTON: usize = SIDE + 1;

/// The cells of the float's text, `inner`, that its picture takes.
pub(in crate::app) fn picture_cells(inner: CellRect) -> CellRect {
    let side = SIDE.min(inner.columns.saturating_sub(1) / 2);
    CellRect {
        column: inner.column + side,
        columns: inner.columns - 2 * side,
        ..inner
    }
}

/// Which way a press on the cell at `row` and `column` turns the viewer whose text is `inner`: -1
/// on its left side, 1 on its right, if it is on either.
pub(in crate::app) fn picture_side(inner: CellRect, (row, column): (usize, usize)) -> Option<i64> {
    let picture = picture_cells(inner);
    if !(inner.row..inner.row + inner.rows).contains(&row) {
        return None;
    }
    let end = picture.column + picture.columns;
    if column < picture.column {
        Some(-1)
    } else {
        (column >= end).then_some(1)
    }
}

/// Each button's words.
const BUTTONS: [&[&[Span<'static>]]; 2] = [
    &[&[Span {
        text: " ‹ ",
        face: Face::Key,
    }]],
    &[&[Span {
        text: " › ",
        face: Face::Key,
    }]],
];

/// Adds the viewer's buttons to `list`, at the middle of its sides, each if `keys` says there is
/// a picture on that side: none while its float is hidden or `menu_shown`.
pub(in crate::app::draw) fn side_panes<'a>(
    editor: &Editor,
    keys: &EdgeKeys,
    menu_shown: bool,
    list: &mut Vec<Pane<'a>>,
) {
    let (Some(says), Some(regions)) = (keys.picture(editor), editor.buffer_float_layout()) else {
        return;
    };
    let inner = regions.inner;
    let picture = picture_cells(inner);
    if menu_shown || picture.column != inner.column + SIDE || inner.column == 0 {
        return;
    }
    let columns = [inner.column - 1, picture.column + picture.columns];
    for (n, column) in columns
        .into_iter()
        .enumerate()
        .filter(|(n, _)| says.beside[*n])
    {
        list.push(Pane {
            id: PaneId(SIDES + u32::from(n == 1)),
            region: CellRect {
                row: inner.row + inner.rows / 2,
                rows: 1,
                column,
                columns: BUTTON,
            },
            layer: Layer::FLOAT_CONTENT,
            origin: None,
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::Lines(BUTTONS[n]),
            dim: 0.0,
            lift: Lift::NONE,
        });
    }
}

#[cfg(test)]
mod tests {
    use oso_core::frame::CellRect;

    use super::{picture_cells, picture_side};

    const INNER: CellRect = CellRect {
        row: 4,
        rows: 10,
        column: 20,
        columns: 60,
    };

    #[test]
    fn the_buttons_have_columns_beside_the_picture() {
        let picture = picture_cells(INNER);
        assert_eq!((picture.column, picture.columns), (22, 56));
        assert_eq!((picture.row, picture.rows), (4, 10));
        let tiny = CellRect {
            columns: 2,
            ..INNER
        };
        assert_eq!(picture_cells(tiny), tiny, "some of it is always left");
    }

    #[test]
    fn a_press_on_a_side_turns_that_way_and_one_on_the_picture_does_not() {
        let side = |row, column| picture_side(INNER, (row, column));
        // The padding's column and the side's two.
        assert_eq!([19, 20, 21].map(|column| side(4, column)), [Some(-1); 3]);
        assert_eq!([78, 79, 80].map(|column| side(13, column)), [Some(1); 3]);
        assert_eq!([side(4, 22), side(13, 77)], [None; 2]);
        // The rows of padding have the title and the keys.
        assert_eq!([side(3, 20), side(14, 79)], [None; 2]);
    }
}
