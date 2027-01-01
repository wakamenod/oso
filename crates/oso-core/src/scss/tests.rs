//! Tests of the SCSS reader (ADR 0386): the pieces of rules, values and at-rules, `#{…}`, what an outline
//! lists, and that a text costs its length.
//!
//! Must not depend on: anything but the reader.

use std::time::Duration;

use proptest::prelude::*;

use super::Token::*;
use super::*;
use crate::test_time::costs_its_length;

/// Each piece of `text`, but signs, with what it is.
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
    out.retain(|(_, token)| !matches!(token, Open(_) | Close(_) | Semicolon | Sign));
    out
}

/// What an outline lists of `text`: each name, and the text it is of.
fn listed(text: &str) -> Vec<(Kind, &str, &str)> {
    let (mut state, mut open, mut found, mut start) = (State::default(), Vec::new(), Vec::new(), 0);
    for line in text.split_inclusive('\n') {
        state.read_definitions((start, line), &mut open, |one| found.push(one));
        start += line.len();
    }
    found.extend(open.into_iter().rev().filter_map(Definition::listed));
    found.sort_by_key(|one| one.range.start);
    found
        .iter()
        .map(|one| (one.kind, &text[one.name.clone()], &text[one.range.clone()]))
        .collect()
}

#[test]
fn a_rule_with_rules_in_it() {
    assert_eq!(
        pieces(
            "nav, .menu > li {\n  color: red;\n  a:hover { top: 0 }\n  &:not(.on)::after { left: 1.5em; }\n  &-item#x[href='a'] {}\n}\n"
        ),
        [
            ("nav", Tag),
            (".menu", Class),
            ("li", Tag),
            ("color", Property),
            ("red", Name),
            ("a", Tag),
            (":hover", Class),
            ("top", Property),
            ("0", Number),
            (":not", Class),
            (".on", Class),
            ("::after", Class),
            ("left", Property),
            ("1.5em", Number),
            ("-item", Class),
            ("#x", Class),
            ("href", Class),
            ("'a'", String),
        ]
    );
}

#[test]
fn a_property_is_told_from_a_selector() {
    for (line, what) in [
        ("color:red;", Property),
        ("color: red", Property),
        ("color:red", Property),
        ("a:hover {", Tag),
        ("a:hover,", Tag),
        ("a:hover .b", Tag),
        ("a:hover > b", Tag),
        ("margin:0 .5em", Property),
        ("font: {", Property),
        ("font: bold {", Tag),
        ("--gap: 1px;", Property),
        ("-webkit-box: x;", Property),
        ("grid-area: 1 / 2;", Property),
        ("li", Tag),
    ] {
        assert_eq!(pieces(line)[0].1, what, "{line:?}");
    }
}

#[test]
fn variables_functions_and_maps() {
    assert_eq!(
        pieces(
            "$gap: 8px !default;\n$map: (\n  small: 1px,\n  'big': math.div($a, 2),\n);\na { width: calc(100% - #{$gap}); color: map.get($m, x) #FFF var(--ink) -$x null; }"
        ),
        [
            ("$gap", Variable),
            ("8px", Number),
            ("!default", Keyword),
            ("$map", Variable),
            ("small", Property),
            ("1px", Number),
            ("'big'", String),
            ("math", Name),
            ("div", Call),
            ("$a", Variable),
            ("2", Number),
            ("a", Tag),
            ("width", Property),
            ("calc", Call),
            ("100%", Number),
            ("#{", Interpolation),
            ("$gap", Variable),
            ("}", Interpolation),
            ("color", Property),
            ("map", Name),
            ("get", Call),
            ("$m", Variable),
            ("x", Name),
            ("#FFF", Number),
            ("var", Call),
            ("--ink", Property),
            ("$x", Variable),
            ("null", Constant),
        ]
    );
}

#[test]
fn a_name_goes_on_after_what_is_put_into_it() {
    assert_eq!(
        pieces(".#{$p}nav, #{$t}-x li {}\n.a {}b {}\n@if $a != b {}"),
        [
            (".", Class),
            ("#{", Interpolation),
            ("$p", Variable),
            ("}", Interpolation),
            ("nav", Class),
            ("#{", Interpolation),
            ("$t", Variable),
            ("}", Interpolation),
            ("-x", Class),
            ("li", Tag),
            (".a", Class),
            ("b", Tag),
            ("@if", Keyword),
            ("$a", Variable),
            ("b", Name),
        ]
    );
}

