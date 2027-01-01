//! Tests of the fields of a buffer (ADR 0384, step 2).
//!
//! Must not depend on: `window` or `editor`.

use proptest::prelude::*;

use super::*;
use crate::buffer::Mode;
use crate::csv::Separator;

fn buffer(text: &str) -> Buffer {
    let mut buffer = Buffer::from_text("t", text);
    assert!(buffer.set_mode(Mode::Csv));
    assert!(buffer.choose_separator(Some(Separator::Comma)));
    buffer
}

/// Each field's text, column and row's start.
fn all(text: &str) -> Vec<(String, usize, usize)> {
    let buffer = buffer(text);
    (buffer.cells(0, usize::MAX).unwrap())
        .map(|cell| (text[cell.range].to_owned(), cell.column, cell.row))
        .collect()
}

#[test]
fn fields_are_given_in_order_with_their_rows() {
    let found = all("a,\"b,\nc\"\r\n\r\n,x\"y,\r\n\n7");
    let expected = [
        ("a", 0, 0),
        ("\"b,\nc\"", 1, 0),
        ("", 0, 12),
        ("x\"y", 1, 12),
        ("", 2, 12),
        ("7", 0, 20),
    ];
    let expected = expected.map(|(text, column, row)| (text.to_owned(), column, row));
    assert_eq!(found, expected);
}

/// The places that going on, or back, from `from` reaches one after another.
fn walk(text: &str, from: usize, on: bool) -> Vec<usize> {
    let buffer = buffer(text);
    let mut reached = Vec::new();
    let mut at = from;
    loop {
        let mut reading = Reading::default();
        let next = if on {
            buffer.field_after(at, 1, &mut reading)
        } else {
            buffer.field_before(at, 1, &mut reading)
        };
        let Some(next) = next else {
            return reached;
        };
        reached.push(next);
        at = next;
    }
}

#[test]
fn going_on_and_back_reaches_each_field_over_blank_lines_and_row_ends() {
    let text = "a,\"b\"\r\n\r\n,c\n";
    // Inside the quotes of `b`.
    assert_eq!(walk(text, 0, true), [3, 9, 10]);
    assert_eq!(walk(text, 10, false), [9, 3, 0]);
    // From inside a field, from its end and from a blank line.
    assert_eq!(walk(text, 5, true), [9, 10]);
    assert_eq!(walk(text, 7, true), [9, 10]);
    assert_eq!(walk(text, 7, false), [3, 0]);
    assert_eq!(walk(text, text.len(), false), [10, 9, 3, 0]);
    let buffer = buffer(text);
    let mut reading = Reading::default();
    assert_eq!(buffer.field_after(0, 3, &mut reading), Some(10));
    assert_eq!(buffer.field_after(0, 4, &mut reading), None);
    assert_eq!(buffer.field_before(10, 2, &mut reading), Some(3));
}

#[test]
fn a_line_that_names_the_separator_is_no_row() {
    let buffer = buffer("sep=,\na,b\n1,2\n");
    let mut reading = Reading::default();
    assert_eq!(buffer.field_after(0, 1, &mut reading), Some(6));
    assert_eq!(buffer.field_before(6, 1, &mut reading), None);
    let here = buffer.column_here(12).unwrap();
    assert_eq!((here.name.as_deref(), here.number), (Some("b"), 2));
    assert_eq!(buffer.column_here(2), None);
}

#[test]
fn a_column_has_its_name_its_number_and_its_values() {
    let text = "店,\"売\t上\"\"\u{202e}高\"\n\"a,\"\"b\",1\nc\n\nd,\"2\",x\n";
    let mut buffer = buffer(text);
    let at = text.find("1").unwrap();
    let here = buffer.column_here(at).unwrap();
    // Nothing in the header that is no character of its own.
    assert_eq!(here.name.as_deref(), Some("売 上\" 高"));
    assert_eq!((here.number, here.of), (2, 2));
    assert_eq!(
        buffer.column_values(at),
        Some((2, vec!["1".to_owned(), "2".to_owned()]))
    );
    assert_eq!(
        buffer.column_values(0).unwrap().1,
        ["a,\"b", "c", "d"].map(str::to_owned)
    );
    // Past the first row's fields it has a number and no name.
    let here = buffer.column_here(text.find('x').unwrap()).unwrap();
    assert_eq!((here.name, here.number, here.of), (None, 3, 2));
    buffer.set_column_names(false);
    assert_eq!(buffer.column_here(at).unwrap().name, None);
    assert_eq!(buffer.column_values(at).unwrap().1.len(), 3);
}

#[test]
fn a_quote_never_closed_reads_no_more_than_a_bound() {
    let buffer = buffer(&format!("a,b\n\"{}", "x,y\n".repeat(2 << 20)));
    let mut reading = Reading::default();
    assert_eq!(buffer.field_after(5, 1, &mut reading), None);
    assert_eq!(buffer.column_here(5).unwrap().number, 1);
}

proptest! {
    /// Many cursors share one reading: each goes where it would alone.
    #[test]
    fn cursors_that_share_a_reading_go_where_each_would_alone(
        text in "[ab,\"\n]{0,60}",
        on: bool,
    ) {
        let buffer = buffer(&text);
        let go = |at, reading: &mut Reading| if on {
            buffer.field_after(at, 1, reading)
        } else {
            buffer.field_before(at, 1, reading)
        };
        let mut shared = Reading::default();
        for at in 0..=text.len() {
            prop_assert_eq!(go(at, &mut shared), go(at, &mut Reading::default()), "{}", at);
        }
    }

    /// The fields agree with what the colours' reader says parts them.
    #[test]
    fn fields_end_where_the_reader_marks_a_separator(text in "[ab,\"\r\n]{0,60}") {
        let buffer = buffer(&text);
        let mut state = crate::csv::State::<b',', false>::default();
        let (mut at, mut marks) = (0, Vec::new());
        for line in text.split_inclusive('\n') {
            state.read(line, |range, token| {
                if token == crate::csv::Token::Mark && &line[range.clone()] == "," {
                    marks.push(at + range.start);
                }
            });
            at += line.len();
        }
        let first = buffer.first_row();
        let ends: Vec<usize> = (buffer.cells(0, usize::MAX).unwrap())
            .map(|cell| cell.range.end)
            .filter(|&end| text[end..].starts_with(','))
            .collect();
        prop_assert_eq!((first, ends), (0, marks));
    }
}
