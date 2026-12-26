//! An answer that grows in the prompt float (ADR 0122, step 3, ADR 0241): its rows grow with its
//! text, wrapped as its window wraps it, up to what its kind takes, and scroll past them.
//!
//! Must not depend on: `editor`, `command` or `keymap`, or the host's window.

use super::{Kind, PromptLayout, layout_for};
use crate::display_map::DisplaySnapshot;
use crate::display_map::wrap_map;
use crate::frame::{CellRect, float_regions};

/// The most rows a review draft's answer takes; past them it scrolls.
pub(crate) const MAX_DRAFT_ROWS: usize = 10;

/// The most rows a typed text's answer takes; past them it scrolls.
const MAX_TEXT_ROWS: usize = 3;

/// The most rows an answer of `kind` takes.
pub(crate) fn most_rows(kind: Kind) -> usize {
    match kind {
        Kind::Draft => MAX_DRAFT_ROWS,
        Kind::Text { .. } => MAX_TEXT_ROWS,
        Kind::Number { .. }
        | Kind::Passphrase
        | Kind::Complete { .. }
        | Kind::Question { .. }
        | Kind::Keyed { .. }
        | Kind::Date { .. } => 1,
    }
}

/// The cells a row of a label takes at most over an answer of its own rows, in a float at `area`.
pub(crate) fn label_columns(area: CellRect) -> usize {
    float_regions(area, 1).inner.columns
}

/// Where a prompt's parts go as [`super::layout`] puts them, its answer `rows` rows tall, up to
/// what its kind takes, where its anchor has room below, the field and its room with it. The
/// float goes up as far as that height needs before the answer gives up rows (ADR 0241); with
/// `low`, it is at the anchor's bottom.
pub(crate) fn growing_layout(
    area: CellRect,
    label: &str,
    kind: Kind,
    message: Option<&str>,
    (rows, low): (usize, bool),
) -> PromptLayout {
    let wanted = rows.clamp(1, most_rows(kind)) - 1;
    let mut placed = layout_for(area, label, kind, message, (wanted, low));
    let outer = placed.regions.outer;
    // A float of one row keeps the label and the answer on it.
    if placed.regions.inner.rows <= 1 || placed.input.rows == 0 {
        return placed;
    }
    let room = (area.row + area.rows).saturating_sub(outer.row + outer.rows);
    let extra = wanted.min(room);
    let grow = |rect: &mut CellRect| {
        if rect.rows > 0 {
            rect.rows += extra;
        }
    };
    grow(&mut placed.regions.outer);
    grow(&mut placed.regions.inner);
    grow(&mut placed.input);
    grow(&mut placed.field);
    grow(&mut placed.field_room);
    placed
}

/// The view rows an answer's text `display` takes in its window `columns` wide, broken where
/// the window's wrap breaks them, at most `most`: it reads only those rows, so a long answer
/// costs no more than a short one.
pub(crate) fn rows_taken(display: &DisplaySnapshot, columns: usize, most: usize) -> usize {
    wrap_map::rows_at_most(display, columns, most)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::frame::{FrameLayout, FrameSize, single};

    fn frame() -> FrameLayout {
        single(
            FrameSize {
                rows: 40,
                columns: 100,
            },
            0,
        )
    }

    fn rows_of(text: &str, columns: usize) -> usize {
        rows_taken(
            &Buffer::from_text("draft", text).display(),
            columns,
            MAX_DRAFT_ROWS,
        )
    }

    #[test]
    fn rows_grow_with_lines_and_wrapping_and_stop_at_ten() {
        assert_eq!(rows_of("", 20), 1);
        assert_eq!(rows_of("a\nb", 20), 2);
        assert_eq!(rows_of("a\n", 20), 2, "the row after a break");
        assert_eq!(rows_of(&"x".repeat(19), 20), 1);
        assert_eq!(rows_of(&"x".repeat(20), 20), 2, "a column short");
        assert_eq!(rows_of(&"\n".repeat(50), 20), MAX_DRAFT_ROWS);
        let long = "x".repeat(10 * 1024 * 1024);
        assert_eq!(rows_of(&long, 2000), MAX_DRAFT_ROWS);
    }

    #[test]
    fn rows_break_between_words_as_the_window_does() {
        // 19 cells a row: four words of four fit; three of twelve take a row each, where
        // counting 38 cells would make two.
        assert_eq!(rows_of("aaaa bbbb cccc dddd", 20), 1);
        let words = ["a", "b", "c"].map(|letter| letter.repeat(12)).join(" ");
        assert_eq!(rows_of(&words, 20), 3);
    }

    #[test]
    fn the_answer_grows_down_and_the_label_stays() {
        let one = growing_layout(
            frame().tiled(),
            "Reply to #7",
            Kind::Draft,
            None,
            (1, false),
        );
        let four = growing_layout(
            frame().tiled(),
            "Reply to #7",
            Kind::Draft,
            None,
            (4, false),
        );
        assert_eq!(one.input.rows, 1);
        assert_eq!(four.input.rows, 4);
        assert_eq!(four.input.row, one.input.row);
        assert_eq!(four.label_cells, one.label_cells);
        assert_eq!(four.regions.outer.rows, one.regions.outer.rows + 3);
        assert_eq!(four.field.rows, 4);
        let many = growing_layout(
            frame().tiled(),
            "Reply to #7",
            Kind::Draft,
            None,
            (50, false),
        );
        assert_eq!(many.input.rows, MAX_DRAFT_ROWS);
    }

    #[test]
    fn a_short_frame_keeps_the_float_inside_it() {
        let frame = single(
            FrameSize {
                rows: 8,
                columns: 100,
            },
            0,
        );
        let placed = growing_layout(frame.tiled(), "Reply to #7", Kind::Draft, None, (10, false));
        let tiled = frame.tiled();
        let outer = placed.regions.outer;
        assert!(outer.row + outer.rows <= tiled.row + tiled.rows);
        assert!(placed.input.rows >= 1);
    }
}