#[test]
fn at_rules() {
    assert_eq!(
        pieces(
            "@use 'sass:math' as m;\n@mixin box($w, $h: 2px) { @content; }\na { @include m.box(1px, $h: 3px); @extend %base; }\n@media (min-width: 40em) and screen { b { top: 0 } }\n@each $k, $v in $map { .#{$k} { left: $v } }\n@if $a == b { } @else if not $c { }\n@function f($x) { @return $x * 2; }\n"
        ),
        [
            ("@use", Keyword),
            ("'sass:math'", String),
            ("as", Keyword),
            ("m", Name),
            ("@mixin", Keyword),
            ("box", Call),
            ("$w", Variable),
            ("$h", Variable),
            ("2px", Number),
            ("@content", Keyword),
            ("a", Tag),
            ("@include", Keyword),
            ("m", Name),
            ("box", Call),
            ("1px", Number),
            ("$h", Variable),
            ("3px", Number),
            ("@extend", Keyword),
            ("%base", Class),
            ("@media", Keyword),
            ("min-width", Property),
            ("40em", Number),
            ("and", Keyword),
            ("screen", Name),
            ("b", Tag),
            ("top", Property),
            ("0", Number),
            ("@each", Keyword),
            ("$k", Variable),
            ("$v", Variable),
            ("in", Keyword),
            ("$map", Variable),
            (".", Class),
            ("#{", Interpolation),
            ("$k", Variable),
            ("}", Interpolation),
            ("left", Property),
            ("$v", Variable),
            ("@if", Keyword),
            ("$a", Variable),
            ("b", Name),
            ("@else", Keyword),
            ("if", Keyword),
            ("not", Keyword),
            ("$c", Variable),
            ("@function", Keyword),
            ("f", Call),
            ("$x", Variable),
            ("@return", Keyword),
            ("$x", Variable),
            ("2", Number),
        ]
    );
}

#[test]
fn comments_strings_and_addresses() {
    assert_eq!(
        pieces(
            "// a { b\n/* c\n  d */ e { /* f */ g: \"h#{$i + 'j'}k\"; }\nl { m: url(http://n/o.png) // p\n}\nq { r: 'open\n  s: t; }"
        ),
        [
            ("// a { b", Comment),
            ("/* c", Comment),
            ("  d */", Comment),
            ("e", Tag),
            ("/* f */", Comment),
            ("g", Property),
            ("\"h", String),
            ("#{", Interpolation),
            ("$i", Variable),
            ("'j'", String),
            ("}", Interpolation),
            ("k\"", String),
            ("l", Tag),
            ("m", Property),
            ("url", Call),
            ("http://n/o.png", String),
            ("// p", Comment),
            ("q", Tag),
            ("r", Property),
            ("'open", String),
            ("s", Name),
            ("t", Name),
        ]
    );
}

#[test]
fn an_outline_has_mixins_functions_and_two_levels_of_rules() {
    use Kind::{Function, Mixin, Rule};
    let text = "$a: 1;\n@mixin box($w) { x { y: z } }\n.card,\n.tile {\n  top: 0;\n  @media print { .in { .deep { b: c } } }\n}\n@function half($x) { @return $x; }\n.open {\n  a: b";
    let found: Vec<_> = listed(text)
        .into_iter()
        .map(|(kind, name, _)| (kind, name))
        .collect();
    assert_eq!(
        found,
        [
            (Mixin, "box"),
            (Rule, "x"),
            (Rule, ".card"),
            (Rule, ".in"),
            (Function, "half"),
            (Rule, ".open")
        ]
    );
    assert!(
        listed(text)[2].2.starts_with(".card,\n.tile {") && listed(text)[2].2.ends_with("} }\n}")
    );
}

/// Each opener that never closes, again and again, on one line and on many.
#[test]
fn a_text_costs_its_length() {
    for part in [
        "a:",
        "a:b,",
        "#{",
        "\"",
        "/*",
        "{",
        "(",
        "@a ",
        "$a:",
        "a{",
        "&",
        "url(",
        "a:hover .b",
        "}",
        "\\",
        "é",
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
    /// A line read from any state gives pieces that ascend, are apart and end on characters.
    #[test]
    fn pieces_are_whole_and_in_order(
        parts in prop::collection::vec(prop::sample::select(vec![
            "a", ":", ";", "{", "}", "#{", "(", ")", "\"", "'", "/*", "*/", "//", "@mixin ", "@if ", "$b", "&", ".c", "#d",
            "%e", "!", "url(", "\\", "1.5px", " ", "\n", "é", "[", "]", ",", "--x",
        ]), 0..40)
    ) {
        let text = parts.concat();
        let count = pieces(&text).len();
        prop_assert!(count <= text.len());
        for (_, name, whole) in listed(&text) {
            prop_assert!(whole.contains(name));
        }
    }
}
