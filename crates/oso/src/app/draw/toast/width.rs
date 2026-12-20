//! How wide a message's toast is (ADR 0301, B1, as amended): at most 40% of its anchor's
//! columns, and no wider than two even rows need, so a long message is no wide band. An error
//! keeps half, as before; oso's own words that two rows of 40% do not hold may take up to half,
//! so none is cut more than before; what is at point, a diagnostic or a link's target, keeps to
//! 40%. Either way [`LEAST`] columns stay the floor, so a narrow anchor's toast is as before.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use std::ops::Range;

use oso_core::editor::Status;
use oso_core::frame::CellRect;

use super::{LEAST, ROWS, room, wrap};

/// The rows [`wrap`] gives: their byte ranges, how many, whether text is left out, and the
/// widest row's cells.
pub(super) type Rows = ([Range<usize>; ROWS], usize, bool, usize);

/// How wide a toast's text may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Width {
    /// Half its anchor: an error's, and the keys tell's.
    Half,
    /// 40%: what is at point, which is not oso's own words.
    Narrow,
    /// 40%, or half where two rows of 40% do not hold it: oso's own words.
    Own,
}

/// How wide a message's toast of `status`' echo line may be: an error's as before, what is at
/// point at 40%, and oso's own words at 40% where two rows hold them.
pub(super) fn width_of(status: &Status) -> Width {
    if status.echo_error {
        Width::Half
    } else if status.echo_is_at_point() {
        Width::Narrow
    } else {
        Width::Own
    }
}

/// `text`'s rows in a toast in `anchor`, after a mark of `taken` cells, as wide as `width`
/// lets it be. Two rows that hold it whole are made as even as they can be.
pub(super) fn rows(text: &str, taken: usize, anchor: CellRect, width: Width) -> Rows {
    let (half, most) = room(anchor);
    if width == Width::Half {
        return wrap(text, (half, most), taken);
    }
    let narrow = narrow_room(anchor);
    let rows = wrap(text, (narrow, most), taken);
    if rows.2 && width == Width::Own {
        return wrap(text, (half, most), taken);
    }
    if rows.2 || rows.1 < 2 {
        return rows;
    }
    even(text, taken, (narrow, most), rows)
}

/// The cells of text a row of a toast in `anchor` has at most at 40%, as [`room`] gives half.
fn narrow_room(anchor: CellRect) -> usize {
    // A column of the anchor at its right, so the toast stands off the edge.
    let most = (anchor.columns * 2 / 5)
        .max(LEAST)
        .min(anchor.columns.saturating_sub(1));
    most.saturating_sub(2)
}

/// `rows`, the whole of `text` in two rows of `columns` cells, in the fewest columns that still
/// hold it whole in as many rows: the narrowest found by halving, as a row that holds more
/// never needs more rows.
fn even(text: &str, taken: usize, (columns, most): (usize, usize), rows: Rows) -> Rows {
    let (mut low, mut high, mut best) = (1, columns, rows);
    while low < high {
        let middle = low + (high - low) / 2;
        let tried = wrap(text, (middle, most), taken);
        if !tried.2 && tried.1 <= best.1 {
            high = middle;
            best = tried;
        } else {
            low = middle + 1;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An anchor of 20 rows of 80 columns: 38 cells a row at half, 30 at 40%.
    const ANCHOR: CellRect = CellRect {
        row: 1,
        column: 0,
        rows: 20,
        columns: 80,
    };

    /// Its rows' text, and the widest row's cells.
    fn shown(text: &str, width: Width) -> (Vec<&str>, bool, usize) {
        let (rows, count, cut, widest) = rows(text, 0, ANCHOR, width);
        let rows = rows[..count].iter().map(|row| &text[row.clone()]).collect();
        (rows, cut, widest)
    }

    #[test]
    fn two_rows_are_at_most_40_percent_and_even() {
        let text = "one two three four five six seven eight nine ten eleven";
        let (rows, cut, widest) = shown(text, Width::Own);
        assert_eq!(
            rows,
            [
                "one two three four five six ",
                "seven eight nine ten eleven"
            ]
        );
        assert!(!cut);
        assert_eq!(widest, 28, "no wider than the even rows need");
        assert_eq!(shown(text, Width::Narrow).0, rows, "what is at point alike");
        let (half, _, widest) = shown(text, Width::Half);
        assert_eq!(half[0], "one two three four five six seven ");
        assert_eq!(widest, 34, "an error's as before");
    }

    #[test]
    fn one_row_stays_one_row() {
        assert_eq!(
            shown("Saved a.txt", Width::Own),
            (vec!["Saved a.txt"], false, 11)
        );
        let row = "a message of thirty cells, yes";
        assert_eq!(shown(row, Width::Own).0, [row]);
    }

    #[test]
    fn owns_words_two_rows_of_40_percent_do_not_hold_take_half_as_before() {
        let text =
            "config.toml asks to load an extension of your own: M-x trust-extension to allow";
        let (rows, cut, widest) = shown(text, Width::Own);
        assert_eq!((rows.len(), cut), (2, true));
        assert_eq!(widest, shown(text, Width::Half).2, "as wide as before");
        assert_eq!(rows, shown(text, Width::Half).0, "cut no more than before");
        let (at_point, cut, widest) = shown(text, Width::Narrow);
        assert_eq!(
            (at_point.len(), cut),
            (2, true),
            "what is at point keeps to 40%"
        );
        assert!(widest <= 30, "{widest}");
    }

    #[test]
    fn a_narrow_anchor_has_the_floor_as_before() {
        for columns in [20, 40, 60, 61] {
            let anchor = CellRect { columns, ..ANCHOR };
            assert_eq!(narrow_room(anchor), room(anchor).0, "{columns}");
        }
        let wide = CellRect {
            columns: 117,
            ..ANCHOR
        };
        assert_eq!((narrow_room(wide), room(wide).0), (44, 56));
    }

    #[test]
    fn evening_finds_the_narrowest_that_holds_it_in_two_rows() {
        let text = "aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk";
        let (rows, cut, widest) = shown(text, Width::Own);
        assert!(!cut);
        assert_eq!(rows.len(), 2);
        let narrower = wrap(text, (widest - 1, ROWS), 0);
        assert!(narrower.2, "a cell less cuts it");
    }
}
