//! Tests of Swift's rules (ADR 0346): text as `swift-format` writes it is a fixed point
//! of them, asked as a whole and line by line (its tables are `formatted`'s), new lines, strings
//! and comments, what the rules leave to the person, and the answer past the budget.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

mod formatted;

use super::tests::{misindented, new_lines, reindented};
use super::{Answer, Budget, Line, Settings, swift};
use crate::display_map::TabWidth;
use crate::rope::Rope;

#[track_caller]
fn fixed(text: &str) {
    assert_eq!(misindented(swift, text), [], "{text}");
    // Each line alone too, its anchor looked for from there.
    let rope = Rope::from(text);
    for (row, line) in text.split('\n').enumerate() {
        let answer = swift(
            &rope,
            Settings::default(),
            &[Line::Row(row)],
            &mut Budget::new(),
        )[0];
        let written = super::pass::measure(line, TabWidth::default());
        if let Answer::Column(column) = answer
            && !written.blank
        {
            assert_eq!(column, written.column, "line {row} alone: {line}");
        }
    }
}

/// The column of a new line where `|` is in `marked`, or none to keep.
#[track_caller]
fn new_line(marked: &str) -> Option<usize> {
    let at = marked.find('|').expect("a mark");
    let text = marked.replacen('|', "", 1);
    match new_lines(swift, &text, &[at])[0] {
        Answer::Column(column) => Some(column),
        Answer::Keep => None,
    }
}

#[test]
fn a_new_line_goes_where_what_comes_next_would() {
    for (marked, column) in [
        ("f {|", 4),
        ("f { x in|", 4),
        ("f { (x: Int, y: Int) -> Int in|", 4),
        ("for x in|", 4),
        ("f()|", 0),
        ("let x =|", 4),
        ("let x: Int?|", 0),
        ("let x = y!|", 0),
        ("let x = a +|", 4),
        ("if a,|", 4),
        ("switch x {|", 0),
        ("switch x {\ncase .a:|", 4),
        ("switch x {\ncase .a: f()|", 4),
        ("f {\n    return|", 4),
        ("prefix operator +++|", 0),
        ("import Foo // a, b,|", 0),
        // Under the first element, by its cells.
        ("f(a,|", 2),
        ("f(\"日本\", [a,|", 11),
        ("f(\n    a,|", 4),
    ] {
        assert_eq!(new_line(marked), Some(column), "{marked:?}");
    }
}

#[test]
fn a_new_line_after_a_chain_goes_on_with_it_until_a_blank_one() {
    assert_eq!(new_line("Text()\n    .bold()|"), Some(4));
    assert_eq!(new_line("Text()\n    .overlay {\n    }|"), Some(4));
    assert_eq!(new_line("Text()\n    .bold()\n|"), Some(0));
    assert_eq!(new_line("Text() {\n}|"), Some(0));
    assert_eq!(new_line("let x = f(\n    a\n)|"), Some(0));
    // What is there tells it from a new statement.
    assert_eq!(new_line("Text()\n    .bold()|let x = 1"), Some(0));
    assert_eq!(new_line("Text()\n    .bold()|.italic()"), Some(4));
}

#[test]
fn lines_inside_a_string_stay_and_a_new_one_follows_them() {
    let text = "let x = \"\"\"\n  a {\n        \\(f(\n1\n))\n   \"\"\"\nlet y = 1";
    assert_eq!(
        reindented(swift, text),
        [Some(0), None, None, Some(12), Some(8), None, Some(0)]
    );
    assert_eq!(new_line("let x = \"\"\"|"), Some(4));
    assert_eq!(new_line("f(\n    \"\"\"|"), Some(4));
    assert_eq!(new_line("let x = \"\"\"\n      a {|"), Some(6));
    // One of one line ends with it.
    assert_eq!(new_line("let x = \"a {|"), Some(0));
    assert_eq!(new_line("let x = #/ (|"), None);
}

#[test]
fn literals_hide_the_brackets_in_them() {
    for line in [
        r###"let x = "{ \" (""###,
        r###"let x = #"{ \" " ("#"###,
        r###"let x = #"\#(a) \(" "#"###,
        r###"let x = ##"" "# {"##"###,
        "let x = /[/{(]\\/\\(/",
        "let x = #/ a/b { /#",
        "let x = a / b // {",
        "let x = `{`",
        "/* { /* ( */ [ */",
    ] {
        let text = format!("{line}\nf()");
        assert_eq!(reindented(swift, &text), [Some(0), Some(0)], "{line}");
    }
    // Two that divide are no regular expression.
    assert_eq!(new_line("x = (a/b + { c/d|"), Some(4));
}

#[test]
fn a_comments_lines_follow_its_start_and_one_taken_out_of_a_chain_stays_in_it() {
    let text = "/**\n* a\nb\n*/\nf {\n/* x\n* y */\n}";
    let mut columns = [0, 1, 1, 1, 0, 4, 5, 0].map(Some);
    columns[2] = None;
    assert_eq!(reindented(swift, text), columns);
    let text = "Text()\n.a()\n// .b()\n.c()\n// d\nf()";
    assert_eq!(reindented(swift, text), [0, 4, 4, 4, 0, 0].map(Some));
}

#[test]
fn text_with_no_indentation_is_indented_whole() {
    let text = "struct A: View {\nvar body: some View {\nVStack {\nText(\"a\")\n.bold()\n}\n.padding()\nlet x = 1\n}\n}";
    assert_eq!(
        reindented(swift, text),
        [0, 4, 8, 12, 16, 8, 8, 8, 4, 0].map(Some)
    );
}

/// What only a later line, or the types, could tell (ADR 0346, "As built").
#[test]
fn what_is_left_to_the_person() {
    // A comment before a `case` sits with the lines before it.
    let text = "switch x {\ncase .a:\n    f()\n// b\ncase .b:\n    g()\n}";
    assert_eq!(misindented(swift, text), [(3, 4, 0)]);
    // An operand split before a looser operator.
    let text = "let x =\n    a\n        && b\n    ? c : d";
    assert_eq!(misindented(swift, text), [(2, 4, 8)]);
}

#[test]
fn past_the_budget_a_line_goes_by_the_one_before() {
    for (marked, column) in [("  f {|", 6), ("  f(|)", 2), ("      a|}", 2), ("  a|", 2)] {
        let at = marked.find('|').expect("a mark");
        let rope = Rope::from(marked.replacen('|', "", 1).as_str());
        let mut budget = Budget::with_limit(0);
        let answer = swift(&rope, Settings::default(), &[Line::New(at)], &mut budget)[0];
        assert_eq!(answer, Answer::Column(column), "{marked:?}");
    }
    let nested = "(".repeat(300);
    let rope = Rope::from(nested.as_str());
    let line = [Line::New(nested.len())];
    assert_eq!(
        swift(&rope, Settings::default(), &line, &mut Budget::new()),
        [Answer::Column(4)]
    );
}
