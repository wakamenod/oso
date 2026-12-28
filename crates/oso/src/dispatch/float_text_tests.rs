//! Scenario tests of a float of text to read, through the [`Dispatcher`](super::Dispatcher)
//! (ADR 0193): motion, the region, copying, isearch and a jump in it, `C-g`'s steps, what does
//! nothing there and says so, `M-x`, the moves to another window, and the key list.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use oso_core::buffer::Mode;
use oso_core::editor::Editor;
use oso_core::menu::ForeignKeys;
use oso_core::window::WindowId;

use super::Dispatcher;
use super::buffer_float_tests::floating;
use super::menu_tests::with_menus;
use super::motion_tests::{at, cursors, send};
use super::terminal_tests::echo;

/// The newest kill's text.
fn newest(editor: &Editor) -> String {
    let entry = editor.kill_ring().get(0).expect("a kill");
    entry.pieces().iter().map(|piece| piece.text()).collect()
}

/// A dispatcher and an editor with the float of 100 numbered lines open over `abc`.
fn reading() -> (Dispatcher, Editor) {
    let (d, mut editor) = at("abc", &[0]);
    floating(&mut editor);
    assert!(editor.buffer_float_reads());
    (d, editor)
}

/// Asserts that `keys` do nothing in the float and beneath it, and that the echo area says so of
/// `what`.
fn refused(d: &mut Dispatcher, editor: &mut Editor, (keys, what): (&str, &str)) {
    let (before, buffer) = (cursors(editor), editor.window().buffer());
    send(d, editor, keys);
    assert!(editor.buffer_float_reads(), "{keys} keeps it");
    assert!(editor.prompt().is_none() && !d.menu_open(), "{keys}");
    assert_eq!(editor.window().buffer(), buffer);
    assert_eq!(cursors(editor), before, "{keys} moves nothing");
    let said = format!("{what} does nothing here: q closes the float");
    assert_eq!(echo(editor), said, "{keys}");
    assert_eq!(editor.tiled().1.text().to_string(), "abc", "{keys}");
}

#[test]
fn motion_moves_in_it_and_not_beneath() {
    let (mut d, mut editor) = reading();
    for (keys, cursor) in [
        ("C-n", 7),
        ("C-e", 13),
        ("C-b", 12),
        ("C-a", 7),
        ("M-f", 11),
        ("<down>", 18),
        ("C-p", 11),
        ("M-<", 0),
        ("C-u 3 C-f", 3),
        ("M->", 790),
    ] {
        send(&mut d, &mut editor, keys);
        assert_eq!(cursors(&editor), [cursor], "{keys}");
    }
    assert!(editor.buffer_float_reads());
    assert_eq!(editor.tiled().0.selections.primary().cursor, 0);
}

#[test]
fn a_region_is_set_and_copied_and_c_g_hides_it_before_it_closes_the_float() {
    let (mut d, mut editor) = reading();
    send(&mut d, &mut editor, "C-SPC C-e C-x C-x");
    assert!(editor.window().selections.mark_active().is_active());
    assert_eq!(cursors(&editor), [0]);
    send(&mut d, &mut editor, "M-w");
    assert_eq!(newest(&editor), "line 0");
    assert!(editor.buffer_float_reads());
    send(&mut d, &mut editor, "C-SPC C-n C-g");
    assert!(!editor.window().selections.mark_active().is_active());
    assert!(editor.buffer_float_reads(), "the region goes first");
    send(&mut d, &mut editor, "C-g");
    assert_eq!(editor.buffer_float(), None);
    // `q` closes it with a region too.
    floating(&mut editor);
    send(&mut d, &mut editor, "C-SPC C-n q");
    assert_eq!(editor.buffer_float(), None);
}

#[test]
fn isearch_and_a_jump_act_in_it() {
    let (mut d, mut editor) = reading();
    send(&mut d, &mut editor, "C-s l i n e SPC 5");
    assert!(editor.isearch().is_some() && editor.buffer_float_reads());
    assert_eq!(cursors(&editor), [41]);
    send(&mut d, &mut editor, "RET");
    assert!(editor.isearch().is_none() && editor.buffer_float_reads());
    // `C-g` ends the search, back where it began, and the float stays.
    send(&mut d, &mut editor, "C-s 9 C-g");
    assert!(editor.isearch().is_none() && editor.buffer_float_reads());
    assert_eq!(cursors(&editor), [41]);
    // More cursors do not show there, so a search makes none.
    send(&mut d, &mut editor, "C-s l i n e C->");
    assert_eq!(cursors(&editor).len(), 1);
    assert_eq!(echo(&editor), "C-> does nothing in this float");
    assert!(editor.isearch().is_some());
    // A key it does not bind ends it, and does nothing in the float either.
    send(&mut d, &mut editor, "C-x C-s");
    assert!(editor.isearch().is_none());
    refused(&mut d, &mut editor, ("C-x C-s", "C-x C-s"));
    send(&mut d, &mut editor, "M-g f");
    assert!(editor.jump().is_some() && editor.buffer_float_reads());
    send(&mut d, &mut editor, "C-g");
    assert!(editor.jump().is_none() && editor.buffer_float_reads());
}

