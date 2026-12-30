//! Tests of the indentation rules of opam's files (ADR 0378, step 6): text as packages have it reindents to
//! itself, and so does the same text with its indentation taken away.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use super::pass::measure;
use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style, opam};
use crate::display_map::TabWidth;
use crate::rope::Rope;
use crate::test_time::within;

const PACKAGE: &str = r#"synopsis:
  "Tide"
# A comment.
description: """
 kept [
"""
depends: [
  "ocaml" {>= "4.14" &
    with-test}
  # é [
  "dune"
]
build: [
  ["dune" "build"
    "-p" name] {
    with-test
  }
  [
    "a"
  ]
]
available:
  arch != "x86" &
  os != "win32"
url {
  src:
    "a.tgz"
  checksum: [
    "md5=0"
  ]
}
"#;

/// The answers for every line of `text`, asked in one pass.
fn answers(text: &str) -> Vec<Answer> {
    let rope = Rope::from(text);
    let settings = Settings::new(2, Style::Spaces, 8).unwrap();
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let mut budget = Budget::with_limit(rope.len() + lines.len() * LINE_COST + LINE_LOOKBACK);
    let answers = opam(&rope, settings, &lines, &mut budget);
    assert!(!budget.is_spent(), "the budget ran out");
    answers
}

/// `text` with each line that has a column in `answers` moved there, or to the line's start.
fn moved(text: &str, answers: Vec<Answer>, flat: bool) -> String {
    let lines = text.split('\n').zip(answers);
    let lines = lines.map(|(line, answer)| match answer {
        Answer::Column(column) if !measure(line, TabWidth::default()).blank => {
            " ".repeat(if flat { 0 } else { column }) + line.trim_start_matches([' ', '\t'])
        }
        _ => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[test]
fn a_line_goes_two_columns_in_from_the_line_of_its_bracket() {
    assert_eq!(moved(PACKAGE, answers(PACKAGE), false), PACKAGE);
    let flat = moved(PACKAGE, answers(PACKAGE), true);
    assert!(flat.contains("\n\"dune\"\n") && flat.contains("\n kept [\n"));
    assert_eq!(moved(&flat, answers(&flat), false), PACKAGE);
}

#[test]
fn a_new_line_goes_there_too() {
    let column = |text: &str| {
        let at = text.find('|').unwrap();
        let rope = Rope::from(text.replacen('|', "", 1).as_str());
        let settings = Settings::new(2, Style::Spaces, 8).unwrap();
        let line = [Line::New(at)];
        opam(&rope, settings, &line, &mut Budget::with_limit(1 << 20))[0]
    };
    assert_eq!(column("build: [|"), Answer::Column(2));
    // Before a closer it is that one's line.
    assert_eq!(column("build: [|]"), Answer::Column(0));
    assert_eq!(column("build: [\n  [\"a\"|]\n]"), Answer::Column(2));
    assert_eq!(column("build: [\n  \"a\"\n]|"), Answer::Column(0));
    assert_eq!(column("synopsis:|"), Answer::Column(2));
    assert_eq!(column("synopsis: \"a\"|"), Answer::Column(0));
    assert_eq!(column("available: a &|"), Answer::Column(2));
    assert_eq!(column("url {\n  src:|\n}"), Answer::Column(4));
    assert_eq!(column("url {\n  src: \"a\"\n}|"), Answer::Column(0));
    assert_eq!(column("a: \"b|"), Answer::Keep);
    assert_eq!(column("a: [ # [|"), Answer::Column(2));
}

/// A bracket that was forgotten moves nothing past the next top field.
#[test]
fn a_top_field_ends_what_was_left_open() {
    let text = "build: [\n  a\nrun: [\n  b\n]\nc: d";
    assert_eq!(answers(text)[4..], [Answer::Column(0), Answer::Column(0)]);
}

/// 1 MB, as a locked file may have: read once, whatever its depth.
#[test]
fn a_long_file_is_read_in_time() {
    let flat = "depends: [\n  \"a\" {= \"1.0\"}\n]\n".repeat(30_000);
    let deep = "[".repeat(1 << 20);
    let steps = "[\n".repeat(20_000);
    let comment = "(*\n".repeat(20_000);
    for (case, text) in [
        ("flat", flat),
        ("deep", deep),
        ("steps", steps),
        ("comments", comment),
    ] {
        within(Duration::from_secs(5), case, || answers(&text));
    }
}
