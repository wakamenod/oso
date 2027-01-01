//! Tests of the lines inside a block comment (ADR 0115), in every mode that has one.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::tests::{Rules, new_lines, reindented};
use super::{
    Answer, Budget, Line, Settings, c, cpp, css, dart, go, groovy, html, java, javascript, json,
    kotlin, objc, rust, scss, sql, swift, terraform, typescript,
};
use crate::rope::Rope;

/// The modes with a `/* */` comment.
const MODES: [(&str, Rules); 18] = [
    ("rust", rust),
    ("dart", dart),
    ("swift", swift),
    ("java", java),
    ("kotlin", kotlin),
    ("groovy", groovy),
    ("css", css),
    ("scss", scss),
    ("terraform", terraform),
    ("json", json),
    ("javascript", javascript),
    ("typescript", typescript),
    ("go", go),
    ("html", html),
    ("sql", sql),
    ("c", c),
    ("objc", objc),
    ("c++", cpp),
];

/// Whether `rules` leave the lines of `text` past its first as they are, blank ones apart.
fn keeps(rules: Rules, text: &str) -> bool {
    let answers = reindented(rules, text);
    (text.lines().zip(answers).skip(1))
        .filter(|(line, _)| !line.is_empty())
        .all(|(line, answer)| answer.is_none_or(|to| line.len() - line.trim_start().len() == to))
}

#[test]
fn a_drawing_in_a_comment_keeps_its_shape() {
    let drawings = [
        "/*\n   +--+\n   |  |==> a\n   +--+\n     b\n*/",
        "/* The parts:\n\n     a\n    / \\\n   b   c\n*/",
    ];
    let mut flat = Vec::new();
    for (name, rules) in MODES {
        for (index, drawing) in drawings.iter().enumerate() {
            let drawing = if name == "html" {
                drawing.replace("/*", "<!--").replace("*/", "-->")
            } else {
                (*drawing).to_owned()
            };
            // The closing line is each mode's own.
            let open = drawing.rsplit_once('\n').unwrap().0;
            if !keeps(rules, open) {
                flat.push((name, index));
            }
        }
    }
    assert_eq!(flat, []);
}

#[test]
fn a_new_line_in_a_comment_goes_on_where_the_one_before_is() {
    for (name, rules) in MODES {
        if ["html", "sql", "c", "c++", "objc"].contains(&name) {
            continue;
        }
        let text = "/*\n   +--+";
        let new = new_lines(rules, text, &[text.len()]);
        assert_eq!(new, [Answer::Column(3)], "{name}");
    }
}

/// `text` with each line where `rules` put it, asked as a region is, and `rows` alone if given.
fn put(rules: Rules, text: &str, rows: std::ops::Range<usize>) -> String {
    let rope = Rope::from(text);
    let asked: Vec<_> = rows.clone().map(Line::Row).collect();
    let mut budget = Budget::with_limit(usize::MAX);
    let mut answers = rules(&rope, Settings::default(), &asked, &mut budget).into_iter();
    let lines = text.split('\n').enumerate().map(|(row, line)| {
        let answer = rows.contains(&row).then(|| answers.next()).flatten();
        match answer {
            Some(Answer::Column(to)) if !line.trim().is_empty() => {
                format!("{}{}", " ".repeat(to), line.trim_start())
            }
            _ => line.to_owned(),
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// A mode, and code that opens a block and closes it, around a comment one level in.
const BLOCKS: [(&str, Rules, &str, &str); 17] = [
    ("rust", rust, "fn f() {", "}"),
    ("dart", dart, "void f() {", "}"),
    ("swift", swift, "func f() {", "}"),
    ("java", java, "class A {", "}"),
    ("kotlin", kotlin, "class A {", "}"),
    ("groovy", groovy, "class A {", "}"),
    ("css", css, "a {", "}"),
    ("scss", scss, "a {", "}"),
    ("terraform", terraform, "a {", "}"),
    ("json", json, "{", "}"),
    ("javascript", javascript, "f(() => {", "})"),
    ("typescript", typescript, "f(() => {", "})"),
    ("go", go, "func f() {", "}"),
    ("sql", sql, "create table t (", ");"),
    ("c", c, "int f() {", "}"),
    ("objc", objc, "int f() {", "}"),
    ("c++", cpp, "int f() {", "}"),
];

#[test]
fn a_comment_goes_with_the_line_it_opens_on_and_keeps_its_shape() {
    let comment = "/* The parts:\n     a\n    / \\\n\n   b   c\nend\n   (d)";
    for (name, rules, open, close) in BLOCKS {
        for from in [0, 1, 4, 9] {
            // In C a comment at column 0 stays there.
            if from == 0 && ["c", "c++", "objc"].contains(&name) {
                continue;
            }
            let at = |column: usize| {
                let lines = comment.lines().map(|line| match line {
                    "" => String::new(),
                    line => format!("{}{line}", " ".repeat(column)),
                });
                format!(
                    "{open}\n{} */\n{close}",
                    lines.collect::<Vec<_>>().join("\n")
                )
            };
            let rows = 0..at(from).lines().count();
            let put_once = put(rules, &at(from), rows.clone());
            assert_eq!(put_once, at(4), "{name} from {from}");
            assert_eq!(put(rules, &put_once, rows), put_once, "{name}, twice");
        }
    }
    let html_at = |column: usize| {
        let of = " ".repeat(column);
        format!("<ul>\n{of}<!-- a\n{of}   * b\n{of}  c -->\n</ul>")
    };
    assert_eq!(put(html, &html_at(1), 0..5), html_at(4));
}

#[test]
fn a_comment_s_lines_stay_when_the_command_does_not_move_the_one_it_opens_on() {
    let text = "class A {\n/* a\n     b\n  c */\n}";
    for (name, rules, ..) in BLOCKS {
        // The region starts inside the comment, or `TAB` is on one line of it.
        for rows in [2..4, 2..3, 3..4] {
            assert_eq!(put(rules, text, rows.clone()), text, "{name} {rows:?}");
        }
    }
    // The first line alone moves alone.
    assert_eq!(
        put(java, text, 1..2),
        "class A {\n    /* a\n     b\n  c */\n}"
    );
}

#[test]
fn a_line_left_of_its_comment_stops_at_column_0() {
    let text = "class A {\n        /* a\n  b\n      c */\n}";
    let once = "class A {\n    /* a\nb\n  c */\n}";
    assert_eq!(put(java, text, 0..5), once);
    assert_eq!(put(java, once, 0..5), once);
}

#[test]
fn a_tab_counts_to_its_stop() {
    let text = "class A {\n\t/* a\n\t  b\n   \tc */\n}";
    assert_eq!(
        put(java, text, 0..5),
        "class A {\n    /* a\n      b\n    c */\n}"
    );
}

#[test]
fn a_comment_that_opens_where_another_ends_goes_as_far_as_the_first() {
    // Its line starts with text of the first, so all three go as far.
    let text = "class A {\n/* a\n  b */ /* c\n     d */\n}";
    let once = "class A {\n    /* a\n      b */ /* c\n         d */\n}";
    assert_eq!(put(java, text, 0..5), once);
    assert_eq!(put(java, once, 0..5), once);
    // Its line starts with the first's `*/`, which has a place of its own.
    let text = "class A {\n/* a\n*/ /* c\n     d */\n}";
    let once = "class A {\n    /* a\n     */ /* c\n         d */\n}";
    assert_eq!(put(java, text, 0..5), once);
    assert_eq!(put(java, once, 0..5), once);
}
