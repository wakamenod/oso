//! Tests of Groovy's highlighting and definitions (ADR 0363): each piece in its face, the texts
//! nested in Markdown and Org, definitions in others across the points of a long text,
//! and edits that give what a fresh read gives.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use oso_core::syntax::Highlight::{
    Comment, Constant, Function, Keyword, Macro, Property, String as Str, Type,
};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::super::highlight_tests::{assert_plain, assert_runs, highlighted, runs};
use super::super::line_reader::STRIDE;
use super::super::tests::{LONG, apply, cases};
use super::super::{Document, Highlighted, Parsed, wall};
use super::*;
use crate::language::Language;
use crate::queries::Queries;

const TEXT: &str = "\
// A class.
@a.B
class C {
    def d(int ee) { f.g = \"h${ii}\" }
}
jj {
    kk 'l', mm: 1
}
";

/// The definitions: each name, and its range.
fn definitions(document: &Document) -> Vec<(String, Range<usize>)> {
    let text = document.text.to_string();
    let defuns = document.defuns().iter();
    defuns
        .map(|one| (text[one.name.clone()].to_owned(), one.range.clone()))
        .collect()
}

/// A block of `count` blocks, each with a call in it.
fn long(count: usize) -> String {
    let each = |at| format!("    part{at} {{\n        note \"a longer $value\", {at}\n    }}\n");
    let parts: String = (0..count).map(each).collect();
    format!("all {{\n{parts}}}\n")
}

fn edit(document: &mut Document, start: usize, old_len: usize, new: &str) {
    let splice = Splice {
        start,
        old_len,
        new_len: new.len(),
    };
    let after = apply(&document.text.clone(), &[(splice, new.to_owned())]);
    document.edit(&[splice], &after);
}

fn settle(document: &mut Document) {
    assert_eq!(document.parse(LONG, wall), Parsed::Done);
    let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
}

fn assert_as_fresh(document: &Document) {
    let fresh = highlighted(Language::Groovy, &document.text.to_string());
    assert_eq!(definitions(document), definitions(&fresh));
    assert_eq!(runs(document), runs(&fresh));
}

#[test]
fn each_piece_has_its_face() {
    let document = highlighted(Language::Groovy, TEXT);
    let found = runs(&document);
    assert_runs(
        &found,
        &[
            ("// A class.", Comment),
            ("@a.B", Macro),
            ("class", Keyword),
            ("C", Type),
            ("def", Keyword),
            ("d", Function),
            ("int", Keyword),
            ("g", Property),
            ("\"h", Str),
            ("jj", Function),
            ("kk", Function),
            ("'l'", Str),
            ("mm", Property),
            ("1", Constant),
        ],
    );
    for plain in ["ee", "ii"] {
        assert_plain(&found, plain);
    }
    let names: Vec<_> = definitions(&document)
        .into_iter()
        .map(|one| one.0)
        .collect();
    assert_eq!(names, ["C", "d", "jj"]);
}

#[test]
fn fences_and_org_blocks_are_coloured() {
    for name in ["groovy", "Gradle", "jenkinsfile"] {
        let text = format!("# T\n\n```{name}\naa 'bb'\n```\n");
        let document = highlighted(Language::Markdown, &text);
        assert_runs(&runs(&document), &[("aa", Function), ("'bb'", Str)]);
    }
    let document = highlighted(Language::Org, "#+begin_src groovy\naa 'bb'\n#+end_src\n");
    assert_runs(&runs(&document), &[("aa", Function), ("'bb'", Str)]);
}

/// A block over many points is known in each piece of it, and those in it too.
#[test]
fn definitions_in_others_are_found_over_a_long_text() {
    let text = long(1000);
    let mut document = highlighted(Language::Groovy, &text);
    assert_eq!(document.defuns().iter().count(), 1001);
    let all = |document: &Document| definitions(document)[0].clone();
    assert_eq!(all(&document), ("all".to_owned(), 0..text.len() - 1));
    // A key in the middle reads on to the next point, and the outer block stays whole.
    let middle = text.find("part500").unwrap();
    edit(&mut document, middle, 0, "x");
    assert_eq!(document.parse(LONG, wall), Parsed::Done);
    let painted: usize = document.pending.ranges().iter().map(Range::len).sum();
    assert!(painted <= 3 * STRIDE, "{painted}");
    settle(&mut document);
    assert_as_fresh(&document);
    assert_eq!(all(&document).1, 0..text.len());
    // The outer one's name, its `{` on and off, and its `}`.
    for (at, old, new) in [(0, 3, "whole"), (6, 1, ""), (6, 0, "{")] {
        edit(&mut document, at, old, new);
        settle(&mut document);
        assert_as_fresh(&document);
    }
    let end = document.text.len() - 2;
    edit(&mut document, end, 2, "");
    settle(&mut document);
    assert_as_fresh(&document);
}

/// What edits put in: what opens and closes things.
fn pieces() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "",
        "a",
        "{",
        "}",
        "(",
        ")",
        "[",
        "]",
        "\"",
        "'",
        "\"\"\"",
        "'''",
        "/",
        "$/",
        "/$",
        "${",
        "$",
        "/*",
        "*/",
        "//",
        "\n",
        " ",
        "é",
        ";",
        "class A",
        "def b(",
        "stage('c') {",
        "task d {",
        "->",
        "\\",
        "throws T",
        "\n{",
        "}\n",
        "e.f {",
    ]);
    prop::collection::vec(piece, 0..4).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(cases(128))]

    /// After any edits, one after another or many at once, the highlights and the definitions are
    /// what a fresh read gives.
    #[test]
    fn edits_give_what_a_fresh_read_gives(
        batches in prop::collection::vec(
            (prop::collection::vec((0..14_000usize, 0..60usize, pieces()), 1..4), any::<bool>()),
            1..6,
        ),
    ) {
        let mut document = highlighted(Language::Groovy, &format!("{TEXT}{}", long(150)));
        for (mut edits, parse) in batches {
            let text = document.text.clone();
            let mut batch: Vec<(Splice, String)> = Vec::new();
            edits.sort_by_key(|(at, ..)| *at);
            for (at, old_len, new) in edits {
                let start = text.clip_offset(at.min(text.len()), Bias::Left);
                let end = text.clip_offset((start + old_len).min(text.len()), Bias::Left);
                let past = batch.last().map_or(0, |(last, _)| last.start + last.old_len + 1);
                if start >= past && start <= end {
                    let splice = Splice { start, old_len: end - start, new_len: new.len() };
                    batch.push((splice, new));
                }
            }
            let after = apply(&text, &batch);
            let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&splices, &after);
            // Some batches come before the last is read.
            if parse {
                settle(&mut document);
            }
        }
        settle(&mut document);
        let fresh = highlighted(Language::Groovy, &document.text.to_string());
        prop_assert_eq!(definitions(&document), definitions(&fresh));
        prop_assert_eq!(runs(&document), runs(&fresh));
    }
}

#[test]
fn an_empty_text_is_read() {
    let document = highlighted(Language::Groovy, "");
    assert_eq!(document.text.len(), Rope::from("").len());
    assert_eq!(definitions(&document), []);
}
