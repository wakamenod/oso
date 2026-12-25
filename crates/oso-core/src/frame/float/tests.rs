//! Tests of where a float at point goes (ADR 0138, steps 9 and 10): below the anchor's row, or
//! above it when more room is there, never over it, moved left to fit, and cut to the room.
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type.

use super::*;
use crate::frame::FrameLayout;

const AREA: CellRect = CellRect {
    row: 0,
    column: 4,
    rows: 20,
    columns: 40,
};

#[test]
fn it_goes_below_the_anchor_with_its_text_at_the_anchor_s_column() {
    let float = at_point(AREA, (3, 10), (5, 12)).unwrap();
    assert_eq!(
        float.outer,
        CellRect {
            row: 4,
            column: 9,
            rows: 5,
            columns: 14
        }
    );
    assert_eq!((float.inner.column, float.inner.columns), (10, 12));
    assert_eq!(float.candidates.rows, 0);
}

#[test]
fn it_goes_above_when_more_rows_fit_there_and_never_over_the_anchor_s_row() {
    let float = at_point(AREA, (17, 10), (10, 12)).unwrap();
    assert_eq!((float.outer.row, float.outer.rows), (7, 10));
    let tight = at_point(AREA, (15, 10), (10, 12)).unwrap();
    assert_eq!(
        (tight.outer.row, tight.outer.rows),
        (5, 10),
        "above, as only 4 fit below"
    );
    let cut = at_point(CellRect { rows: 6, ..AREA }, (2, 10), (10, 12)).unwrap();
    assert_eq!(
        (cut.outer.row, cut.outer.rows),
        (3, 3),
        "cut to the room below"
    );
}

#[test]
fn it_moves_left_to_fit_and_is_cut_to_the_area_s_width() {
    let float = at_point(AREA, (0, 40), (5, 12)).unwrap();
    assert_eq!(
        float.outer.column + float.outer.columns,
        AREA.column + AREA.columns
    );
    let wide = at_point(AREA, (0, 6), (5, 100)).unwrap();
    assert_eq!((wide.outer.column, wide.outer.columns), (4, 40));
}

#[test]
fn nothing_goes_outside_the_area_or_where_nothing_fits() {
    assert!(at_point(AREA, (25, 10), (5, 12)).is_none());
    assert!(at_point(AREA, (3, 2), (5, 12)).is_none());
    let one_row = CellRect { rows: 1, ..AREA };
    assert!(at_point(one_row, (0, 10), (5, 12)).is_none());
}

/// The tiled area of a frame of `rows` by `columns` with one window: all but the modeline and
/// the echo area.
fn one_window(rows: usize, columns: usize) -> FrameLayout {
    crate::frame::single(crate::frame::FrameSize { rows, columns }, 0)
}

fn rect(row: usize, column: usize, rows: usize, columns: usize) -> CellRect {
    CellRect {
        row,
        column,
        rows,
        columns,
    }
}

/// jejeje's results' place (ADR 0193): at most 100 columns and 75%, 30 rows and 60%.
const RESULTS: FloatPlace = FloatPlace::Centred {
    columns: Bound {
        max: 100,
        share: Percent::new(75),
        least: 0,
    },
    rows: Bound {
        max: 30,
        share: Percent::new(60),
        least: 0,
    },
};

#[test]
fn a_share_is_at_most_a_hundred_percent() {
    assert_eq!(Percent::new(75).get(), 75);
    assert_eq!(Percent::new(250).get(), 100);
}

#[test]
fn a_centred_buffer_float_takes_its_share_up_to_its_cap_with_a_column_of_padding() {
    // 40 text rows by 200: 75% is 150 columns, capped at 100; 60% is 24 rows, with a row of
    // padding above for the title and below for the keys (ADR 0315).
    let regions = buffer_float_regions(one_window(42, 200).tiled(), RESULTS);
    assert_eq!(regions.inner, rect(8, 50, 24, 100));
    assert_eq!(regions.outer, rect(7, 49, 26, 102));
    assert!(!regions.gap && regions.padded_below());
    assert_eq!((regions.candidates.rows, regions.preview.rows), (0, 0));
    // 60 text rows: 36 is past the cap of 30. 80 columns: 75% is 60.
    let regions = buffer_float_regions(one_window(62, 80).tiled(), RESULTS);
    assert_eq!(regions.inner, rect(15, 10, 30, 60));
    assert_eq!(regions.outer, rect(14, 9, 32, 62));
}

#[test]
fn a_buffer_float_at_the_completion_place_takes_its_centre_and_width_with_the_owner_s_rows() {
    let place = FloatPlace::CompletionPlace { rows: 28 };
    let layout = one_window(42, 100);
    let regions = buffer_float_regions(layout.tiled(), place);
    let list = list_regions(layout.tiled(), 18);
    // As wide as a list's float, with its padding, and as tall as asked, centred.
    assert_eq!(
        (regions.outer.column, regions.outer.columns),
        (list.outer.column, list.outer.columns)
    );
    assert_eq!(regions.inner, rect(6, 19, 28, 62));
    assert_eq!(regions.outer, rect(5, 18, 30, 64));
}

