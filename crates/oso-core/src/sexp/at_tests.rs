//! Tests of [`sexp_at`]: where the expression at a place starts and ends, when there is none, and
//! its budget (ADR 0116, "Actions on an expression, as amended").
//!
//! Must not depend on: `editor` or `command`; these run on text alone.

use super::tests::{display, highlights};
use super::*;
use crate::syntax::Highlight;

/// What [`sexp_at`] takes at the `|` of `case`, with `parts` as [`highlights`] has them.
fn taken_at(case: &str, parts: &[(&str, Highlight)]) -> Result<Option<String>, ScanError> {
    let offset = case.find('|').unwrap();
    let text = case.replacen('|', "", 1);
    let display = display(&text);
    let highlights = highlights(&text, parts);
    let highlights = (!parts.is_empty()).then_some(&highlights);
    let syntax = Syntax::new(&display, highlights, Table::Rust);
    let found = sexp_at(&syntax, offset, &mut WalkBudget::new())?;
    Ok(found.map(|range| text[range].to_owned()))
}

#[test]
fn the_sexp_at_a_place_starts_on_its_line_and_leaves_the_blanks_before_it() {
    let some = |text: &str| Ok(Some(text.to_owned()));
    assert_eq!(taken_at("|one two", &[]), some("one"));
    assert_eq!(taken_at("o|ne two", &[]), some("ne"), "the rest of a word");
    assert_eq!(taken_at("|(a [b]\n c) d", &[]), some("(a [b]\n c)"));
    assert_eq!(taken_at("|&x, y", &[]), some("&x"));
    assert_eq!(taken_at("|\t  one two", &[]), some("one"), "an indent");
    assert_eq!(taken_at("one|\u{3000}漢字 x", &[]), some("漢字"));
    for none in ["one|\ntwo", "one|  \r\ntwo", "one|;\ntwo", "one|", "one| ;"] {
        assert_eq!(taken_at(none, &[]), Ok(None), "{none:?}");
    }
    assert_eq!(
        taken_at("(a|) b", &[]),
        Err(ScanError::EndsPrematurely),
        "a closer"
    );
    assert_eq!(taken_at("|(a b", &[]), Err(ScanError::Unbalanced));
    // A closer on a later line is not at the place.
    assert_eq!(taken_at("(a|\n) b", &[]), Ok(None));
}

#[test]
fn the_sexp_at_a_place_reads_strings_and_comments_as_the_highlights_say() {
    let parts = [
        ("\"a\nb\"", Highlight::String),
        ("// c d", Highlight::Comment),
    ];
    let some = |text: &str| Ok(Some(text.to_owned()));
    assert_eq!(
        taken_at("|\"a\nb\" // c d\ne", &parts),
        some("\"a\nb\""),
        "over two lines"
    );
    assert_eq!(taken_at("\"|a\nb\" // c d\ne", &parts), some("a"));
    assert_eq!(taken_at("\"a|\nb\" // c d\ne", &parts), Ok(None));
    assert_eq!(taken_at("\"a\nb\" // |c d\ne", &parts), some("c"));
    assert_eq!(
        taken_at("\"a\nb\" |// c d\ne", &parts),
        Ok(None),
        "a comment is passed, and what follows is on a later line"
    );
}

#[test]
fn the_sexp_at_a_place_is_read_within_the_budget() {
    for text in [" ".repeat(1 << 24), format!("({})", "a ".repeat(1 << 23))] {
        let display = display(&text);
        let syntax = Syntax::new(&display, None, Table::Rust);
        let found = sexp_at(&syntax, 0, &mut WalkBudget::new());
        assert_eq!(found, Err(ScanError::TooFar));
    }
}
