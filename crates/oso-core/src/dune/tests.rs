//! Tests of the reader of dune's files (ADR 0378, step 6).
//!
//! Must not depend on: anything but the reader.

use std::time::Duration;

use proptest::prelude::*;

use super::{Stanza, State, Token, without_comments};
use crate::test_time::within;

const PROJECT: &str = r#"(lang dune 3.0) ; which dune
; (a comment)
(library
 (name tide)
 (flags (:standard -w +a-4 "a \"%{x}\" b"))
 (enabled_if
  (<> %{profile} "re
le;a)se")))

(rule
 (targets a.ml
  b.ml)
 (action
  (with-stdout-to %{targets}
   (echo "\| let a = "%{version}" )
         "\> let b = "%{raw}" ;
         ))))
(copy_files# src/*.ml)
"#;

/// Each piece's text, and what it is.
fn pieces(text: &str) -> Vec<(&str, Token)> {
    let mut state = State::default();
    let mut found = Vec::new();
    for line in text.split_inclusive('\n') {
        state.read(line, |range, token| found.push((&line[range], token)));
    }
    found
}

/// Each stanza's name and text.
fn stanzas(text: &str) -> Vec<(&str, &str)> {
    let mut state = State::default();
    let (mut open, mut found) = (Vec::new(), Vec::new());
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        state.read_stanzas((start, line), &mut open, |ended| found.push(ended));
        start += line.len();
    }
    let parts = |of: Stanza| (&text[of.name], &text[of.range]);
    found.into_iter().chain(open).map(parts).collect()
}

#[test]
fn each_piece_is_what_it_is() {
    use Token::*;
    assert_eq!(
        pieces(PROJECT),
        [
            ("lang", Keyword),
            ("; which dune", Comment),
            ("; (a comment)", Comment),
            ("library", Keyword),
            ("name", Field),
            ("flags", Field),
            (":standard", Constant),
            (r#""a \""#, String),
            ("%{x}", Variable),
            (r#"\" b""#, String),
            ("enabled_if", Field),
            ("%{profile}", Variable),
            ("\"re", String),
            ("le;a)se\"", String),
            ("rule", Keyword),
            ("targets", Field),
            ("action", Field),
            ("with-stdout-to", Field),
            ("%{targets}", Variable),
            ("echo", Field),
            (r#""\| let a = ""#, String),
            ("%{version}", Variable),
            ("\" )", String),
            (r#""\> let b = "%{raw}" ;"#, String),
            ("copy_files#", Keyword),
        ]
    );
}

#[test]
fn odd_words_and_variables() {
    use Token::*;
    assert_eq!(
        pieces(r"(a lib%{x}b%{y} %{open (b) \%{c} %d})"),
        [
            ("a", Keyword),
            ("%{x}", Variable),
            ("%{y}", Variable),
            ("b", Field)
        ]
    );
    // The first element is a string or a list, or stands on a line of its own.
    assert_eq!(pieces("(\"a\" b)"), [("\"a\"", String)]);
    assert_eq!(pieces("((a b))"), [("a", Field)]);
    assert_eq!(pieces("(\n a\n (\n  b))"), [("a", Keyword), ("b", Field)]);
    assert_eq!(pieces("a é ; é\r\n"), [("; é", Comment)]);
}

#[test]
fn a_stanza_is_named_by_its_first_word_and_the_element_after_it() {
    let found = stanzas(PROJECT);
    let names: Vec<_> = found.iter().map(|one| one.0).collect();
    assert_eq!(
        names,
        [
            "lang dune 3.0",
            "library\n (name tide)",
            "rule\n (targets a.ml\n  b.ml)",
            "copy_files# src/*.ml"
        ]
    );
    assert_eq!(found[0].1, "(lang dune 3.0)");
    assert!(found[1].1.starts_with("(library") && found[1].1.ends_with("se\")))"));
    let name = |text| stanzas(text)[0].0;
    assert_eq!(name("(a)"), "a");
    assert_eq!(name("(a b ; c\n d)"), "a b");
    assert_eq!(name("(a b (c))"), "a b");
    assert_eq!(name("(a \"b\nc\" d)"), "a \"b\nc\" d");
    assert_eq!(name("((a))"), "");
}

#[test]
fn a_shown_name_has_no_comment() {
    let text = "(rule ; (a\n ; b\n (alias \"c ; d\n;\" e)) ; f";
    let name = stanzas(text)[0].0;
    assert_eq!(name, "rule ; (a\n ; b\n (alias \"c ; d\n;\" e)");
    assert_eq!(without_comments(name), "rule \n \n (alias \"c ; d\n;\" e)");
}

/// A bracket that is not closed spoils its own stanza alone.
#[test]
fn a_bracket_at_the_lines_start_is_a_stanzas() {
    let text = "(library\n (name a)\n; b\n(test\n (name c))\n";
    assert_eq!(
        stanzas(text),
        [
            ("library\n (name a)", "(library\n (name a)"),
            ("test\n (name c)", "(test\n (name c))"),
        ]
    );
    assert_eq!(pieces(text)[3], ("test", Token::Keyword));
    // One closed too often.
    assert_eq!(stanzas("(a))\n (b c)")[1], ("b c", "(b c)"));
}

/// 1 MB, as a generated file may have, in many stanzas or in one line.
#[test]
fn a_long_file_is_read_in_time() {
    let flat = "(rule\n (targets a.ml)\n (action (run b %{deps})))\n".repeat(20_000);
    let line = "(a \"%{".repeat(150_000);
    for (case, text) in [("flat", flat), ("one line", line)] {
        let read = || (pieces(&text).len(), stanzas(&text).len());
        within(Duration::from_secs(5), case, read);
    }
}

proptest! {
    /// The pieces are in the line, ascending and apart, and a stanza's name is in it.
    #[test]
    fn prop_pieces_ascend_and_names_are_inside(text in "[a(); \"\\\\|>%{}:é\n\r]{0,60}") {
        let mut state = State::default();
        for line in text.split_inclusive('\n') {
            let mut end = 0;
            state.read(line, |range, _| {
                assert!(end <= range.start && range.start < range.end);
                assert!(line.get(range.clone()).is_some());
                end = range.end;
            });
        }
        let mut state = State::default();
        let (mut open, mut found, mut start) = (Vec::new(), Vec::new(), 0);
        for line in text.split_inclusive('\n') {
            state.read_stanzas((start, line), &mut open, |ended| found.push(ended));
            start += line.len();
        }
        found.append(&mut open);
        for one in found {
            prop_assert!(one.range.start <= one.name.start && one.name.end <= one.range.end);
            prop_assert!(text.get(one.range).is_some() && text.get(one.name).is_some());
        }
    }
}