#[test]
fn a_small_frame_gives_up_a_buffer_float_s_rows_and_keeps_it_off_the_edges() {
    let place = FloatPlace::CompletionPlace { rows: 28 };
    // 10 text rows: a row stays free above and below, and the padding goes first.
    let regions = buffer_float_regions(one_window(12, 100).tiled(), place);
    assert_eq!((regions.outer.row, regions.outer.rows), (1, 8));
    assert_eq!(regions.inner.rows, 8);
    // 2 columns stay free at each side, however much a share asks.
    let wide = FloatPlace::Centred {
        columns: Bound {
            max: 500,
            share: Percent::new(100),
            least: 0,
        },
        rows: Bound {
            max: 500,
            share: Percent::new(100),
            least: 0,
        },
    };
    let regions = buffer_float_regions(one_window(42, 100).tiled(), wide);
    assert_eq!(regions.outer, rect(1, 2, 38, 96));
    assert_eq!(regions.inner, rect(1, 3, 38, 94));
    // With 2 text rows or fewer, no row stays free, and it is never taller than the area.
    let regions = buffer_float_regions(one_window(4, 100).tiled(), place);
    assert_eq!((regions.outer.row, regions.outer.rows), (0, 2));
    let regions = buffer_float_regions(one_window(3, 100).tiled(), RESULTS);
    assert_eq!((regions.outer.row, regions.outer.rows), (0, 1));
    // A share of nothing still shows a row and a column.
    let none = FloatPlace::Centred {
        columns: Bound {
            max: 100,
            share: Percent::new(0),
            least: 0,
        },
        rows: Bound {
            max: 30,
            share: Percent::new(0),
            least: 0,
        },
    };
    let regions = buffer_float_regions(one_window(42, 100).tiled(), none);
    assert_eq!((regions.inner.rows, regions.inner.columns), (1, 1));
}

/// The floating terminal's size (ADR 0202): 62% of each, and at least 100 columns.
fn terminal_bounds() -> (Bound, Bound) {
    let share = Percent::new(62);
    (
        Bound {
            max: usize::MAX,
            share,
            least: 100,
        },
        Bound {
            max: usize::MAX,
            share,
            least: 0,
        },
    )
}

#[test]
fn the_least_columns_win_over_the_share_but_never_over_the_room() {
    let (columns, rows) = terminal_bounds();
    let place = FloatPlace::Centred { columns, rows };
    // 62% of 200 is 124 columns, more than the least.
    let regions = buffer_float_regions(one_window(52, 200).tiled(), place);
    assert_eq!((regions.inner.columns, regions.inner.rows), (124, 31));
    // 62% of 140 is 86, fewer than 100: the least wins, with its padding.
    let regions = buffer_float_regions(one_window(52, 140).tiled(), place);
    assert_eq!(regions.inner.columns, 100);
    assert_eq!(regions.outer.columns, 102);
    // 90 columns leave room for 86 with the edges: the room caps the least.
    let regions = buffer_float_regions(one_window(52, 90).tiled(), place);
    assert_eq!(regions.outer, rect(regions.outer.row, 2, 33, 86));
}

#[test]
fn a_float_at_the_top_or_the_bottom_keeps_a_row_from_its_edge_and_is_centred_across() {
    let (columns, rows) = terminal_bounds();
    // 50 text rows: 31 of them, 62%.
    let frame = one_window(52, 200);
    let centred = buffer_float_regions(frame.tiled(), FloatPlace::Centred { columns, rows });
    let top = buffer_float_regions(frame.tiled(), FloatPlace::Top { columns, rows });
    let bottom = buffer_float_regions(frame.tiled(), FloatPlace::Bottom { columns, rows });
    assert_eq!(top.outer, rect(1, 37, 33, 126));
    assert_eq!(centred.outer, rect(8, 37, 33, 126));
    assert_eq!(bottom.outer, rect(16, 37, 33, 126));
    assert_eq!(top.inner.rows, 31);
    assert_eq!(bottom.outer.row + bottom.outer.rows, 49, "a row free below");
    // The same size at each place, and the same padding.
    for regions in [top, bottom] {
        assert_eq!(regions.inner.columns, centred.inner.columns);
        assert_eq!(regions.inner.column, regions.outer.column + 1);
    }
}

#[test]
fn a_float_at_an_edge_of_a_small_frame_takes_what_rows_there_are() {
    let tall = Bound {
        max: 500,
        share: Percent::new(100),
        least: 0,
    };
    let top = FloatPlace::Top {
        columns: tall,
        rows: tall,
    };
    let bottom = FloatPlace::Bottom {
        columns: tall,
        rows: tall,
    };
    // 10 text rows: 8 of them, a row free at each edge, wherever it is.
    for place in [top, bottom] {
        let regions = buffer_float_regions(one_window(12, 100).tiled(), place);
        assert_eq!((regions.outer.row, regions.outer.rows), (1, 8));
    }
    // 2 text rows: no row stays free.
    for place in [top, bottom] {
        let regions = buffer_float_regions(one_window(4, 100).tiled(), place);
        assert_eq!((regions.outer.row, regions.outer.rows), (0, 2));
    }
}

