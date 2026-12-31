//! Tests of the agent channel's question with keys of its own (ADR 0315, ADR 0382).
//!
//! Must not depend on: `command`, `keymap` or the host's window.

use crate::editor::Editor;
use crate::frame::FrameSize;
use crate::minibuffer::{KeyAnswer, Outcome, PromptError};

const ANSWERS: &[KeyAnswer] = &[
    KeyAnswer {
        key: 'y',
        chip: " y ",
        verb: "look",
    },
    KeyAnswer {
        key: 'A',
        chip: " A ",
        verb: "look and act",
    },
    KeyAnswer {
        key: 'd',
        chip: " d ",
        verb: "another",
    },
    KeyAnswer {
        key: 'n',
        chip: " n ",
        verb: "no",
    },
];

#[test]
fn an_agents_question_with_keys_of_its_own_waits_and_c_g_puts_it_off() {
    let mut editor = Editor::default();
    let tiled = editor.window().id();
    let id = (editor.ask_for_agent_keyed("Lend it?", "save-buffer", ANSWERS)).unwrap();
    assert!(editor.prompt().is_none(), "nothing opens by itself");
    assert_eq!(editor.window().id(), tiled);
    // While it waits no key answers it.
    assert_eq!(editor.answer_question_key('y'), Err(PromptError::NoPrompt));
    let waiting = &editor.waiting_prompts()[0];
    assert!(waiting.from_agent());
    assert_eq!(waiting.label(), "Agent: Lend it? (y, A, d or n)");

    assert_eq!(editor.open_waiting_prompt(), Ok(id));
    editor.quit();
    assert!(editor.prompt().is_none());
    assert_eq!(editor.waiting_prompts()[0].id(), id, "it waits on");
    assert!(editor.take_prompt_outcome().is_none(), "and nothing ran");
    assert!(!editor.take_agents_answer());
}

#[test]
fn each_key_of_an_agents_question_is_told_to_its_command_as_the_agents() {
    for key in ['y', 'A', 'd', 'n'] {
        let mut editor = Editor::default();
        (editor.ask_for_agent_keyed("Lend it?", "save-buffer", ANSWERS)).unwrap();
        editor.open_waiting_prompt().unwrap();
        // A key that is none of its own leaves it open.
        assert_eq!(editor.answer_question_key('a'), Err(PromptError::NoPrompt));
        editor.answer_question_key(key).unwrap();
        assert!(editor.prompt().is_none() && editor.waiting_prompts().is_empty());
        match editor.take_prompt_outcome() {
            Some(Outcome::RunKey("save-buffer", told)) => assert_eq!(told, key),
            other => panic!("{key}: {other:?}"),
        }
        assert!(editor.take_agents_answer(), "{key}");
    }
}

#[test]
fn a_question_of_the_persons_own_is_not_the_agents() {
    let mut editor = Editor::default();
    editor
        .ask_keyed("Lend it?", "save-buffer", ANSWERS)
        .unwrap();
    assert!(!editor.prompt().unwrap().from_agent(), "it opens at once");
    editor.answer_question_key('y').unwrap();
    assert!(!editor.take_agents_answer());
}

#[test]
fn an_agents_question_withdrawn_takes_no_key() {
    let mut editor = Editor::default();
    let mut ask = || (editor.ask_for_agent_keyed("Lend it?", "save-buffer", ANSWERS)).unwrap();
    let (open, waits) = (ask(), ask());
    editor.go_to_waiting_prompt(open).unwrap();
    for id in [open, waits] {
        assert!(editor.withdraw_agent_question(id));
    }
    assert_eq!(editor.answer_question_key('y'), Err(PromptError::NoPrompt));
    assert!(editor.take_prompt_outcome().is_none());
}

/// What the fit says is what the question then does, at each height.
#[test]
fn an_agents_question_fits_as_it_is_then_drawn() {
    let long = format!("Lend it? {}", "It sees all of it. ".repeat(20));
    let mut seen = [false; 2];
    for rows in 8..40 {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize { rows, columns: 80 });
        let fits = editor.agent_keyed_question_fits(&long, ANSWERS);
        (editor.ask_for_agent_keyed(&long, "save-buffer", ANSWERS)).unwrap();
        editor.open_waiting_prompt().unwrap();
        assert_eq!(editor.prompt_layout().unwrap().label_cut, !fits, "{rows}");
        seen[usize::from(fits)] = true;
    }
    assert_eq!(seen, [true; 2], "both were tried");
}
