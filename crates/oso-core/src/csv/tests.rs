//! Tests of the reader of text in columns and of the guess of its separator (ADR 0384).
//!
//! Must not depend on: a buffer; these read lines.

use proptest::prelude::*;

use super::Token::{Header, Mark, Names, Number};
use super::*;

/// What `text` is, piece by piece, each with its text.
fn pieces<const SEPARATOR: u8, const HEADER: bool>(text: &str) -> Vec<(&str, Token)> {
    let mut state = State::<SEPARATOR, HEADER>::default();
    let mut found = Vec::new();
    for line in text.split_inclusive('\n') {
        state.read(line, |range, token| found.push((&line[range], token)));
    }
    found
}

/// The same but for the separators and quotes.
fn fields<const SEPARATOR: u8>(text: &str) -> Vec<(&str, Token)> {
    let mut found = pieces::<SEPARATOR, true>(text);
    found.retain(|(_, token)| *token != Mark);
    found
}

#[test]
fn the_first_row_names_the_columns_and_the_others_have_numbers() {
    assert_eq!(
        pieces::<b',', true>("店,\"a\"\"b\"\r\n\r\n渋谷店,12\r\nx,\"1,980\"\n"),
        [
            ("店", Header),
            (",", Mark),
            ("\"", Mark),
            ("a\"\"b", Header),
            ("\"", Mark),
            (",", Mark),
            ("12", Number),
            (",", Mark),
            ("\"", Mark),
            ("1,980", Number),
            ("\"", Mark),
        ]
    );
    assert_eq!(
        pieces::<b',', false>("12,a\n"),
        [("12", Number), (",", Mark)]
    );
}

#[test]
fn a_quoted_field_goes_on_over_lines_with_its_separators() {
    let text = "a,\"b\n\nc, 1\",d\n1,\"2\n3,4\n5\",6\n";
    assert_eq!(
        fields::<b','>(text),
        [
            ("a", Header),
            ("b", Header),
            ("c, 1", Header),
            ("d", Header),
            ("1", Number),
            ("6", Number),
        ]
    );
}

#[test]
fn a_quote_that_starts_no_field_is_a_character() {
    assert_eq!(
        fields::<b','>("a\n5\" pipe,7\n \"8\",9\n"),
        [("a", Header), ("7", Number), ("9", Number)]
    );
    // One that is never closed takes the rest, and what follows a closing one is the field's.
    assert_eq!(fields::<b','>("a\n\"b,1\n2,3\n"), [("a", Header)]);
    assert_eq!(
        fields::<b','>("\"a\"b,c\n\"1\"2,3\n"),
        [
            ("a", Header),
            ("b", Header),
            ("c", Header),
            ("1", Number),
            ("3", Number)
        ]
    );
}

#[test]
fn a_first_line_may_name_the_separator() {
    assert_eq!(
        fields::<b';'>("sep=;\r\na;b\r\n1;2\r\n"),
        [
            ("sep=;", Names),
            ("a", Header),
            ("b", Header),
            ("1", Number),
            ("2", Number)
        ]
    );
    // Only the first.
    assert_eq!(
        fields::<b';'>("a\nsep=;\n"),
        [("a", Header)],
        "a row with an empty field"
    );
}

#[test]
fn numbers_are_amounts() {
    for text in [
        "0",
        "12",
        "-3.5",
        "+4",
        ".5",
        "5.",
        "1,234,567",
        "1,234.50",
        "12%",
        " 7 ",
        "1e-6",
        "0.5",
    ] {
        for separator in [b',', b';'] {
            assert!(number::is_number(text.as_bytes(), separator), "{text}");
        }
    }
    for text in [
        "",
        " ",
        "-",
        ".",
        "%",
        "007",
        "090-1234-5678",
        "2026-12-01",
        "1,23",
        "1234,567",
        "12a",
        "1e",
        "1.2.3",
        "１２",
        "=1+1",
        "NaN",
    ] {
        assert!(!number::is_number(text.as_bytes(), b','), "{text}");
    }
    // Between semicolons a comma may be the point.
    for text in ["0,5", "-12,25", "1.234,5", "1.234.567,8", "1,5%"] {
        assert!(number::is_number(text.as_bytes(), b';'), "{text}");
        assert!(!number::is_number(text.as_bytes(), b','), "{text}");
    }
    for text in ["1,2,3", "007,5", "1.23,4,5", "12.3.4", ","] {
        assert!(!number::is_number(text.as_bytes(), b';'), "{text}");
    }
}

