//! Tests of finding the code in literate Haskell.
//!
//! Must not depend on: anything but the module under test.

use proptest::prelude::*;

use super::{Literate, MOST_RANGES, read};

/// The code of `text`, each range as it reads.
fn code(text: &str) -> Vec<&str> {
    let ranges = read(text).code.into_iter();
    ranges.map(|range| &text[range]).collect()
}

fn marks(text: &str) -> Vec<&str> {
    let ranges = read(text).marks.into_iter();
    ranges.map(|range| &text[range]).collect()
}

#[test]
fn lines_with_a_mark_are_code_from_the_column_behind_it() {
    let text = "Prose.\n\n> f 0 = 1\n>\n>   where\n\nAnd > this (\n\n>g = 2\n> h";
    assert_eq!(code(text), ["f 0 = 1\n", "\n", "  where\n", "g = 2\n", "h"]);
    assert_eq!(marks(text), [">"; 5]);
}

#[test]
fn a_tab_behind_the_mark_is_indentation_unless_the_first_code_has_one() {
    assert_eq!(code("> f = do\n>\ta\n"), ["f = do\n", "\ta\n"]);
    assert_eq!(
        code(">\n>\tf = do\n>\t  a\n> b"),
        ["\n", "f = do\n", "  a\n", "b"]
    );
}

#[test]
fn a_block_after_code_with_a_mark_is_read_from_the_same_column() {
    let block = "\\begin{code}\n\n  f = do\n    a\n b\n\\end{code}\n> g\n";
    let text = format!("> e\n{block}");
    assert_eq!(code(&text), ["e\n", "f = do\n", "  a\n", "b\n", "g\n"]);
    assert_eq!(code(block)[0], "\n  f = do\n    a\n b\n");
    // As in a file that the compiler refuses.
    assert_eq!(code("> e\n\\begin{code}\nf\n  g\n"), ["e\n", "f\n  g\n"]);
}

#[test]
fn a_block_is_one_range_and_a_mark_in_it_is_code() {
    let text = "a\n\\begin{code}\nf = 1\n\n> g\n\\end{code} b\n> h\n";
    assert_eq!(code(text), ["f = 1\n\n> g\n", "h\n"]);
    assert_eq!(marks(text), ["\\begin{code}", "\\end{code}", ">"]);
}

#[test]
fn a_block_that_nothing_ends_holds_the_rest() {
    assert_eq!(code("\\begin{code}\nf\n> g"), ["f\n> g"]);
    assert_eq!(code("\\begin{code}"), [""; 0]);
    assert_eq!(code("\\begin{code}\n\\end{code}\n"), [""; 0]);
}

#[test]
fn blanks_alone_at_the_end_of_an_indented_block_are_no_code_yet() {
    for blanks in ["", " ", "  "] {
        let text = format!("> e\n\\begin{{code}}\n  f\n{blanks}");
        assert_eq!(code(&text), ["e\n", "f\n"], "{blanks:?}");
    }
    assert_eq!(code("> e\n\\begin{code}\n  f\n   "), ["e\n", "f\n", " "]);
}

#[test]
fn a_mark_counts_at_the_lines_start_alone() {
    assert_eq!(code(" > a\n \\begin{code}\nb\n\\end{code}\n"), [""; 0]);
    assert_eq!(code("\\begin{verbatim}\n\\begin{codes}\n"), [""; 0]);
    assert_eq!(read(""), Literate::default());
    // A mark with nothing behind it at the text's end is no code yet.
    assert_eq!((code(">"), marks(">")), (vec![], vec![">"]));
    assert_eq!(code("> "), [""; 0]);
    assert_eq!(code("> f\r\n>\r\n"), ["f\r\n", "\r\n"]);
}

#[test]
fn what_follows_the_most_ranges_is_prose() {
    let text = "> a\n".repeat(MOST_RANGES + 10);
    let found = read(&text);
    assert_eq!(found.code.len(), MOST_RANGES);
    assert_eq!(found.marks.len(), MOST_RANGES);
    // A block costs one, however long it is.
    let text = format!("\\begin{{code}}\n{}", "a\n".repeat(MOST_RANGES * 2));
    assert_eq!(read(&text).code.len(), 1);
}

proptest! {
    /// Code and marks are in order and apart, on characters' bounds, and each range of code but the last ends its line.
    #[test]
    fn prop_ranges_are_in_order_and_apart(
        lines in prop::collection::vec("(> |>|>\t|\\\\begin\\{code\\}|\\\\end\\{code\\}|)[aé >]{0,4}(\r?\n)?", 0..20)
    ) {
        let text = lines.concat();
        let found = read(&text);
        for ranges in [&found.code, &found.marks] {
            prop_assert!(ranges.iter().all(|range| range.start < range.end && text.get(range.clone()).is_some()));
            prop_assert!(ranges.windows(2).all(|pair| pair[0].end <= pair[1].start));
        }
        for range in &found.code {
            prop_assert!(range.end == text.len() || text[..range.end].ends_with('\n'));
            let marks = found.marks.iter();
            prop_assert!(marks.clone().all(|mark| mark.end <= range.start || range.end <= mark.start));
        }
    }
}
