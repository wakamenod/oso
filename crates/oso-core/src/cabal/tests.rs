//! Tests of the reader of `.cabal` files and `cabal.project` (ADR 0375, step 6).
//!
//! Must not depend on: anything but the reader.

use std::time::Duration;

use proptest::prelude::*;

use super::{Section, State, Token};
use crate::test_time::costs_its_length;

const PACKAGE: &str = "\
cabal-version: 3.0
-- A comment.
Name : app
description:
  library: no field here
  -- a comment in it
    \"quoted\" and \"open

common shared
  ghc-options: -Wall \"-with-rtsopts=-N \\\"x\\\"\"

library
  import: shared
  if os(windows) && !flag(true) || false
    build-depends: Win32
  else
    build-depends: unix

-- Of the next.
Test-Suite spec
  main-is: Spec.hs
";

/// Each piece's text, and what it is.
fn pieces(text: &str) -> Vec<(&str, Token)> {
    let mut state = State::default();
    let mut found = Vec::new();
    for line in text.split_inclusive('\n') {
        state.read(line, |range, token| found.push((&line[range], token)));
    }
    found
}

/// Each section's name and text.
fn sections(text: &str) -> Vec<(&str, &str)> {
    let mut state = State::default();
    let (mut open, mut found) = (Vec::new(), Vec::new());
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        state.read_sections((start, line), &mut open, |ended| found.push(ended));
        start += line.len();
    }
    let parts = |of: Section| (&text[of.name], &text[of.range]);
    found.into_iter().chain(open).map(parts).collect()
}

#[test]
fn each_piece_of_a_package_is_what_it_is() {
    use Token::*;
    assert_eq!(
        pieces(PACKAGE),
        [
            ("cabal-version", Field),
            ("-- A comment.", Comment),
            ("Name", Field),
            ("description", Field),
            ("-- a comment in it", Comment),
            ("\"quoted\"", String),
            ("common", Keyword),
            ("shared", Name),
            ("ghc-options", Field),
            (r#""-with-rtsopts=-N \"x\"""#, String),
            ("library", Keyword),
            ("import", Keyword),
            ("if", Keyword),
            ("os", Asked),
            ("flag", Asked),
            ("false", Constant),
            ("build-depends", Field),
            ("else", Keyword),
            ("build-depends", Field),
            ("-- Of the next.", Comment),
            ("Test-Suite", Keyword),
            ("spec", Name),
            ("main-is", Field),
        ]
    );
}

#[test]
fn a_projects_file_is_read_too() {
    use Token::*;
    assert_eq!(
        pieces(
            "packages: .\n  sub/\npackage app\n  tests: True\nconstraints: a -- b\nlibrary.x\npackage: a\n"
        ),
        [
            ("packages", Field),
            ("package", Keyword),
            ("app", Name),
            ("tests", Field),
            ("constraints", Field),
            ("package", Field),
        ]
    );
}

#[test]
fn a_section_lasts_to_its_last_line_that_is_no_comment() {
    let found = sections(PACKAGE);
    let names: Vec<_> = found.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["common shared", "library", "Test-Suite spec"]);
    assert!(found[1].1.ends_with("build-depends: unix"));
    assert_eq!(found[2].1, "Test-Suite spec\n  main-is: Spec.hs");
    // A field of the file's own ends one.
    let found = sections("flag a\n  default: False\nextra: b\nlibrary {\n}\n");
    assert_eq!(
        found,
        [
            ("flag a", "flag a\n  default: False"),
            ("library", "library {")
        ]
    );
}

/// A crafted line costs its length.
#[test]
fn long_lines_cost_their_length() {
    for part in [
        "if os(", "if true ", "a: \"", "a: \\\"", "library ", "a", " ", "é",
    ] {
        for before in ["", "if ", "a: "] {
            let line = |by: usize| before.to_owned() + &part.repeat((1 << 20) / part.len() / by);
            costs_its_length(Duration::from_secs(1), (before, part), line, |line| {
                State::default().read(line, |_, _| {});
            });
        }
    }
}

proptest! {
    /// Pieces are apart, ascending, never empty and on characters; so are sections, which hold their names.
    #[test]
    fn prop_pieces_and_sections_are_apart(
        lines in prop::collection::vec(
            "( {0,3})(library|flag|if|else|name|import|--|)( |:|\\{|\\(|)([a-zé\"\\\\ :(){}-]{0,12})(\r|)",
            0..12,
        )
    ) {
        let text = lines.join("\n");
        let mut state = State::default();
        for line in text.split_inclusive('\n') {
            let mut end = 0;
            state.read(line, |range, _| {
                assert!(range.start >= end && range.end > range.start, "{line:?}");
                assert!(line.get(range.clone()).is_some());
                end = range.end;
            });
        }
        let mut end = 0;
        let start = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
        for (name, section) in sections(&text) {
            prop_assert!(start(section) >= end && section.starts_with(name) && !name.is_empty());
            end = start(section) + section.len();
        }
    }
}
