//! Scenario tests of the keys that zoom the frame's text, through the [`Dispatcher`]
//! (ADR 0037, ADR 0324).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every
//! OS with no window.

use oso_core::editor::Editor;
use oso_core::key::KeySequence;
use oso_core::keymap::Keymap;

use super::Dispatcher;
use super::motion_tests::{at, cursors, send};

#[test]
fn the_keys_zoom_the_frame_s_text() {
    let (mut d, mut editor) = at("one two one\n", &[0]);
    for (keys, size) in [
        ("M-+", 140),
        ("M-=", 150),
        ("M--", 140),
        ("M-0", 130),
        ("C-x C-+ C-x C-=", 150),
        ("C-x C--", 140),
        ("C-x C-0", 130),
        ("C-u 4 C-x C-+", 170),
        ("C-u 0 C-x C-+", 130),
    ] {
        let effects = send(&mut d, &mut editor, keys);
        assert!(effects.redraw, "{keys}");
        assert_eq!(editor.text_size(), size, "{keys}");
    }
}

/// `M--` and `M-0` go on a prefix argument begun by a digit or `C-u`, as before (ADR 0058), and
/// `C-u -` and `C-u 0` begin the ones they began.
#[test]
fn a_prefix_argument_begun_keeps_the_keys() {
    for (keys, cursor) in [
        ("M-1 M-0 C-f", 20),
        ("M-1 M-0 M-0 C-b", 0),
        ("C-u M-0 C-f", 10),
        ("M-5 M-- C-f", 5),
        ("M-5 M-- M-- C-f", 15),
        ("C-u M-- C-f", 9),
        ("C-u - 2 C-f", 8),
        ("C-u 0 C-f", 10),
        // Once `C-u` has closed the number, they go on it still.
        ("C-u 3 C-u M-- C-f", 7),
        ("C-u 1 C-u M-0 C-f", 20),
    ] {
        let (mut d, mut editor) = at(&"x".repeat(40), &[10]);
        send(&mut d, &mut editor, keys);
        assert_eq!(editor.text_size(), 130, "{keys}");
        assert_eq!(cursors(&editor), [cursor], "{keys}");
        send(&mut d, &mut editor, "M--");
        assert_eq!(
            editor.text_size(),
            120,
            "{keys} is used up, and M-- zooms again"
        );
    }
}

/// What is open when a zoom's key is pressed.
type Open = fn(&Dispatcher, &Editor) -> bool;

#[test]
fn a_prompt_a_question_a_search_a_menu_and_a_jump_stay_open_and_zoom() {
    let prompt: Open = |_, editor| editor.prompt().is_some();
    let question: Open = |_, editor| {
        editor
            .prompt()
            .is_some_and(|prompt| prompt.kind().is_question())
    };
    let open: [(&str, Open); 8] = [
        ("M-x", prompt),
        ("M-x s a v e", prompt),
        ("C-s o n e", |_, editor| editor.isearch().is_some()),
        ("M-% o RET x RET", |_, editor| editor.replace().is_some()),
        ("a C-x k RET", question),
        ("C-c a", |d, _| d.menu_open()),
        ("M-j o", |_, editor| editor.jump().is_some()),
        ("C-SPC C-e C-x TAB", |_, editor| {
            editor.indent_rigidly_layer()
        }),
    ];
    for (keys, is_open) in open {
        let (mut d, mut editor) = at("one two one\n", &[0]);
        send(&mut d, &mut editor, keys);
        assert!(is_open(&d, &editor), "{keys} opens");
        assert!(send(&mut d, &mut editor, "M-= M-= M--").redraw, "{keys}");
        assert_eq!(editor.text_size(), 140, "{keys}");
        assert!(is_open(&d, &editor), "{keys} stays");
        send(&mut d, &mut editor, "M-0");
        assert_eq!(editor.text_size(), 130, "{keys}");
        assert!(is_open(&d, &editor), "{keys} stays");
    }
}

/// A list's float closes for any key it does not bind (ADR 0193), but not for a zoom.
#[test]
fn a_float_stays_open_and_zooms() {
    let (mut d, mut editor) = at("one two one\n", &[0]);
    let list = oso_core::buffer::Mode::PageList;
    let id = super::buffer_float_tests::floating_in(&mut editor, list);
    send(&mut d, &mut editor, "M-= M-+ M--");
    assert_eq!((editor.text_size(), editor.buffer_float()), (140, Some(id)));
    // `C-x` is a key like any other to it: the float closes, and the keys go on beneath.
    send(&mut d, &mut editor, "C-x C-0");
    assert_eq!((editor.text_size(), editor.buffer_float()), (130, None));
}

/// The person's own key for a zoom runs whatever is open too, and one of the keys given to
/// another command zooms nothing.
#[test]
fn the_person_s_keys_decide_which_keys_zoom() {
    let (mut d, mut editor) = at("one two one\n", &[0]);
    let mut keys = Keymap::new();
    for (key, command) in [("C-M-z", "text-scale-increase"), ("M-0", "forward-char")] {
        let id = crate::commands::registry().lookup(command).unwrap();
        let key: KeySequence = key.parse().unwrap();
        keys.bind(&key.0, id).unwrap();
    }
    d.set_user_keymap(keys);
    send(&mut d, &mut editor, "M-0");
    assert_eq!(cursors(&editor), [1]);
    send(&mut d, &mut editor, "C-s o C-M-z");
    assert!(editor.isearch().is_some());
    assert_eq!(editor.text_size(), 140);
}
