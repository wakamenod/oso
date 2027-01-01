//! Tests of GraphQL's indentation rules (ADR 0388): text as Prettier writes it reindents to itself, and so does the same
//! text with its indentation taken away; new lines and descriptions; and a long text in time.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style, graphql};
use crate::rope::Rope;
use crate::test_time::within;

const SCHEMA: &str = r#"schema {
  query: Query
}

"A day."
scalar Date

union Any =
  | Ship
  | Crew

union Few = Ship | Crew
type Ship implements Node &
  Named {
  id: ID! # {
  crew(
    first: Int = 10
    by: Order = {
      at: NAME
    }
  ): [Sailor!]!
    @deprecated(
      reason: "x"
    )
  old: Int
}

type Tug
  @key(fields: "id")
  @tag {
  id: ID
}

directive @auth(by: Role) on
  | OBJECT
  | FIELD_DEFINITION

enum Order {
  NAME
}

query Ships($first: Int) {
  ships(first: $first, where: { name: "x" }) {
    ...Parts
    ... on Tug {
      pull
    }
  }
}
"#;

fn two() -> Settings {
    Settings::new(2, Style::Spaces, 8).unwrap()
}

/// The answers for every line of `text`, asked in one pass.
fn answers(text: &str) -> Vec<Answer> {
    let rope = Rope::from(text);
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let mut budget = Budget::with_limit(rope.len() + lines.len() * LINE_COST + LINE_LOOKBACK);
    let answers = graphql(&rope, two(), &lines, &mut budget);
    assert!(!budget.is_spent(), "the budget ran out");
    answers
}

fn moved(text: &str) -> String {
    let lines = text.split('\n').zip(answers(text));
    let lines = lines.map(|(line, answer)| match answer {
        Answer::Column(column) if !line.trim().is_empty() => " ".repeat(column) + line.trim_start(),
        _ => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[test]
fn a_schema_as_prettier_writes_it_stays() {
    assert_eq!(moved(SCHEMA), SCHEMA);
    let flat: Vec<_> = SCHEMA.split('\n').map(str::trim_start).collect();
    assert_eq!(moved(&flat.join("\n")), SCHEMA);
    // Each line alone too, its anchor looked for from there.
    let rope = Rope::from(SCHEMA);
    for (row, line) in SCHEMA.split('\n').enumerate() {
        let alone = graphql(&rope, two(), &[Line::Row(row)], &mut Budget::new())[0];
        let written = line.len() - line.trim_start().len();
        assert!(
            line.is_empty() || alone == Answer::Column(written),
            "line {row}: {alone:?}"
        );
    }
}

/// A description's text stays, and words in it that start a definition elsewhere start none.
#[test]
fn a_descriptions_lines_stay() {
    let text =
        "type A {\n  a: Int\n}\n\"\"\"\ntype of {\n      a ship\n\"\"\"\ntype B {\n  b: Int\n}\n";
    assert_eq!(moved(text), text);
    let rope = Rope::from(text);
    let alone = graphql(&rope, two(), &[Line::Row(8)], &mut Budget::new())[0];
    assert_eq!(alone, Answer::Column(2));
}

#[test]
fn a_new_line_goes_there_too() {
    let column = |text: &str| {
        let at = text.find('|').unwrap();
        let rope = Rope::from(text.replacen('|', "", 1).as_str());
        graphql(&rope, two(), &[Line::New(at)], &mut Budget::new())[0]
    };
    for (text, at) in [
        ("type A {|", 2),
        ("type A {|}", 0),
        ("type A {\n  b: C|", 2),
        ("type A {\n  b(|", 4),
        ("type A {\n  b(c: D): E|", 2),
        ("type A {\n}|", 0),
        ("scalar A|", 0),
        ("{\n  a {|", 4),
    ] {
        assert_eq!(column(text), Answer::Column(at), "{text:?}");
    }
    // After `|` itself.
    for (text, at) in [
        ("union A =", 2),
        ("union A = B", 0),
        ("union A =\n  | B", 2),
    ] {
        let rope = Rope::from(text);
        let answer = graphql(&rope, two(), &[Line::New(text.len())], &mut Budget::new())[0];
        assert_eq!(answer, Answer::Column(at), "{text:?}");
    }
}

#[test]
fn a_long_text_is_read_in_time() {
    for (case, text) in [
        ("types", "type A {\n  b: C\n}\n".repeat(40_000)),
        ("deep", "{".repeat(1 << 20)),
        ("steps", "{\n".repeat(80_000)),
        ("text", "\"\"\"\n".to_owned() + &"b\n".repeat(80_000)),
    ] {
        within(Duration::from_secs(5), case, || answers(&text));
    }
}
