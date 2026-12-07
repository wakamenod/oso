//! Tests of scrolling by pixels (ADR 0246, PR 3): where each command puts a view's top over
//! rows of mixed heights, `vscroll` in a unit taller than the window, and that the cursor stays
//! in view. Blocks' rows are weighed apart from rows of text, as only tests do until blocks have
//! heights of their own; with rows of one height and no tall unit, the rules are the row rules.
//!
//! Must not depend on: `editor` or `command`.

use super::{PxRows, TopPx};
use crate::display_map::wrap_map::{RowHeights, WrapMap};
use crate::display_map::{Block, DisplayMap, DisplaySnapshot, TabWidth};
use crate::motion::Edge;
use crate::rope::Rope;
use crate::window::{self, Recenter, Rows, ViewSize, ViewTop};
use proptest::prelude::*;

/// `lines` lines, `l0` on, with `blocks` as (line, rows), and the rows of a window that does
/// not wrap.
fn rows_of(lines: usize, blocks: &[(usize, u32)]) -> (DisplaySnapshot, WrapMap) {
    let text: String = (0..lines).map(|line| format!("l{line}\n")).collect();
    let mut map = DisplayMap::new(&Rope::from(text.as_str()), TabWidth::default());
    let blocks: Vec<Block> = (blocks.iter())
        .map(|&(line, rows)| Block { line, rows, key: 0 })
        .collect();
    map.set_blocks(0..usize::MAX, &blocks);
    let display = map.snapshot();
    let wrap = WrapMap::unwrapped(&display);
    (display, wrap)
}

fn top(row: usize, vscroll: u32) -> TopPx {
    TopPx { row, vscroll }
}

/// Ten lines and the empty one after them; six rows of a block below `l1`. Rows of text are
/// 10 px, a block's 7, a window 3 rows, 30 px: `l1`'s unit, 52 px, is taller.
///
/// y: 0 `l0` 0–10, 1 `l1` 10–20, 2–7 the block 20–62, 8 `l2` 62–72, 9 `l3` 72–82, … 16 the
/// empty line 132–142.
fn sample() -> (DisplaySnapshot, WrapMap) {
    rows_of(10, &[(1, 6)])
}

fn px<'a>(display: &'a DisplaySnapshot, wrap: &'a WrapMap) -> PxRows<'a> {
    let rows = Rows::new(display, Some((wrap, display.revision())));
    PxRows::new(rows, RowHeights::new(10).with_block_row(7), 3)
}

#[test]
fn a_pixel_resolves_to_a_units_top_or_into_a_tall_unit() {
    let (display, wrap) = sample();
    let px = px(&display, &wrap);
    assert_eq!(px.resolve(0, true), top(0, 0));
    assert_eq!(px.resolve(5, true), top(1, 0), "down: the next unit");
    assert_eq!(px.resolve(5, false), top(0, 0), "up: its own");
    assert_eq!(
        px.resolve(15, false),
        top(1, 5),
        "a tall unit: exactly there"
    );
    assert_eq!(px.resolve(30, true), top(1, 20), "in its block too");
    assert_eq!(px.resolve(62, true), top(8, 0));
    assert_eq!(px.resolve(65, true), top(9, 0));
    assert_eq!(
        px.resolve(10_000, true),
        top(16, 0),
        "past the end: the last"
    );
}

#[test]
fn a_vscroll_shows_only_in_a_tall_unit_and_less_than_it() {
    let (display, wrap) = sample();
    let px = px(&display, &wrap);
    assert_eq!(px.valid(top(1, 100)), top(1, 51));
    assert_eq!(px.valid(top(0, 5)), top(0, 0), "l0 fits");
    assert_eq!(px.px(top(1, 20)), 30);
    // From 30 px: the block's second row, 3 px of it above; through 59 px, the block's sixth.
    assert_eq!(px.shown(top(1, 20)), (3, 3, 5));
    assert_eq!(px.shown(top(0, 0)), (0, 0, 4));
}

