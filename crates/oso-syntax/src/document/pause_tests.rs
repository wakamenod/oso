//! Tests of a parse that is paused and goes on (ADR 0111): the trees and the colours are those of a
//! parse that never paused, whole, cut or edited, in one tree or in the trees of a text's parts.
//!
//! Must not depend on: the worker; these call a document directly.
//!
//! A pause comes at every Nth time tree-sitter asks, not on a clock, so that a case is the same on
//! every machine.

use std::ops::ControlFlow;

use oso_core::rope::Rope;
use oso_core::syntax::Splice;
use proptest::prelude::*;
use tree_sitter::Tree;

use super::properties::{Drawn, SEEDS, batches, splices_of};
use super::tests::{LONG, Node, apply, cases, nodes};
use super::vue_tests::{Found, found};
use super::{Document, Highlighted, Parsed, wall};
use crate::language::Language;
use crate::queries::Queries;

/// `progress`, and a pause at every `every`th asking of a call, if it is given.
pub(super) fn or_every<State>(
    every: Option<u32>,
    mut progress: impl FnMut(&State) -> ControlFlow<()>,
) -> impl FnMut(&State) -> ControlFlow<()> {
    let mut asked = 0;
    move |state| {
        asked += 1;
        if every.is_some_and(|every| asked % every == 0) {
            return ControlFlow::Break(());
        }
        progress(state)
    }
}

/// Parses `document` to the end, paused at every `every`th asking. How many times it paused.
fn parse_paused(document: &mut Document, every: Option<u32>) -> usize {
    document.limits = (LONG, LONG, LONG);
    document.pause_every = every;
    let mut paused = 0;
    loop {
        match document.parse(LONG, wall) {
            Parsed::Paused => paused += 1,
            Parsed::Done => return paused,
            Parsed::Failed(failure) => panic!("{failure:?}"),
        }
    }
}

/// Every tree of `document`, its own and its parts'.
fn trees(document: &Document) -> Vec<Vec<Node>> {
    let parts = document.parts.iter().flat_map(|parts| parts.trees());
    let own = document.tree.iter();
    own.chain(parts.filter_map(|(_, tree)| tree))
        .map(|tree: &Tree| nodes(tree))
        .collect()
}

