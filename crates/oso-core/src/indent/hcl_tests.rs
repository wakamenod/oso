//! Tests of HCL's indentation rules (ADR 0387): text as `terraform fmt` writes it reindents to itself, and so does the
//! same text with its indentation taken away; new lines and heredocs; and a long text in time.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style, terraform};
use crate::rope::Rope;
use crate::test_time::within;

const MAIN: &str = r#"# Two harbours.
terraform {
  required_providers {
    aws = {
      source = "a/b"
    }
  }
}

locals {
  names = [
    for k, v in var.a : k
    if v != null
  ]
  tags = merge({
    a = 1
  }, var.tags)
  size = (
    var.a ?
    1 :
    2
  )
  /* One
   * two. */
  text = jsonencode({
    list = [{
      b = "${c}"
    }]
  })
}

resource "a" "b" {
  c = <<-EOT
 kept {
      ${d}
  EOT
  e = f(
    g, # {
    h
  )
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
    let answers = terraform(&rope, two(), &lines, &mut budget);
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
fn a_file_as_fmt_writes_it_stays() {
    assert_eq!(moved(MAIN), MAIN);
    let (before, heredoc) = MAIN.split_once("resource").unwrap();
    let flat: Vec<_> = before.split('\n').map(str::trim_start).collect();
    assert_eq!(moved(&(flat.join("\n") + "resource" + heredoc)), MAIN);
}

#[test]
fn a_new_line_goes_there_too() {
    let column = |text: &str| {
        let at = text.find('|').unwrap();
        let rope = Rope::from(text.replacen('|', "", 1).as_str());
        terraform(&rope, two(), &[Line::New(at)], &mut Budget::new())[0]
    };
    for (text, at) in [
        ("a {|", 2),
        ("a {|}", 0),
        ("a {\n  b = c|", 2),
        ("a {\n  b =|", 2),
        ("a = [|", 2),
        ("a = f({|", 2),
        ("a {\n  b = {\n    c = 1\n  }|", 2),
        ("a {\n  b = <<E\n    c|", 4),
        ("a {\n  b = 1 # {|", 2),
        ("a {\n}|", 0),
    ] {
        assert_eq!(column(text), Answer::Column(at), "{text:?}");
    }
}

#[test]
fn a_long_text_is_read_in_time() {
    for (case, text) in [
        ("blocks", "a {\n  b = c\n}\n".repeat(40_000)),
        ("deep", "{".repeat(1 << 20)),
        ("steps", "a {\n".repeat(40_000)),
        ("heredoc", "a = <<E\n".to_owned() + &"b\n".repeat(80_000)),
    ] {
        within(Duration::from_secs(5), case, || answers(&text));
    }
}
