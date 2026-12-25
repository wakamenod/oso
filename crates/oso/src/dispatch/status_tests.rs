//! What keys leave in the echo area, and in the log's way: failures, undefined keys and
//! what is being typed (ADR 0058, ADR 0063).
//!
//! Must not depend on: `app`, winit or the renderer; these are plain functions of the
//! editor state.

use std::path::PathBuf;

use oso_core::buffer::Buffer;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx};
use oso_core::editor::{Editor, Status};
use oso_core::key::KeySequence;
use oso_core::load::decode_all;
use oso_core::window::ViewSize;

use super::Dispatcher;
use crate::commands::kept_messages;
use crate::{bindings, commands};

fn send(dispatcher: &mut Dispatcher, editor: &mut Editor, keys: &str) {
    let keys: KeySequence = keys.parse().unwrap();
    dispatcher.handle_keys(editor, keys.0);
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

fn editor(text: &str) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("test", text));
    editor.set_view_size(ViewSize::new(5, 40));
    editor
}

/// An editor showing a loaded file that may hold secrets.
fn on_a_secret(text: &str) -> Editor {
    let path = PathBuf::from("/tmp/.env");
    let mut buffer = Buffer::visiting(path.clone());
    buffer.apply_load(decode_all(text.as_bytes(), Default::default()));
    buffer.judge_secret(Some(&[path]));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(5, 40));
    editor
}

#[test]
fn a_failed_command_shows_until_the_next_key() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = editor("ab");
    send(&mut dispatcher, &mut editor, "C-b");
    assert_eq!(echo(&editor), "Beginning of buffer");
    assert_eq!(kept_messages(&editor).len(), 1);
    send(&mut dispatcher, &mut editor, "C-f");
    assert_eq!(echo(&editor), "");
    assert_eq!(kept_messages(&editor).len(), 1, "it stays in *Messages*");
}

#[test]
fn run_command_empties_the_echo_area_too() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = editor("ab");
    send(&mut dispatcher, &mut editor, "C-b");
    let (_, result) = dispatcher.run_command(&mut editor, "forward-char", None);
    assert_eq!(result, Ok(()));
    assert_eq!(echo(&editor), "");
}

#[test]
fn an_undefined_key_reaches_the_echo_area_and_nothing_else() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = editor("ab");
    send(&mut dispatcher, &mut editor, "C-x C-z");
    assert_eq!(echo(&editor), "C-x C-z is undefined");
    send(&mut dispatcher, &mut editor, "C-x Ж");
    assert_eq!(echo(&editor), "C-x Ж is undefined");
    send(&mut dispatcher, &mut editor, "<f35>");
    assert_eq!(echo(&editor), "<f35> is undefined");
    assert_eq!(kept_messages(&editor).len(), 0);
}

#[test]
fn text_after_a_prefix_is_not_quoted() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = editor("ab");
    send(&mut dispatcher, &mut editor, "C-x");
    dispatcher.insert_text(&mut editor, "typed");
    assert_eq!(echo(&editor), "C-x is undefined");
    assert_eq!(kept_messages(&editor).len(), 0);
}

#[test]
fn quitting_says_so_whichever_way() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = editor("ab");
    send(&mut dispatcher, &mut editor, "C-g");
    assert_eq!(echo(&editor), "Quit");
    send(&mut dispatcher, &mut editor, "C-f");
    assert_eq!(echo(&editor), "");
    send(&mut dispatcher, &mut editor, "C-x C-g");
    assert_eq!(echo(&editor), "Quit");
}

#[test]
fn a_pending_prefix_key_shows_until_it_resolves() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = editor("ab");
    send(&mut dispatcher, &mut editor, "C-x");
    assert_eq!(echo(&editor), "C-x-");
    send(&mut dispatcher, &mut editor, "C-g");
    assert_eq!(echo(&editor), "Quit");
}

#[test]
fn a_prefix_argument_shows_as_it_is_typed() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = editor("abcdefghijklmnopqrstuvwxyz");
    for (keys, shown) in [
        ("C-u", "C-u-"),
        ("C-u", "C-u 16-"),
        ("3", "C-u 3-"),
        ("5", "C-u 35-"),
        ("C-x", "C-u 35 C-x-"),
    ] {
        send(&mut dispatcher, &mut editor, keys);
        assert_eq!(echo(&editor), shown, "after {keys}");
    }
    send(&mut dispatcher, &mut editor, "C-g");
    assert_eq!(echo(&editor), "Quit");

    send(&mut dispatcher, &mut editor, "C-u -");
    assert_eq!(echo(&editor), "C-u --");
    send(&mut dispatcher, &mut editor, "5");
    assert_eq!(echo(&editor), "C-u -5-");
    send(&mut dispatcher, &mut editor, "C-b");
    assert_eq!(echo(&editor), "", "the command used it");

    send(&mut dispatcher, &mut editor, "M-3 C-f");
    assert_eq!(echo(&editor), "");
}

