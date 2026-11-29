//! Tests of where a float at point goes (ADR 0138, steps 9 and 10): below the anchor's row, or
//! above it when more room is there, never over it, moved left to fit, and cut to the room.
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type.

use super::*;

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
    },
    rows: Bound {
        max: 30,
        share: Percent::new(60),
    },
};

#[test]
fn a_share_is_at_most_a_hundred_percent() {
    assert_eq!(Percent::new(75).get(), 75);
    assert_eq!(Percent::new(250).get(), 100);
}

#[test]
fn a_centred_buffer_float_takes_its_share_up_to_its_cap_with_a_column_of_padding() {
    // 40 text rows by 200: 75% is 150 columns, capped at 100; 60% is 24 rows.
    let regions = buffer_float_regions(&one_window(42, 200), RESULTS);
    assert_eq!(regions.inner, rect(8, 50, 24, 100));
    assert_eq!(regions.outer, rect(8, 49, 24, 102));
    assert!(!regions.gap && !regions.padded_below());
    assert_eq!((regions.candidates.rows, regions.preview.rows), (0, 0));
    // 60 text rows: 36 is past the cap of 30. 80 columns: 75% is 60.
    let regions = buffer_float_regions(&one_window(62, 80), RESULTS);
    assert_eq!(regions.inner, rect(15, 10, 30, 60));
    assert_eq!(regions.outer, rect(15, 9, 30, 62));
}

#[test]
fn a_buffer_float_at_the_completion_place_takes_its_centre_and_width_with_the_owner_s_rows() {
    let place = FloatPlace::CompletionPlace { rows: 28 };
    let layout = one_window(42, 100);
    let regions = buffer_float_regions(&layout, place);
    let completion = completion_regions(&layout, 18, false);
    // As wide as a completion's float, with its padding, and as tall as asked, centred.
    assert_eq!(
        (regions.outer.column, regions.outer.columns),
        (completion.outer.column, completion.outer.columns)
    );
    assert_eq!(regions.inner, rect(6, 20, 28, 60));
    assert_eq!(regions.outer, rect(6, 19, 28, 62));
}

#[test]
fn a_small_frame_gives_up_a_buffer_float_s_rows_and_keeps_it_off_the_edges() {
    let place = FloatPlace::CompletionPlace { rows: 28 };
    // 10 text rows: a row stays free above and below.
    let regions = buffer_float_regions(&one_window(12, 100), place);
    assert_eq!((regions.outer.row, regions.outer.rows), (1, 8));
    // 2 columns stay free at each side, however much a share asks.
    let wide = FloatPlace::Centred {
        columns: Bound {
            max: 500,
            share: Percent::new(100),
        },
        rows: Bound {
            max: 500,
            share: Percent::new(100),
        },
    };
    let regions = buffer_float_regions(&one_window(42, 100), wide);
    assert_eq!(regions.outer, rect(1, 2, 38, 96));
    assert_eq!(regions.inner, rect(1, 3, 38, 94));
    // With 2 text rows or fewer, no row stays free, and it is never taller than the area.
    let regions = buffer_float_regions(&one_window(4, 100), place);
    assert_eq!((regions.outer.row, regions.outer.rows), (0, 2));
    let regions = buffer_float_regions(&one_window(3, 100), RESULTS);
    assert_eq!((regions.outer.row, regions.outer.rows), (0, 1));
    // A share of nothing still shows a row and a column.
    let none = FloatPlace::Centred {
        columns: Bound {
            max: 100,
            share: Percent::new(0),
        },
        rows: Bound {
            max: 30,
            share: Percent::new(0),
        },
    };
    let regions = buffer_float_regions(&one_window(42, 100), none);
    assert_eq!((regions.inner.rows, regions.inner.columns), (1, 1));
}
