//! Tests of the highlighting and the sections of `.cabal` files (ADR 0375, step 6): each piece in its face,
//! the texts nested in Markdown and Org, and edits that give what a fresh read gives.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::sum_tree::Bias;
use oso_core::syntax::Highlight::{Comment, Constant, Function, Keyword, Property, String as Str};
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
name: app
-- A comment.
library
  if os(windows) && true
    ghc-options: -Wall \"-x y\"

test-suite spec
  main-is: Spec.hs
";

/// The definitions: each name, and its range.
fn definitions(document: &Document) -> Vec<(String, Range<usize>)> {
    let text = document.text.to_string();
    let defuns = document.defuns().iter();
    defuns
        .map(|one| (text[one.name.clone()].to_owned(), one.range.clone()))
        .collect()
}

/// `count` sections, each with a long field.
fn long(count: usize) -> String {
    let each = |at| format!("flag f{at}\n  description: a long text\n    over lines: {at}\n\n");
    (0..count).map(each).collect()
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
    let fresh = highlighted(Language::Cabal, &document.text.to_string());
    assert_eq!(definitions(document), definitions(&fresh));
    assert_eq!(runs(document), runs(&fresh));
}

#[test]
fn each_piece_has_its_face() {
    let document = highlighted(Language::Cabal, TEXT);
    let found = runs(&document);
    assert_runs(
        &found,
        &[
            ("name", Property),
            ("-- A comment.", Comment),
            ("library", Keyword),
            ("if", Keyword),
            ("os", Function),
            ("true", Constant),
            ("ghc-options", Property),
            ("\"-x y\"", Str),
            ("test-suite", Keyword),
            ("spec", Function),
        ],
    );
    assert_plain(&found, "windows");
    let names: Vec<_> = (definitions(&document).into_iter())
        .map(|one| one.0)
        .collect();
    assert_eq!(names, ["library", "test-suite spec"]);
}

#[test]
fn fences_and_org_blocks_are_coloured() {
    let faces = [("flag", Keyword), ("aa", Function)];
    let document = highlighted(Language::Markdown, "# T\n\n```cabal\nflag aa\n```\n");
    assert_runs(&runs(&document), &faces);
    let document = highlighted(Language::Org, "#+begin_src cabal\nflag aa\n#+end_src\n");
    assert_runs(&runs(&document), &faces);
}

/// A key costs what it changes, and a section that takes in the next is known whole.
#[test]
fn an_edit_far_in_a_long_file_reads_a_little() {
    let mut document = highlighted(Language::Cabal, &long(1_000));
    assert_eq!(document.defuns().iter().count(), 1_000);
    let middle = document.text.to_string().find("flag f500").unwrap();
    for (old, new) in [
        (0, "x"),
        (1, ""),
        (0, " "),
        (1, ""),
        (9, ""),
        (0, "library"),
    ] {
        edit(&mut document, middle, old, new);
        assert_eq!(document.parse(LONG, wall), Parsed::Done);
        let painted: usize = document.pending.ranges().iter().map(Range::len).sum();
        assert!(painted <= 3 * STRIDE, "{painted}");
        settle(&mut document);
        assert_as_fresh(&document);
    }
}

/// What edits put in: what starts a section, a field and a comment, and what moves a line in.
fn pieces() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "",
        "a",
        ":",
        " ",
        "  ",
        "\n",
        "\n\n",
        "--",
        "\"",
        "\\",
        "{",
        "}",
        "é",
        "library",
        "\nflag b\n",
        "if ",
        "else",
        "os(",
        ")",
        "\n  import: c",
        "\r\n",
        "\t",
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
        let mut document = highlighted(Language::Cabal, &format!("{TEXT}{}", long(200)));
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
        let fresh = highlighted(Language::Cabal, &document.text.to_string());
        prop_assert_eq!(definitions(&document), definitions(&fresh));
        prop_assert_eq!(runs(&document), runs(&fresh));
    }
}
