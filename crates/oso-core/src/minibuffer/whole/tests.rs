//! Tests of a row that shows whole (ADR 0361): no character of its text is lost, every line fits, and its annotation
//! stays.
//!
//! Must not depend on: the editor; these place text in cells.

use proptest::prelude::*;

use super::{WholeRow, whole_row};
use crate::minibuffer::cells_of;

/// The cells that each line takes, with its indent and what stands on it.
fn cells(row: &WholeRow, text: &str, note: &str) -> Vec<usize> {
    let mut cells: Vec<usize> = (row.lines.iter().enumerate())
        .map(|(at, line)| {
            let cut = usize::from(row.cut && at + 1 == row.lines.len());
            usize::from(at > 0) * row.indent + cells_of(&text[line.clone()]) + cut
        })
        .collect();
    if let Some(of) = &row.note {
        for (at, line) in of.lines.iter().enumerate() {
            let cut = usize::from(of.cut && at + 1 == of.lines.len());
            let end = of.column + cells_of(&note[line.clone()]) + cut;
            match cells.get_mut(of.line + at) {
                Some(cells) => *cells = end.max(*cells),
                None => cells.push(end),
            }
        }
    }
    cells
}

#[test]
fn a_long_word_breaks_and_a_short_one_does_not() {
    let path = "/Users/me/.local/state/oso/runs/oso.gradle";
    let text = format!("gradle --init-script {path}");
    let row = whole_row(&text, "may download", 60, 12);
    assert_eq!(&text[row.lines[1].clone()], path);
    let row = whole_row(&text, "may download", 30, 12);
    let lines: Vec<&str> = row.lines.iter().map(|line| &text[line.clone()]).collect();
    let wanted = [
        "gradle --init-script /User",
        "s/me/.local/state/oso/runs",
        "/oso.gradle",
    ];
    assert_eq!(lines, wanted);
    assert_eq!(row.note.map(|note| (note.line, note.cut)), Some((3, false)));
}

#[test]
fn with_too_few_rows_the_text_is_cut_and_the_annotation_stays() {
    let text = "one two three four five six seven eight nine ten eleven twelve";
    let row = whole_row(text, "may download", 30, 2);
    assert!(row.cut);
    assert_eq!((row.lines.len(), row.note.unwrap().line), (1, 1));
    let row = whole_row(text, "may download", 30, 1);
    let note = row.note.unwrap();
    assert_eq!((note.line, note.column, note.cut), (0, 18, false));
    assert_eq!(&text[row.lines[0].clone()], "one two three f");
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn the_lines_are_the_text_and_each_fits(
        text in "([a-z/'=.-]{1,30}|[ ]{1,3}|[日本語コマンド]{1,9}|e\u{301}|👩‍💻){0,30}",
        note in "[a-z ,]{0,40}",
        columns in 2_usize..100,
        rows in 1_usize..14,
    ) {
        let row = whole_row(&text, &note, columns, rows);
        let joined: String = row.lines.iter().map(|line| &text[line.clone()]).collect();
        if row.cut {
            prop_assert!(text.starts_with(&joined) && joined != text);
        } else {
            prop_assert_eq!(&joined, &text);
        }
        let cells = cells(&row, &text, &note);
        prop_assert!(cells.len() <= rows, "{} lines in {}", cells.len(), rows);
        prop_assert!(cells.iter().all(|cells| *cells <= columns), "{:?} of {}", cells, columns);
        let narrow = rows == 1 && columns < 6;
        prop_assert_eq!(row.note.is_some(), !note.is_empty() && !narrow);
        if let Some(of) = row.note {
            let said: String = of.lines.iter().map(|line| &note[line.clone()]).collect();
            prop_assert!(note.starts_with(&said));
            prop_assert_eq!(of.cut, said != note);
            // The text gives its lines up first.
            prop_assert!(!of.cut || row.lines.len() == 1);
        }
    }
}
