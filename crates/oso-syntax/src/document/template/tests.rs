//! Tests of GraphQL in JavaScript's and TypeScript's template strings (ADR 0388): which are, in the colours of a `.graphql`
//! file, what `${…}` holds, what is being typed, and edits that give what a fresh read gives.
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::Duration;

use oso_core::syntax::Highlight::{
    self, Comment, Function, Keyword, Property, String as Str, Type,
};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::super::highlight_tests::{highlighted, runs};
use super::super::tests::{LONG, apply, cases};
use super::super::vue_tests::{Drawn, assert_all, found as found_in, splices};
use super::super::{Document, Highlighted, wall};
use super::MAX_BYTES;
use crate::language::Language;
use crate::queries::Queries;

const SCRIPTS: [Language; 3] = [Language::JavaScript, Language::TypeScript, Language::Tsx];

const QUERY: &str =
    "\n  # A `b`\n  query Ship($id: ID! = 1) {\n    ship(id: $id) @live { name, ...Hull }\n  }\n";

fn colours(document: &Document, start: usize, len: usize) -> Vec<Option<Highlight>> {
    (start..start + len)
        .map(|at| document.highlights().at(at))
        .collect()
}

/// As in a `.graphql` file, with a tag, as what a function takes, and after a comment.
#[test]
fn a_template_string_in_graphql_has_its_colours() {
    let query = QUERY.replace('`', "'");
    let alone = highlighted(Language::Graphql, &query);
    assert!(runs(&alone).len() > 8);
    let alone = colours(&alone, 0, query.len());
    for language in SCRIPTS {
        for (before, after) in [
            ("const a = gql`", "`;\nlet b = 1;\n"),
            ("f(graphql`", "`, 'c');\n"),
            ("const a = graphql(`", "`);\n"),
            ("const a = gql(`", "`, { b: 1 });\n"),
            ("const a = /* GraphQL */ `", "`;\n"),
            ("f(/*graphql*/`", "`);\n"),
        ] {
            let text = format!("{before}{query}{after}");
            let document = highlighted(language, &text);
            let found = colours(&document, before.len(), query.len());
            assert_eq!(found, alone, "{language:?} {before}");
            assert_eq!(document.highlights().at(before.len() - 1), Some(Str));
            assert_eq!(
                document.highlights().at(before.len() + query.len()),
                Some(Str)
            );
        }
    }
}

#[test]
fn any_other_template_string_stays_a_string() {
    for before in [
        "`",
        "a`",
        "css`",
        "a.gql`",
        "f(`",
        "gql(1, `",
        "/* of GraphQL */ `",
        "// GraphQL\n`",
    ] {
        for language in SCRIPTS {
            let text = format!("x = {before}query {{ a }}`;\n");
            assert_all(
                &highlighted(language, &text),
                &text,
                "query { a }",
                Some(Str),
            );
        }
    }
    // One longer than a fence may be.
    let long = format!("gql`query {{ {} }}`;\n", "a ".repeat(MAX_BYTES / 2));
    assert_all(
        &highlighted(Language::TypeScript, &long),
        &long,
        "query",
        Some(Str),
    );
}

/// A long one is found from any piece of it, and a script with none is never asked.
#[test]
fn a_piece_late_in_a_string_knows_its_tag() {
    let fields = "  name # a\n".repeat(1_200);
    for (gap, class) in [(0, Some(Property)), (200, Some(Property)), (300, Some(Str))] {
        let text = format!(
            "let a = 1;\nconst b = gql/*{}*/`{{\n{fields}}}`;\n",
            "-".repeat(gap)
        );
        let mut document = highlighted(Language::TypeScript, &text);
        let last = text.rfind("name").unwrap();
        assert_eq!(document.highlights().at(last), class, "{gap}");
        let splice = Splice {
            start: last,
            old_len: 0,
            new_len: 1,
        };
        let now = apply(
            &oso_core::rope::Rope::from(text.as_str()),
            &[(splice, "x".to_owned())],
        );
        document.edit(&[splice], &now);
        let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
        assert_eq!(done, Highlighted::Done);
        assert_eq!(
            found_in(&document),
            found_in(&highlighted(Language::TypeScript, &now.to_string())),
            "{gap}"
        );
    }
}