#[test]
fn a_prefix_handed_over_shows_too() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = editor("ab");
    let keys: KeySequence = "C-x".parse().unwrap();
    dispatcher.restore_pending(&mut editor, &keys.0);
    assert_eq!(echo(&editor), "C-x-");
}

#[test]
fn a_failure_around_a_secret_stays_in_the_echo_area() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = on_a_secret("KEY=value\n");
    send(&mut dispatcher, &mut editor, "C-b");
    assert_eq!(echo(&editor), "Beginning of buffer", "for the person there");
    assert_eq!(
        kept_messages(&editor).len(),
        0,
        "not in the log or *Messages*"
    );
    send(&mut dispatcher, &mut editor, "M->");
    send(&mut dispatcher, &mut editor, "C-f");
    assert_eq!(echo(&editor), "End of buffer");
    assert_eq!(kept_messages(&editor).len(), 0);

    // Out of view, it no longer shows.
    let other = editor.add_buffer(Buffer::new("other"));
    editor.show(other);
    assert_eq!(echo(&editor), "");
    send(&mut dispatcher, &mut editor, "C-h e");
    assert_eq!(
        editor.current().1.text().len(),
        0,
        "*Messages* holds nothing"
    );
}

#[test]
fn a_message_a_command_leaves_around_a_secret_stays_out_of_the_messages_too() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = on_a_secret("KEY=value\n");
    // Saving an unmodified buffer calls `Editor::message` itself, and returns no error.
    send(&mut dispatcher, &mut editor, "C-x C-s");
    assert_eq!(echo(&editor), "(No changes need to be saved)");
    assert_eq!(kept_messages(&editor).len(), 0);
}

fn panics(_: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    panic!("deliberate panic in a test command");
}

#[test]
fn a_panic_around_a_secret_reaches_the_messages_naming_only_the_command() {
    let mut registry = commands::registry();
    let command = Command {
        name: "just-panic",
        doc: "Panic, to test the command boundary.",
        args: ArgSpec::None,
        reach: oso_core::command::Reach::Look,
        run: panics,
        state: None,
    };
    registry.register(command).unwrap();
    let mut global = bindings::global_keymap(&registry);
    let keys: KeySequence = "C-c z".parse().unwrap();
    let id = registry.lookup("just-panic").unwrap();
    global.bind(&keys.0, id).unwrap();
    let mut dispatcher = Dispatcher::with(registry, global);
    let mut editor = on_a_secret("KEY=value\n");
    send(&mut dispatcher, &mut editor, "C-c z");
    assert_eq!(kept_messages(&editor), ["just-panic panicked"]);
}

#[test]
fn an_undefined_key_around_a_secret_goes_with_it() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = on_a_secret("KEY=value\n");
    send(&mut dispatcher, &mut editor, "C-x Ж");
    assert_eq!(echo(&editor), "C-x Ж is undefined");
    let other = editor.add_buffer(Buffer::new("other"));
    editor.show(other);
    assert_eq!(echo(&editor), "");
}

#[test]
fn a_key_in_messages_cannot_change_them() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = editor("ab");
    send(&mut dispatcher, &mut editor, "C-b C-h e");
    let shown = editor.current().1.text().to_string();
    assert_eq!(shown, "Beginning of buffer\n");
    send(&mut dispatcher, &mut editor, "a");
    assert_eq!(echo(&editor), "Buffer is read-only");
    assert!(!editor.current().1.is_modified());
    assert_eq!(
        editor.current().1.text().to_string(),
        "Beginning of buffer\nBuffer is read-only\n"
    );
    send(&mut dispatcher, &mut editor, "C-h e");
    assert_eq!(editor.current().1.name(), "test");
}

#[test]
fn a_failed_run_command_around_a_secret_stays_in_the_echo_area() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = on_a_secret("KEY=value\n");
    let (_, result) = dispatcher.run_command(&mut editor, "backward-char", None);
    assert!(result.is_err());
    assert_eq!(echo(&editor), "Beginning of buffer");
    assert_eq!(kept_messages(&editor).len(), 0);
}

