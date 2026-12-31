//! Tests of literate Haskell (ADR 0375, step 7): the colours of both forms and of the marks, an outline that prose does
//! not cut, and edits against reading anew.
//!
//! Must not depend on: the worker; these call a document directly.

use std::cell::RefCell;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{Comment, Keyword, Type};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::blade_tests::clean;
use super::highlight_tests::highlighted;
use super::tests::{LONG, apply, cases};
use super::vue_tests::assert_all;
use super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

const LITERATE: &str = "It's a (module\n\n> module A where\n>\n> f :: Int -> T\n\nwhere f is defined:\n\n\
    > f 0 = g\n\nand then\n\n> f n = h\n>   where\n>     h = n\n\n\\begin{code}\nk = do\n  f 1\n\\end{code}\n\nThe where\n";

fn read(text: &str) -> Document {
    highlighted(Language::Literate, text)
}

/// Puts `new` in place of `old_len` bytes from `start` on, and highlights what that changed.
fn edit(document: &mut Document, start: usize, old_len: usize, new: &str) {
    edit_with(&mut Queries::new(), document, start..start + old_len, new);
}

/// [`edit`], in place of `old`, with `queries` that stay compiled.
fn edit_with(
    queries: &mut Queries,
    document: &mut Document,
    old: std::ops::Range<usize>,
    new: &str,
) {
    let (start, old_len) = (old.start, old.len());
    let splice = Splice {
        start,
        old_len,
        new_len: new.len(),
    };
    let now = apply(&document.text, &[(splice, new.to_owned())]);
    document.edit(&[splice], &now);
    let done = document.highlight(queries, &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
}

/// Each defun as its name and its whole text.
fn defuns(document: &Document) -> Vec<(String, String)> {
    let text = document.text.to_string();
    (document.defuns().iter())
        .map(|defun| {
            let of = |range: &std::ops::Range<usize>| text[range.clone()].to_owned();
            (of(&defun.name), of(&defun.range))
        })
        .collect()
}

#[test]
fn code_has_haskells_colours_and_prose_none() {
    let document = read(LITERATE);
    let all = |part, highlight| assert_all(&document, LITERATE, part, highlight);
    all("It's a (module\n\n", None);
    all("where f is defined:", None);
    all("The where", None);
    all("Int", Some(Type));
    all("do", Some(Keyword));
}

#[test]
fn an_entry_of_the_outline_goes_over_the_prose_in_it() {
    let document = read(LITERATE);
    let found = defuns(&document);
    let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["f", "k"]);
    let (_, f) = &found[0];
    assert!(
        f.starts_with("f :: Int") && f.trim_end().ends_with("h = n"),
        "{f:?}"
    );
}

#[test]
fn a_file_without_a_module_line_is_read_too() {
    let text = "> f = 1\n\nand\n\n> g = 2\n";
    let found = defuns(&read(text));
    let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["f", "g"]);
}

#[test]
fn a_file_with_both_forms_is_one_program() {
    let text = "> module A where\n> f = 1\n\n\\begin{code}\n  g = do\n    f\n\n  h = 2\n\\end{code}\n\n> i = do\n>\tf\n";
    let found = defuns(&read(text));
    let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["f", "g", "h", "i"]);
}

#[test]
fn the_marks_have_a_colour_of_their_own() {
    let text = "> type A = B\n\\begin{code}\nc = 1\n\\end{code}\n";
    let document = read(text);
    assert_all(&document, text, ">", Some(Comment));
    assert_all(&document, text, "type", Some(Keyword));
    assert_all(&document, text, "A", Some(Type));
    assert_all(&document, text, "\\begin{code}", Some(Keyword));
    assert_all(&document, text, "\\end{code}", Some(Keyword));
}

#[test]
fn prose_that_becomes_code_is_coloured() {
    let text = "a\n\n type A = B\n";
    let mut document = read(text);
    assert_eq!(defuns(&document), []);
    edit(&mut document, 3, 0, ">");
    assert_eq!(document.highlights().at(5), Some(Keyword));
}

#[test]
fn an_edit_in_the_prose_keeps_the_function_around_it() {
    let mut document = read(LITERATE);
    let at = LITERATE.find("and then").unwrap();
    edit(&mut document, at, 3, "or");
    assert_eq!(defuns(&document), defuns(&read(&document.text.to_string())));
    assert_eq!(defuns(&document).len(), 2);
}

