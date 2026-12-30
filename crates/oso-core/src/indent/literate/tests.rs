//! Tests of the rules in a literate file (ADR 0375, step 7): that they are Haskell's over the code alone, wherever
//! the copy starts, and that prose keeps its indentation.
//!
//! Must not depend on: `buffer` or `editor`, as the module it tests.

use super::*;

/// `text` with each line's answer as [`Line::Row`] before it: a column, or `.` for none.
fn rows(text: &str) -> String {
    let rope = Rope::from(text);
    let lines: Vec<Line> = (0..text.lines().count()).map(Line::Row).collect();
    let answers = answers(&rope, Settings::default(), &lines, &mut Budget::new());
    (answers.iter())
        .map(|answer| match answer {
            Answer::Column(column) => column.to_string(),
            Answer::Keep => ".".to_owned(),
        })
        .collect()
}

fn new_line(text: &str) -> Answer {
    let rope = Rope::from(text);
    let line = [Line::New(text.len())];
    answers(&rope, Settings::default(), &line, &mut Budget::new())[0]
}

#[test]
fn prose_keeps_its_indentation_and_code_has_haskells() {
    assert_eq!(rows("A text.\n\n> f = do\n>\n  indented\n"), "...4.");
    assert_eq!(rows("\\begin{code}\nf = do\n\n\\end{code}\n\n"), "..4..");
}

#[test]
fn a_new_line_goes_where_the_code_before_leaves_it() {
    for (text, column) in [
        ("> f = do", 4),
        (">f = do", 4),
        (">\tf = do", 4),
        ("\\begin{code}\nf = do", 4),
        // Prose between is no code, whatever it opens.
        ("> f = do\n\nAnd (then \"so:\n\n>     a", 4),
        ("> f = a\n\n\\begin{code}\ng = do", 4),
        // Prose goes on with its own line's.
        ("> f = do\n\n  prose do", 2),
        ("\\begin{code}\nf = do\n\\end{code}\nprose", 0),
    ] {
        assert_eq!(new_line(text), Answer::Column(column), "{text:?}");
    }
}

#[test]
fn a_block_that_starts_before_the_copy_is_code() {
    let long = "a = b\n".repeat(LINE_LOOKBACK / 3);
    let text = format!("\\begin{{code}}\n{long}f = do\n\n\\end{{code}}\n> g = do");
    let rope = Rope::from(text.as_str());
    let end = rope.line_start(rope.line_count() - 1);
    let row = rope.offset_to_point(end).row - 2;
    // Nothing after the line says that it is in a block, so it is not known.
    assert_eq!(is_code(&rope, &[row], &mut Budget::new()), [false]);
    // With the block's end in the copy, it is.
    let code = is_code(&rope, &[row, row + 1, row + 2], &mut Budget::new());
    assert_eq!(code, [true, false, true]);
    assert_eq!(new_line(&text), Answer::Column(4));
}

#[test]
fn places_far_apart_have_a_copy_each_within_one_budget() {
    let prose = "A line of prose.\n".repeat(LINE_LOOKBACK / 8);
    let text = format!("> f = do\n> a\n{prose}> g = do\n> b\n");
    let rope = Rope::from(text.as_str());
    let rows = [1, rope.line_count() - 2];
    let mut budget = Budget::new();
    let far = places(&rope, Settings::default(), &rows, &mut budget);
    for place in far {
        assert_eq!(place.unwrap().stops[0], 4);
    }
    assert!(!budget.is_spent());
    let mut none = Budget::with_limit(8);
    assert_eq!(
        places(&rope, Settings::default(), &rows, &mut none),
        [None, None]
    );
    assert!(none.is_spent());
}
