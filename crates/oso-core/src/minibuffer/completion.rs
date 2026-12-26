//! Where the parts of a prompt that completes go in its float, centred across its
//! anchor (ADR 0076): the label, the answer and the count on one row, with the candidates' rows right
//! below it, and a date prompt's, with its calendar's rows there (ADR 0193).
//!
//! Must not depend on: `editor`, `command` or `keymap`; it places text in cells.

use super::{MIN_INPUT_COLUMNS, PromptLayout, cells_of, cut_to};
use crate::complete::ROWS;
use crate::frame::{CellRect, FloatRegions, completion_regions, list_regions};

/// The rows of a date prompt's calendar under its answer (ADR 0193): the month's name, the
/// weekdays' and six weeks, so that it keeps one height whatever the month.
pub(crate) const CALENDAR_ROWS: usize = 8;

/// The cells between the label and the answer, and before the count.
const GAP: usize = 1;

/// The cells a list's count takes at most, `total/total`, and `+` after it for a list that left
/// some out.
fn count_cells(total: usize, cut: bool) -> usize {
    2 * total.max(1).to_string().len() + 1 + usize::from(cut)
}

/// Where a prompt that says `label` and completes over `total` candidates goes in `area`, its
/// anchor (ADR 0315), with `message` at the end of its answer, `cut` if the list left some out. The
/// answer's row holds the label first, cut with `…` to a third of the row at most, then the answer
/// with a message at its end, which leaves it at least 8 columns, then the count at the row's end,
/// kept as wide as the widest count (ADR 0354).
/// There is no field around the answer. The float has `wanted` rows of candidates below, [`ROWS`] at
/// most.
pub(crate) fn completion_layout(
    area: CellRect,
    label: &str,
    message: Option<&str>,
    (total, cut): (usize, bool),
    previews: bool,
    wanted: usize,
) -> PromptLayout {
    let regions = completion_regions(area, (ROWS, wanted), previews);
    centred_layout((area, regions), label, message, count_cells(total, cut))
}

/// Where a date prompt that says `label` goes in `area`, its anchor, with `message` at
/// the end of its answer (ADR 0193): at a completion's place, its answer's row as a
/// completion's with no count, and [`CALENDAR_ROWS`] rows of its calendar below in the
/// candidates' place.
pub(crate) fn date_layout(area: CellRect, label: &str, message: Option<&str>) -> PromptLayout {
    let regions = list_regions(area, CALENDAR_ROWS);
    centred_layout((area, regions), label, message, 0)
}

/// The parts of a float in `regions` of `anchor`: the label, the answer and a count
/// of `count` cells on its first row.
fn centred_layout(
    (anchor, regions): (CellRect, FloatRegions),
    label: &str,
    message: Option<&str>,
    count: usize,
) -> PromptLayout {
    let inner = regions.inner;
    let rect = |column: usize, columns: usize| {
        let columns = if inner.rows == 0 {
            0
        } else {
            columns.min(inner.columns.saturating_sub(column))
        };
        CellRect {
            row: inner.row,
            column: inner.column + column.min(inner.columns),
            rows: usize::from(columns > 0),
            columns,
        }
    };
    let count = count.min(inner.columns.saturating_sub(MIN_INPUT_COLUMNS));
    // Where the answer and its message end.
    let end = inner.columns - (count + usize::from(count > 0) * GAP).min(inner.columns);
    let (shown, cut) = cut_to(label, inner.columns / 3);
    let label_columns = cells_of(shown) + cells_of(cut);
    let start = (label_columns + usize::from(label_columns > 0) * GAP).min(end);
    let left = end - start;
    let message_columns = message.map_or(0, |message| {
        (cells_of(message) + 3).min(left.saturating_sub(MIN_INPUT_COLUMNS))
    });
    PromptLayout {
        anchor,
        regions,
        label: if label_columns > 0 {
            std::iter::once(0..shown.len()).collect()
        } else {
            Vec::new()
        },
        label_cut: !cut.is_empty(),
        label_cells: rect(0, label_columns),
        input: rect(start, left - message_columns),
        field: rect(0, 0),
        field_room: rect(0, 0),
        message: rect(start + left - message_columns, message_columns),
        keys: [rect(0, 0); super::MOST_KEYS],
        verbs: [rect(0, 0); super::MOST_KEYS],
        count: rect(inner.columns - count, count),
    }
}

#[cfg(test)]
mod tests {
    use super::{ROWS, completion_layout};
    use crate::frame::{CellRect, FrameSize, single as frame_layout};

    fn end(rect: CellRect) -> usize {
        rect.column + rect.columns
    }

    fn overlaps(a: CellRect, b: CellRect) -> bool {
        a.rows > 0
            && b.rows > 0
            && a.columns > 0
            && b.columns > 0
            && a.row < b.row + b.rows
            && b.row < a.row + a.rows
            && a.column < end(b)
            && b.column < end(a)
    }

    #[test]
    fn the_label_the_answer_and_the_count_share_its_row_in_that_order() {
        let frame = frame_layout(
            FrameSize {
                rows: 42,
                columns: 100,
            },
            0,
        );
        let layout = completion_layout(
            frame.tiled(),
            "M-x",
            Some("No match"),
            (340, false),
            false,
            ROWS,
        );
        let inner = layout.regions.inner;
        assert_eq!(
            layout.count,
            CellRect {
                column: end(inner) - 7,
                columns: 7,
                ..inner
            }
        );
        assert_eq!(layout.label_cells.column, inner.column);
        assert_eq!(layout.label_cells.columns, 3);
        assert_eq!(layout.input.column, inner.column + 4);
        assert_eq!(end(layout.message) + 1, layout.count.column);
        assert_eq!(end(layout.input), layout.message.column);
        assert_eq!(layout.field.columns, 0, "no field around the answer");
        assert_eq!(layout.regions.candidates.rows, ROWS);
        assert_eq!(layout.regions.candidates.row, inner.row + 1);
    }

    #[test]
    fn a_long_label_is_cut_to_a_third_of_the_row() {
        let frame = frame_layout(
            FrameSize {
                rows: 42,
                columns: 100,
            },
            0,
        );
        let label = "a label much longer than half of the float's row, by far and away";
        let layout = completion_layout(frame.tiled(), label, None, (3, false), false, ROWS);
        assert!(layout.label_cut);
        assert_eq!(layout.label_cells.columns, layout.regions.inner.columns / 3);
    }

    proptest::proptest! {
        /// The parts stay inside the float and never overlap, from frames of no rows up.
        #[test]
        fn prop_a_completions_parts_never_overlap(
            rows in 0usize..44,
            columns in 0usize..160,
            total in 0usize..100_000,
            label in "[a-z ]{0,80}",
            message in proptest::option::of("[a-z]{0,30}"),
        ) {
            let frame = frame_layout(FrameSize { rows, columns }, 0);
            let layout = completion_layout(frame.tiled(), &label, message.as_deref(), (total, false), false, ROWS);
            let outer = layout.regions.outer;
            let parts = [
                layout.count,
                layout.label_cells,
                layout.input,
                layout.message,
                layout.regions.candidates,
            ];
            for (index, part) in parts.iter().enumerate() {
                if part.rows == 0 || part.columns == 0 {
                    continue;
                }
                proptest::prop_assert!(part.row >= outer.row);
                proptest::prop_assert!(part.row + part.rows <= outer.row + outer.rows);
                proptest::prop_assert!(part.column >= outer.column && end(*part) <= end(outer));
                for other in &parts[index + 1..] {
                    proptest::prop_assert!(!overlaps(*part, *other), "{part:?} {other:?}");
                }
            }
        }
    }
}
