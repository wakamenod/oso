//! `windmove-*` under cards (ADR 0298): the window that way by where the cards are on the
//! screen, whatever rows and columns the gaps and headers cost each run of them.
//!
//! Must not depend on: the host's window.

use super::NoWindow;
use super::tests::{editor, ids, lines, selected};
use crate::buffer::Buffer;
use crate::editor::Editor;
use crate::frame::{Cards, PixelGrid, Side, Way, WindowLine};
use crate::selection::SelectionSet;
use crate::window::{DockSlot, WindowId};

const LINE: usize = "line 000\n".len();
const CELL: [usize; 2] = [10, 20];
const CARDS: Cards = Cards {
    gap: 12,
    padding: 8,
    sides: 8,
};

/// An editor whose windows are cards on 2000 by 1600 pixels.
fn carded() -> Editor {
    let mut editor = editor(&lines(100), (79, 199));
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    editor.set_surface(2000, 1600);
    editor.set_cards(Some(CARDS));
    editor.set_window_line(WindowLine::Header);
    editor
}

/// Four pages stacked in the browser area, the selection left where it was.
fn four_pages(editor: &mut Editor) -> Vec<WindowId> {
    for name in ["one", "two", "three", "four"] {
        let page = editor.add_buffer(Buffer::page(name));
        editor.place_page(page).expect("a page");
    }
    editor.area_windows()
}

/// The pixels `window`'s card takes from the top, or from the left.
fn pixels(editor: &Editor, window: WindowId, way: Way) -> (usize, usize) {
    let regions = editor.regions(window).unwrap();
    let (origin, cells) = (regions.origin(), regions.outer());
    let (start, first, count, cell) = match way {
        Way::Across => (origin[0], cells.column, cells.columns, CELL[0]),
        Way::Down => (origin[1], cells.row, cells.rows, CELL[1]),
    };
    let (before, after) = match way {
        Way::Across => (CARDS.sides, CARDS.sides),
        Way::Down => (
            CARDS.padding + editor.frame().header_room(regions),
            CARDS.padding,
        ),
    };
    let start = start as usize + first * cell;
    (
        start - before as usize,
        start + count * cell + after as usize,
    )
}

/// Puts the cursor on `row` of the selected window's text, and returns the middle of its cell in
/// pixels from the top.
fn on_row(editor: &mut Editor, row: usize) -> usize {
    editor.current_mut().0.selections = SelectionSet::new(LINE * row);
    editor.follow_cursor();
    let regions = editor.regions(selected(editor)).unwrap();
    regions.origin()[1] as usize + (regions.text.row + row) * CELL[1] + CELL[1] / 2
}

/// How far the pixel `at` is from `window`'s card.
fn distance(editor: &Editor, window: WindowId, way: Way, at: usize) -> usize {
    let (start, end) = pixels(editor, window, way);
    start.saturating_sub(at) + (at + 1).saturating_sub(end)
}

/// From every row of the selected window, `side` goes to the one of `beside` nearest on the
/// screen, though the row's number is another's in places.
fn goes_to_the_nearest(editor: &mut Editor, side: Side, beside: &[WindowId]) {
    let rows = editor.regions(selected(editor)).unwrap().text.rows;
    let (mut others, mut met) = (0, Vec::new());
    for row in 0..rows {
        let y = on_row(editor, row);
        let near = *(beside.iter())
            .min_by_key(|id| distance(editor, **id, Way::Down, y))
            .unwrap();
        assert_eq!(editor.window_toward(side), Ok(near), "row {row}");
        let cell = editor.regions(selected(editor)).unwrap().text.row + row;
        let cells = editor.regions(near).unwrap().outer();
        others += usize::from(!(cells.row..cells.row + cells.rows).contains(&cell));
        met.push(near);
    }
    met.dedup();
    assert_eq!(met, beside, "each in turn, down to the last row");
    assert!(others > 1, "rows whose number is not one of its");
}

#[test]
fn right_reaches_the_page_beside_the_cursor_from_every_row() {
    for line in [WindowLine::Header, WindowLine::Modeline] {
        let mut editor = carded();
        editor.set_window_line(line);
        let pages = four_pages(&mut editor);
        goes_to_the_nearest(&mut editor, Side::Right, &pages);
        assert_eq!(editor.windmove(Side::Right), Ok(()));
        assert_eq!(selected(&editor), pages[3], "from the last row");
    }
}

#[test]
fn left_from_each_page_goes_back() {
    let mut editor = carded();
    let tree = selected(&editor);
    for page in four_pages(&mut editor) {
        editor.select_window(page);
        assert_eq!(editor.windmove(Side::Left), Ok(()));
        assert_eq!(selected(&editor), tree);
    }
}

#[test]
fn the_trees_own_splits_go_by_the_screen_too() {
    for side in [Side::Right, Side::Left] {
        let mut editor = carded();
        let first = selected(&editor);
        let second = editor.split_window(Way::Across, false).unwrap();
        let (one, stacked) = match side {
            Side::Right => (first, second),
            _ => (second, first),
        };
        editor.select_window(stacked);
        for _ in 0..3 {
            editor.split_window(Way::Down, false).unwrap();
        }
        editor.balance_windows();
        editor.select_window(one);
        let stack: Vec<_> = ids(&editor).into_iter().filter(|id| *id != one).collect();
        goes_to_the_nearest(&mut editor, side, &stack);
        // The cursor is on the last row still.
        assert_eq!(editor.windmove_swap_states(side), Ok(()));
        assert_eq!(selected(&editor), one);
    }
}