#[test]
fn a_message_from_outside_a_command_behind_a_pending_key_shows_when_it_ends() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = editor("ab");
    send(&mut dispatcher, &mut editor, "C-x");
    editor.message("Not saved: no space: /p/a.txt");
    assert_eq!(echo(&editor), "C-x-");
    send(&mut dispatcher, &mut editor, "C-g");
    assert_eq!(echo(&editor), "Not saved: no space: /p/a.txt");
    send(&mut dispatcher, &mut editor, "C-f");
    assert_eq!(echo(&editor), "");
    assert_eq!(kept_messages(&editor), ["Not saved: no space: /p/a.txt"]);
}

#[test]
fn going_to_the_messages_and_back_keeps_the_goal_of_c_n() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = editor("ab\ncdef\n");
    send(&mut dispatcher, &mut editor, "C-e C-h e C-h e C-n");
    assert_eq!(
        editor.window().selections.primary().cursor,
        "ab\ncdef".len()
    );
}

#[test]
fn a_refused_exit_around_a_secret_asks_and_a_message_waiting_behind_its_keys_stays() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = on_a_secret("KEY=value\n");
    send(&mut dispatcher, &mut editor, "a C-x");
    editor.message("Wrote /tmp/.env");
    send(&mut dispatcher, &mut editor, "C-c");
    assert!(
        editor
            .prompt()
            .is_some_and(|prompt| prompt.kind().is_question())
    );
    assert_eq!(echo(&editor), "Wrote /tmp/.env", "not seen yet");
    send(&mut dispatcher, &mut editor, "n");
    assert_eq!(echo(&editor), "");
}

/// Whether the echo area's line is drawn as an error (ADR 0301).
fn error_shown(editor: &Editor) -> bool {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo_error
}

#[test]
fn a_refusal_and_an_undefined_key_are_messages_and_a_refused_save_an_error_until_the_next_key() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = editor("ab");
    send(&mut dispatcher, &mut editor, "C-b");
    assert_eq!(echo(&editor), "Beginning of buffer");
    assert!(!error_shown(&editor));
    send(&mut dispatcher, &mut editor, "C-x C-z");
    assert_eq!(echo(&editor), "C-x C-z is undefined");
    assert!(!error_shown(&editor));
    // An internal buffer has no file, so its text is not saved.
    let messages = editor.messages_buffer();
    editor.show(messages);
    send(&mut dispatcher, &mut editor, "C-x C-s");
    assert_eq!(echo(&editor), "Cannot save an internal buffer");
    assert!(error_shown(&editor));
    // Keys in progress show in its place, and are no error.
    send(&mut dispatcher, &mut editor, "C-x");
    assert_eq!(echo(&editor), "C-x-");
    assert!(!error_shown(&editor));
    send(&mut dispatcher, &mut editor, "C-g");
    // A message that says nothing failed is no error.
    send(&mut dispatcher, &mut editor, "C-SPC");
    assert_eq!(echo(&editor), "Mark set");
    assert!(!error_shown(&editor));
}

#[test]
fn a_panic_is_drawn_as_an_error_and_a_failure_around_a_secret_too() {
    let mut registry = commands::registry();
    let panic = Command {
        name: "just-panic",
        doc: "Panic, to test the command boundary.",
        args: ArgSpec::None,
        reach: oso_core::command::Reach::Look,
        run: panics,
        state: None,
    };
    let fail = Command {
        name: "just-fail",
        doc: "Fail, to test what a failure looks like.",
        run: |_, _| Err(CommandError::failed("The disk is full")),
        ..panic
    };
    let mut keys = Vec::new();
    for (command, key) in [(panic, "C-c z"), (fail, "C-c y")] {
        let sequence: KeySequence = key.parse().unwrap();
        keys.push((registry.register(command).unwrap(), sequence));
    }
    let mut global = bindings::global_keymap(&registry);
    for (id, sequence) in keys {
        global.bind(&sequence.0, id).unwrap();
    }
    let mut dispatcher = Dispatcher::with(registry, global);
    let mut editor = editor("ab");
    send(&mut dispatcher, &mut editor, "C-c z");
    assert_eq!(echo(&editor), "just-panic panicked");
    assert!(error_shown(&editor));
    // Around a secret, a failure stays in the echo area alone, still an error.
    let mut editor = on_a_secret("KEY=value\n");
    send(&mut dispatcher, &mut editor, "C-c y");
    assert_eq!(echo(&editor), "The disk is full");
    assert!(error_shown(&editor));
}
