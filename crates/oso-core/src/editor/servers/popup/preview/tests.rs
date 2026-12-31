//! Tests of the completion popup's preview (ADR 0238, (b)): shown off the first row only, no
//! edit while it shows, gone with the popup, stale once anything moved, and committed as one
//! undo step of its own.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use std::ops::Range;

use crate::buffer::Buffer;
use crate::display_map::{DisplayPoint, Preedit};
use crate::editor::Editor;
use crate::editor::servers::{CompletionPopupAnswer, CompletionPopupItem};
use crate::frame::FrameSize;
use crate::selection::SelectionSet;
use crate::window::Screen;

/// An editor showing `text` with the cursor at `at`, and a popup over `labels` open there.
fn popup(text: &str, at: usize, labels: &[&str]) -> Editor {
    let items = labels.iter().map(|label| item(label, None)).collect();
    with_items(text, at, items)
}

fn with_items(text: &str, at: usize, items: Vec<CompletionPopupItem>) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", text));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor.current_mut().0.selections = SelectionSet::new(at);
    let at = editor.ask_at();
    let answer = CompletionPopupAnswer {
        serial: 7,
        at,
        revision: at.revision,
        items,
        incomplete: false,
        invoked: false,
    };
    editor.open_completion_popup(answer).unwrap();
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

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

fn preview(editor: &Editor) -> Option<(String, usize)> {
    let preview = editor.completion_preview()?;
    assert!(preview.is_preview());
    Some((preview.text().to_owned(), preview.hides()))
}

#[test]
fn a_row_not_the_first_is_previewed_over_the_word_and_nothing_is_edited() {
    let mut editor = popup("let x = pri;", 11, &["println", "printf"]);
    assert_eq!(preview(&editor), None, "the first row is not previewed");
    editor.completion_popup_move(1);
    assert_eq!(preview(&editor), Some(("printf".into(), 3)));
    assert_eq!(text(&editor), "let x = pri;");
    assert!(!editor.current().1.is_modified());
    // The screen draws it in place of `pri`, and `;` after it.
    let mut screen = Screen::default();
    editor.screen(&mut screen);
    assert_eq!(screen.preedit(), Some((DisplayPoint::new(0, 8), 6)));
    // Back on the first row, or once the popup closes, there is none.
    editor.completion_popup_move(1);
    assert_eq!(preview(&editor), None, "cycled back to the first");
    editor.completion_popup_move(-1);
    assert!(preview(&editor).is_some());
    editor.close_completion_popup();
    assert_eq!(preview(&editor), None);
    assert_eq!(text(&editor), "let x = pri;");
}

#[test]
fn committing_inserts_the_row_as_one_undo_step() {
    let mut editor = popup("let x = pri;", 11, &["println", "printf"]);
    editor.completion_popup_move(1);
    editor.commit_completion_preview();
    assert_eq!(text(&editor), "let x = printf;");
    assert!(editor.completion_popup().is_none());
    assert_eq!(editor.window().selections.primary().cursor, 14);
    editor.undo().unwrap();
    assert_eq!(text(&editor), "let x = pri;");
}

#[test]
fn committing_with_no_preview_does_nothing() {
    let mut editor = popup("let x = pri;", 11, &["println", "printf"]);
    editor.commit_completion_preview();
    assert_eq!(text(&editor), "let x = pri;");
    assert!(
        editor.completion_popup().is_some(),
        "the first row stays as it was"
    );
}

#[test]
fn a_preview_is_not_drawn_once_the_cursor_moved() {
    let mut editor = popup("let x = pri;", 11, &["println", "printf"]);
    editor.completion_popup_move(1);
    editor.current_mut().0.selections = SelectionSet::new(10);
    assert_eq!(preview(&editor), None);
}

#[test]
fn an_input_methods_composition_commits_it_first() {
    let mut editor = popup("let x = pri;", 11, &["println", "printf"]);
    editor.completion_popup_move(1);
    editor.set_preedit(Some(Preedit::new("か".into(), None)));
    assert_eq!(text(&editor), "let x = printf;");
    assert!(editor.completion_preview().is_none());
    let mut screen = Screen::default();
    editor.screen(&mut screen);
    assert_eq!(screen.preedit(), Some((DisplayPoint::new(0, 14), 2)));
}

#[test]
fn a_row_that_replaces_past_the_cursor_or_holds_a_line_break_is_not_previewed() {
    // `pri|nt`: the second item replaces through `nt`.
    let items = vec![item("println", None), item("printf", Some(8..13))];
    let mut editor = with_items("let x = print", 11, items);
    editor.completion_popup_move(1);
    assert_eq!(preview(&editor), None);
    let mut editor = popup("let x = pri", 11, &["println", "pri\nx"]);
    editor.completion_popup_move(1);
    assert_eq!(preview(&editor), None);
}