/// A tag typed before a long string that is coloured already, and taken away again, changes the whole of it, to its last
/// line, when it is painted in the worker's pieces.
#[test]
fn a_tag_typed_and_taken_away_repaints_the_whole_string() {
    let fields = "  query a { name(b: 1) } # c\n".repeat(430);
    assert!((12_000..MAX_BYTES).contains(&fields.len()));
    for language in SCRIPTS {
        for (before, tag, after) in [
            ("const a = ", "gql", "`"),
            ("const a = ", "/* GraphQL */ ", "`"),
            ("const a =\n  ", "gql", "\n  `"),
            ("const a =\n  ", "/* GraphQL */", "\n  `"),
            ("const a =\n  ", "/*\n\n GraphQL */", "\n\n  `"),
            ("f(", "graphql(", "`"),
        ] {
            let plain = format!("let z = 1;\n{before}{after}{fields}`;\nlet y = 2;\n");
            let start = "let z = 1;\n".len() + before.len();
            let mut text = oso_core::rope::Rope::from(plain.as_str());
            let mut document = highlighted(language, &plain);
            let mut queries = Queries::new();
            for (old_len, new) in [(0, tag), (tag.len(), ""), (0, tag)] {
                let splice = Splice {
                    start,
                    old_len,
                    new_len: new.len(),
                };
                text = apply(&text, &[(splice, new.to_owned())]);
                document.edit(&[splice], &text);
                // In slices, each of which takes one step at least.
                let mut done = Highlighted::Paused;
                while done == Highlighted::Paused {
                    done = document.highlight(&mut queries, &[], Duration::from_micros(1), wall);
                }
                assert_eq!(done, Highlighted::Done, "{language:?} {before:?} {tag:?}");
                let fresh = highlighted(language, &text.to_string());
                let case = format!("{language:?} {before:?} {tag:?} {new:?}");
                assert_eq!(found_in(&document), found_in(&fresh), "{case}");
                let last = text.to_string().rfind("name").unwrap();
                let class = if new.is_empty() {
                    Some(Str)
                } else {
                    Some(Property)
                };
                if !tag.ends_with('(') {
                    assert_eq!(document.highlights().at(last), class, "{case}");
                }
            }
        }
    }
}

/// What `${…}` holds is the script's, and what follows it goes on with the GraphQL before it.
#[test]
fn what_a_hole_holds_is_the_script_s() {
    let text = "const a = gql`\n  query A { b ${c('d')} e }\n  ${F}\n  fragment G on H { i }\n  ${/* j */ gql`type K { l: M }`}\n`;\n";
    for language in SCRIPTS {
        let document = highlighted(language, text);
        for (part, class) in [
            ("query", Some(Keyword)),
            ("c", Some(Function)),
            ("'d'", Some(Str)),
            ("e", Some(Property)),
            ("fragment", Some(Keyword)),
            ("H", Some(Type)),
            ("/* j */", Some(Comment)),
        ] {
            let from = text.find("query").unwrap();
            let words = if part == "c" {
                "c("
            } else if part == "e" {
                "e }"
            } else {
                part
            };
            let start = from + text[from..].find(words).unwrap();
            let found = colours(&document, start, part.len());
            assert_eq!(found, vec![class; part.len()], "{language:?} {part}");
        }
    }
}

/// One being typed spoils nothing of the script that its own tree does not.
#[test]
fn an_unclosed_one_is_coloured_as_far_as_the_script_s_tree_has_it() {
    for language in SCRIPTS {
        for text in [
            "gql`",
            "gql``",
            "gql`${",
            "gql`query {",
            "gql`${a}`",
            "gql(`",
            "graphql`\n\"\"\"\n`; let a = 1;\n",
        ] {
            let document = highlighted(language, text);
            assert_eq!(document.highlights().len(), text.len());
        }
        // A `"""` left open ends with its string.
        let text = "graphql`\n\"\"\"\n`;\nlet a = 'b';\n";
        assert_all(&highlighted(language, text), text, "let", Some(Keyword));
    }
}

const TEXT: &str = "import { gql } from 'a';\nconst b = gql`\n  type C {\n    d(e: F): G # h\n  }\n  ${i}\n  \"\"\"\n  j\n  \"\"\"\n  enum K { L }\n`;\nconst m = `n ${o}`;\n/* GraphQL */ `{ p }`;\nfunction q() { return graphql(`{ r(s: \"t\") }`); }\n";

const PIECES: [&str; 20] = [
    "",
    "",
    " a",
    "\n",
    "`",
    "gql`",
    "gql",
    "graphql(`",
    "`)",
    "${",
    "}",
    "{",
    "\"\"\"",
    "\"",
    "#",
    "type A {\n",
    "/* GraphQL */ `",
    "query ",
    "'",
    "/*",
];

