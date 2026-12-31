//! Scenario tests of `M-,` and `C-M-,` through the [`Dispatcher`] in buffers that no language server follows: back and forward
//! while the window keeps a place of a jump (ADR 0088, ADR 0138).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no window.

use oso_core::buffer::{Buffer, BufferId, ServerMark};
use oso_core::editor::Editor;
use oso_core::frame::Way;
use oso_core::keymap::Keymap;

use super::Dispatcher;
use super::lsp_tests::{followed, send};
use crate::commands;

/// Two buffers, the second shown, with a jump from 2 to 9 in it.
fn jumped() -> (Dispatcher, Editor, [BufferId; 2]) {
    let (dispatcher, mut editor) = followed(None);
    let first = editor.window().buffer();
    let second = editor.add_buffer(Buffer::from_text("u.rs", &"y".repeat(20)));
    editor.show(second);
    editor.xref_to_place(second, 2);
    editor.xref_to_place(second, 9);
    (dispatcher, editor, [first, second])
}

/// The buffer that the selected window shows, and its cursor.
fn here(editor: &Editor) -> (BufferId, usize) {
    let window = editor.window();
    (window.buffer(), window.selections.primary().cursor)
}

#[test]
fn m_comma_goes_back_through_the_places_and_then_through_the_buffers() {
    let (mut d, mut editor, [first, second]) = jumped();
    send(&mut d, &mut editor, "M-,");
    assert_eq!(here(&editor), (second, 2));
    send(&mut d, &mut editor, "C-M-,");
    assert_eq!(here(&editor), (second, 9));
    send(&mut d, &mut editor, "M-, M-,");
    assert_eq!(here(&editor), (second, 0), "where the first jump left");
    send(&mut d, &mut editor, "M-,");
    assert_eq!(here(&editor).0, first, "no place is left back");
    // Forward from any buffer of the window.
    send(&mut d, &mut editor, "C-M-,");
    assert_eq!(here(&editor), (second, 2));
}

/// With no jump both keys are what the global table says.
#[test]
fn with_no_place_kept_the_keys_are_as_they_were() {
    let (mut d, mut editor) = followed(None);
    let first = editor.window().buffer();
    let second = editor.add_buffer(Buffer::from_text("u.rs", "y"));
    editor.show(second);
    send(&mut d, &mut editor, "C-M-,");
    assert_eq!(here(&editor).0, second);
    let mut status = oso_core::editor::Status::default();
    editor.status_into(editor.window().id(), &mut status);
    assert_eq!(status.echo, "C-M-, is undefined");
    send(&mut d, &mut editor, "M-,");
    assert_eq!(here(&editor).0, first);
}

#[test]
fn a_killed_buffer_s_places_are_passed_over_and_a_split_window_has_the_same() {
    let (mut d, mut editor, [first, second]) = jumped();
    editor.xref_to_place(first, 5);
    editor.split_window(Way::Across, false).unwrap();
    let other = editor.frame().windows()[1].0;
    editor.select_window(other);
    send(&mut d, &mut editor, "M-,");
    assert_eq!(here(&editor), (second, 9));
    editor.xref_to_place(first, 7);
    editor.kill_buffer(second);
    // What is left are the places in the first buffer, of which it has none back.
    assert!(!editor.xref_keeps(false));
}

/// Whoever binds `M-,` themselves has it so, wherever they are.
#[test]
fn the_person_s_own_key_goes_first() {
    let (mut d, mut editor, [first, _]) = jumped();
    let own = [("M-,", "previous-buffer")];
    d.set_user_keymap(Keymap::from_table(&commands::registry(), &own).unwrap());
    send(&mut d, &mut editor, "M-,");
    assert_eq!(here(&editor).0, first);
}

#[test]
fn what_says_a_key_says_the_one_in_force() {
    let (d, mut editor, _) = jumped();
    let keys = |editor: &Editor| {
        ["lsp-go-back", "lsp-go-forward", "previous-buffer"].map(|name| d.where_is(editor, name))
    };
    // `M-x` and the name is said of one that no key runs.
    assert_eq!(
        keys(&editor),
        ["M-,", "M-x lsp-go-forward", "M-x previous-buffer"]
    );
    let listed = |editor: &Editor| {
        (d.command_candidates(editor).iter()).any(|command| command.text() == "lsp-go-back")
    };
    assert!(listed(&editor));
    // A hint for anywhere does not go by one window.
    assert_eq!(d.where_is_anywhere("previous-buffer"), "M-,");
    while editor.xref_back().is_ok() {}
    assert_eq!(keys(&editor), ["M-x lsp-go-back", "C-M-,", "M-,"]);
    assert!(!listed(&editor));
    // Where a server follows the file nothing depends on what the window keeps.
    let (d, editor) = followed(Some(ServerMark::Ready));
    assert_eq!(d.where_is(&editor, "lsp-go-back"), "M-,");
}

/// The program there gets what oso binds to nothing, and `C-M-,` with it.
#[test]
fn a_terminal_has_neither() {
    let (d, mut editor, _) = jumped();
    let terminal = editor.add_terminal_buffer("*terminal*");
    editor.show(terminal);
    assert!(editor.xref_keeps(false));
    assert_eq!(d.where_is(&editor, "lsp-go-back"), "M-x lsp-go-back");
}
