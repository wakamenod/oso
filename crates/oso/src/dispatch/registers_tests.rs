//! Scenario tests of registers with their `C-x r` keys and the character their prompt reads,
//! through the [`Dispatcher`] (ADR 0288).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use oso_core::command::Reach;
use oso_core::editor::Editor;

use super::Given;
use super::motion_tests::{at, cursors, send, text};
use crate::commands::kept_messages;

fn last_message(editor: &Editor) -> Option<String> {
    kept_messages(editor).pop()
}

fn prompt_label(editor: &Editor) -> Option<String> {
    editor.prompt().map(|prompt| prompt.label().to_owned())
}

#[test]
fn c_x_r_s_copies_the_region_and_c_x_r_i_inserts_it_with_the_mark_before() {
    let (mut d, mut editor) = at("alpha beta\n", &[0]);
    send(&mut d, &mut editor, "C-SPC M-f C-x r s");
    assert_eq!(prompt_label(&editor).as_deref(), Some("Copy to register:"));
    send(&mut d, &mut editor, "a");
    assert!(editor.prompt().is_none(), "one character ends it");
    assert!(!editor.window().selections.mark_active().is_active());
    assert!(editor.kill_ring().is_empty());
    send(&mut d, &mut editor, "C-e C-x r i");
    assert_eq!(prompt_label(&editor).as_deref(), Some("Insert register:"));
    send(&mut d, &mut editor, "a");
    assert_eq!(text(&editor), "alpha betaalpha\n");
    assert_eq!(cursors(&editor), [15]);
    assert_eq!(editor.window().selections.primary().mark, Some(10));
    send(&mut d, &mut editor, "C-u C-x r g a");
    assert_eq!(text(&editor), "alpha betaalphaalpha\n");
    assert_eq!(cursors(&editor), [15], "C-u leaves the cursor before it");
}

#[test]
fn c_u_c_x_r_s_deletes_and_one_undo_brings_it_back() {
    let (mut d, mut editor) = at("alpha beta\n", &[0]);
    send(&mut d, &mut editor, "C-SPC M-f C-u C-x r x z");
    assert_eq!(text(&editor), " beta\n");
    send(&mut d, &mut editor, "C-z");
    assert_eq!(text(&editor), "alpha beta\n");
    send(&mut d, &mut editor, "C-e C-x r i z");
    assert_eq!(text(&editor), "alpha betaalpha\n");
}

#[test]
fn several_cursors_put_back_a_piece_each() {
    let (mut d, mut editor) = at("one\ntwo\n", &[0, 4]);
    send(&mut d, &mut editor, "C-SPC C-e C-x r s m");
    send(&mut d, &mut editor, "C-x r i m");
    assert_eq!(text(&editor), "oneone\ntwotwo\n");
}

#[test]
fn append_and_prepend_add_to_the_text() {
    let (mut d, mut editor) = at("one two\n", &[0]);
    send(&mut d, &mut editor, "C-SPC M-f C-x r s t");
    send(&mut d, &mut editor, "C-SPC M-f M-x");
    d.insert_text(&mut editor, "append-to-register");
    send(&mut d, &mut editor, "RET");
    assert_eq!(
        prompt_label(&editor).as_deref(),
        Some("Append to register:")
    );
    send(&mut d, &mut editor, "t");
    send(&mut d, &mut editor, "C-a C-SPC C-f M-x");
    d.insert_text(&mut editor, "prepend-to-register");
    send(&mut d, &mut editor, "RET t C-e C-x r i t");
    // `one`, then ` two` after it, then `o` before it.
    assert_eq!(text(&editor), "one twooone two\n");
}

#[test]
fn c_x_r_spc_keeps_a_place_that_follows_edits_and_c_x_r_j_goes_back() {
    let (mut d, mut editor) = at("alpha beta\n", &[6]);
    send(&mut d, &mut editor, "C-x r SPC");
    assert_eq!(prompt_label(&editor).as_deref(), Some("Point to register:"));
    send(&mut d, &mut editor, "p M-<");
    d.insert_text(&mut editor, "my ");
    send(&mut d, &mut editor, "C-e C-x r j p");
    assert_eq!(cursors(&editor), [9]);
    assert_eq!(
        editor.window().selections.primary().mark,
        Some(13),
        "the mark is pushed where the cursor was"
    );
    send(&mut d, &mut editor, "C-x r C-SPC q C-x r j q");
    assert_eq!(cursors(&editor), [9]);
}

