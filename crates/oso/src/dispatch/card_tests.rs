//! The keys that answer from a native session's composer: a letter the host said answers the card
//! (ADR 0180), and the chords that ask for an answer to a call (ADR 0308).
//!
//! Must not depend on: `app` or winit; these drive the default dispatcher.

use oso_core::buffer::Buffer;
use oso_core::editor::{Editor, NativeAction};

use super::Dispatcher;
use super::composer_tests::{actions, composer, text};
use super::motion_tests::send;

/// Types `key` as one the host said answers the card.
fn answers(d: &mut Dispatcher, editor: &mut Editor, key: &str) {
    d.set_key_answers_card(true);
    send(d, editor, key);
    d.take_key_answered_card();
}

#[test]
fn a_key_the_host_said_answers_the_card_runs_the_cards_command_in_an_empty_composer() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    for key in ["y", "n", "N"] {
        answers(&mut d, &mut editor, key);
    }
    assert_eq!(
        actions(&mut editor),
        [NativeAction::Allow, NativeAction::Deny, NativeAction::Note]
    );
    assert_eq!(text(&editor), "", "none of them is typed");
    // With no word of the host's, each is typed, as ever; and its word holds for one key.
    send(&mut d, &mut editor, "y");
    assert_eq!(text(&editor), "y");
    assert_eq!(actions(&mut editor), []);
}

#[test]
fn what_the_host_said_answers_nothing_where_the_key_would_not_be_typed_first() {
    // With text in the composer.
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "dra");
    answers(&mut d, &mut editor, "y");
    assert_eq!(text(&editor), "ydra");
    // After a prefix argument, in a prompt, and in a buffer that is no composer.
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    send(&mut d, &mut editor, "M-2");
    answers(&mut d, &mut editor, "y");
    assert_eq!(text(&editor), "yy");
    send(&mut d, &mut editor, "DEL DEL M-x");
    answers(&mut d, &mut editor, "y");
    assert!(editor.prompt().is_some());
    send(&mut d, &mut editor, "C-g");
    let other = editor.add_buffer(Buffer::from_text("notes", ""));
    editor.show(other);
    answers(&mut d, &mut editor, "n");
    assert_eq!(text(&editor), "n");
    // A key of a sequence, and one the host's word came too late for.
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    send(&mut d, &mut editor, "C-c");
    d.set_key_answers_card(true);
    send(&mut d, &mut editor, "y");
    assert!(
        !d.take_key_answered_card(),
        "a call's chord, not the card's"
    );
    assert_eq!(actions(&mut editor), [NativeAction::Allow], "the chord's");
    send(&mut d, &mut editor, "C-x");
    answers(&mut d, &mut editor, "y");
    send(&mut d, &mut editor, "a");
    assert_eq!(text(&editor), "a");
    assert_eq!(actions(&mut editor), [], "nothing was answered");
}

/// The composer's chords ask for an answer to a call, whatever is written there, and write nothing; a
/// letter alone is text, and `C-c n` begins the notes' keys as everywhere (ADR 0308).
#[test]
fn the_composers_chords_ask_for_an_answer_and_a_letter_is_text() {
    for draft in ["", "a draft"] {
        let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
        composer(&mut editor, draft);
        let at = editor.window().selections.clone();
        send(&mut d, &mut editor, "C-c y C-c d C-c D C-u C-c y");
        assert_eq!(
            actions(&mut editor),
            [
                NativeAction::Allow,
                NativeAction::Deny,
                NativeAction::Note,
                // With an argument, what the composer refuses.
                NativeAction::Unread,
            ]
        );
        assert_eq!(text(&editor), draft);
        assert_eq!(editor.window().selections, at);
        send(&mut d, &mut editor, "y n d N D");
        assert_eq!(text(&editor), format!("yndND{draft}"));
        assert_eq!(actions(&mut editor), []);
        send(&mut d, &mut editor, "C-c n");
        assert!(d.keys_in_progress(), "the notes' keys go on");
        send(&mut d, &mut editor, "C-g");
        assert_eq!(actions(&mut editor), []);
    }
}

/// No chord answers from a macro, from input held back, or as a held key's repeat.
#[test]
fn only_a_chord_pressed_now_asks_for_an_answer() {
    let asked = [NativeAction::Allow, NativeAction::Deny, NativeAction::Note];
    let keys = "C-c y C-c d C-c D";
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    d.as_held(&mut editor, |d, editor| {
        send(d, editor, keys);
        oso_core::command::Effects::default()
    });
    assert_eq!(actions(&mut editor), [], "held back");
    d.set_key_repeats(true);
    send(&mut d, &mut editor, keys);
    assert_eq!(actions(&mut editor), [], "a repeat");
    d.set_key_repeats(false);
    send(&mut d, &mut editor, &format!("C-x ( {keys} C-x )"));
    assert_eq!(actions(&mut editor), asked, "as it is recorded");
    send(&mut d, &mut editor, "C-x e");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while editor.macro_replaying() {
        d.replay(&mut editor, until);
    }
    assert_eq!(actions(&mut editor), [], "replayed");
    assert_eq!(text(&editor), "");
}

#[test]
fn a_key_that_ran_the_cards_command_says_so_and_a_typed_one_does_not() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    d.set_key_answers_card(true);
    send(&mut d, &mut editor, "y");
    assert!(d.take_key_answered_card());
    assert!(!d.take_key_answered_card(), "taken");
    composer(&mut editor, "draft");
    d.set_key_answers_card(true);
    send(&mut d, &mut editor, "y");
    assert!(!d.take_key_answered_card(), "typed: its repeats type too");
}

#[test]
fn a_replayed_macro_types_in_the_composer_what_answered_as_it_was_recorded() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    send(&mut d, &mut editor, "C-x (");
    answers(&mut d, &mut editor, "n");
    send(&mut d, &mut editor, "C-x )");
    assert_eq!(actions(&mut editor), [NativeAction::Deny]);
    answers(&mut d, &mut editor, "C-x e");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while editor.macro_replaying() {
        d.replay(&mut editor, until);
    }
    assert_eq!(actions(&mut editor), [], "a macro answers nothing");
    assert_eq!(text(&editor), "n");
}
