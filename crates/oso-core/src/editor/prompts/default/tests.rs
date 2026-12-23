//! Tests of a prompt's default (ADR 0138, step 14; ADR 0315, step 6): `M-n` gives it from what
//! was typed, `M-p` gives that back, the history walks as before, an empty `RET` takes an
//! offered one, a filled answer is no default, a said one is shown only, and a passphrase takes
//! none.
//!
//! Must not depend on: `command` or `keymap`.

use crate::buffer::{Buffer, Replacement};
use crate::date::Date;
use crate::editor::Editor;
use crate::minibuffer::{Kind, Outcome, PromptError};

fn typed(editor: &mut Editor, text: &str) {
    let id = editor.prompt().unwrap().buffer();
    let edit = Replacement { range: 0..0, text };
    editor.apply_edits(id, &[edit]).unwrap();
}

fn shown(editor: &Editor) -> String {
    let id = editor.prompt().unwrap().buffer();
    editor.buffer(id).unwrap().text().to_string()
}

fn with_history(editor: &mut Editor, answers: &[&str]) {
    for answer in answers {
        let kind = Kind::Text {
            history: Some("lsp-rename"),
        };
        editor.open_prompt("Rename to: ", kind).unwrap();
        typed(editor, answer);
        editor.submit_prompt().unwrap();
    }
}

#[test]
fn m_n_gives_the_default_and_m_p_what_was_typed_back() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "let value = 1;\n"));
    with_history(&mut editor, &["older"]);
    let kind = Kind::Text {
        history: Some("lsp-rename"),
    };
    let prompt = editor.open_prompt("Rename ‘value’ to: ", kind).unwrap();
    editor.offer_prompt_default(prompt, "value");
    typed(&mut editor, "va");
    editor.walk_history(false).unwrap();
    assert_eq!(shown(&editor), "value");
    assert_eq!(
        editor.walk_history(false),
        Err(PromptError::Invalid),
        "past the default"
    );
    editor.walk_history(true).unwrap();
    assert_eq!(shown(&editor), "va", "what was typed comes back");
    editor.walk_history(true).unwrap();
    assert_eq!(shown(&editor), "older", "the history is walked as before");
    editor.walk_history(false).unwrap();
    assert_eq!(shown(&editor), "va");
    editor.walk_history(false).unwrap();
    assert_eq!(shown(&editor), "value");
}

fn answered(editor: &mut Editor) -> String {
    match editor.take_prompt_outcome() {
        Some(Outcome::Answered { text, .. }) => text,
        _ => panic!("no answer"),
    }
}

#[test]
fn an_offered_default_shows_while_the_answer_is_empty_and_an_empty_ret_takes_it() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "let value = 1;\n"));
    let prompt = editor
        .open_prompt("Say: ", Kind::Text { history: None })
        .unwrap();
    editor.offer_prompt_default(prompt, "hello");
    assert_eq!(shown(&editor), "", "the input stays empty");
    assert_eq!(editor.prompt().unwrap().shown_default(), Some("hello"));
    editor.submit_prompt().unwrap();
    assert_eq!(answered(&mut editor), "hello");

    // What is typed is the answer, and `M-n` gives the default with no history.
    let prompt = editor
        .open_prompt("Say: ", Kind::Text { history: None })
        .unwrap();
    editor.offer_prompt_default(prompt, "hello");
    typed(&mut editor, "hi");
    editor.submit_prompt().unwrap();
    assert_eq!(answered(&mut editor), "hi");
    let prompt = editor
        .open_prompt("Say: ", Kind::Text { history: None })
        .unwrap();
    editor.offer_prompt_default(prompt, "hello");
    editor.walk_history(false).unwrap();
    assert_eq!(shown(&editor), "hello");
}

#[test]
fn a_filled_answer_is_no_default_and_m_p_empties_it() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "let value = 1;\n"));
    let prompt = editor
        .open_prompt("Issue: ", Kind::Text { history: None })
        .unwrap();
    editor.fill_prompt(prompt, "#12");
    assert_eq!(shown(&editor), "#12");
    assert_eq!(editor.prompt().unwrap().shown_default(), None);
    editor.walk_history(true).unwrap();
    assert_eq!(shown(&editor), "", "M-p gives an empty answer back");
    editor.submit_prompt().unwrap();
    assert_eq!(answered(&mut editor), "", "an empty answer stays empty");
}

#[test]
fn a_prompt_filled_with_a_secret_answers_with_one() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "let value = 1;\n"));
    let prompt = editor
        .open_prompt("Arguments: ", Kind::Text { history: None })
        .unwrap();
    editor.fill_prompt_with_secret(prompt, "--key abc");
    assert_eq!(shown(&editor), "--key abc");
    editor.submit_prompt().unwrap();
    let outcome = editor.take_prompt_outcome();
    assert!(
        matches!(outcome, Some(Outcome::Answered { secret: true, .. })),
        "{outcome:?}"
    );
}

#[test]
fn a_said_default_shows_but_an_empty_ret_gives_nothing_and_m_n_walks_the_history() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "let value = 1;\n"));
    with_history(&mut editor, &["older"]);
    let kind = Kind::Text {
        history: Some("lsp-rename"),
    };
    let prompt = editor.open_prompt("Query replace: ", kind).unwrap();
    editor.say_prompt_default(prompt, "a → b");
    assert_eq!(editor.prompt().unwrap().shown_default(), Some("a → b"));
    editor.walk_history(true).unwrap();
    assert_eq!(shown(&editor), "older", "M-p walks the history");
    editor.walk_history(false).unwrap();
    assert_eq!(shown(&editor), "");
    assert_eq!(
        editor.walk_history(false),
        Err(PromptError::Invalid),
        "M-n gives no default"
    );
    editor.submit_prompt().unwrap();
    assert_eq!(answered(&mut editor), "");
}

#[test]
fn a_date_prompt_offers_its_day() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "let value = 1;\n"));
    let day = Date::new(2026, 12, 14).unwrap();
    editor.open_date_prompt("Date: ", day, day).unwrap();
    assert_eq!(editor.prompt().unwrap().shown_default(), Some("2026-12-14"));
    editor.walk_history(false).unwrap();
    assert_eq!(shown(&editor), "2026-12-14", "M-n gives it");
}

#[test]
fn a_passphrase_or_a_prompt_gone_takes_no_default() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "let value = 1;\n"));
    let prompt = editor
        .open_prompt("Passphrase: ", Kind::Passphrase)
        .unwrap();
    editor.offer_prompt_default(prompt, "secret");
    assert!(editor.walk_history(false).is_err());
    assert_eq!(shown(&editor), "");
    editor.submit_prompt().unwrap();
    editor.offer_prompt_default(prompt, "late");
    assert!(editor.prompt().is_none());
}