#[test]
fn screens_page_through_a_tall_unit_by_the_window_less_two_rows() {
    let (display, wrap) = sample();
    let px = px(&display, &wrap);
    // A page is 30 px less two rows of 10.
    assert_eq!(px.screen(top(0, 0), true), Ok(top(1, 0)));
    assert_eq!(px.screen(top(1, 0), true), Ok(top(1, 10)));
    assert_eq!(px.screen(top(1, 40), true), Ok(top(1, 50)));
    assert_eq!(px.screen(top(1, 50), true), Ok(top(9, 0)), "past it, whole");
    assert_eq!(px.screen(top(9, 0), false), Ok(top(8, 0)));
    assert_eq!(px.screen(top(8, 0), false), Ok(top(1, 42)), "back into it");
    assert_eq!(px.screen(top(1, 5), false), Ok(top(0, 0)));
    assert_eq!(px.screen(top(0, 0), false), Err(Edge::Start));
    assert_eq!(px.screen(top(16, 0), true), Err(Edge::End));
    assert_eq!(px.screen(top(15, 0), true), Ok(top(16, 0)), "to the last");
}

#[test]
fn lines_count_rows_as_the_screen_does_each_its_own_height() {
    let (display, wrap) = sample();
    let px = px(&display, &wrap);
    assert_eq!(px.lines(top(1, 0), 3), Ok(top(1, 24)), "l1, two block rows");
    assert_eq!(px.lines(top(1, 24), -1), Ok(top(1, 17)));
    // From inside a row, its own top is the first line up.
    assert_eq!(px.lines(top(1, 26), -1), Ok(top(1, 24)));
    assert_eq!(px.lines(top(0, 0), 1), Ok(top(1, 0)));
    assert_eq!(px.lines(top(1, 0), 0), Ok(top(1, 0)));
    assert_eq!(px.lines(top(0, 0), -1), Err(Edge::Start));
    assert_eq!(px.lines(top(15, 0), 2), Err(Edge::End));
}

#[test]
fn a_block_below_the_last_line_is_the_end_for_screens_and_lines() {
    // Ten lines and the empty one after them, with two rows of a block below that one: 10 px
    // rows of text, 7 px of a block's, a window of 2 rows, 20 px, so that `l10`'s unit, 24 px,
    // is tall. y: 9 `l9` 90–100, 10 the empty line 100–110, 11–12 the block 110–124.
    let (display, wrap) = rows_of(10, &[(10, 2)]);
    let rows = Rows::new(&display, Some((&wrap, display.revision())));
    let px = PxRows::new(rows, RowHeights::new(10).with_block_row(7), 2);
    assert_eq!(
        px.screen(top(9, 0), true),
        Ok(top(10, 0)),
        "a page of 10 px"
    );
    // Into the tall unit as far as a page goes, then no further: the top never rests past it.
    assert_eq!(px.screen(top(10, 0), true), Ok(top(10, 10)));
    assert_eq!(
        px.lines(top(10, 0), 1),
        Ok(top(10, 10)),
        "its block's first row"
    );
    // A unit that fits: a window of 3 rows, 30 px. Its block's rows are no top's.
    let px = PxRows::new(rows, RowHeights::new(10).with_block_row(7), 3);
    assert_eq!(px.screen(top(10, 0), true), Err(Edge::End));
    assert_eq!(px.lines(top(10, 0), 1), Err(Edge::End));
    assert_eq!(px.lines(top(10, 0), 2), Err(Edge::End));
    assert_eq!(
        px.lines(top(10, 0), 0),
        Ok(top(10, 0)),
        "no lines: it stays"
    );
    assert_eq!(px.lines(top(9, 0), 2), Ok(top(10, 0)), "to the last line");
}