#[test]
fn right_from_a_docked_composer_reaches_the_last_page() {
    let mut editor = carded();
    let host = editor.window().buffer();
    let carrier = selected(&editor);
    let input = editor.add_buffer(Buffer::from_text("*compose: s*", ""));
    editor.set_dock(host, DockSlot::Composer, Some(input));
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    let pages = four_pages(&mut editor);
    editor.select_window(composer);
    assert_eq!(editor.window_toward(Side::Right), Ok(pages[3]));
    assert_eq!(editor.window_toward(Side::Up), Ok(carrier));
    assert_eq!(editor.window_toward(Side::Down), Err(NoWindow(Side::Down)));
    assert_eq!(editor.window_toward(Side::Left), Err(NoWindow(Side::Left)));
    editor.select_window(carrier);
    assert_eq!(editor.window_toward(Side::Down), Ok(composer));
}

/// One window over four side by side: the gaps cost the four columns, so a column's number is at
/// another place on the screen in each.
#[test]
fn down_and_up_across_unequal_columns_go_by_the_screen() {
    let mut editor = carded();
    let wide = selected(&editor);
    let below = editor.split_window(Way::Down, false).unwrap();
    editor.select_window(below);
    for _ in 0..3 {
        editor.split_window(Way::Across, false).unwrap();
    }
    editor.balance_windows();
    let four: Vec<_> = ids(&editor).into_iter().filter(|id| *id != wide).collect();
    for &id in &four {
        editor.select_window(id);
        assert_eq!(editor.window_toward(Side::Up), Ok(wide));
    }
    editor.select_window(wide);
    let long = editor.add_buffer(Buffer::from_text("long", &"x".repeat(400)));
    editor.show_in(wide, long);
    let text = editor.regions(wide).unwrap().text;
    let mut met = Vec::new();
    for column in 0..text.columns {
        editor.current_mut().0.selections = SelectionSet::new(column);
        let left = editor.regions(wide).unwrap().origin()[0] as usize;
        let x = left + (text.column + column) * CELL[0] + CELL[0] / 2;
        let near = *(four.iter())
            .min_by_key(|id| distance(&editor, **id, Way::Across, x))
            .unwrap();
        assert_eq!(
            editor.window_toward(Side::Down),
            Ok(near),
            "column {column}"
        );
        met.push(near);
    }
    met.dedup();
    assert_eq!(met, four);
}

/// Windows under a wide one end some columns before it, as each pays for its own card; the area
/// touches the last of them all the same, and no window is at the right of the area's.
#[test]
fn the_area_is_reached_from_a_row_of_windows_under_a_wide_one() {
    let mut editor = carded();
    let wide = selected(&editor);
    let pages = four_pages(&mut editor);
    let below = editor.split_window(Way::Down, false).unwrap();
    editor.select_window(below);
    editor.split_window(Way::Across, false).unwrap();
    editor.split_window(Way::Across, false).unwrap();
    editor.balance_windows();
    let row = ids(&editor)[1..].to_vec();
    editor.select_window(row[2]);
    let to = editor.window_toward(Side::Right).unwrap();
    assert!(pages[1..].contains(&to), "a page beside it");
    editor.select_window(row[0]);
    assert_eq!(editor.window_toward(Side::Right), Ok(row[1]), "not past it");
    editor.select_window(pages[0]);
    assert_eq!(editor.window_toward(Side::Left), Ok(wide));
    editor.select_window(pages[3]);
    assert_eq!(editor.window_toward(Side::Left), Ok(row[2]));
    assert_eq!(
        editor.window_toward(Side::Right),
        Err(NoWindow(Side::Right))
    );
}

#[test]
fn the_side_window_and_the_tree_reach_each_other_from_the_last_row() {
    let mut editor = carded();
    let tree = selected(&editor);
    let lower = editor.split_window(Way::Down, false).unwrap();
    let list = editor.add_buffer(Buffer::from_text("*Spaces*", &lines(100)));
    let side = editor.show_side_window(list, 30);
    for id in [tree, lower] {
        editor.select_window(id);
        assert_eq!(editor.window_toward(Side::Left), Ok(side));
    }
    editor.select_window(side);
    goes_to_the_nearest(&mut editor, Side::Right, &[tree, lower]);
}

/// A question's list goes into the window under the selected one's left edge on the screen, where
/// the selected one is too short to split.
#[test]
fn a_list_goes_in_the_window_below_by_the_screen() {
    let mut editor = carded();
    let first = selected(&editor);
    let left = editor.split_window(Way::Down, false).unwrap();
    editor.select_window(left);
    let right = editor.split_window(Way::Across, false).unwrap();
    editor.select_window(first);
    for _ in 0..3 {
        editor.split_window(Way::Across, false).unwrap();
    }
    editor.balance_windows();
    editor.resize_window(Way::Down, -34).unwrap();
    let third = ids(&editor)[2];
    editor.select_window(third);
    let regions = editor.regions(third).unwrap();
    let under = editor.regions(right).unwrap().outer();
    assert!(regions.outer().rows < 6, "too short to split");
    assert!(regions.text.column < under.column, "by the numbers, left");
    let edge = pixels(&editor, third, Way::Across).0 + CARDS.sides as usize;
    assert_eq!(distance(&editor, right, Way::Across, edge), 0);
    let list = editor.add_internal_buffer("*listed*", crate::buffer::Mode::Fundamental);
    editor.pop_up_below(list, 3).unwrap();
    assert_eq!(editor.window_by_id(right).unwrap().buffer(), list);
    assert_ne!(editor.window_by_id(left).unwrap().buffer(), list);
}
