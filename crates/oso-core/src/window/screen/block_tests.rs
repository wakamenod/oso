//! Tests of a screen's block rows (ADR 0250): one a block, after its line's last row, as tall
//! as the block (ADR 0246), holding no text and no point, the last perhaps past the window's
//! bottom, and counted where a frame puts the cursor, a preedit's line laid out again among
//! them. Rows of text are a pixel tall here, so a block's height reads as rows' worth.
//!
//! Must not depend on: `editor` or `command`; windows are made here.

use super::*;
use crate::buffer::BufferId;
use crate::display_map::wrap_map::{RowHeights, WrapMap, WrapRule};
use crate::display_map::{Block, DisplayMap, TabWidth};
use crate::rope::Rope;
use crate::selection::SelectionSet;
use crate::window::{ViewSize, WindowId};

/// A window `rows` by `columns` on `text`, with `blocks` as (line, height), its key the line
/// times 10, wrapped if `wraps`, its cursor at `cursor`.
pub(super) fn make(
    text: &str,
    blocks: &[(usize, u32)],
    (rows, columns): (usize, usize),
    wraps: bool,
    cursor: usize,
) -> (Window, DisplaySnapshot) {
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::default());
    let blocks: Vec<Block> = blocks
        .iter()
        .map(|&(line, height)| Block {
            line,
            height,
            key: line as u64 * 10,
        })
        .collect();
    map.set_blocks(0..usize::MAX, &blocks);
    let display = map.snapshot();
    let mut window = Window::new(WindowId::new(0), BufferId(0));
    window.set_size(ViewSize::new(rows, columns));
    let wrap = match wraps {
        true => WrapMap::new(&display, columns),
        false => WrapMap::unwrapped(&display),
    };
    window.set_wrap(Some(wrap), &display, 0);
    window.selections = SelectionSet::new(cursor);
    (window, display)
}

fn screen(window: &Window, display: &DisplaySnapshot, preedit: Option<&Preedit>) -> Screen {
    let mut out = Screen::default();
    window.screen_into((display, preedit), RowHeights::default(), &mut out);
    out
}

/// Each row as a line's (line, column, continues), or a block's (line, key, height).
#[derive(Debug, PartialEq, Eq)]
enum Shape {
    Text(usize, usize, bool),
    Block(usize, u64, u32),
}

fn shape(screen: &Screen) -> Vec<Shape> {
    screen
        .rows()
        .iter()
        .map(|row| match row.block {
            Some(block) => Shape::Block(row.line, block.key, row.height),
            None => Shape::Text(row.line, row.column, row.continues),
        })
        .collect()
}

#[test]
fn an_unwrapped_lines_block_row_follows_it_with_no_text_or_number() {
    let (window, display) = make("ab\ncd\nef\n", &[(1, 2)], (6, 10), false, 0);
    let screen = screen(&window, &display, None);
    assert_eq!(
        shape(&screen),
        [
            Shape::Text(0, 0, false),
            Shape::Text(1, 0, false),
            Shape::Block(1, 10, 2),
            Shape::Text(2, 0, false),
            Shape::Text(3, 0, false),
        ]
    );
    assert_eq!(
        (screen.rows().iter().map(|row| row.top)).collect::<Vec<_>>(),
        [0, 1, 2, 4, 5]
    );
    let block = screen.rows()[2];
    assert!(!block.starts_line());
    assert_eq!(
        (block.start, block.end),
        (6, 6),
        "where the line's row ends"
    );
    assert!(screen.drawn(&block).is_empty());
    assert_eq!(screen.mark(&block), None);
    // A point on the line is on its row of text, and the next line's on its own.
    assert_eq!(screen.row_of(DisplayPoint::new(1, 2)), Some(1));
    assert_eq!(screen.row_of(DisplayPoint::new(2, 0)), Some(3));
    assert_eq!(screen.span(), 0..9);
}

#[test]
fn a_wrapped_lines_block_follows_its_last_row_and_shows_past_the_windows_end() {
    let text = "aaaa bbbb cccc\nx\n";
    let (window, display) = make(text, &[(0, 5)], (4, 11), true, 0);
    let screen = screen(&window, &display, None);
    assert_eq!(
        shape(&screen),
        [
            Shape::Text(0, 0, true),
            Shape::Text(0, 10, false),
            Shape::Block(0, 0, 5),
        ]
    );
    assert_eq!(
        screen.in_view(4).len(),
        3,
        "all of its rows, fewer than the window's"
    );
}

