//! Tests of the HCL reader (ADR 0387): blocks, attributes and expressions, the code in strings, heredocs, and what an
//! outline lists.
//!
//! Must not depend on: anything but the reader.

use std::time::Duration;

use proptest::prelude::*;

use super::Token::*;
use super::*;
use crate::test_time::costs_its_length;

/// Each piece of `text`, but signs and brackets, with what it is.
fn pieces(text: &str) -> Vec<(&str, Token)> {
    let mut state = State::default();
    let mut out = Vec::new();
    for line in text.split_inclusive('\n') {
        let mut end = 0;
        state.read(line, |range, token| {
            assert!(end <= range.start && range.start < range.end, "{line:?}");
            end = range.end;
            out.push((&line[range], token));
        });
    }
    out.retain(|(_, token)| !matches!(token, Open(_) | Close(_) | Sign));
    out
}

fn listed(text: &str) -> Vec<(&str, &str)> {
    let (mut state, mut open, mut found, mut start) = (State::default(), Vec::new(), Vec::new(), 0);
    for line in text.split_inclusive('\n') {
        state.read_definitions((start, line), &mut open, |one| found.push(one));
        start += line.len();
    }
    found.extend(open);
    found
        .iter()
        .map(|one| (&text[one.name.clone()], &text[one.range.clone()]))
        .collect()
}

#[test]
fn a_block_with_attributes() {
    assert_eq!(
        pieces(
            "resource \"aws_instance\" \"web\" {\n  ami = var.image_id # Which.\n  count = 2\n  tags = { Name = \"web\", \"k\" : true }\n  lifecycle { ignore_changes = [tags] }\n  dynamic setting {\n}\n"
        ),
        [
            ("resource", Block),
            ("\"aws_instance\"", Label),
            ("\"web\"", Label),
            ("ami", Key),
            ("var", Name),
            ("image_id", Attribute),
            ("# Which.", Comment),
            ("count", Key),
            ("2", Number),
            ("tags", Key),
            ("Name", Key),
            ("\"web\"", String),
            ("\"k\"", String),
            ("true", Constant),
            ("lifecycle", Block),
            ("ignore_changes", Key),
            ("tags", Name),
            ("dynamic", Block),
            ("setting", Label),
        ]
    );
}

#[test]
fn expressions() {
    assert_eq!(
        pieces(
            "a = [for k, v in var.m : upper(v) if v != null]\nb = x ? file(\"f\") : aws_x.y[0].id\nc = { for s in l : s.name => s... }\nd = a == b && !c\ne = -1.5e3 >= 0x\n"
        ),
        [
            ("a", Key),
            ("for", Keyword),
            ("k", Name),
            ("v", Name),
            ("in", Keyword),
            ("var", Name),
            ("m", Attribute),
            ("upper", Call),
            ("v", Name),
            ("if", Keyword),
            ("v", Name),
            ("null", Constant),
            ("b", Key),
            ("x", Name),
            ("file", Call),
            ("\"f\"", String),
            ("aws_x", Name),
            ("y", Attribute),
            ("0", Number),
            ("id", Attribute),
            ("c", Key),
            ("for", Keyword),
            ("s", Name),
            ("in", Keyword),
            ("l", Name),
            ("s", Name),
            ("name", Attribute),
            ("s", Name),
            ("d", Key),
            ("a", Name),
            ("b", Name),
            ("c", Name),
            ("e", Key),
            ("1.5e3", Number),
            ("0x", Number),
        ]
    );
}

