//! Tests of what `C-M-i`'s answer does first (ADR 0238, (c)): the common prefix in, at each
//! cursor that shares the word, a sole match in whole with its resolve asked after, and
//! nothing for an automatic answer, a prefix the word does not start, or items that replace
//! more than the word.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use std::ops::Range;

use crate::buffer::Buffer;
use crate::editor::Editor;
use crate::editor::servers::{CompletionPopupAnswer, CompletionPopupItem};
use crate::frame::FrameSize;
use crate::selection::{Selection, SelectionSet};

/// An editor showing `text` with the cursor at `at`, wide enough for a popup.
fn editing(text: &str, at: usize) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", text));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor.current_mut().0.selections = SelectionSet::new(at);
    editor
}

fn item(label: &str, range: Option<Range<usize>>) -> CompletionPopupItem {
    CompletionPopupItem {
        label: label.into(),
        annotation: "function".into(),
        filter: None,
        text: label.into(),
        stops: Box::default(),
        choices: Box::default(),
        kind: Default::default(),
        as_is: true,
        own: false,
        range,
        extra: Vec::new(),
    }
}

/// `labels` as `C-M-i`'s answer, or an automatic one.
fn answer(editor: &Editor, labels: &[&str], invoked: bool) -> CompletionPopupAnswer {
    let items = labels.iter().map(|label| item(label, None)).collect();
    with_items(editor, items, invoked)
}

fn with_items(
    editor: &Editor,
    items: Vec<CompletionPopupItem>,
    invoked: bool,
) -> CompletionPopupAnswer {
    let at = editor.ask_at();
    CompletionPopupAnswer {
        serial: 7,
        at,
        revision: at.revision,
        items,
        incomplete: false,
        invoked,
    }
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

fn labels(editor: &Editor) -> Vec<String> {
    let popup = editor.completion_popup().unwrap();
    popup.rows().map(|(_, row)| row.text().to_owned()).collect()
}

fn cursor(editor: &Editor) -> usize {
    editor.window().selections.primary().cursor
}

#[test]
fn the_common_prefix_goes_in_first_and_the_popup_shows_over_the_matches() {
    let mut editor = editing("let x = pri", 11);
    let asked = answer(&editor, &["println", "printf", "printx"], true);
    editor.open_completion_popup(asked).unwrap();
    assert_eq!(text(&editor), "let x = print");
    assert_eq!(cursor(&editor), 13);
    assert_eq!(labels(&editor), ["println", "printf", "printx"]);
    // One undo step gives the word back.
    editor.close_completion_popup();
    editor.undo().unwrap();
    assert_eq!(text(&editor), "let x = pri");
}

#[test]
fn an_exact_match_among_longer_ones_shows_first_once_the_prefix_is_in() {
    let mut editor = editing("printl", 6);
    let asked = answer(&editor, &["println_x", "println"], true);
    editor.open_completion_popup(asked).unwrap();
    assert_eq!(text(&editor), "println");
    assert_eq!(labels(&editor), ["println", "println_x"]);
}

#[test]
fn with_the_common_part_typed_nothing_changes_and_the_popup_shows() {
    let mut editor = editing("print", 5);
    let asked = answer(&editor, &["println", "printf"], true);
    editor.open_completion_popup(asked).unwrap();
    assert_eq!(text(&editor), "print");
    assert_eq!(labels(&editor), ["println", "printf"]);
}

#[test]
fn a_sole_match_goes_in_whole_and_its_resolve_is_asked_after() {
    let mut editor = editing("printl", 6);
    let asked = answer(&editor, &["println", "format"], true);
    editor.open_completion_popup(asked).unwrap();
    assert_eq!(text(&editor), "println");
    assert!(editor.completion_popup().is_none());
    assert_eq!(editor.take_completion_resolve(), Some((7, 0)));
    assert_eq!(editor.take_completion_resolve(), None, "once");
}

#[test]
fn an_automatic_answer_inserts_nothing() {
    let mut editor = editing("pri", 3);
    let asked = answer(&editor, &["println", "printf"], false);
    editor.open_completion_popup(asked).unwrap();
    assert_eq!(text(&editor), "pri");
    let mut editor = editing("printl", 6);
    let asked = answer(&editor, &["println", "format"], false);
    editor.open_completion_popup(asked).unwrap();
    assert_eq!(text(&editor), "printl");
    assert_eq!(labels(&editor), ["println"]);
}

#[test]
fn a_prefix_the_word_does_not_start_case_and_all_is_not_inserted() {
    // The matcher ignores case here; the prefix test does not.
    let mut editor = editing("pri", 3);
    let asked = answer(&editor, &["PrintLn", "PrintF"], true);
    editor.open_completion_popup(asked).unwrap();
    assert_eq!(text(&editor), "pri");
    assert_eq!(labels(&editor), ["PrintLn", "PrintF"]);
}

#[test]
fn the_prefix_ends_where_the_word_does_and_the_popup_stays() {
    for (typed, labels, after) in [
        (
            "HEA",
            ["HEALTHCHECK --interval", "HEALTHCHECK NONE"],
            "HEALTHCHECK",
        ),
        ("gi", ["git-lfs", "git-log"], "git"),
        // Nothing of a word is shared.
        ("", ["\"small\"", "\"large\""], ""),
    ] {
        let mut editor = editing(typed, typed.len());
        let answer = answer(&editor, &labels, true);
        editor.open_completion_popup(answer).unwrap();
        assert_eq!(text(&editor), after);
        assert_eq!(
            editor.completion_popup().map(|popup| popup.len()),
            Some(2),
            "{typed}"
        );
    }
}

#[test]
fn items_that_replace_more_than_the_word_get_no_prefix() {
    let mut editor = editing("x.pri", 5);
    let items = vec![item("println", Some(0..5)), item("printf", Some(0..5))];
    editor
        .open_completion_popup(with_items(&editor, items, true))
        .unwrap();
    assert_eq!(text(&editor), "x.pri");
}

#[test]
fn the_prefix_goes_in_at_each_cursor_whose_word_is_the_primary_s() {
    let mut editor = editing("pri\npri\nxpri\n", 3);
    let cursors = vec![Selection::at(3), Selection::at(7), Selection::at(12)];
    editor.current_mut().0.selections = SelectionSet::from_parts(cursors, 0).unwrap();
    let asked = answer(&editor, &["println", "printf"], true);
    editor.open_completion_popup(asked).unwrap();
    assert_eq!(
        text(&editor),
        "print\nprint\nxpri\n",
        "not where the word is longer"
    );
    assert_eq!(labels(&editor), ["println", "printf"]);
}