proptest! {
    #![proptest_config(cases(192))]

    /// After any edits the highlights are what a fresh read gives, wherever the script's tree holds no error.
    #[test]
    fn edits_give_what_a_fresh_read_gives(
        language in prop::sample::select(&SCRIPTS[..]),
        batches in prop::collection::vec(
            prop::collection::vec((0usize..=1000, prop::sample::select(vec![0usize, 0, 1, 9]), 0..PIECES.len()), 1..3),
            1..5,
        ),
    ) {
        let mut text = oso_core::rope::Rope::from(TEXT);
        let mut document = highlighted(language, TEXT);
        for drawn in batches {
            let drawn: Vec<Drawn> = drawn;
            let batch = splices(&text.to_string(), &PIECES, drawn);
            text = apply(&text, &batch);
            let edits: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&edits, &text);
            let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
            prop_assert_eq!(done, Highlighted::Done);
            let fresh = highlighted(language, &text.to_string());
            let sound = |document: &Document| document.tree.as_ref().is_some_and(|tree| !tree.root_node().has_error());
            if sound(&document) && sound(&fresh) {
                prop_assert_eq!(found_in(&document), found_in(&fresh), "{}", text);
            }
        }
    }
}

/// In a Vue component's scripts as in a file of their language, the GraphQL and what is around it (ADR 0367).
#[test]
fn a_component_s_scripts_have_it_too() {
    let script = format!(
        "const a = gql`{}`;\nlet b = f(graphql(`{{ c(d: 1) ${{e}} }}`));\n",
        QUERY.replace('`', "'")
    );
    for (language, lang) in [
        (Language::JavaScript, ""),
        (Language::TypeScript, " lang=\"ts\""),
        (Language::Tsx, " lang=\"tsx\""),
    ] {
        let before = format!("<template>\n  <p>{{{{ g }}}}</p>\n</template>\n<script{lang}>\n");
        let text = format!("{before}{script}</script>\n<style>\n.h {{ color: red }}\n</style>\n");
        let document = highlighted(Language::Vue, &text);
        let alone = highlighted(language, &script);
        assert_eq!(
            colours(&document, before.len(), script.len()),
            colours(&alone, 0, script.len()),
            "{language:?}"
        );
        assert_all(&document, &text, "query", Some(Keyword));
        assert_all(
            &document,
            &text,
            "red",
            highlighted(Language::Css, ".h { color: red }")
                .highlights()
                .at(12),
        );
    }
}

/// A string that a script leaves open goes on into the next script, as the two are one tree: it is a string in both.
#[test]
fn a_string_cut_by_its_script_s_end_stays_one() {
    let text = "<script>\na = gql`query b {\n</script>\n<script setup>\nc }`; let d\n</script>\n<template><p>gql`query`</p></template>\n";
    let document = highlighted(Language::Vue, text);
    assert_all(&document, text, "query b {", Some(Str));
    let plain = text.rfind("query").unwrap();
    assert_eq!(document.highlights().at(plain), None);
}

/// As [`a_tag_typed_and_taken_away_repaints_the_whole_string`], in a component.
#[test]
fn a_tag_typed_and_taken_away_repaints_a_component_s_string() {
    let fields = "  query a { name(b: 1) } # c\n".repeat(430);
    for (before, tag, after) in [
        ("const a = ", "gql", "`"),
        ("const a =\n  ", "gql", "\n  `"),
        ("const a =\n  ", "/* GraphQL */", "\n  `"),
        ("f(", "graphql(", "`"),
    ] {
        let head = format!("<template>\n  <p/>\n</template>\n<script setup lang=\"ts\">\n{before}");
        let plain = format!("{head}{after}{fields}`;\nlet y = 2;\n</script>\n");
        let mut text = oso_core::rope::Rope::from(plain.as_str());
        let mut document = highlighted(Language::Vue, &plain);
        let mut queries = Queries::new();
        for (old_len, new) in [(0, tag), (tag.len(), ""), (0, tag)] {
            let splice = Splice {
                start: head.len(),
                old_len,
                new_len: new.len(),
            };
            text = apply(&text, &[(splice, new.to_owned())]);
            document.edit(&[splice], &text);
            // In slices, each of which takes one step at least.
            let mut done = Highlighted::Paused;
            while done == Highlighted::Paused {
                done = document.highlight(&mut queries, &[], Duration::from_micros(1), wall);
            }
            assert_eq!(done, Highlighted::Done, "{before:?} {tag:?}");
            let fresh = highlighted(Language::Vue, &text.to_string());
            assert_eq!(
                found_in(&document),
                found_in(&fresh),
                "{before:?} {tag:?} {new:?}"
            );
        }
    }
}