#[test]
fn c_g_cancels_the_name_and_an_empty_register_says_so() {
    let (mut d, mut editor) = at("ab\n", &[0]);
    send(&mut d, &mut editor, "C-SPC C-f C-x r s C-g");
    assert!(editor.prompt().is_none());
    send(&mut d, &mut editor, "C-x r i a");
    assert_eq!(text(&editor), "ab\n");
    assert_eq!(
        last_message(&editor).as_deref(),
        Some("Register a is empty")
    );
    send(&mut d, &mut editor, "C-x r j a");
    assert_eq!(
        last_message(&editor).as_deref(),
        Some("Register a is empty")
    );
}

#[test]
fn no_mark_no_copy() {
    let (mut d, mut editor) = at("ab\n", &[0]);
    send(&mut d, &mut editor, "C-x r s a");
    assert_eq!(
        last_message(&editor).as_deref(),
        Some("The mark is not set now, so there is no region")
    );
}

#[test]
fn window_and_frame_registers_are_refused() {
    let (mut d, mut editor) = at("ab\n", &[0]);
    send(&mut d, &mut editor, "C-x r w");
    assert_eq!(
        last_message(&editor).as_deref(),
        Some("oso keeps no window layout in registers")
    );
    send(&mut d, &mut editor, "C-x r f");
    assert_eq!(
        last_message(&editor).as_deref(),
        Some("oso keeps no frames in registers")
    );
    send(&mut d, &mut editor, "C-u C-x r SPC a");
    assert_eq!(
        last_message(&editor).as_deref(),
        Some("oso keeps no frames in registers")
    );
    send(&mut d, &mut editor, "C-x r j a");
    assert_eq!(
        last_message(&editor).as_deref(),
        Some("Register a is empty"),
        "nothing was kept"
    );
}

#[test]
fn list_registers_shows_them_in_registers_withheld_from_the_agent() {
    let (mut d, mut editor) = at("alpha\nbeta\n", &[0]);
    send(
        &mut d,
        &mut editor,
        "C-SPC C-e C-x r s a C-n C-x r SPC b M-x",
    );
    d.insert_text(&mut editor, "list-registers");
    send(&mut d, &mut editor, "RET");
    let id = editor.registers_buffer().expect("*Registers* was made");
    let shown = editor.buffer(id).unwrap();
    assert_eq!(shown.name(), "*Registers*");
    assert!(shown.withheld_from_agents());
    assert_eq!(
        shown.text().to_string(),
        "a: text: alpha\nb: a place in test:2\n"
    );
    send(&mut d, &mut editor, "M-x");
    d.insert_text(&mut editor, "list-registers");
    send(&mut d, &mut editor, "RET");
    assert_eq!(editor.registers_buffer(), Some(id), "the same buffer again");
}

#[test]
fn the_agent_may_keep_and_go_to_places_and_copy_but_not_insert_or_list() {
    let (mut d, mut editor) = at("alpha beta\n", &[6]);
    let (_, ran) = d
        .run_for_agent(
            &mut editor,
            "point-to-register",
            Given::Text("p"),
            Reach::Look,
        )
        .unwrap();
    assert_eq!(ran, Ok(()));
    send(&mut d, &mut editor, "M-<");
    let (_, ran) = d
        .run_for_agent(
            &mut editor,
            "jump-to-register",
            Given::Text("p"),
            Reach::Look,
        )
        .unwrap();
    assert_eq!(ran, Ok(()));
    assert_eq!(cursors(&editor), [6]);
    let refused = d.run_for_agent(
        &mut editor,
        "copy-to-register",
        Given::Text("c"),
        Reach::Look,
    );
    assert!(refused.is_err(), "a change, not a look");
    for name in ["insert-register", "list-registers"] {
        let refused = d.run_for_agent(&mut editor, name, Given::Text("p"), Reach::Change);
        assert!(refused.is_err(), "{name} needs a person");
    }
}
