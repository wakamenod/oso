//! Tests of the person's own snippets in the list (ADR 0383): where their rows stand, that the list opens
//! over a whole word of theirs, that they go in whole, and where they are left out.
//!
//! Must not depend on: the host, its files or its servers; these drive the editor alone.

use super::tests::{at, item, open, plain, selected, template, text};
use super::*;
use crate::editor::CompletionPopupItem;

fn mine(word: &str, marked: &str) -> CompletionPopupItem {
    CompletionPopupItem {
        label: word.into(),
        own: true,
        ..template(marked)
    }
}

fn rows(editor: &Editor) -> Vec<String> {
    (editor.completion_popup().into_iter())
        .flat_map(CompletionPopup::rows)
        .map(|(_, row)| row.text().to_owned())
        .collect()
}

#[test]
fn own_rows_that_start_with_the_word_lead_and_an_exact_match_leads_them() {
    let mut editor = at("tf|");
    let items = || {
        vec![
            plain("tfn"),
            plain("tf_all"),
            mine("tfntable", "x"),
            mine("atf", "y"),
        ]
    };
    open(&mut editor, false, items()).unwrap();
    assert_eq!(rows(&editor), ["tfntable", "tfn", "tf_all", "atf"]);
    let mut editor = at("tfn|");
    open(&mut editor, false, items()).unwrap();
    assert_eq!(rows(&editor), ["tfn", "tfntable"]);
}

#[test]
fn the_list_opens_over_the_whole_word_of_one_and_it_goes_in_whole() {
    let mut editor = at("tfn|");
    let own = || vec![mine("tfn", "#[test]\nfn «name»() {}")];
    open(&mut editor, false, own()).unwrap();
    assert_eq!(rows(&editor), ["tfn"]);
    assert_eq!(editor.take_completion_resolve(), None, "no server knows it");
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "#[test]\nfn name() {}");
    assert_eq!(selected(&editor), "name");
    // Before a `(` and by the name's key too: its text has no name.
    let mut editor = at("tfn|(1)");
    open(&mut editor, false, own()).unwrap();
    assert!(!editor.completion_popup_names());
    editor.completion_popup_insert_name().unwrap();
    assert_eq!(text(&editor), "#[test]\nfn name() {}(1)");
}

#[test]
fn off_the_first_row_another_key_leaves_the_text_as_typed() {
    let mut editor = at("to|");
    let items = vec![mine("to", "TO"), mine("todo", "TODO(«who»): ")];
    open(&mut editor, false, items).unwrap();
    editor.completion_popup_move(1);
    assert!(editor.completion_preview().is_none());
    editor.commit_completion_preview();
    assert_eq!(text(&editor), "to");
}

#[test]
fn they_are_left_out_after_what_names_a_member() {
    for (marked, there) in [
        ("a.t|", false),
        ("A::t|", false),
        ("a->t|", false),
        ("a: t|", true),
        ("a > t|", true),
        ("(t|", true),
        ("t|", true),
    ] {
        let mut editor = at(marked);
        let items = vec![plain("tab"), item("tag", "tag"), mine("tfn", "x")];
        open(&mut editor, false, items).unwrap();
        assert_eq!(rows(&editor).contains(&"tfn".to_owned()), there, "{marked}");
    }
    let mut editor = at("a.t|");
    let alone = open(&mut editor, true, vec![mine("tfn", "x")]);
    assert_eq!(alone, Err(Some("No completions")));
}

#[test]
fn the_common_start_of_their_words_goes_in_first() {
    let mut editor = at("t|");
    let items = vec![mine("tfn", "one"), mine("tfntable", "two")];
    open(&mut editor, true, items).unwrap();
    assert_eq!(text(&editor), "tfn");
    assert_eq!(rows(&editor), ["tfn", "tfntable"]);
}
