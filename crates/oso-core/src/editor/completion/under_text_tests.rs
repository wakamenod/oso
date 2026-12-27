//! Tests of a list under a prompt that reads any text (ADR 0361): what is selected as its rows
//! come late.
//!
//! Must not depend on: threads or the file system; the rows are made up.

use std::sync::Arc;

use crate::complete::Candidate;
use crate::editor::Editor;
use crate::editor::edit_tests::edit;
use crate::minibuffer::{Kind, PromptId};

fn rows(texts: &[&str]) -> Arc<[Candidate]> {
    (texts.iter())
        .map(|text| Candidate::new(*text, "", ""))
        .collect()
}

fn reading() -> (Editor, PromptId) {
    let mut editor = Editor::default();
    let kind = Kind::Text {
        history: Some("compile"),
    };
    let id = editor.open_prompt("Run: ", kind).unwrap();
    (editor, id)
}

fn type_in(editor: &mut Editor, text: &str) {
    let id = editor.prompt().unwrap().buffer();
    let end = editor.buffer(id).unwrap().text().len();
    editor.apply_edits(id, &[edit(0..end, text)]).unwrap();
    editor.match_completion();
}

/// What `RET` would take: a row, or `None` for what is typed.
fn selected(editor: &Editor) -> Option<String> {
    let candidates = editor.prompt()?.candidates()?;
    (candidates.selected_candidate()).map(|row| row.text().to_owned())
}

#[test]
fn with_none_chosen_a_row_is_selected_only_once_it_is_moved_to() {
    let (mut editor, id) = reading();
    assert!(editor.list_under_text(id, rows(&["just ci", "just test"]), false));
    assert_eq!(selected(&editor), None);
    type_in(&mut editor, "just");
    assert_eq!(selected(&editor), None);
    type_in(&mut editor, "");
    assert_eq!(selected(&editor), None);
    editor.move_completion(1).unwrap();
    assert_eq!(selected(&editor).as_deref(), Some("just ci"));
}

#[test]
fn rows_that_come_late_keep_what_was_typed_and_moved_to() {
    let mut editor = Editor::default();
    let id = (editor.open_text_over("Run: ", "compile", rows(&["a 1", "a 2"]))).unwrap();
    let all = || rows(&["a 1", "a 2", "a 3"]);
    assert!(editor.list_under_text(id, all(), true));
    assert_eq!(selected(&editor).as_deref(), Some("a 1"));
    editor.move_completion(1).unwrap();
    assert!(editor.list_under_text(id, all(), true));
    assert_eq!(selected(&editor).as_deref(), Some("a 2"));
    type_in(&mut editor, "a");
    assert!(editor.list_under_text(id, all(), true));
    assert_eq!(selected(&editor), None, "what is typed is the answer");
    assert_eq!(editor.prompt().unwrap().candidates().unwrap().len(), 3);
}

#[test]
fn rows_show_only_under_the_innermost_prompt_that_reads_text() {
    let (mut editor, id) = reading();
    editor.ask("Sure?", "other").unwrap();
    let question = editor.prompt().unwrap().id();
    assert!(!editor.list_under_text(id, rows(&["a"]), true));
    assert!(!editor.list_under_text(question, rows(&["a"]), true));
}