#[test]
fn the_separator_is_the_one_most_rows_agree_on() {
    use Separator::{Bar, Comma, Semicolon, Tab};
    for (text, expected) in [
        ("a,b\n1,2\n", Some(Comma)),
        ("a;b\n1,5;2,5\n", Some(Semicolon)),
        ("a\tb\n1,5\t2,5\n", Some(Tab)),
        ("a|b\n1|2\n", Some(Bar)),
        ("a,b\n\"1;2\",3\n\"4;\n5\",6\n", Some(Comma)),
        ("SEP=|\na,b\n1,2\n", Some(Bar)),
        // Most rows are enough.
        ("a,b\n1,2\n3\n4,5\n", Some(Comma)),
        // What is being typed.
        ("name,", Some(Comma)),
        // None: one column, prose, a title over the table, nothing.
        ("a\nb\nc\n", None),
        // Short tables with notes below, without empty last fields, or with blanks after the commas.
        (
            "a,b,c\n1,2,3\n4,5,6\n7,8,9\nThe shop\nWith tax\n",
            Some(Comma),
        ),
        ("a,b,c\n1,2,3\n4,5\n6,7,8\n9,1\n", Some(Comma)),
        ("a, b\n1, 2\n3, 4\n", Some(Comma)),
        ("a;b\n1;2\n3;4\nnote\nnote\n", Some(Semicolon)),
        // A letter, most of whose lines have one comma.
        (
            "Dear all,\n\nwe move in spring, and need help with boxes, shelves and a sign.\nIt opens in \
             April, we think.\nBring gloves, please.\nUntil then\n",
            None,
        ),
        ("Dear all,\nwe met, as said, on Monday.\nThe end.\n", None),
        ("Sales\na,b\n1,2\n", None),
        ("", None),
        ("\n\n", None),
    ] {
        assert_eq!(guess(text, true), expected, "{text:?}");
    }
}

#[test]
fn a_row_that_is_cut_off_says_nothing() {
    assert_eq!(guess("a,b\n1,2,3,4", false), Some(Separator::Comma));
    assert_eq!(guess("a,b", false), None);
    assert_eq!(guess("a,\"b\nc", false), None);
    assert_eq!(guess("a,\"b\nc", true), Some(Separator::Comma));
}

proptest! {
    /// Any text: the pieces are in order, apart, in the line and on characters, and reading a line
    /// depends on the state before it alone.
    #[test]
    fn pieces_are_in_order_and_on_characters(text in "[a1,;\"\\n\\r é店=.-]{0,80}") {
        let mut state = State::<b',', true>::default();
        for line in text.split_inclusive('\n') {
            let (mut end, mut same) = (0, Vec::new());
            let mut again = state;
            state.read(line, |range, token| {
                assert!(range.start >= end && range.start < range.end, "{line:?}");
                end = range.end;
                assert!(!line[range.clone()].contains('\n'));
                same.push((range, token));
            });
            let mut other = Vec::new();
            again.read(line, |range, token| other.push((range, token)));
            prop_assert_eq!(same, other);
            prop_assert_eq!(state, again);
        }
    }

    /// A table written by RFC 4180's rules is guessed, whatever its fields hold.
    #[test]
    fn a_table_as_the_rules_write_it_is_guessed(
        rows in prop::collection::vec(prop::collection::vec("[a-c1,;|\\t\"\\n]{0,6}", 3), 2..8),
        at in 0..4usize,
    ) {
        let separator = Separator::ALL[at];
        let quoted = |field: &String| format!("\"{}\"", field.replace('"', "\"\""));
        let line = |row: &Vec<String>| {
            let fields: Vec<_> = row.iter().map(quoted).collect();
            fields.join(&char::from(separator.byte()).to_string()) + "\r\n"
        };
        let text: String = rows.iter().map(line).collect();
        prop_assert_eq!(guess(&text, true), Some(separator));
    }
}
