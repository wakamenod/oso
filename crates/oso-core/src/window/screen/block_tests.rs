//! Tests of a screen's block rows (ADR 0250): after their line's last row, holding no text and
//! no point, cut at the window's last row, and counted where a frame puts the cursor, a
//! preedit's line laid out again among them.
//!
//! Must not depend on: `editor` or `command`; windows are made here.

use super::*;
use crate::buffer::BufferId;
use crate::display_map::wrap_map::{RowHeights, WrapMap};
use crate::display_map::{Block, DisplayMap, TabWidth};
use crate::rope::Rope;
use crate::selection::SelectionSet;
use crate::window::{ViewSize, WindowId};

/// A window `rows` by `columns` on `text`, with `blocks` as (line, rows), its key the line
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
        .map(|&(line, rows)| Block {
            line,
            rows,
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

/// Each row as a line's (line, column, continues), or a block's (line, key, row, rows).
#[derive(Debug, PartialEq, Eq)]
enum Shape {
    Text(usize, usize, bool),
    Block(usize, u64, u32, u32),
}

fn shape(screen: &Screen) -> Vec<Shape> {
    screen
        .rows()
        .iter()
        .map(|row| match row.block {
            Some(block) => Shape::Block(row.line, block.key, block.row, block.rows),
            None => Shape::Text(row.line, row.column, row.continues),
        })
        .collect()
}

#[test]
fn an_unwrapped_lines_block_rows_follow_it_with_no_text_or_number() {
    let (window, display) = make("ab\ncd\nef\n", &[(1, 2)], (6, 10), false, 0);
    let screen = screen(&window, &display, None);
    assert_eq!(
        shape(&screen),
        [
            Shape::Text(0, 0, false),
            Shape::Text(1, 0, false),
            Shape::Block(1, 10, 0, 2),
            Shape::Block(1, 10, 1, 2),
            Shape::Text(2, 0, false),
            Shape::Text(3, 0, false),
        ]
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
    assert_eq!(screen.row_of(DisplayPoint::new(2, 0)), Some(4));
    assert_eq!(screen.span(), 0..9);
}

#[test]
fn a_wrapped_lines_block_follows_its_last_row_and_is_cut_at_the_windows_end() {
    let text = "aaaa bbbb cccc\nx\n";
    let (window, display) = make(text, &[(0, 5)], (4, 11), true, 0);
    let screen = screen(&window, &display, None);
    assert_eq!(
        shape(&screen),
        [
            Shape::Text(0, 0, true),
            Shape::Text(0, 10, false),
            Shape::Block(0, 0, 0, 5),
            Shape::Block(0, 0, 1, 5),
        ]
    );
}

#[test]
fn rows_from_a_top_after_a_block_and_the_cursors_place_count_its_rows() {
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
        window.set_top(4, &display);
        assert_eq!(window.top_row(&display), 4);
        let screen = screen(&window, &display, None);
        assert_eq!(screen.top(), 4);
        assert_eq!(
            shape(&screen),
            [
                Shape::Text(1, 0, false),
                Shape::Block(1, 10, 0, 1),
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
            Shape::Block(0, 0, 0, 2),
            Shape::Block(0, 0, 1, 2),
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
    // With a block above the line, the caret's row counts its rows.
    let (window, display) = make("top\naaaa bbbbb\n", &[(0, 3)], (10, 11), true, 14);
    assert_eq!(window.caret_row(&display, &preedit), Some(5));
    assert_eq!(
        window
            .cursor_place((&display, RowHeights::default()), Some(&preedit))
            .map(|place| place.0),
        Some(5)
    );
    let screen = self::screen(&window, &display, Some(&preedit));
    assert_eq!(screen.rows()[5].line, 1);
    assert_eq!(screen.rows()[5].column, 5);
}
