//! Tests of the indentation rules of dune's files (ADR 0378, step 6): text as `dune format` writes it reindents to
//! itself, and so does the same text with its indentation taken away.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use super::pass::measure;
use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style, dune};
use crate::display_map::TabWidth;
use crate::rope::Rope;
use crate::test_time::within;

const PROJECT: &str = r#"(lang dune 3.0)

(library
 (name tide)
 ; é (
 (flags
  (:standard -w "a
 kept (
" b))
 (libraries é (select
               c)
  d))

(rule
 (action
  (echo "\| let a = (
        "\> let b = (
        )
  e)
)
f
"#;

/// The answers for every line of `text`, asked in one pass, with a size the rules do not take.
fn answers(text: &str) -> Vec<Answer> {
    let rope = Rope::from(text);
    let settings = Settings::new(4, Style::Spaces, 8).unwrap();
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let mut budget = Budget::with_limit(rope.len() + lines.len() * LINE_COST + LINE_LOOKBACK);
    let answers = dune(&rope, settings, &lines, &mut budget);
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
fn a_line_goes_one_column_in_from_its_bracket() {
    assert_eq!(moved(PROJECT, answers(PROJECT), false), PROJECT);
    let flat = moved(PROJECT, answers(PROJECT), true);
    assert!(flat.contains("\n(name tide)\n") && flat.contains("\n kept (\n"));
    assert_eq!(moved(&flat, answers(&flat), false), PROJECT);
}

#[test]
fn a_new_line_goes_there_too() {
    let column = |text: &str| {
        let at = text.find('|').unwrap();
        let rope = Rope::from(text.replacen('|', "", 1).as_str());
        let settings = Settings::default();
        let line = [Line::New(at)];
        dune(&rope, settings, &line, &mut Budget::with_limit(1 << 20))[0]
    };
    assert_eq!(column("(library|"), Answer::Column(1));
    assert_eq!(column("(library\n (name a)|"), Answer::Column(1));
    assert_eq!(column("(library\n (libraries a|"), Answer::Column(2));
    assert_eq!(column("(library\n (name a))|"), Answer::Column(0));
    assert_eq!(column("(a \"b|"), Answer::Keep);
    assert_eq!(column("(a ; (|"), Answer::Column(1));
    // The `)` of the pair just typed.
    assert_eq!(column("(a|)"), Answer::Column(1));
    assert_eq!(column("(a\n (b|))"), Answer::Column(2));
}

/// 1 MB, as a generated file may have: read once, whatever its depth.
#[test]
fn a_long_file_is_read_in_time() {
    let flat = "(rule\n (targets a.ml)\n (action (run b %{deps})))\n".repeat(20_000);
    let deep = "(".repeat(1 << 20);
    let steps = "(a\n".repeat(20_000);
    for (case, text) in [("flat", flat), ("deep", deep), ("steps", steps)] {
        within(Duration::from_secs(5), case, || answers(&text));
    }
}
