//! What is handed over of the prompts' answers.
//!
//! Must not depend on: which histories the host keeps.

use std::sync::Arc;

use crate::buffer::Buffer;
use crate::complete::Candidate;
use crate::editor::{CompletionStyle, Editor};
use crate::minibuffer::{Kind, PromptId, RecordedAnswer};

fn editor() -> Editor {
    Editor::with_buffer(Buffer::from_text("a", ""))
}

/// Opens a prompt over `one` and `two` that takes any text.
fn open(editor: &mut Editor) -> PromptId {
    let items: Arc<[Candidate]> = ["one", "two"]
        .map(|text| Candidate::new(text, "", ""))
        .into();
    let style = CompletionStyle {
        takes_input: true,
        ..CompletionStyle::default()
    };
    (editor.open_completion_as("Branch: ", "branch", items, style)).unwrap()
}

/// Types `typed` at that prompt and gives the answer.
fn answer(editor: &mut Editor, typed: &str) {
    let prompt = open(editor);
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

/// `RET` on a part of a row gives the row. `M-RET` gives what is typed, which is no row, also
/// where the list has one of the same text.
#[test]
fn what_m_ret_gives_is_typed_and_not_a_row() {
    let mut editor = editor();
    answer(&mut editor, "tw");
    for typed in ["tw", "two"] {
        let prompt = open(&mut editor);
        editor.fill_prompt(prompt, typed.to_owned());
        editor.submit_typed().unwrap();
        editor.take_prompt_outcome();
    }
    assert_eq!(
        editor.take_recorded_answers(),
        [
            recorded("branch", "two", true),
            recorded("branch", "tw", false),
            recorded("branch", "two", false),
        ]
    );
}

/// A secret put in the prompt makes the whole answer one, a row or not.
#[test]
fn an_answer_a_secret_was_put_in_is_not_handed_over() {
    for text in ["two", "hunter2"] {
        let mut editor = editor();
        let prompt = open(&mut editor);
        editor.fill_prompt_with_secret(prompt, text.to_owned());
        editor.submit_typed().unwrap();
        assert_eq!(editor.take_recorded_answers(), [], "{text}");
        assert_eq!(editor.histories().count(), 0, "nor recorded: {text}");
    }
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