/// What a run of the property below found: without its `\end{code}`, the last function goes on into the prose, and
/// when the mark was back, the outline had lost it.
#[test]
fn a_function_whose_blocks_end_was_broken_and_mended_stays_in_the_outline() {
    let mut document = read(LITERATE);
    edit(&mut document, 147, 7, "\\end{code}\n");
    edit(&mut document, 0, 6, "f");
    let before = document.text.to_string();
    edit(&mut document, 143, 0, "f");
    assert!(defuns(&document)[1].1.ends_with("The where"));
    edit(&mut document, 143, 1, "");
    assert_eq!(document.text.to_string(), before);
    assert_eq!(defuns(&document), defuns(&read(&before)));
    assert_eq!(defuns(&document)[1], ("k".to_owned(), "k = do".to_owned()));
}

/// What a later run found: the grammar may read `f 0 = g` as either of two kinds, and after these edits, the last two of
/// which take two others back, it is another than in a fresh read.
#[test]
fn an_equation_of_either_kind_stays_in_its_function() {
    let mut document = read(LITERATE);
    let edits = [
        (19, 1, "\n"),
        (1, 1, "> "),
        (99, 0, "\n"),
        (47, 7, " "),
        (47, 1, "-> T\n\nw"),
        (99, 1, ""),
    ];
    for (at, len, with) in edits {
        edit(&mut document, at, len, with);
    }
    let found = defuns(&document);
    assert_eq!(found, defuns(&read(&document.text.to_string())));
    let (name, f) = &found[0];
    assert!(name == "f" && f.ends_with("h = n"), "{found:?}");
}

/// The grammar takes a comment with no end for a part of the class before it or not, and an edit can leave either; the
/// code ends before the text does.
#[test]
fn a_comment_with_no_end_is_no_part_of_the_class_before_it() {
    let mut document = read(">class A where f::a\n\n\n>\n");
    edit(&mut document, 19, 0, "{-");
    edit(&mut document, 23, 5, "\\end{code}\n");
    let found = defuns(&document);
    assert_eq!(found, defuns(&read(&document.text.to_string())));
    assert_eq!(found[0], ("A".to_owned(), "class A where f::a".to_owned()));
}

/// Edits give the colours and the outline that reading the text anew gives, where no tree holds an error: with one,
/// what the grammar makes of it goes by the edits too. Most random edits leave an error. So two edits in a row may
/// leave one, and are then undone, which gives a text to compare in nearly each case.
#[test]
fn prop_edits_give_what_a_fresh_read_gives() {
    // Compiled once for all cases; each case still reads its texts anew.
    let queries = RefCell::new(Queries::new());
    proptest!(cases(64), |(
        edits in prop::collection::vec((0..LITERATE.len(), 0..12usize, "(> |\n|\\\\end\\{code\\}\n|f|\\(| )"), 1..6)
    )| {
        let mut queries = queries.borrow_mut();
        let mut document = Document::new(Language::Literate, Rope::from(LITERATE));
        prop_assert_eq!(document.highlight(&mut queries, &[], LONG, wall), Highlighted::Done);
        // What undoes the edits since the last text without an error.
        let mut undo = Vec::new();
        let last = edits.len() - 1;
        for (index, (at, len, with)) in edits.into_iter().enumerate() {
            let text = document.text.to_string();
            let start = at.min(text.len());
            let old = start..start + len.min(text.len() - start);
            undo.push((start..start + with.len(), text[old.clone()].to_owned()));
            edit_with(&mut queries, &mut document, old, &with);
            if clean(&document) {
                undo.clear();
            } else if undo.len() == 2 || index == last {
                while let Some((new, old)) = undo.pop() {
                    edit_with(&mut queries, &mut document, new, &old);
                }
            }
        }
        let mut fresh = Document::new(Language::Literate, document.text.clone());
        prop_assert_eq!(fresh.highlight(&mut queries, &[], LONG, wall), Highlighted::Done);
        let is_clean = clean(&document) && clean(&fresh);
        prop_assume!(is_clean);
        for byte in 0..document.text.len() {
            prop_assert_eq!(document.highlights().at(byte), fresh.highlights().at(byte), "at {}", byte);
        }
        prop_assert_eq!(defuns(&document), defuns(&fresh));
    });
}
