//! Tests of a Justfile's indentation rules (ADR 0349): brackets, strings, which lines are a
//! recipe's, and what lies past the reach.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::Place;
use crate::indent::tests::{new_lines, reindented};
use crate::indent::{Answer, Budget, LINE_LOOKBACK, Line, Settings, just, just_places};
use crate::rope::Rope;

/// The place of a line after `text`.
fn place(text: &str) -> Place {
    let rope = Rope::from(text);
    let ats = [text.len()];
    let places = just_places(&rope, Settings::default(), &ats, &mut Budget::new());
    places.into_iter().next().flatten().unwrap()
}

#[test]
fn a_line_after_a_header_is_the_recipe_s() {
    for header in [
        "a:",
        "a:\r",
        "@a b c='d:e' *f=(g + ':='): h (i 'j' k) && l # m",
        "a: (b\n  'c')",
        "a b=`c\nd`:",
        "a: \\\n  b",
        "a:\n\n",
        "[private]\na:",
        "x := 'y'\n# z\na:",
    ] {
        assert_eq!(place(&format!("{header}\n")), Place::Header, "{header:?}");
    }
    for other in [
        "",
        "a := b",
        "export a := 'b:'",
        "alias a := b",
        "set shell := ['a:']",
        "import 'a:b'",
        "[group: 'a']",
        "# a:",
        "a:\n    b\nc := d",
        "a:\n    b\n# c",
        "  a:",
    ] {
        assert_eq!(place(&format!("{other}\n")), Place::Other, "{other:?}");
    }
}

#[test]
fn a_body_s_indentation_is_its_first_line_s_as_written() {
    for lead in ["  ", "\t", "    ", "\t  "] {
        let text = format!("a:\n\n{lead}b (\n{lead}{lead}c '\n\n");
        assert_eq!(place(&text), Place::Body(lead.to_owned()), "{lead:?}");
    }
    let deep = format!("a:\n{}b\n", " ".repeat(257));
    assert_eq!(place(&deep), Place::Other);
}

#[test]
fn text_and_brackets_go_on_over_lines() {
    for text in [
        "a := '''\nb: 'c'\n",
        "a := \"\"\"\n\\\"\"\"\n",
        "a := `b\n",
        "a := 'b\n",
        "a := \"\\\"\n",
        "a := ('''\n",
    ] {
        assert_eq!(place(text), Place::Text, "{text:?}");
    }
    for text in ["a := (\n", "set shell := [\n'b',\n", "a := ( # )\n"] {
        assert_eq!(place(text), Place::Brackets, "{text:?}");
    }
    assert_eq!(place("a := ''\nb := (')')\n"), Place::Other);
}

#[test]
fn only_lines_in_brackets_move() {
    let text = "set shell := [\n'a',\n        (b +\nc),\n  ]\nd:\n  e (\n f\n    g\nh := '''\n (\n'''\n  i := j\n";
    let kept = None;
    assert_eq!(
        reindented(just, text),
        [
            kept,
            Some(4),
            Some(4),
            Some(8),
            Some(0),
            kept,
            kept,
            kept,
            kept,
            kept,
            kept,
            kept,
            kept,
            kept
        ]
    );
}

#[test]
fn a_new_line_goes_in_after_a_header_and_a_bracket() {
    for (text, column) in [
        ("a:", 4),
        ("a:\n  b", 2),
        ("a := (", 4),
        ("a := (\n    b +", 4),
        ("a := b", 0),
        ("a: \\", 4),
        ("", 0),
    ] {
        let answers = new_lines(just, text, &[text.len()]);
        assert_eq!(answers, [Answer::Column(column)], "{text:?}");
    }
    assert_eq!(new_lines(just, "a := '''", &[8]), [Answer::Keep]);
}

#[test]
fn far_down_nothing_is_told() {
    let text = format!("{}a := (\nb", "c := d\n".repeat(LINE_LOOKBACK / 7 + 1));
    let rope = Rope::from(text.as_str());
    let row = rope.line_count() - 1;
    let settings = Settings::default();
    let answers = just(&rope, settings, &[Line::Row(row)], &mut Budget::new());
    assert_eq!(answers, [Answer::Keep]);
    let places = just_places(&rope, settings, &[text.len()], &mut Budget::new());
    assert_eq!(places, [None]);
}

#[test]
fn brackets_past_the_deepest_kept_are_counted() {
    let open = "(".repeat(300);
    let close = ")".repeat(300);
    assert_eq!(reindented(just, &format!("a := {open}\n b\n"))[1], None);
    assert_eq!(place(&format!("a := {open}{close}\n")), Place::Other);
}
