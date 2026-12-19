//! A prompt on the echo row (ADR 0315, Q7): while the selected window shows a web page, which a
//! float over it would freeze into a snapshot, an ask of one row reads where isearch does, so
//! that nothing covers the page. Its label comes first, then the answer, its message, and the
//! keys at the row's end, in no panel. Under toasts it reads so on the page's ask line, which a
//! narrow page has too (ADR 0323).
//!
//! Must not depend on: `editor`; the editor chooses which prompt reads here.

use std::ops::Range;

use super::{
    INPUT_COLUMNS, Kind, MIN_INPUT_COLUMNS, PromptLayout, cells_of, cut_to, keys_at, keys_cells,
    label_body, label_width, rows_of,
};
use crate::frame::{CellRect, FloatRegions, PROMPT_COLUMNS};

/// The cells kept at the row's end for the keys the row names, where the answer keeps twice
/// [`INPUT_COLUMNS`] beside them: `C-s next  RET stop  C-g leave` and a gap before them.
pub(crate) const KEYS_COLUMNS: usize = 32;

/// The fewest cells a message takes, a blank and its brackets among them: in fewer it would say
/// nothing, so the answer has them.
const MESSAGE_LEAST: usize = 5;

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
    let label = whole_label(echo.columns, label, kind)?;
    Some(placed(echo, label, kind, message))
}

/// [`layout`] on `line`, a page's ask line. On one narrower than a prompt's float, a label that
/// leaves the answer less than [`MIN_INPUT_COLUMNS`] is cut with `…`, or left out where not even
/// that has room, and there are no keys beside the answer. A question is never cut: one that
/// does not show whole with its keys reads on no line, and a float holds it.
pub(crate) fn on_line(
    line: CellRect,
    label: &str,
    kind: Kind,
    message: Option<&str>,
) -> Option<PromptLayout> {
    let question = matches!(kind, Kind::Question { .. });
    if line.columns >= PROMPT_COLUMNS || question {
        let label = whole_label(line.columns, label, kind)?;
        return Some(placed(line, label, kind, message));
    }
    if label.contains('\n') {
        return None;
    }
    let room = line.columns.saturating_sub(MIN_INPUT_COLUMNS);
    let label = if cells_of(label) <= room {
        Label::whole(label)
    } else {
        // A blank after the `…`, which the label's own end no longer gives.
        let (shown, cut) = cut_to(label, room.saturating_sub(1));
        let cells = cells_of(shown) + cells_of(cut);
        if shown.is_empty() {
            Label::whole("")
        } else {
            Label {
                rows: std::iter::once(0..shown.len()).collect(),
                cells,
                cut: true,
            }
        }
    };
    Some(placed(line, label, kind, message))
}

/// What of a label one row shows: its bytes, the cells they take, and whether it was cut.
struct Label {
    rows: Vec<Range<usize>>,
    cells: usize,
    cut: bool,
}

impl Label {
    fn whole(body: &str) -> Self {
        Self {
            rows: (!body.is_empty())
                .then_some(0..body.len())
                .into_iter()
                .collect(),
            cells: cells_of(body),
            cut: false,
        }
    }
}

/// The whole of `label` in its share of a row of `columns`, if that holds it.
fn whole_label(columns: usize, label: &str, kind: Kind) -> Option<Label> {
    let body = label_body(label, kind);
    let width = label_width(kind, columns);
    if width == 0 || body.contains('\n') {
        return None;
    }
    let (rows, cut) = rows_of(body, width, 1);
    if cut || rows.len() > 1 {
        return None;
    }
    let cells = (rows.first()).map_or(0, |range| cells_of(&body[range.clone()]));
    Some(Label { rows, cells, cut })
}

/// The layout of a prompt with `label` on `echo`, whose cells hold it.
fn placed(echo: CellRect, label: Label, kind: Kind, message: Option<&str>) -> PromptLayout {
    let row = CellRect { rows: 1, ..echo };
    let label_columns = label.cells;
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
    let gap = (kind.is_question() && label_columns > 0) || label.cut;
    let start = label_columns + usize::from(gap);
    let left = row.columns.saturating_sub(start);
    let message_cells = |room: usize| {
        let cells = message.map_or(0, |text| (cells_of(text) + 3).min(room));
        if cells < MESSAGE_LEAST { 0 } else { cells }
    };
    let mut layout = PromptLayout {
        anchor: echo,
        regions,
        label: label.rows,
        label_cut: label.cut,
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
        return layout;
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
    layout
}

#[cfg(test)]
mod tests {
    use super::{KEYS_COLUMNS, layout, on_line};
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

    /// A page's ask line narrower than a prompt's float: the answer keeps 8 cells, after a
    /// blank, and the label is cut, or goes where it has no room (ADR 0323, B2e).
    #[test]
    fn a_narrow_line_cuts_a_text_s_label_and_never_a_question_s() {
        let label = "Find in page: ";
        let on = |columns| on_line(echo(columns), label, TEXT, Some("2/9")).unwrap();
        let whole = on(22);
        assert!(!whole.label_cut);
        assert_eq!((whole.input.column, whole.input.columns), (14, 8));
        assert_eq!(whole.message.columns, 0, "the answer goes first");
        assert_eq!(on(28).message.columns, 6);
        let cut = on(21);
        assert!(cut.label_cut);
        // `Find in pag…`, and a blank.
        assert_eq!((cut.label.len(), cut.label.first()), (1, Some(&(0..11))));
        assert_eq!(cut.label_cells.columns, 12);
        assert_eq!((cut.input.column, cut.input.columns), (13, 8));
        // Room for no letter beside the `…`: the answer has the line.
        for columns in [6, 8, 10] {
            let bare = on(columns);
            assert_eq!((bare.label.len(), bare.label_cells.columns), (0, 0));
            assert_eq!((bare.input.column, bare.input.columns), (0, columns));
        }
        assert!(on_line(echo(30), "Two\nrows: ", TEXT, None).is_none());
        // As on the echo row from a prompt's float's width on.
        assert_eq!(
            on_line(echo(60), label, TEXT, None),
            layout(echo(60), label, TEXT, None)
        );

        let kind = Kind::Question {
            yes: "x",
            verbs: ["lend", "keep"],
            third: None,
            no: None,
        };
        let ask = |columns| on_line(echo(columns), "Lend the page? (y or n)", kind, None);
        // The text, a blank, and the keys with no verbs.
        let placed = ask(22).unwrap();
        assert!(!placed.label_cut && placed.verbs[0].columns == 0);
        assert_eq!(placed.keys[1].column + placed.keys[1].columns, 22);
        assert!(ask(21).is_none());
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