/// An anchor `top` pixels down the area, `height` tall, at column 10.
fn anchor(top: i64, height: u32) -> Anchor {
    Anchor {
        top,
        height,
        column: 10,
    }
}

#[test]
fn off_the_grid_it_sits_on_its_rows_bottom_by_a_shift() {
    // Cells 20 px tall; a row from 47 to 57 px, as after a block of 27 px.
    let float = at_px(AREA, (anchor(47, 10), 20), (5, 12)).unwrap();
    assert_eq!((float.outer.row, float.outer.rows, float.shift), (2, 5, 17));
    assert_eq!(
        float.outer.row as i64 * 20 + i64::from(float.shift),
        57,
        "its top is the row's bottom"
    );
    // A row taller than a cell, as a scaled one: below its bottom all the same.
    let float = at_px(AREA, (anchor(40, 24), 20), (5, 12)).unwrap();
    assert_eq!((float.outer.row, float.shift), (3, 4));
}

#[test]
fn off_the_grid_above_its_row_it_ends_on_its_rows_top() {
    // A row from 347 to 357 px of 400: 2 cells' room below, 17 above.
    let float = at_px(AREA, (anchor(347, 10), 20), (5, 12)).unwrap();
    let end = (float.outer.row + float.outer.rows) as i64 * 20 + i64::from(float.shift);
    assert_eq!(
        (float.outer.rows, end),
        (5, 347),
        "its bottom is the row's top"
    );
    assert!((-19..=0).contains(&float.shift));
    // As many rows as whole cells fit above.
    let float = at_px(AREA, (anchor(347, 10), 20), (30, 12)).unwrap();
    assert_eq!(
        (float.outer.row, float.outer.rows, float.shift),
        (1, 17, -13)
    );
}

#[test]
fn rows_only_in_part_in_the_area_still_anchor_one() {
    // The cursor's row cut by the area's top under a vscroll: below what shows of it.
    let float = at_px(AREA, (anchor(-5, 10), 20), (5, 12)).unwrap();
    assert_eq!((float.outer.row, float.shift), (0, 5));
    // A row wholly above or below the area anchors nothing.
    assert!(at_px(AREA, (anchor(-10, 10), 20), (5, 12)).is_none());
    assert!(at_px(AREA, (anchor(400, 10), 20), (5, 12)).is_none());
}

proptest::proptest! {
    /// On rows of one height, a row's pixels place a float where its cells did, with no shift.
    #[test]
    fn prop_rows_on_the_grid_place_it_as_cells_do(
        row in 0usize..20,
        column in 0usize..50,
        (rows, columns) in (0usize..30, 0usize..60),
        cell in 1u32..40,
    ) {
        let cells = at_point(AREA, (row, column), (rows, columns));
        let top = row as i64 * i64::from(cell);
        let anchor = Anchor { top, height: cell, column };
        let px = at_px(AREA, (anchor, cell), (rows, columns));
        proptest::prop_assert_eq!(px, cells);
        proptest::prop_assert!(px.is_none_or(|float| float.shift == 0));
    }
}

/// An area of `rows` rows, wide enough for any float.
fn area(rows: usize) -> CellRect {
    CellRect {
        row: 2,
        column: 0,
        rows,
        columns: 100,
    }
}

/// A list's float gives up its room first, then its keys' row, then its candidates (ADR 0299, as
/// amended).
#[test]
fn a_short_area_takes_a_list_s_room_then_its_keys_row_then_its_candidates() {
    let full = |rows| completion_rows(area(rows), 12);
    assert_eq!(full(40), (2 + 5, 12, Ends::Room), "a seventh down");
    assert_eq!(full(17), (2 + 1, 12, Ends::Room), "higher where it must");
    assert_eq!(full(16), (2, 12, Ends::Room));
    assert_eq!(full(15), (2, 12, Ends::Keys));
    assert_eq!(full(14), (2, 12, Ends::Keys));
    assert_eq!(full(13), (2, 12, Ends::None));
    assert_eq!(full(10), (2, 9, Ends::None));
    assert_eq!(full(1), (2, 0, Ends::None));
}

/// A prompt with keys has a row more below its answer than one without, where the area has it,
/// and its label and its answer stay where they are.
#[test]
fn a_prompt_s_keys_take_a_row_below_its_answer_where_there_is_one() {
    for rows in 0..60 {
        let without = float_regions_for(area(rows), 1, (0, false), false);
        let with = float_regions_for(area(rows), 1, (0, false), true);
        let more = usize::from(rows >= 5);
        assert_eq!(with.outer.rows, without.outer.rows + more, "{rows}");
        assert_eq!(with.inner, without.inner, "{rows}");
        assert!(with.outer.row + with.outer.rows <= 2 + rows, "{rows}");
        let keys = with.keys_row();
        assert_eq!(keys.is_some(), rows >= 4, "{rows}");
        assert!(keys.is_none_or(|row| row == with.inner.row + with.inner.rows));
    }
}
