//! Tests of what a row of a run's errors says (ADR 0361, step 2), on what the tools wrote.
//!
//! Must not depend on: the UI thread, threads or the file system.

use oso_core::editor::RunText;
use oso_core::rope::Rope;

use super::super::read::Reader;
use super::*;

/// What each place's row says.
fn rows(text: &str) -> Vec<String> {
    let mut out = RunText::default();
    Reader::default().read(text, &mut out);
    let text = Rope::from(out.text.as_str());
    out.places.iter().map(|place| said(&text, place)).collect()
}

#[test]
fn a_row_says_the_rest_of_its_line_or_the_line_that_heads_it() {
    let text = "error[E0308]: mismatched types\n  --> src/a.rs:3:5\n   |\n\
        src/b.c:2:3: error: expected ';'\n";
    assert_eq!(
        rows(text),
        ["error[E0308]: mismatched types", "error: expected ';'"]
    );
    let text = "thread 'main' (4) panicked at m.rs:1:30:\nindex out of bounds\nmore\n";
    assert_eq!(rows(text), ["index out of bounds"]);
}

#[test]
fn a_call_s_row_says_what_failed_after_it_in_python_and_before_it_elsewhere() {
    let python = "Traceback (most recent call last):\n\
        \x20 File \"a.py\", line 7, in test\n    f()\n\
        \x20 File \"b.py\", line 2, in f\n    return int(x)\n\
        ValueError: invalid literal\n";
    assert_eq!(rows(python), ["ValueError: invalid literal"; 2]);
    let node = "TypeError: no 'z'\n    at price (/w/cart.js:1:32)\n    at run (/w/a.js:2:18)\n";
    assert_eq!(rows(node), ["TypeError: no 'z'"; 2]);
}

#[test]
fn a_row_of_text_that_is_gone_says_nothing_and_a_long_line_is_cut() {
    let mut out = RunText::default();
    Reader::default().read("a.c:1: error\n", &mut out);
    let mut place = out.places.remove(0);
    assert_eq!(said(&Rope::from("short"), &place), "", "past its end");
    place.range = None;
    assert_eq!(said(&Rope::from(out.text.as_str()), &place), "");
    let long = format!("a.c:1: {}\n", "é\u{202e}".repeat(5000));
    let row = rows(&long).remove(0);
    assert!(row.chars().count() <= MAX_SHOWN + 1 && !row.contains('\u{202e}'));
}