#[test]
fn the_wheel_moves_by_base_rows_and_stops_with_the_end_at_the_bottom() {
    let (display, wrap) = sample();
    let px = px(&display, &wrap);
    assert_eq!(px.wheel(top(1, 0), 2), top(1, 20));
    assert_eq!(px.wheel(top(1, 20), -1), top(1, 10));
    assert_eq!(px.wheel(top(1, 5), -1), top(0, 0));
    // 142 px less the window's 30: l8's top.
    assert_eq!(px.wheel(top(9, 0), 1000), top(14, 0));
    assert_eq!(
        px.wheel(top(16, 0), 3),
        top(16, 0),
        "a view past that stays"
    );
    assert_eq!(px.pull_back(top(16, 0), 1), top(15, 0));
    assert_eq!(
        px.pull_back(top(16, 0), 9),
        top(14, 0),
        "no further than the end"
    );
}

#[test]
fn recentering_puts_the_row_where_asked_into_a_tall_unit_too() {
    let (display, wrap) = sample();
    let px = px(&display, &wrap);
    // l2 at 62 px.
    assert_eq!(px.recenter(8, Recenter::Middle), top(1, 42));
    assert_eq!(px.recenter(8, Recenter::Line(0)), top(8, 0));
    assert_eq!(px.recenter(8, Recenter::Line(-1)), top(1, 32));
    assert_eq!(
        px.recenter(8, Recenter::Line(-9)),
        top(8, 0),
        "no lower than the top"
    );
    assert_eq!(px.recenter(0, Recenter::Middle), top(0, 0));
}

#[test]
fn following_moves_by_the_fewest_pixels_and_keeps_a_rows_vscroll() {
    let (display, wrap) = sample();
    let px = px(&display, &wrap);
    assert_eq!(
        px.follow(top(0, 0), 8),
        Some(top(1, 32)),
        "l2 at the bottom"
    );
    assert_eq!(px.follow(top(1, 32), 1), None, "l1, scrolled into");
    assert_eq!(px.follow(top(1, 32), 0), Some(top(0, 0)));
    assert_eq!(px.follow(top(1, 0), 1), None);
    assert_eq!(px.follow(top(8, 0), 10), None);
}

#[test]
fn a_cursor_the_view_leaves_goes_to_the_nearest_row_of_text_in_view() {
    let (display, wrap) = sample();
    let px = px(&display, &wrap);
    // 30–60 px: only l1's block's rows.
    assert_eq!(px.in_view(top(1, 20), 0), Some(1));
    assert_eq!(px.in_view(top(1, 20), 8), Some(1));
    assert_eq!(px.in_view(top(1, 20), 1), None);
    // 55–85 px: l2 and l3 whole, l4 in part.
    assert_eq!(px.in_view(top(1, 45), 10), Some(9));
    assert_eq!(px.in_view(top(1, 45), 9), None);
    assert_eq!(px.in_view(top(1, 45), 0), Some(1));
}

/// A view and a cursor row, and whether the cursor shows: its row whole, or the top's row in a
/// tall unit scrolled into.
fn cursor_shows(px: &PxRows<'_>, at: TopPx, row: usize) -> bool {
    let start = px.px(at);
    let whole = px.top(row) >= start && px.top(row + 1) <= start + px.window();
    whole || (row == at.row && at.vscroll > 0)
}

/// The row rules' top after `step` from `was`, as `Window::set_top` puts it: never in a block's
/// rows, past one going down and to its line going up.
fn by_rows(rows: &Rows<'_>, was: usize, next: usize) -> TopPx {
    let next = next.min(rows.count() - 1);
    TopPx::at(rows.text_row(next, next > was))
}

/// [`by_rows`] of a step down by `lines` rows that the row rules allow: the end where the top
/// would go to no row of text below `was`, as in a block below the last line.
fn down_by_rows(
    rows: &Rows<'_>,
    was: usize,
    (next, lines): (Result<usize, Edge>, usize),
) -> Result<TopPx, Edge> {
    match next.map(|next| by_rows(rows, was, next)) {
        Ok(top) if lines > 0 && top.row == was => Err(Edge::End),
        other => other,
    }
}

