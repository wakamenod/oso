//! What is handed over of the prompts' answers.
//!
//! Must not depend on: which histories the host keeps.

use std::sync::Arc;

use crate::buffer::Buffer;
use crate::complete::Candidate;
use crate::editor::{CompletionStyle, Editor};
use crate::minibuffer::{Kind, RecordedAnswer};

fn editor() -> Editor {
    Editor::with_buffer(Buffer::from_text("a", ""))
}

/// Opens a prompt over `one` and `two` that takes any text, types `typed` and gives the answer.
fn answer(editor: &mut Editor, typed: &str) {
    let items: Arc<[Candidate]> = ["one", "two"]
        .map(|text| Candidate::new(text, "", ""))
        .into();
    let style = CompletionStyle {
        takes_input: true,
        ..CompletionStyle::default()
    };
    let prompt = editor
        .open_completion_as("Branch: ", "branch", items, style)
        .unwrap();
    editor.fill_prompt(prompt, typed.to_owned());
    editor.submit_prompt().unwrap();
    editor.take_prompt_outcome();
}

fn recorded(history: &str, text: &str, listed: bool) -> RecordedAnswer {
    RecordedAnswer {
        history: history.to_owned(),
        text: text.to_owned(),
        listed,
    }
}

#[test]
fn a_row_is_told_from_text_typed_past_the_list() {
    let mut editor = editor();
    answer(&mut editor, "two");
    answer(&mut editor, "https://person:token@host");
    let answers = editor.take_recorded_answers();
    assert_eq!(
        answers,
        [
            recorded("branch", "two", true),
            recorded("branch", "https://person:token@host", false),
        ]
    );
    assert!(editor.take_recorded_answers().is_empty(), "once");
    let shown = format!("{answers:?}");
    assert!(
        !shown.contains("token") && !shown.contains("two"),
        "{shown}"
    );
}

#[test]
fn an_answer_no_history_takes_is_not_handed_over() {
    let mut editor = editor();
    let none = Kind::Text { history: None };
    let empty = Kind::Text { history: Some("") };
    for (kind, text) in [
        (none, "a"),
        (empty, "a"),
        (
            Kind::Text {
                history: Some("line"),
            },
            "",
        ),
        (Kind::Passphrase, "a"),
    ] {
        let prompt = editor.open_prompt("Say: ", kind).unwrap();
        editor.fill_prompt(prompt, text.to_owned());
        editor.submit_prompt().unwrap();
    }
    // One a control socket request opened is not the person's.
    let line = Kind::Text {
        history: Some("line"),
    };
    let prompt = editor.open_prompt("Say: ", line).unwrap();
    editor.keep_out_of_history(prompt);
    editor.fill_prompt(prompt, "a".to_owned());
    editor.submit_prompt().unwrap();
    // Nor one with a buffer that may hold secrets in view.
    assert_eq!(editor.take_recorded_answers(), []);
    let mut editor = Editor::with_buffer(Buffer::visiting("/w/.env".into()));
    let prompt = editor.open_prompt("Say: ", line).unwrap();
    editor.fill_prompt(prompt, "a".to_owned());
    editor.submit_prompt().unwrap();
    assert_eq!(editor.take_recorded_answers(), []);
}

#[test]
fn a_clear_empties_every_history_and_what_was_not_taken() {
    let mut editor = editor();
    answer(&mut editor, "two");
    editor.carry_history("isearch", ["needle".to_owned()]);
    assert!(!editor.take_histories_cleared());
    editor.clear_histories();
    assert_eq!(editor.histories().count(), 0);
    assert!(editor.take_recorded_answers().is_empty());
    assert!(editor.take_histories_cleared());
    assert!(!editor.take_histories_cleared(), "once");
}