#[test]
fn code_in_strings() {
    assert_eq!(
        pieces(
            "a = \"x-${var.b}-${join(\"-\", [\"${c}\"])}y $${no} \\\"\"\nb = \"%{ if x ~}t%{ endif }\"\nc = \"open ${d\ne = 1"
        ),
        [
            ("a", Key),
            ("\"x-", String),
            ("${", Interpolation),
            ("var", Name),
            ("b", Attribute),
            ("}", Interpolation),
            ("-", String),
            ("${", Interpolation),
            ("join", Call),
            ("\"-\"", String),
            ("\"", String),
            ("${", Interpolation),
            ("c", Name),
            ("}", Interpolation),
            ("\"", String),
            ("}", Interpolation),
            ("y $${no} \\\"\"", String),
            ("b", Key),
            ("\"", String),
            ("%{", Interpolation),
            ("if", Keyword),
            ("x", Name),
            ("~", Interpolation),
            ("}", Interpolation),
            ("t", String),
            ("%{", Interpolation),
            ("endif", Keyword),
            ("}", Interpolation),
            ("\"", String),
            ("c", Key),
            ("\"open ", String),
            ("${", Interpolation),
            ("d", Name),
            ("e", Key),
            ("1", Number),
        ]
    );
}

#[test]
fn heredocs_and_comments() {
    assert_eq!(
        pieces(
            "p = <<-EOT\n  { \"a\": \"${b}\" } # text\n  EOTX\n  EOT\nq = f(<<E, 2)\nx\nE\n/* r\n= */ s = 1 // t\n"
        ),
        [
            ("p", Key),
            ("<<-EOT", Heredoc),
            ("  { \"a\": \"", String),
            ("${", Interpolation),
            ("b", Name),
            ("}", Interpolation),
            ("\" } # text", String),
            ("  EOTX", String),
            ("EOT", Heredoc),
            ("q", Key),
            ("f", Call),
            ("<<E", Heredoc),
            ("2", Number),
            ("x", String),
            ("E", Heredoc),
            ("/* r", Comment),
            ("= */", Comment),
            ("s", Key),
            ("1", Number),
            ("// t", Comment),
        ]
    );
}

/// One longer than what is kept of it ends at itself, and at no other line that starts as it does.
#[test]
fn a_heredocs_word_may_be_long() {
    let word = "W".repeat(40);
    let text = format!(
        "a = <<{word}\n{word}W\n{}X\nb {{\n{word}\nc = 1\n",
        &word[1..]
    );
    let strings = (pieces(&text).iter())
        .filter(|piece| piece.1 == String)
        .count();
    assert_eq!(strings, 3);
    assert_eq!(pieces(&text).last(), Some(&("1", Number)));
}

#[test]
fn an_outline_has_the_outer_blocks() {
    let text = "terraform {\n  backend \"s3\" {}\n}\nvariable \"region\" { default = \"x\" }\nlocals {\n  a = 1\n}\noutput \"o\" {\n  value = 1\n";
    let names: Vec<_> = listed(text).into_iter().map(|(name, _)| name).collect();
    assert_eq!(
        names,
        ["terraform", "variable \"region\"", "locals", "output \"o\""]
    );
    assert_eq!(listed(text)[2].1, "locals {\n  a = 1\n}");
}

/// Each opener that never closes, again and again, on one line and on many.
#[test]
fn a_text_costs_its_length() {
    for part in [
        "a = ", "\"", "${", "\"${", "%{", "/*", "{", "(", "a ", "a \"b\" ", "<<A", "<<A\n${", "}",
        "\\", "é", "a.",
    ] {
        for broken in ["", "\n"] {
            let text = |half: usize| format!("{part}{broken}").repeat(400_000 / part.len() / half);
            costs_its_length(
                Duration::from_secs(2),
                format!("{part:?} {broken:?}"),
                text,
                |text| listed(text).len(),
            );
        }
    }
}

proptest! {
    /// Whatever a text holds, its pieces ascend, are apart and end on characters.
    #[test]
    fn pieces_are_whole_and_in_order(
        parts in prop::collection::vec(prop::sample::select(vec![
            "a", "=", "{", "}", "${", "%{", "~}", "(", ")", "[", "]", "\"", "/*", "*/", "//", "#", "<<E", "\nE\n", "resource ", ".b", ":",
            ",", "1.5", " ", "\n", "é", "\\", "$${", "for ", "true",
        ]), 0..40)
    ) {
        let text = parts.concat();
        prop_assert!(pieces(&text).len() <= text.len());
        for (name, whole) in listed(&text) {
            prop_assert!(whole.contains(name));
        }
    }
}