/// The colours and the outline, once the parse is done.
fn painted(document: &mut Document, queries: &mut Queries) -> Found {
    let done = document.highlight(queries, &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
    found(document)
}

/// A text whose parts have a tree each, and that some edits give other parts far below them.
fn with_parts(language: Language) -> String {
    let lines = |line: &str| line.repeat(20);
    let function = lines("function a() {\n  return 2\n}\n");
    match language {
        Language::Vue => format!(
            "<script>\n{function}</script>\n<template>\n{}</template>\n{}</template>\n<style>\n{}</style>\n",
            lines("  <p>b {{ c }}</p>\n"),
            lines("  <i id=\"d\">e</i>\n"),
            lines(".f { color: red }\n"),
        ),
        Language::Blade => format!(
            "{}@verbatim\n{}@endverbatim\n{}@php\n{}@endphp\n{}",
            lines("<p g=\"h\">i {{ $j }}</p>\n"),
            lines("<b id=\"k\">{{ l }}</b>\n"),
            lines("<i id=\"k\">m</i>\n"),
            lines("$n = 'o';\n"),
            lines("{{-- <u id=\"k\">m</u> --}}\n<u id=\"k\">m</u>\n"),
        ),
        _ => format!(
            "{}<?php\n{function}?>\n{}",
            lines("<p id=\"q\"><?= $r ?> s</p>\n"),
            lines("<i id=\"q\">t</i><?php /* */ ?>\n<b id=\"u\">v</b>\n"),
        ),
    }
}

/// The languages with no seed: those whose parts have a tree each, and Haskell.
const UNSEEDED: [Language; 4] = [
    Language::Vue,
    Language::Blade,
    Language::Php,
    Language::Haskell,
];

/// The text of a seed, or of one of [`UNSEEDED`] after them.
fn text_of(seed: usize) -> (Language, String) {
    match SEEDS.get(seed) {
        Some((language, unit, times)) => (*language, unit.repeat(*times)),
        None => {
            let language = UNSEEDED[seed - SEEDS.len()];
            let text = match language {
                Language::Haskell => "f :: Int -> [Int]\nf a = case a of\n  0 -> []\n  b | b > 1, c <- g b -> do\n    d <- [c ..]\n    pure d\n    where g = (+ 1)\n\n".repeat(20),
                _ => with_parts(language),
            };
            (language, text)
        }
    }
}

/// Follows `drawn` in both documents.
fn edit(documents: [&mut Document; 2], text: &Rope, drawn: &[Drawn]) -> Rope {
    let batch = splices_of(&text.to_string(), drawn);
    let after = apply(text, &batch);
    let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
    for document in documents {
        document.edit(&splices, &after);
    }
    after
}

/// An edit can change where the parts are far below it, and their trees are read again there, paused or
/// not: each edit here opens something at the start of each line in turn.
fn assert_parts_are_read_again(language: Language, opens: &str) {
    let text = with_parts(language);
    let mut queries = Queries::new();
    for (at, _) in text.match_indices('\n') {
        let splice = Splice {
            start: at + 1,
            old_len: 0,
            new_len: opens.len(),
        };
        let after = apply(&Rope::from(text.as_str()), &[(splice, opens.to_owned())]);
        let [paused, whole] = [Some(1), None].map(|every| {
            let mut document = Document::new(language, Rope::from(text.as_str()));
            parse_paused(&mut document, None);
            document.edit(&[splice], &after);
            let pauses = parse_paused(&mut document, every);
            assert_eq!(pauses > 0, every.is_some(), "{language:?}");
            let trees = trees(&document);
            (trees, painted(&mut document, &mut queries))
        });
        // Not `assert_eq`, whose message would hold both trees.
        assert!(paused == whole, "{opens:?} at {} in {language:?}", at + 1);
    }
}

#[test]
fn a_component_edited_and_paused_has_its_colours() {
    assert_parts_are_read_again(Language::Vue, "/*");
    assert_parts_are_read_again(Language::Vue, "<!--");
}

#[test]
fn a_template_edited_and_paused_has_its_colours() {
    assert_parts_are_read_again(Language::Blade, "<?php ");
}

#[test]
fn a_php_file_edited_and_paused_has_its_colours() {
    assert_parts_are_read_again(Language::Php, "/*");
}

/// A long list is balanced once it is read, in steps that a pause may come between; at which lengths
/// one does is the parser's to say, so there are many.
#[test]
fn a_long_list_paused_ends_as_one_that_never_paused() {
    for lines in (40..=500).step_by(20) {
        let text = Rope::from(format!("a = %i[\n{}]\n", "bb cc dd ee\n".repeat(lines)).as_str());
        let [paused, whole] = [Some(1), None].map(|every| {
            let mut document = Document::new(Language::Ruby, text.clone());
            let pauses = parse_paused(&mut document, every);
            assert_eq!(pauses > 0, every.is_some());
            trees(&document)
        });
        assert!(paused == whole, "{lines} lines");
    }
}

/// An edit that comes in the middle of a pause waits: the parse it paused ends in the tree of the text
/// it began with, and the edit is followed from there, as when nothing was paused.
#[test]
fn an_edit_during_a_pause_waits_for_the_parse_it_paused() {
    for seed in 0..SEEDS.len() + UNSEEDED.len() {
        let (language, text) = text_of(seed);
        let text = Rope::from(text.as_str());
        let mut paused = Document::new(language, text.clone());
        let mut whole = Document::new(language, text.clone());
        parse_paused(&mut whole, None);
        paused.pause_every = Some(2);
        let stopped = paused.parse(LONG, wall);
        let drawn = [(2_000, 7, vec![7, 3]), (7_000, 0, vec![1])];
        edit([&mut paused, &mut whole], &text, &drawn);
        if stopped == Parsed::Paused {
            assert!(paused.waiting.is_some(), "{language:?}");
        }
        parse_paused(&mut paused, Some(1));
        parse_paused(&mut whole, None);
        assert_eq!(trees(&paused), trees(&whole), "{language:?}");
    }
}

proptest! {
    #![proptest_config(cases(48))]

    /// Paused at every Nth asking, a document has the trees and the colours of one that never paused,
    /// after its first parse and after each batch of edits, errors or none.
    #[test]
    fn a_paused_parse_ends_as_one_that_never_paused(
        seed in 0..SEEDS.len() + UNSEEDED.len(),
        batches in batches(),
        every in prop::sample::select(vec![1u32, 2, 3, 5, 17, 101]),
    ) {
        let (language, text) = text_of(seed);
        let mut text = Rope::from(text.as_str());
        let mut paused = Document::new(language, text.clone());
        let mut whole = Document::new(language, text.clone());
        for drawn in batches {
            parse_paused(&mut paused, Some(every));
            parse_paused(&mut whole, None);
            prop_assert!(trees(&paused) == trees(&whole), "{}", text);
            text = edit([&mut paused, &mut whole], &text, &drawn);
        }
        parse_paused(&mut paused, Some(every));
        parse_paused(&mut whole, None);
        prop_assert!(trees(&paused) == trees(&whole), "{}", text);
        let mut queries = Queries::new();
        prop_assert_eq!(painted(&mut paused, &mut queries), painted(&mut whole, &mut queries));
    }
}
