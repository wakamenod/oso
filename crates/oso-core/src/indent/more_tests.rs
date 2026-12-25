//! Tests of `RET` before a `)` or `]` that a `,` or an operator still asks something for (ADR
//! 0115), in every mode whose rules leave that to the shared pass.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::tests::{Rules, new_lines};
use super::{
    Answer, bash, c, cpp, css, dart, go, html, javascript, json, just, python, ruby, rust, sql,
    swift, toml, typescript,
};

/// The answer for a new line where `^` is in `marked`.
#[track_caller]
fn new_line(rules: Rules, marked: &str) -> Answer {
    let at = marked.find('^').expect("a mark");
    new_lines(rules, &marked.replacen('^', "", 1), &[at])[0]
}

/// The modes with calls and lists.
const CALLS: [(&str, Rules); 13] = [
    ("rust", rust),
    ("ruby", ruby),
    ("c", c),
    ("c++", cpp),
    ("dart", dart),
    ("swift", swift),
    ("python", python),
    ("sql", sql),
    ("css", css),
    ("javascript", javascript),
    ("typescript", typescript),
    ("go", go),
    ("just", just),
];

#[test]
fn a_new_line_before_a_closer_goes_where_the_next_element_does() {
    let texts = [
        "x = f(a,^",
        "x = f(\n    a, ^",
        "x = f(a +^",
        "x = f(g(b), a + ^",
    ];
    for (name, rules) in CALLS {
        for text in texts {
            let alone = new_line(rules, text);
            let closed = new_line(rules, &format!("{text})"));
            assert_eq!(closed, alone, "{name}: {text}");
            // Others line up what is in a bracket, or put a closer level with that.
            if !["rust", "go", "javascript", "typescript"].contains(&name) {
                continue;
            }
            let ended = text.trim_end_matches([',', '+', ' ', '^']);
            let closes = new_line(rules, &format!("{ended}^)"));
            assert_ne!(closed, closes, "{name}: {text}");
        }
    }
    for rules in [json, toml, javascript, rust] {
        let text = "x = [1,^";
        assert_eq!(new_line(rules, &format!("{text}]")), new_line(rules, text));
        assert_ne!(
            new_line(rules, &format!("{text}]")),
            new_line(rules, "x = [1^]")
        );
    }
    let script = "<script>\n  f(a,^";
    let alone = new_line(html, script);
    assert_eq!(new_line(html, &format!("{script})")), alone);
    assert_ne!(new_line(html, "<script>\n  f(a^)"), alone);
    for text in ["x=$(a |^", "x=$(a &&^"] {
        assert_eq!(new_line(bash, &format!("{text})")), new_line(bash, text));
    }
}

#[test]
fn a_new_line_before_a_closer_goes_to_its_opener_where_nothing_more_is_asked_for() {
    let cases: [(Rules, &str); 21] = [
        (rust, "f(a^)"),
        (rust, "f(a?^)"),
        (rust, "f(Vec<u8>^)"),
        (rust, "f(a /* b, */^)"),
        (rust, "f(a, // b\n^)"),
        (rust, "f(*^)"),
        (c, "f(i++^)"),
        (c, "f(i--^)"),
        (c, "f(int *^)"),
        (cpp, "f(T &^)"),
        (python, "f(a, *^)"),
        (python, "f(a, /^)"),
        (swift, "f(0, +^)"),
        (swift, "f(/a/^)"),
        (ruby, "f(/a/^)"),
        (ruby, "f(:+^)"),
        (javascript, "f(/a/^)"),
        (typescript, "f(a?^)"),
        (css, "f(100%^)"),
        (sql, "f(SELECT *^)"),
        (bash, "f=(a,^)"),
    ];
    for (rules, text) in cases {
        let closes = text.replacen('^', "\n", 1);
        let row = super::Line::Row(closes.lines().count() - 1);
        let rope = crate::rope::Rope::from(closes.as_str());
        let mut budget = super::Budget::new();
        let there = rules(&rope, super::Settings::default(), &[row], &mut budget)[0];
        assert_eq!(new_line(rules, text), there, "{text}");
    }
}

#[test]
fn a_brace_goes_to_its_opener_after_a_comma_too() {
    for rules in [rust, javascript, go, json, dart] {
        assert_eq!(new_line(rules, "x = {a,^}"), new_line(rules, "x = {a^}"));
    }
}

#[test]
fn a_line_that_is_there_is_never_moved_by_what_comes_before_its_closer() {
    let text = "f(\n    a,\n)\n";
    for rules in [rust, dart, javascript, go, swift, ruby] {
        assert_eq!(super::tests::reindented(rules, text)[2], Some(0));
    }
}