#[test]
fn what_does_not_read_does_nothing_and_says_so() {
    let (mut d, mut editor) = reading();
    for (keys, what) in [
        ("x", "x"),
        ("C-d", "C-d"),
        ("C-k", "C-k"),
        ("C-w", "C-w"),
        ("C-y", "C-y"),
        ("RET", "RET"),
        ("C-x C-s", "C-x C-s"),
        ("C-x C-f", "C-x C-f"),
        ("C-x b", "C-x b"),
        ("C-x 0", "C-x 0"),
        ("C-x 1", "C-x 1"),
        ("C-x 2", "C-x 2"),
        ("C-x C-c", "C-x C-c"),
        ("C-h k", "C-h k"),
        ("C->", "C->"),
        ("C-M-v", "C-M-v"),
        ("<f19>", "<f19>"),
    ] {
        refused(&mut d, &mut editor, (keys, what));
    }
    d.commit_text(&mut editor, "日本");
    assert!(editor.buffer_float_reads());
    assert_eq!(echo(&editor), "Text does nothing here: q closes the float");
    assert_eq!(editor.tiled().1.text().to_string(), "abc");
}

#[test]
fn a_menu_s_key_does_nothing_there() {
    let (mut d, mut editor) = with_menus("abc", 0, ForeignKeys::Warn);
    floating(&mut editor);
    refused(&mut d, &mut editor, ("C-c m", "C-c m"));
}

/// Types `name` at `M-x` in the float, and answers.
fn m_x(d: &mut Dispatcher, editor: &mut Editor, name: &str) {
    send(d, editor, "M-x");
    assert!(editor.prompt().is_some() && !editor.buffer_float_reads());
    d.insert_text(editor, name);
    send(d, editor, "RET");
    assert!(editor.prompt().is_none());
}

#[test]
fn m_x_opens_over_it_and_runs_what_reads() {
    let (mut d, mut editor) = reading();
    send(&mut d, &mut editor, "M-x C-g");
    assert!(editor.buffer_float_reads(), "it comes back");
    m_x(&mut d, &mut editor, "end-of-buffer");
    assert!(editor.buffer_float_reads());
    assert_eq!(cursors(&editor), [790]);
    m_x(&mut d, &mut editor, "save-buffer");
    assert!(editor.buffer_float_reads());
    assert_eq!(
        echo(&editor),
        "save-buffer does nothing here: q closes the float"
    );
    m_x(&mut d, &mut editor, "other-window");
    assert_eq!(editor.buffer_float(), None);
}

/// Two windows side by side, the right one selected, with the float over it.
fn side_by_side() -> (Dispatcher, Editor, WindowId) {
    let (mut d, mut editor) = at("abc", &[0]);
    editor.set_frame_size(oso_core::frame::FrameSize {
        rows: 42,
        columns: 200,
    });
    send(&mut d, &mut editor, "C-x 3");
    let right = editor.window().id();
    floating(&mut editor);
    (d, editor, right)
}

#[test]
fn a_move_to_another_window_closes_it_and_goes_from_the_one_beneath() {
    let (mut d, mut editor, right) = side_by_side();
    send(&mut d, &mut editor, "C-x o");
    assert_eq!(editor.buffer_float(), None);
    assert_ne!(editor.window().id(), right);
    // By command, so by the person's own key too.
    let (mut d, mut editor, right) = side_by_side();
    let mut keymap = oso_core::keymap::Keymap::new();
    let bind = |name: &str| crate::commands::registry().lookup(name).unwrap();
    let keys = |keys: &str| keys.parse::<oso_core::key::KeySequence>().unwrap();
    keymap.bind(&keys("s-h").0, bind("windmove-left")).unwrap();
    keymap
        .bind(&keys("S-s-h").0, bind("windmove-swap-states-left"))
        .unwrap();
    keymap.bind(&keys("s-n").0, bind("next-line")).unwrap();
    d.set_user_keymap(keymap);
    send(&mut d, &mut editor, "s-n");
    assert_eq!(cursors(&editor), [7], "a key of theirs that moves");
    send(&mut d, &mut editor, "S-s-h");
    assert!(editor.buffer_float_reads(), "a swap is no move");
    send(&mut d, &mut editor, "s-h");
    assert_eq!(editor.buffer_float(), None);
    assert_ne!(editor.window().id(), right, "{}", echo(&editor));
}

#[test]
fn its_mode_s_own_keys_run() {
    use oso_core::editor::JejejeRequest;
    let (mut d, mut editor) = at("abc", &[0]);
    super::buffer_float_tests::floating_in(&mut editor, Mode::Jejeje);
    send(&mut d, &mut editor, "C-n t");
    assert_eq!(editor.take_jejeje_requests(), [JejejeRequest::TestAgain]);
    assert!(editor.buffer_float_reads());
}

#[test]
fn the_key_list_names_only_what_does_something_there() {
    let (mut d, mut editor) = reading();
    send(&mut d, &mut editor, "C-x C-h");
    let list = d.key_list().expect("the list shows");
    let keys: Vec<&str> = (list.entries().iter())
        .flat_map(|entry| entry.keys.iter().map(String::as_str))
        .collect();
    assert!(
        keys.contains(&"C-x") && keys.contains(&"o") && keys.contains(&"h"),
        "{keys:?}"
    );
    assert!(
        !keys.contains(&"C-s") && !keys.contains(&"b") && !keys.contains(&"2"),
        "{keys:?}"
    );
}
