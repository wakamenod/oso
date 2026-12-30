//! Tests of the reader of opam's files (ADR 0378, step 6).
//!
//! Must not depend on: anything but the reader.

use std::time::Duration;

use proptest::prelude::*;

use super::{Item, State, Token};
use crate::test_time::within;

const PACKAGE: &str = r#"opam-version: "2.0" # which opam
(* a (* nested *) "comment
 url { *)
synopsis:
  "Tide tables \"%{name}%\" x"
description: """
A "table": # of
tides"""
depends: [
  "ocaml" {>= "4.14" & with-test}
  "dune"
]
available: arch != "x86" & ocaml:native = true
url {
  src: "a.tgz"
checksum: ["md5=%{x"]
}
extra-source "x.patch" { src: "b" }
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

/// Each item's name and text.
fn items(text: &str) -> Vec<(&str, &str)> {
    let mut state = State::default();
    let (mut open, mut found) = (Vec::new(), Vec::new());
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        state.read_items((start, line), &mut open, |ended| found.push(ended));
        start += line.len();
    }
    let parts = |of: Item| (&text[of.name], &text[of.range]);
    found.into_iter().chain(open).map(parts).collect()
}

#[test]
fn each_piece_is_what_it_is() {
    use Token::*;
    assert_eq!(
        pieces(PACKAGE),
        [
            ("opam-version", Field),
            ("\"2.0\"", String),
            ("# which opam", Comment),
            ("(* a (* nested *) \"comment", Comment),
            (" url { *)", Comment),
            ("synopsis", Field),
            (r#""Tide tables \""#, String),
            ("%{name}%", Variable),
            (r#"\" x""#, String),
            ("description", Field),
            ("\"\"\"", String),
            ("A \"table\": # of", String),
            ("tides\"\"\"", String),
            ("depends", Field),
            ("\"ocaml\"", String),
            ("\"4.14\"", String),
            ("\"dune\"", String),
            ("available", Field),
            ("\"x86\"", String),
            ("true", Constant),
            ("url", Keyword),
            ("src", Field),
            ("\"a.tgz\"", String),
            ("checksum", Field),
            ("\"md5=%{x\"", String),
            ("extra-source", Keyword),
            ("\"x.patch\"", String),
            ("src", Field),
            ("\"b\"", String),
        ]
    );
    // Neither is a field: an update of the environment, and a package's variable.
    assert_eq!(pieces("[PATH := a]\nfoo:bar"), []);
    assert_eq!(pieces("(*) a *) b: é # é\r\n").len(), 3);
}

#[test]
fn sections_and_top_fields_are_the_items() {
    let found = items(PACKAGE);
    let names: Vec<_> = found.iter().map(|one| one.0).collect();
    assert_eq!(
        names,
        [
            "opam-version",
            "synopsis",
            "description",
            "depends",
            "available",
            "url",
            "extra-source \"x.patch\""
        ]
    );
    assert_eq!(found[0].1, "opam-version: \"2.0\"");
    assert!(found[3].1.ends_with("\"dune\"\n]"));
    assert!(found[5].1.ends_with("x\"]\n}"));
}

/// A bracket that is not closed spoils its own item alone.
#[test]
fn an_item_at_the_lines_start_is_a_top_one() {
    let text = "build: [\n  a\nrun: b\n";
    assert_eq!(items(text), [("build", "build: [\n  a"), ("run", "run: b")]);
    let text = "build: [\nurl {\n}\n";
    assert_eq!(items(text), [("build", "build: ["), ("url", "url {\n}")]);
}

/// 1 MB: many lines as a locked file has, one line, and comments that never close or nest deep.
#[test]
fn a_long_file_is_read_in_time() {
    let flat = "depends: [\n  \"a\" {= \"1.%{b}%\"}\n]\n".repeat(30_000);
    let list = format!("depends: [\n{}]\n", "  \"a\" {= \"1.0\"}\n".repeat(60_000));
    for (case, text) in [
        ("flat", flat),
        ("list", list),
        ("one line", "a \"%{\\".repeat(170_000)),
        ("words", "a:b ".repeat(260_000)),
        ("blanks", format!("a{}{{", " ".repeat(1 << 20))),
        ("comments", "(*".repeat(1 << 19)),
        ("comments over lines", "(*\n".repeat(1 << 18)),
        ("open comment", format!("(*{}", "a: b\n".repeat(200_000))),
    ] {
        let read = || (pieces(&text).len(), items(&text).len());
        within(Duration::from_secs(5), case, read);
    }
}

proptest! {
    /// The pieces are in the line, ascending and apart, and an item's name is in it.
    #[test]
    fn prop_pieces_ascend_and_names_are_inside(text in "[a:(){}*\"\\\\%#é\n\r ]{0,60}") {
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
            state.read_items((start, line), &mut open, |ended| found.push(ended));
            start += line.len();
        }
        found.append(&mut open);
        for one in found {
            prop_assert!(one.range.start <= one.name.start && one.name.end <= one.range.end);
            prop_assert!(text.get(one.range).is_some() && text.get(one.name).is_some());
        }
    }
}
