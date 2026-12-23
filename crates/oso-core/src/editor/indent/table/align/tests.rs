//! Tests of the table aligner: widths in display cells, the separator's colons, escaped pipes,
//! ragged rows, and where a cursor goes.
//!
//! Must not depend on: the editor's state; the aligner maps lines to lines.

use proptest::prelude::*;

use super::{Style, align, cells, follow, is_row, width};

fn aligned(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    align(&lines, Style::Gfm).lines.join("\n")
}

#[test]
fn columns_take_their_widest_cell() {
    assert_eq!(
        aligned("|a|bb|\n|---|---|\n|ccccc|d|"),
        "| a     | bb  |\n| ----- | --- |\n| ccccc | d   |",
    );
}

#[test]
fn a_full_width_character_counts_two_cells() {
    assert_eq!(
        aligned("| 名前 | x |\n|-|-|\n| ab | y |"),
        "| 名前 | x   |\n| ---- | --- |\n| ab   | y   |",
    );
    assert_eq!(
        aligned("| ① a | x |\n|-|-|\n| abcd | y |"),
        "| ① a | x   |\n| ---- | --- |\n| abcd | y   |",
    );
    assert_eq!(width("日本語"), 6);
    assert_eq!(width("e\u{301}"), 1);
}

#[test]
fn the_separator_keeps_its_colons_and_pads_its_column() {
    assert_eq!(
        aligned("| l | c | r | n |\n|:--|:-:|--:|---|\n| long | long | long | long |"),
        "| l    |  c   |    r | n    |\n\
         | :--- | :--: | ---: | ---- |\n\
         | long | long | long | long |",
    );
}

#[test]
fn an_escaped_pipe_is_text() {
    assert_eq!(
        aligned("| a \\| b | c |\n| - | - |"),
        "| a \\| b | c   |\n| ------ | --- |"
    );
}

#[test]
fn ragged_rows_get_every_column_and_the_first_row_s_indentation() {
    assert_eq!(
        aligned("  | a | b | c |\n|---|\n    | d"),
        "  | a   | b   | c   |\n  | --- | --- | --- |\n  | d   |     |     |",
    );
}

#[test]
fn a_row_starts_with_a_pipe_past_blanks() {
    assert!(is_row("| a", Style::Gfm));
    assert!(is_row(" \t|", Style::Gfm));
    assert!(!is_row("a | b", Style::Gfm));
    assert!(!is_row("", Style::Gfm));
}

#[test]
fn what_follows_the_last_pipe_is_a_cell_unless_blank() {
    assert_eq!(cells("| a | b").1.len(), 2);
    assert_eq!(cells("| a | b |  ").1.len(), 2);
    assert_eq!(cells("|").1.len(), 0);
}

#[test]
fn a_cursor_stays_in_its_cell_s_text() {
    let line = "|a|bb|";
    let out = align(&[line], Style::Gfm);
    let new = &out.lines[0];
    assert_eq!(new, "| a   | bb  |");
    let at = |offset| follow(line, offset, &out.starts[0], new.len());
    assert_eq!(at(0), 0, "before the first pipe");
    assert_eq!(at(1), 2, "before a");
    assert_eq!(at(2), 3, "after a");
    assert_eq!(at(4), 9, "between b and b");
    assert_eq!(at(5), 10, "after bb");
    assert_eq!(at(6), new.len(), "past the last pipe");
}

#[test]
fn a_cursor_in_blanks_goes_to_the_edge_of_the_text() {
    let line = "|   a   |";
    let out = align(&[line], Style::Gfm);
    let at = |offset| follow(line, offset, &out.starts[0], out.lines[0].len());
    assert_eq!(at(2), 2);
    assert_eq!(at(7), 3);
}

/// Lines of a table: rows of cells of a few kinds of text, or separators.
fn row() -> impl Strategy<Value = String> {
    let cell = prop::sample::select(vec![
        "", "a", " a ", "日本", "\\|", ":-:", "--", "x\ty", "é", "`|`",
    ]);
    (prop::collection::vec(cell, 0..5), any::<bool>(), 0usize..3).prop_map(
        |(cells, closed, indent)| {
            let mut line = " ".repeat(indent);
            line.push('|');
            line.push_str(&cells.join("|"));
            if closed {
                line.push('|');
            }
            line
        },
    )
}

proptest! {
    /// Aligning twice changes nothing more; every row has its pipes at the same columns, and
    /// keeps its cells' text.
    #[test]
    fn aligning_is_idempotent_and_lines_up_the_pipes(rows in prop::collection::vec(row(), 1..6)) {
        let lines: Vec<&str> = rows.iter().map(String::as_str).collect();
        let once = align(&lines, Style::Gfm);
        let again: Vec<&str> = once.lines.iter().map(String::as_str).collect();
        prop_assert_eq!(&align(&again, Style::Gfm).lines, &once.lines);
        let pipes = |line: &str| {
            let (lead, cells) = cells(line);
            let mut columns = vec![width(&line[..lead])];
            columns.extend(cells.iter().map(|cell| width(&line[..cell.span.end])));
            columns
        };
        let first = pipes(&once.lines[0]);
        for line in &once.lines {
            prop_assert_eq!(pipes(line), first.clone(), "{:?}", once.lines);
        }
        for (before, after) in lines.iter().zip(&once.lines) {
            let texts = |line: &str| -> Vec<String> {
                cells(line).1.into_iter().map(|cell| line[cell.text].to_owned()).filter(|t| !t.is_empty()).collect()
            };
            let kept = texts(before);
            let now = texts(after);
            // A separator's dashes are redrawn; any other row keeps its text.
            if !kept.iter().all(|t| super::separator(t).is_some()) || kept.is_empty() {
                prop_assert_eq!(kept, now);
            }
        }
    }

    /// A cursor anywhere in a row lands on a character boundary of the aligned row.
    #[test]
    fn a_cursor_lands_on_a_boundary(row in row(), offset in 0usize..40) {
        let offset = row.floor_char_boundary(offset.min(row.len()));
        let out = align(&[row.as_str()], Style::Gfm);
        let new = &out.lines[0];
        let to = follow(&row, offset, &out.starts[0], new.len());
        prop_assert!(new.is_char_boundary(to), "{} in {:?} from {} in {:?}", to, new, offset, row);
    }
}
