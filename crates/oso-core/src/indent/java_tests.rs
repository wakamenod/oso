//! Tests of Java's rules (ADR 0356): text as the language server's formatter writes it is a fixed
//! point of them, asked as a whole and line by line (its tables are `formatted`'s), new lines,
//! text blocks and comments, what the rules leave to the person, and the answer past the budget.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

mod formatted;

use super::tests::{misindented, new_lines, reindented};
use super::{Answer, Budget, Line, Settings, java};
use crate::display_map::TabWidth;
use crate::rope::Rope;

#[track_caller]
fn fixed(text: &str) {
    assert_eq!(misindented(java, text), [], "{text}");
    // Each line alone too, its anchor looked for from there.
    let rope = Rope::from(text);
    for (row, line) in text.split('\n').enumerate() {
        let answer = java(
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
    match new_lines(java, &text, &[at])[0] {
        Answer::Column(column) => Some(column),
        Answer::Keep => None,
    }
}

#[test]
fn a_new_line_goes_where_what_comes_next_would() {
    for (marked, column) in [
        ("class A {|", 4),
        ("class A\n        extends B {|", 4),
        ("@Override|", 0),
        ("@A(x = 1)|", 0),
        ("@a.B|", 0),
        ("@interface A {|", 4),
        ("interface A {\n    default int f() {|", 8),
        ("@interface A {\n    int[] a() default {|", 12),
        ("import a.b;|", 0),
        ("int x =|", 8),
        ("int x = 1;|", 0),
        ("f(a,|", 8),
        ("f(|", 8),
        ("f(x -> {|", 4),
        ("f(new A() {|", 4),
        ("int[] a = {|", 8),
        ("int[][] a = { {|", 8),
        ("f(new int[] {|", 8),
        ("@A({|", 8),
        ("if (a)|", 4),
        ("if (a) {|", 4),
        ("if (a\n        && b) {|", 4),
        ("if (a) b();\nelse|", 4),
        ("for (;;)|", 4),
        ("do|", 4),
        ("while (a);|", 0),
        ("switch (x) {|", 4),
        ("switch (x) {\n    case 1:|", 8),
        ("switch (x) {\n    case 1:\n        f();|", 8),
        ("switch (x) {\n    case 1 ->|", 8),
        ("switch (x) {\n    case 1 -> f();|", 4),
        ("switch (x) {\n    default:|", 8),
        ("return switch (x) {|", 4),
        ("enum A {\n    B,|", 4),
        ("enum A {\n    B(1) {|", 8),
        ("a:|", 0),
        ("x = a ? b :|", 8),
        ("import a; // {|", 0),
        ("throw new A(|", 8),
        ("char c = '{';|", 0),
        ("char c = '\\'';|", 0),
        ("String s = \"{ \\\" (\";|", 0),
        ("f(/* { */|", 8),
        // Before the closer typed with its opener.
        ("f(|)", 0),
        ("f(a|)", 0),
        ("f(a,|)", 8),
        ("f(a, b +|)", 8),
        ("f(x ->|)", 8),
        ("a[b +|]", 8),
        ("for (a;|)", 8),
        ("int[] a = {1,|}", 0),
        ("f(\n        a,\n        b|)", 0),
    ] {
        assert_eq!(new_line(marked), Some(column), "{marked:?}");
    }
}

#[test]
fn an_else_goes_to_its_own_if() {
    fixed(
        "if (a)\n    if (b)\n        c();\n    else\n        d();\nelse if (e)\n    f();\nelse\n    g();\nh();\n",
    );
    fixed("if (a) {\n    if (b)\n        c();\n} else\n    d();\nif (e)\n    f();\n");
    fixed("for (;;)\n    if (a)\n        b();\n    else {\n        c();\n    }\nd();\n");
    // With the brace of one on its own line.
    fixed(
        "if (a)\n{\n    b();\n}\nelse\n{\n    c();\n}\ntry {\n}\ncatch (A e) {\n}\nfinally {\n}\n",
    );
}

#[test]
fn lines_in_a_text_block_stay_and_a_new_one_follows_them() {
    let text = "var x = \"\"\"\n  a {\n        \\\"\"\" (\n   \"\"\";\nvar y = 1;";
    assert_eq!(reindented(java, text), [Some(0), None, None, None, Some(0)]);
    assert_eq!(new_line("var x = \"\"\"|"), Some(8));
    assert_eq!(new_line("var x = \"\"\"\n      a {|"), Some(6));
    // A string of one line ends with it.
    assert_eq!(new_line("f(\"a {|"), Some(8));
}

#[test]
fn a_comments_lines_follow_its_start() {
    let text = "/**\n* a\nb\n*/\nclass A {\n/* x\n* y */\n// z\n}";
    assert_eq!(
        reindented(java, text),
        [
            Some(0),
            Some(1),
            None,
            Some(1),
            Some(0),
            Some(4),
            Some(5),
            Some(4),
            Some(0)
        ]
    );
    // A drawing keeps its shape, and a new line goes on where the one before is.
    assert_eq!(
        reindented(java, "/*\n   +--+\n   |  |\n     a\n */"),
        [Some(0), None, None, None, Some(1)]
    );
    assert_eq!(new_line("/*\n   +--+|"), Some(3));
}

#[test]
fn text_with_no_indentation_is_indented_whole() {
    let text = "class A {\n@B\nvoid f() {\nif (a)\nreturn b\n.c();\nswitch (d) {\ncase 1:\ng(x -> {\nh();\n});\n}\n}\n}";
    assert_eq!(
        reindented(java, text),
        [0, 4, 4, 8, 12, 20, 8, 12, 16, 20, 16, 8, 4, 0].map(Some)
    );
}

/// Where the formatter goes further in (ADR 0356, "As built").
#[test]
fn what_is_left_to_the_person() {
    // An operand of a tighter operator inside a looser one's.
    let text = "int c = 1\n        + 2\n                * 3;";
    assert_eq!(misindented(java, text), [(2, 8, 16)]);
}

#[test]
fn past_the_budget_a_line_goes_by_the_one_before() {
    for (marked, column) in [
        ("  f() {|", 6),
        ("  f(|)", 2),
        ("      a|}", 2),
        ("  a|", 2),
    ] {
        let at = marked.find('|').expect("a mark");
        let rope = Rope::from(marked.replacen('|', "", 1).as_str());
        let mut budget = Budget::with_limit(0);
        let answer = java(&rope, Settings::default(), &[Line::New(at)], &mut budget)[0];
        assert_eq!(answer, Answer::Column(column), "{marked:?}");
    }
    let nested = "(".repeat(300);
    let rope = Rope::from(nested.as_str());
    let line = [Line::New(nested.len())];
    assert_eq!(
        java(&rope, Settings::default(), &line, &mut Budget::new()),
        [Answer::Column(4)]
    );
}
