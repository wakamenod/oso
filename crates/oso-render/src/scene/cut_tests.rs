//! Tests of the marks of a cut row (ADR 0104, as amended): `›` in the last cell of a row its line
//! goes on past, over its character, and `‹` in the first cell of a row whose text is all to the
//! left of a window moved sideways, both in the wrap mark's face.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use oso_core::buffer::Buffer;
use oso_core::display_map::DisplayPoint;
use oso_core::window::{Screen, ViewSize, ViewTop};

use super::cut::{BACK, ON};
use crate::pane::{Face, PaneContent};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, quad_cells, rect, text_view, theme};

/// What a window of 10 columns, moved `left` columns sideways, draws of `text`, its cursor at
/// `cursor`: each quad's row and column and whether it is in the wrap mark's colour, and what
/// was shaped.
fn drawn(text: &str, left: usize, cursor: DisplayPoint) -> (Vec<(i32, i32, bool)>, Vec<String>) {
    let buffer = Buffer::from_text("t", text);
    let display = buffer.display();
    let mut screen = Screen::default();
    let top = ViewTop { row: 0, left };
    screen.show_lines(&display, top, ViewSize::new(4, 10), 20);
    let view = crate::pane::TextView {
        screen: Box::leak(Box::new(screen)),
        cursor,
        ..text_view(&buffer)
    };
    let mut scene = Scene::new(LIMITS, theme());
    let panes = [pane(0, rect(0, 0, 4, 10), 0, PaneContent::Text(view))];
    let system = build(&mut scene, &panes, &mut FakeAtlas::default());
    let quads = u32::try_from(scene.quads().len()).unwrap();
    let mark = theme().foreground(Face::WrapMark);
    let cells = quad_cells(&scene, 0..quads).into_iter();
    let drawn = (cells.zip(scene.quads()))
        .map(|((row, column), quad)| (row, column, quad.color() == mark))
        .collect();
    (drawn, system.shaped)
}

/// A cursor nowhere in view, so no box is drawn.
const AWAY: DisplayPoint = DisplayPoint::new(1000, 0);

/// The text cells `columns` of `row`, in the text's colour.
fn text(row: i32, columns: std::ops::Range<i32>) -> Vec<(i32, i32, bool)> {
    columns.map(|column| (row, column, false)).collect()
}

#[test]
fn a_cut_row_ends_in_a_mark_over_its_last_cell_and_a_whole_one_in_none() {
    let (drawn, shaped) = drawn("abcdefghijkl\nshort\nexactly10!\n", 0, AWAY);
    let mut expected = text(0, 0..9);
    expected.push((0, 9, true));
    expected.extend(text(1, 0..5));
    expected.extend(text(2, 0..10));
    assert_eq!(drawn, expected);
    assert!(shaped.contains(&ON.to_string()), "{shaped:?}");
}

#[test]
fn the_cursor_box_on_the_last_cell_shows_its_character_and_no_mark() {
    let (drawn, _) = drawn("abcdefghijkl\n", 0, DisplayPoint::new(0, 9));
    assert!(!drawn.iter().any(|&(.., mark)| mark), "{drawn:?}");
    assert!(drawn.contains(&(0, 9, false)), "{drawn:?}");
}

#[test]
fn a_wide_character_half_under_the_mark_is_hidden_with_it() {
    // `世` takes columns 8 and 9 of the first row, and 9 and 10 of the second, across the edge.
    let (drawn, _) = drawn("abcdefgh\u{4e16}x\nabcdefghi\u{4e16}\n", 0, AWAY);
    let mut expected = text(0, 0..8);
    expected.push((0, 9, true));
    expected.extend(text(1, 0..9));
    expected.push((1, 9, true));
    assert_eq!(drawn, expected);
}

#[test]
fn a_row_moved_past_all_its_text_shows_the_back_mark_and_an_empty_one_shows_none() {
    // Moved 5 columns: `abc` is all to the left, the empty line has nothing, the long line shows
    // `fghijklmn` and goes on past the edge, and `abcdefg` shows `fg`.
    let text_ = "abc\n\nabcdefghijklmnop\nabcdefg\n";
    let (drawn, shaped) = drawn(text_, 5, AWAY);
    let mut expected = vec![(0, 0, true)];
    expected.extend(text(2, 0..9));
    expected.push((2, 9, true));
    expected.extend(text(3, 0..2));
    assert_eq!(drawn, expected);
    assert!(shaped.contains(&BACK.to_string()), "{shaped:?}");
}

#[test]
fn a_line_far_to_the_left_of_the_shaped_columns_still_shows_the_back_mark() {
    // Moved past a step of shaped columns, so the short line has nothing shaped at all.
    let (drawn, _) = drawn("abc\n", 70, AWAY);
    assert_eq!(drawn, [(0, 0, true)]);
}
