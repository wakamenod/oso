//! Tests of SCSS's indentation rules (ADR 0386): text as Prettier writes it reindents to itself, and so does the same
//! text with its indentation taken away; new lines, strings and comments; and a long text in time.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style, scss};
use crate::rope::Rope;
use crate::test_time::within;

const SHEET: &str = r#"@use "sass:map";

$gap: 8px;
$map: (
  small: 1px,
  nested: (
    a: $gap,
  ),
  "long":
    hsl(
      1,
      2
    ),
  b: c,
);
$stack:
  system-ui,
  sans-serif;

// A mixin.
@mixin card($pad: $gap) {
  padding: $pad;
  @if $pad > 0 {
    margin: 0;
  } @else if $pad {
    margin: 1px;
  }
}

.a,
.b > .c,
.d
  > .e {
  @include card(
    $gap * 2
  );
  transition:
    color 0.2s,
    top 0.1s;
  width: calc(
    100% - #{$gap}
  );

  &:hover,
  &.on {
    top: 0;
  }

  @media (min-width: 1px) and
    (max-width: 9px) {
    top: 1px;
  }
  @if $a == 1 or
    (
      $b == 2 and
      $c
    ) or
    $d
  {
    top: 2px;
  }
  /* One
   * two. */
}

@each $name, $size in $map {
  .t-#{$name} {
    size: $size;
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
    let answers = scss(&rope, two(), &lines, &mut budget);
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
fn a_sheet_as_prettier_writes_it_stays() {
    assert_eq!(moved(SHEET), SHEET);
    let flat: Vec<_> = SHEET.split('\n').map(str::trim_start).collect();
    assert_eq!(moved(&flat.join("\n")), SHEET);
    // Each line alone too, its anchor looked for from there.
    let rope = Rope::from(SHEET);
    for (row, line) in SHEET.split('\n').enumerate() {
        let alone = scss(&rope, two(), &[Line::Row(row)], &mut Budget::new())[0];
        let written = line.len() - line.trim_start().len();
        assert!(
            line.is_empty() || alone == Answer::Column(written),
            "line {row}: {alone:?}"
        );
    }
}

#[test]
fn a_new_line_goes_there_too() {
    let column = |text: &str| {
        let at = text.find('|').unwrap();
        let rope = Rope::from(text.replacen('|', "", 1).as_str());
        scss(&rope, two(), &[Line::New(at)], &mut Budget::new())[0]
    };
    for (text, at) in [
        ("a {|", 2),
        ("a {|}", 0),
        ("a {\n  b: c;|", 2),
        ("a {\n  b:|", 4),
        ("a {\n  b: c,|", 4),
        ("a,|", 0),
        ("a {\n  b,|", 2),
        ("$m: (|", 2),
        ("$m: (\n  a: 1,\n);|", 0),
        ("a { // {|", 2),
        ("a {\n  b: url(//x);|", 2),
        ("a {\n  @include b;\n}|", 0),
    ] {
        assert_eq!(column(text), Answer::Column(at), "{text:?}");
    }
}

#[test]
fn a_long_text_is_read_in_time() {
    for (case, text) in [
        ("rules", "a {\n  b: c;\n}\n".repeat(40_000)),
        ("deep", "{".repeat(1 << 20)),
        ("steps", "a {\n".repeat(40_000)),
        ("values", "a: b,\n".repeat(40_000)),
        ("holes", "#{\n".repeat(40_000)),
    ] {
        within(Duration::from_secs(5), case, || answers(&text));
    }
}
