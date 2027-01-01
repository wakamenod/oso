//! Tests of the highlighting of rows of fields (ADR 0384): each piece in its face, the texts nested in
//! Markdown and Org, edits that give what a fresh read gives, and that only what windows show is painted.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use oso_core::syntax::Highlight::{Comment, Constant, Markup, Strong};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::super::highlight::PIECE;
use super::super::highlight_tests::{assert_plain, assert_runs, highlighted, runs};
use super::super::tests::{LONG, apply, cases};
use super::super::{Highlighted, Parsed, wall};
use super::*;
use crate::queries::Queries;

fn language(separator: Separator, header: bool) -> Language {
    Language::Csv(Form { separator, header })
}

/// A document of `text`, all of it shown.
fn shown_whole(language: Language, text: &str) -> Document {
    let mut document = Document::new(language, Rope::from(text));
    settle(&mut document);
    document
}

fn settle(document: &mut Document) {
    assert_eq!(document.parse(LONG, wall), Parsed::Done);
    let whole = 0..document.text.len();
    let done = document.highlight(
        &mut Queries::new(),
        std::slice::from_ref(&whole),
        LONG,
        wall,
    );
    assert_eq!(done, Highlighted::Done);
}

#[test]
fn each_piece_has_its_face_by_how_the_fields_are_parted() {
    let text = "sep=;\n店舗;\"a,b\"\n渋谷店;\"1,980\"\nx;y\n";
    let document = shown_whole(language(Separator::Semicolon, true), text);
    let found = runs(&document);
    assert_runs(
        &found,
        &[
            ("sep=;", Comment),
            ("店舗", Strong),
            (";\"", Markup),
            ("a,b", Strong),
            ("1,980", Constant),
        ],
    );
    assert_plain(&found, "渋谷店");
    let document = shown_whole(language(Separator::Tab, false), "a;b\t12\n");
    assert_runs(&runs(&document), &[("\t", Markup), ("12", Constant)]);
    assert_plain(&runs(&document), "a;b");
}

#[test]
fn fences_and_org_blocks_are_coloured() {
    for (name, text) in [("csv", "aa,1"), ("tsv", "aa\t1")] {
        let markdown = format!("# T\n\n```{name}\n{text}\n{text}\n```\n");
        let org = format!("#+begin_src {name}\n{text}\n{text}\n#+end_src\n");
        for (language, text) in [(Language::Markdown, markdown), (Language::Org, org)] {
            let document = highlighted(language, &text);
            assert_runs(&runs(&document), &[("aa", Strong), ("1", Constant)]);
        }
    }
}

/// Only what windows show is painted, with some lines around it, and the rest once it is shown: what the
/// highlights of a large file cost does not follow its size.
#[test]
fn only_what_windows_show_is_painted() {
    let text = "name,12\n".repeat(100_000);
    let mut document = Document::new(language(Separator::Comma, true), Rope::from(text.as_str()));
    let mut queries = Queries::new();
    let mut paint = |document: &mut Document, shown: Range<usize>| {
        let shown = std::slice::from_ref(&shown);
        let done = document.highlight(&mut queries, shown, LONG, wall);
        assert_eq!(done, Highlighted::Done);
        assert!(document.is_highlighted(shown));
    };
    let painted = |document: &Document| {
        let runs = document.highlights().runs(0..text.len());
        let marks = runs.filter(|(_, highlight)| *highlight == Some(Markup));
        marks.map(|(range, _)| range.start).collect::<Vec<_>>()
    };
    paint(&mut document, 0..80);
    let first = painted(&document);
    // A piece more than asked for at most.
    let most = 2 * AROUND + 2 * PIECE + 80;
    assert!(first.len() * 8 <= most, "{}", first.len());
    assert_eq!(first[0], 4);
    let middle = text.len() / 2;
    paint(&mut document, middle..middle + 80);
    let both = painted(&document);
    assert!(both.len() > first.len() && both.len() * 8 <= 2 * most);
    assert!(both.contains(&(middle + 4)));
    // Nothing shown: nothing to do.
    let mut unseen = Document::new(language(Separator::Comma, true), Rope::from(text.as_str()));
    let done = unseen.highlight(&mut Queries::new(), &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
    assert_eq!(painted(&unseen), []);
}

/// A quote opened far above is known where the window is.
#[test]
fn a_quote_opened_above_reaches_what_is_shown() {
    let rows = "a,12\n".repeat(50_000);
    let mut document = shown_whole(language(Separator::Comma, true), &rows);
    let last = rows.len() - 5..rows.len();
    let has_marks = |document: &Document, range: Range<usize>| {
        let mut runs = document.highlights().runs(range);
        runs.any(|(_, highlight)| highlight.is_some())
    };
    assert!(has_marks(&document, last.clone()));
    for (old, new) in [(0, "\""), (1, "")] {
        let splice = Splice {
            start: 5,
            old_len: old,
            new_len: new.len(),
        };
        let after = apply(&document.text.clone(), &[(splice, new.to_owned())]);
        document.edit(&[splice], &after);
        settle(&mut document);
        let end = document.text.len();
        assert_eq!(has_marks(&document, end - 5..end), new.is_empty());
    }
}

const ATOMS: [&str; 10] = ["a", "1", ",", "\"", "\n", "\r\n", "é", " ", "sep=;", "\"\""];

proptest! {
    #![proptest_config(cases(64))]

    /// Any run of edits leaves the colours a fresh read gives.
    #[test]
    fn edits_give_what_a_fresh_read_gives(
        start in prop::collection::vec(0..ATOMS.len(), 0..400),
        repeat in 1..40usize,
        edits in prop::collection::vec((any::<prop::sample::Index>(), 0..20usize, prop::collection::vec(0..ATOMS.len(), 0..6)), 1..6),
    ) {
        let text = |atoms: &[usize]| atoms.iter().map(|&at| ATOMS[at]).collect::<String>();
        let language = language(Separator::Comma, true);
        let mut document = shown_whole(language, &text(&start).repeat(repeat));
        for (at, old, new) in edits {
            let rope = document.text.clone();
            let from = rope.clip_offset(at.index(rope.len() + 1), Bias::Left);
            let to = rope.clip_offset((from + old).min(rope.len()), Bias::Right);
            let new = text(&new);
            let splice = Splice { start: from, old_len: to - from, new_len: new.len() };
            let after = apply(&rope, &[(splice, new)]);
            document.edit(&[splice], &after);
            settle(&mut document);
            let fresh = shown_whole(language, &document.text.to_string());
            prop_assert_eq!(runs(&document), runs(&fresh));
        }
    }
}
