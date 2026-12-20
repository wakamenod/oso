//! The chords of a native session's composer that ask for an answer to its call or its plan (ADR 0308).
//!
//! Must not depend on: `app` or winit; these drive the default dispatcher.

use oso_core::editor::{Editor, NativeAction};

use super::Dispatcher;
use super::composer_tests::{actions, composer, text};
use super::motion_tests::send;

/// The composer's chords ask for an answer to what waits, whatever is written there, and write nothing; a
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