#[test]
fn rows_from_a_top_after_a_block_and_the_cursors_place_count_its_row() {
    let text = "l0\nl1\nl2\nl3\n";
    for wraps in [false, true] {
        let (mut window, display) = make(text, &[(0, 3), (1, 1)], (4, 10), wraps, 6);
        assert_eq!(
            window
                .cursor_place((&display, RowHeights::default()), None)
                .map(|place| place.0),
            None
        );
        // l1, the block's row below it, l2 and l3.
        window.set_top(2, &display);
        assert_eq!(window.top_row(&display), 2);
        let screen = screen(&window, &display, None);
        assert_eq!(screen.top(), 2);
        assert_eq!(
            shape(&screen),
            [
                Shape::Text(1, 0, false),
                Shape::Block(1, 10, 1),
                Shape::Text(2, 0, false),
                Shape::Text(3, 0, false),
            ],
            "wraps {wraps}"
        );
        let place = window
            .cursor_place((&display, RowHeights::default()), None)
            .map(|place| place.0);
        assert_eq!(place, Some(2), "l2's row, after the block's");
    }
}

#[test]
fn a_preedit_on_a_line_with_a_block_keeps_the_block_below_its_rows() {
    let text = "aaaa bbbbb\nnext";
    let (window, display) = make(text, &[(0, 2)], (10, 11), true, 10);
    let preedit = Preedit::new("xyz".into(), None);
    let screen = screen(&window, &display, Some(&preedit));
    assert_eq!(
        shape(&screen),
        [
            Shape::Text(0, 0, true),
            Shape::Text(0, 5, false),
            Shape::Block(0, 0, 2),
            Shape::Text(1, 0, false),
        ]
    );
    // The caret's row is the line's second, before the block.
    assert_eq!(window.caret_row(&display, &preedit), Some(1));
    assert_eq!(
        window
            .cursor_place((&display, RowHeights::default()), Some(&preedit))
            .map(|place| place.0),
        Some(1)
    );
    // With a block above the line, the caret's row counts its row.
    let (window, display) = make("top\naaaa bbbbb\n", &[(0, 3)], (10, 11), true, 14);
    assert_eq!(window.caret_row(&display, &preedit), Some(3));
    assert_eq!(
        window
            .cursor_place((&display, RowHeights::default()), Some(&preedit))
            .map(|place| place.0),
        Some(3)
    );
    let screen = self::screen(&window, &display, Some(&preedit));
    assert_eq!(screen.rows()[3].line, 1);
    assert_eq!(screen.rows()[3].column, 5);
}

/// `l0` to `l7`, each wrapping into three rows at 10 columns, with a block a pixel tall below
/// each, in a window of 4 rows of 10 px.
fn short_blocks() -> (String, Vec<(usize, u32)>) {
    let text = "aaaa bbbb cccc dddd eeee\n".repeat(8);
    (text, (0..8).map(|line| (line, 1)).collect())
}

#[test]
fn short_blocks_leave_room_for_more_rows_than_the_window_has() {
    let (text, blocks) = short_blocks();
    let (window, display) = make(&text, &blocks, (4, 10), true, 0);
    let mut shown = Screen::default();
    window.screen_into((&display, None), RowHeights::new(10), &mut shown);
    // l0's three rows 0–30, its block 30–31, l1's first row 31–41: five rows in 40 px.
    assert_eq!(shown.rows().len(), 5);
    assert_eq!(
        shown.in_view(4).len(),
        5,
        "all of them, past the window's 4 rows"
    );
}

#[test]
fn realizing_the_view_wraps_every_row_of_text_short_blocks_let_show() {
    let (text, blocks) = short_blocks();
    let (mut window, display) = make(&text, &blocks, (4, 10), true, 0);
    let heights = RowHeights::new(10);
    let mut expected = Screen::default();
    window.screen_into((&display, None), heights, &mut expected);
    // Not yet wrapped, then the view wrapped as commands do, each with a budget, till nothing
    // in its reach is left: tests' budgets are small.
    window.set_wrap(
        Some(WrapMap::provisional(&display, 10, WrapRule::Words)),
        &display,
        0,
    );
    loop {
        window.wrap.as_mut().expect("a wrap").refill();
        if !window.realize_view(&display) {
            break;
        }
    }
    let mut shown = Screen::default();
    window.screen_into((&display, None), heights, &mut shown);
    assert_eq!(shape(&shown), shape(&expected));
}

#[test]
fn the_bytes_in_view_cover_the_rows_short_blocks_let_show() {
    let (text, blocks) = short_blocks();
    let (window, display) = make(&text, &blocks, (4, 10), true, 0);
    let mut shown = Screen::default();
    window.screen_into((&display, None), RowHeights::new(10), &mut shown);
    let last = shown.rows().last().copied().expect("rows");
    let bytes = window.shown_bytes(&display);
    assert_eq!(bytes.start, 0);
    assert!(
        bytes.end >= last.end,
        "{bytes:?} holds the last row's {}",
        last.end
    );
}