proptest! {
    /// With rows of one height and no unit taller than the window, screens, lines, the wheel and
    /// following are the row rules.
    #[test]
    fn prop_rows_of_one_height_scroll_as_rows(
        lines in 1usize..30,
        blocks in prop::collection::vec((0usize..30, 1u32..4), 0..5),
        size in 5usize..9,
        start in 0usize..40,
        cursor in 0usize..40,
        by in -12isize..12,
    ) {
        let (display, wrap) = rows_of(lines, &blocks);
        let rows = Rows::new(&display, Some((&wrap, display.revision())));
        let px = PxRows::new(rows, RowHeights::new(3), size);
        let count = rows.count();
        let was = rows.text_row(start.min(count - 1), false);
        let cursor = rows.text_row(cursor.min(count - 1), false);
        let at = TopPx::at(was);
        let view = ViewSize::new(size, 80);
        let lines_by = by.unsigned_abs();
        let expected = match by >= 0 {
            true => down_by_rows(&rows, was, (window::scroll_up(was, count, lines_by), lines_by)),
            false => window::scroll_down(was, lines_by).map(|next| by_rows(&rows, was, next)),
        };
        prop_assert_eq!(px.lines(at, by), expected);
        let screen = window::screen_lines(view);
        let expected = down_by_rows(&rows, was, (window::scroll_up(was, count, screen), screen));
        prop_assert_eq!(px.screen(at, true), expected);
        let expected = window::scroll_down(was, screen);
        prop_assert_eq!(px.screen(at, false), expected.map(|next| by_rows(&rows, was, next)));
        let next = window::wheel(was, view, count, by);
        prop_assert_eq!(px.wheel(at, by), by_rows(&rows, was, next));
        let shown = ViewTop { row: was, left: 0 };
        let point = crate::display_map::DisplayPoint::new(cursor, 0);
        let next = window::follow(shown, view, point, 1).row;
        let expected = (next != was).then(|| by_rows(&rows, was, next));
        prop_assert_eq!(px.follow(at, cursor), expected);
    }

    /// Over rows of any heights, every command leaves a top `vscroll` only in a tall unit, and
    /// the cursor, moved into view as a command moves it, in view; screens move the top the way
    /// they go.
    #[test]
    fn prop_scrolling_keeps_the_cursor_in_view(
        lines in 1usize..25,
        blocks in prop::collection::vec((0usize..25, 1u32..12), 0..5),
        (base, block) in (1u32..12, 1u32..16),
        size in 1usize..8,
        steps in prop::collection::vec((0u8..6, -9isize..9, 0usize..40), 1..12),
    ) {
        let (display, wrap) = rows_of(lines, &blocks);
        let rows = Rows::new(&display, Some((&wrap, display.revision())));
        let px = PxRows::new(rows, RowHeights::new(base).with_block_row(block), size);
        let count = rows.count();
        let (mut at, mut cursor) = (TopPx::default(), 0);
        for (kind, by, row) in steps {
            let was = px.px(at);
            let next = match kind {
                0 => px.screen(at, by >= 0).ok(),
                1 => px.lines(at, by).ok(),
                2 => Some(px.wheel(at, by)),
                3 => Some(px.recenter(cursor, match by {
                    0 => Recenter::Middle,
                    by => Recenter::Line(by),
                })),
                _ => {
                    cursor = rows.text_row(row.min(count - 1), false);
                    Some(px.follow(at, cursor).unwrap_or(at))
                }
            };
            let Some(next) = next else { continue };
            if kind == 0 {
                prop_assert!(match by >= 0 {
                    true => px.px(next) > was,
                    false => px.px(next) < was,
                }, "a screen goes its way");
            }
            at = next;
            prop_assert_eq!(px.valid(at), at, "a vscroll only where it shows");
            prop_assert_eq!(rows.text_row(at.row, false), at.row, "a row of text");
            if let Some(row) = px.in_view(at, cursor) {
                cursor = row;
            }
            prop_assert!(cursor_shows(&px, at, cursor), "the cursor shows");
        }
    }
}
