//! Tests of oso's queries: each compiles, names only classes, and uses only the predicates
//! tree-sitter's crate evaluates (ADR 0111).
//!
//! Must not depend on: the worker; these call the module directly.

use super::{Kind, Queries, slot, source};
use crate::language::Language;

const ALL: [Kind; Kind::ALL.len()] = Kind::ALL;

/// The predicates tree-sitter's crate evaluates itself (ADR 0111).
const ALLOWED: [&str; 3] = ["eq?", "match?", "any-of?"];

#[test]
fn every_query_has_a_place_of_its_own() {
    let mut slots: Vec<usize> = ALL.into_iter().filter_map(slot).collect();
    slots.sort_unstable();
    assert_eq!(slots, (0..ALL.len()).collect::<Vec<_>>());
}

#[test]
fn every_query_compiles_once() {
    let mut queries = Queries::new();
    for kind in ALL {
        assert!(queries.get(kind).is_none(), "{kind:?} compiled before use");
        assert!(queries.prepare(kind), "{kind:?}");
        assert!(queries.get(kind).is_some(), "{kind:?}");
    }
}

#[test]
fn every_highlight_capture_names_a_class() {
    let mut queries = Queries::new();
    for kind in ALL
        .into_iter()
        .filter(|kind| matches!(kind, Kind::Highlights(_)))
    {
        assert!(queries.prepare(kind), "{kind:?}");
        let prepared = queries.get(kind).unwrap();
        for (name, class) in prepared.query.capture_names().iter().zip(&prepared.classes) {
            // A capture whose name starts with `_` is only a predicate's; `@plain` leaves its node plain.
            assert!(
                class.is_some() || name.starts_with('_') || *name == "plain",
                "{kind:?} captures @{name}"
            );
        }
    }
}

#[test]
fn every_definitions_capture_is_a_kind_or_the_name() {
    let mut queries = Queries::new();
    for kind in ALL
        .into_iter()
        .filter(|kind| matches!(kind, Kind::Definitions(_)))
    {
        assert!(queries.prepare(kind), "{kind:?}");
        let prepared = queries.get(kind).unwrap();
        assert!(prepared.name.is_some(), "{kind:?} captures no @name");
        for (name, defun) in prepared.query.capture_names().iter().zip(&prepared.kinds) {
            // A capture whose name starts with `_` is only a predicate's (ADR 0228).
            assert!(
                defun.is_some() || ["name", "top"].contains(name) || name.starts_with('_'),
                "{kind:?} captures @{name}"
            );
        }
    }
}

/// A pattern that starts at the file itself makes tree-sitter look at every node there again for
/// each piece, so that a big file takes time by the square of its size (ADR 0111). A definitions
/// query marks such a node with `@top` instead.
#[test]
fn no_pattern_starts_at_the_whole_file() {
    let mut parser = tree_sitter::Parser::new();
    for kind in ALL {
        let (grammar, text) = source(kind).unwrap();
        parser.set_language(&grammar).unwrap();
        // Markdown's inline grammar reads no empty text.
        let trees = ["", "a"].map(|text| parser.parse(text, None).unwrap());
        let file = (trees.iter().map(|tree| tree.root_node()))
            .find(|root| !root.is_error())
            .unwrap()
            .kind();
        assert!(!names(text, file), "{kind:?} has a pattern at ({file}");
    }
}

/// Whether query `text` has a node of `kind` in it, its comments and quoted tokens aside.
fn names(text: &str, kind: &str) -> bool {
    text.lines()
        .filter(|line| !line.trim_start().starts_with(';'))
        .flat_map(|line| {
            let line = unquoted(line);
            line.split('(')
                .skip(1)
                .map(|rest| {
                    let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_');
                    rest[..end.unwrap_or(rest.len())].to_owned()
                })
                .collect::<Vec<_>>()
        })
        .any(|name| name == kind)
}

#[test]
fn the_whole_file_check_sees_one() {
    let text = "; (program) in a comment\n(\"(program\")\n[\n  (program\n    (a) @b)]";
    assert!(names(text, "program"));
    assert!(!names(
        "; (program) here\n(\"(program\" (programs))",
        "program"
    ));
}

#[test]
fn queries_use_only_the_predicates_tree_sitter_evaluates() {
    let mut queries = Queries::new();
    for kind in ALL {
        assert!(queries.prepare(kind), "{kind:?}");
        let query = &queries.get(kind).unwrap().query;
        for pattern in 0..query.pattern_count() {
            assert!(query.general_predicates(pattern).is_empty(), "{kind:?}");
            assert!(query.property_predicates(pattern).is_empty(), "{kind:?}");
            assert!(query.property_settings(pattern).is_empty(), "{kind:?}");
        }
        // The crate evaluates `not-` forms and `#set!` too: the text says what is used. A `#`
        // in a quoted token, as C's `"#include"`, is no predicate.
        let (_, text) = source(kind).unwrap();
        for line in text
            .lines()
            .filter(|line| !line.trim_start().starts_with(';'))
        {
            for predicate in unquoted(line).split('#').skip(1) {
                let name: String = predicate
                    .chars()
                    .take_while(|c| !c.is_whitespace() && *c != ')')
                    .collect();
                assert!(ALLOWED.contains(&name.as_str()), "{kind:?} uses #{name}");
            }
        }
    }
}

/// `line` with its quoted tokens left out, escapes inside them too.
fn unquoted(line: &str) -> String {
    let (mut out, mut quoted, mut escaped) = (String::new(), false, false);
    for c in line.chars() {
        match (quoted, escaped, c) {
            (true, true, _) => escaped = false,
            (true, false, '\\') => escaped = true,
            (_, false, '"') => quoted = !quoted,
            (false, _, c) => out.push(c),
            (true, false, _) => {}
        }
    }
    out
}

#[test]
fn the_predicate_check_reads_past_quoted_tokens_only() {
    assert_eq!(
        unquoted(r##""#include" @macro (#eq? @x "a\"#b")"##),
        " @macro (#eq? @x )"
    );
    assert!(unquoted(r##"("#if") (#not-eq? @x "y")"##).contains("#not-eq?"));
}

#[test]
fn the_predicate_check_sees_another_predicate() {
    let text = "((identifier) @type (#not-eq? @type \"x\"))";
    let query = tree_sitter::Query::new(&Language::Rust.grammar().unwrap(), text).unwrap();
    let name = text.split('#').nth(1).unwrap().split(' ').next().unwrap();
    assert!(!ALLOWED.contains(&name));
    // `#not-eq?` is one the crate evaluates, so only the text check catches it.
    assert!(query.general_predicates(0).is_empty());
}
