//! A prompt on the echo row (ADR 0315, Q7): while the selected window shows a web page, which a
//! float over it would freeze into a snapshot, an ask of one row reads where isearch does, so
//! that nothing covers the page. Its label comes first, then the answer, its message, and the
//! keys at the row's end, in no panel.
//!
//! Must not depend on: `editor`; the editor chooses which prompt reads here.

use super::{
    INPUT_COLUMNS, Kind, MIN_INPUT_COLUMNS, PromptLayout, cells_of, keys_at, keys_cells,
    label_body, label_width, rows_of,
};
use crate::frame::{CellRect, FloatRegions, PROMPT_COLUMNS};

/// The cells kept at the row's end for the keys the row names, where the answer keeps twice
/// [`INPUT_COLUMNS`] beside them: `C-s next  RET stop  C-g leave` and a gap before them.
pub(crate) const KEYS_COLUMNS: usize = 32;

/// Where a prompt with `label` reads on `echo`, the echo row, with `message` at its answer's
/// end, or a question's keys at the row's end: none where the row is narrower than a prompt's
/// float, or the label takes more than its share of one row, as a float holds it then.
pub(crate) fn layout(
    echo: CellRect,
    label: &str,
    kind: Kind,
    message: Option<&str>,
) -> Option<PromptLayout> {
    if echo.rows == 0 || echo.columns < PROMPT_COLUMNS {
        return None;
    }
    let row = CellRect { rows: 1, ..echo };
    let body = label_body(label, kind);
    let width = label_width(kind, row.columns);
    if width == 0 || body.contains('\n') {
        return None;
    }
    let (rows, cut) = rows_of(body, width, 1);
    if cut || rows.len() > 1 {
        return None;
    }
    let label_columns = rows
        .first()
        .map_or(0, |range| cells_of(&body[range.clone()]));
    let rect = |column: usize, columns: usize| {
        let columns = columns.min(row.columns.saturating_sub(column));
        CellRect {
            row: row.row,
            column: row.column + column.min(row.columns),
            rows: usize::from(columns > 0),
            columns,
        }
    };
    let none = rect(0, 0);
    let regions = FloatRegions {
        outer: row,
        inner: row,
        gap: false,
        candidates: none,
        preview: none,
        shift: 0,
    };
    let start = label_columns + usize::from(kind.is_question() && label_columns > 0);
    let left = row.columns.saturating_sub(start);
    let message_cells = |room: usize| message.map_or(0, |text| (cells_of(text) + 3).min(room));
    let mut layout = PromptLayout {
        anchor: echo,
        regions,
        label: rows,
        label_cut: false,
        label_cells: rect(0, label_columns),
        input: none,
        field: none,
        field_room: none,
        message: none,
        keys: [none; 3],
        verbs: [none; 3],
        count: none,
    };
    if let Kind::Question { verbs, third, .. } = kind {
        let [yes, no] = verbs;
        let verbs = [yes, no, third.map_or("", |third| third.verb)];
        let third = third.is_some();
        let verbs = Some(verbs).filter(|verbs| keys_cells(Some(*verbs), third) < left);
        let [keys, verbs] = keys_at(
            start.max(row.columns.saturating_sub(keys_cells(verbs, third))),
            verbs,
            third,
        );
        let message_columns = message_cells(keys[0].0.saturating_sub(start + 1));
        layout.message = rect(start, message_columns);
        layout.keys = keys.map(|(column, columns)| rect(column, columns));
        layout.verbs = verbs.map(|(column, columns)| rect(column, columns));
        return Some(layout);
    }
    // The keys keep the row's end only where the answer keeps room enough beside them.
    let keys = if left >= KEYS_COLUMNS + 2 * INPUT_COLUMNS {
        KEYS_COLUMNS
    } else {
        0
    };
    let room = left - keys;
    let message_columns = message_cells(room.saturating_sub(MIN_INPUT_COLUMNS));
    layout.input = rect(start, room - message_columns);
    layout.message = rect(start + room - message_columns, message_columns);
    Some(layout)
}

#[cfg(test)]
mod tests {
    use super::{KEYS_COLUMNS, layout};
    use crate::frame::CellRect;
    use crate::minibuffer::Kind;

    fn echo(columns: usize) -> CellRect {
        CellRect {
            row: 39,
            column: 0,
            rows: 1,
            columns,
        }
    }

    const TEXT: Kind = Kind::Text { history: None };

    #[test]
    fn the_label_comes_first_then_the_answer_its_message_and_room_for_the_keys() {
        let placed = layout(echo(120), "Find in page: ", TEXT, Some("2/9")).unwrap();
        let regions = placed.regions;
        assert_eq!((regions.outer, regions.inner), (echo(120), echo(120)));
        assert!(!regions.gap && !regions.padded_below(), "no padding");
        assert_eq!(placed.anchor, echo(120));
        assert_eq!(
            (placed.label.len(), placed.label.first()),
            (1, Some(&(0..14)))
        );
        let cells = |column, columns| CellRect {
            row: 39,
            column,
            rows: 1,
            columns,
        };
        assert_eq!(placed.label_cells, cells(0, 14));
        // `[2/9]` and a space before it.
        let message = 6;
        let end = 120 - KEYS_COLUMNS;
        assert_eq!(placed.input, cells(14, end - message - 14));
        assert_eq!(placed.message, cells(end - message, message));
        assert_eq!(placed.field.columns, 0, "no field is drawn");
        assert_eq!(placed.field_room.columns, 0);
    }

    #[test]
    fn a_row_too_narrow_for_the_keys_gives_the_answer_all_of_it() {
        let placed = layout(echo(60), "Find in page: ", TEXT, None).unwrap();
        assert_eq!((placed.input.column, placed.input.columns), (14, 46));
        assert_eq!(placed.message.columns, 0);
    }

    #[test]
    fn a_label_a_row_does_not_hold_or_a_row_narrower_than_a_prompt_s_float_reads_none() {
        assert!(layout(echo(43), "Go: ", TEXT, None).is_none());
        assert!(layout(echo(80), &"word ".repeat(20), TEXT, None).is_none());
        assert!(layout(echo(80), "Two\nrows: ", TEXT, None).is_none());
        let none = CellRect {
            rows: 0,
            ..echo(120)
        };
        assert!(layout(none, "Go: ", TEXT, None).is_none());
    }

    #[test]
    fn a_question_s_keys_and_their_verbs_end_the_row() {
        let kind = Kind::Question {
            yes: "x",
            verbs: ["lend", "keep"],
            third: None,
            no: None,
        };
        let placed = layout(echo(100), "Lend the page? (y or n)", kind, None).unwrap();
        let label = (placed.label.len(), placed.label.first());
        assert_eq!(label, (1, Some(&(0..14))), "the keys' words are on chips");
        assert_eq!(placed.input.columns, 0);
        let [y, n, w] = placed.keys;
        let [yes, no, _] = placed.verbs;
        assert!(y.columns > 0 && n.columns > 0 && w.columns == 0);
        assert!(yes.columns > 0 && no.columns > 0);
        assert_eq!(no.column + no.columns, 100, "they end the row");
        assert!(y.column >= 15);
    }
}
