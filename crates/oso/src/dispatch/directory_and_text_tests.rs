//! A command that reads a directory and a name only with a prefix argument
//! (`ArgSpec::DirectoryAndTextOnPrefix`, ADR 0121): run at once without one, and with `C-u`
//! asked a directory, then a name, and run with both.
//!
//! Must not depend on: `app` or winit; these drive a dispatcher with a command of their own.

use oso_core::command::{ArgSpec, Args, Choice, Command, CommandError, Ctx, Reach};
use oso_core::complete::Candidate;
use oso_core::editor::Editor;
use oso_core::kill::FromClipboard;

use super::Dispatcher;
use super::motion_tests::send;
use super::project_tests::list_directories;
use crate::commands::kept_messages;

const CHOICE: Choice = Choice {
    list: "say-choices",
    prompt: "On:",
    history: "say-choice",
};

/// Says what it was given.
fn say(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let read = ctx.directory_and_text();
    let secret = if ctx.answer_secret() { " secret" } else { "" };
    let chosen = ctx.choice().map(|choice| format!(" on {choice}"));
    let said = format!("ran {read:?} {:?}{secret}", args.prefix());
    ctx.editor.message(said + &chosen.unwrap_or_default());
    Ok(())
}

fn dispatcher() -> Dispatcher {
    let mut registry = crate::commands::registry();
    let id = registry
        .register(Command {
            name: "say",
            doc: "Say what it was given.",
            args: ArgSpec::DirectoryAndTextOnPrefix {
                choice: Some(CHOICE),
                directory: "In directory:",
                directory_history: "say-directory",
                prompt: "Name:",
                history: "say",
            },
            reach: Reach::Person,
            run: say,
            state: None,
        })
        .unwrap();
    let mut global = crate::bindings::global_keymap(&registry);
    let keys: oso_core::key::KeySequence = "C-c s".parse().unwrap();
    global.bind(&keys.0, id).unwrap();
    Dispatcher::with(registry, global)
}

fn last(editor: &Editor) -> String {
    kept_messages(editor).pop().unwrap_or_default()
}

fn editor() -> Editor {
    let mut editor = Editor::default();
    editor.set_start_directory(std::path::PathBuf::from("/p/oso"));
    editor
}

#[test]
fn without_a_prefix_it_runs_at_once_with_nothing_read() {
    let (mut d, mut editor) = (dispatcher(), editor());
    send(&mut d, &mut editor, "C-c s");
    assert!(editor.prompt().is_none());
    assert_eq!(last(&editor), "ran None None");
}

#[test]
fn with_c_u_it_reads_a_directory_then_a_name() {
    let (mut d, mut editor) = (dispatcher(), editor());
    send(&mut d, &mut editor, "C-u C-c s");
    let prompt = editor.prompt().expect("the directory's prompt");
    assert!(
        prompt.label().starts_with("In directory:"),
        "{}",
        prompt.label()
    );
    list_directories(&mut editor);
    send(&mut d, &mut editor, "RET");
    let prompt = editor.prompt().expect("the name's prompt");
    assert!(prompt.label().starts_with("Name:"), "{}", prompt.label());
    send(&mut d, &mut editor, "a p i RET");
    assert!(editor.prompt().is_none());
    // The completion joins a directory with the system's separator.
    let directory = format!("/p{}oso/", std::path::MAIN_SEPARATOR);
    let ran = format!("ran {:?} Some(4)", Some((directory.as_str(), "api")));
    assert_eq!(last(&editor), ran);
}

/// The host's candidates, in its order, are read first, and quitting there runs nothing.
#[test]
fn with_candidates_to_choose_from_it_reads_one_first() {
    let (mut d, mut editor) = (dispatcher(), editor());
    let rows = ["two", "one"].map(|name| Candidate::new(name, "", ""));
    editor.set_listed(CHOICE.list, rows.into());
    send(&mut d, &mut editor, "C-u C-c s C-g");
    assert!(editor.prompt().is_none());
    send(&mut d, &mut editor, "C-u C-c s");
    assert!(editor.prompt().unwrap().label().starts_with("On:"));
    send(&mut d, &mut editor, "RET");
    let label = editor.prompt().unwrap().label().to_owned();
    assert!(label.starts_with("In directory:"), "{label}");
    list_directories(&mut editor);
    send(&mut d, &mut editor, "RET");
    send(&mut d, &mut editor, "a p i RET");
    assert!(last(&editor).ends_with(" on two"), "{}", last(&editor));
    // With no prefix nothing is read.
    send(&mut d, &mut editor, "C-c s");
    assert_eq!(last(&editor), "ran None None");
}

#[test]
fn quitting_either_prompt_runs_nothing() {
    let (mut d, mut editor) = (dispatcher(), editor());
    send(&mut d, &mut editor, "C-u C-c s C-g");
    assert!(editor.prompt().is_none());
    send(&mut d, &mut editor, "C-u C-c s");
    list_directories(&mut editor);
    send(&mut d, &mut editor, "RET C-g");
    assert!(editor.prompt().is_none());
    assert!(!last(&editor).starts_with("ran"), "{}", last(&editor));
}

/// Yanks the newest kill, as `C-y` does once the clipboard answered.
fn yank(d: &mut Dispatcher, editor: &mut Editor) {
    send(d, editor, "C-y");
    assert!(d.take_clipboard_request().is_some());
    d.clipboard_answered(editor, &FromClipboard::Own);
}

#[test]
fn a_secret_yanked_into_either_prompt_is_told_to_the_command() {
    for into_first in [true, false] {
        let (mut d, mut editor) = (dispatcher(), editor());
        // A secret entry whose text names a directory listed there.
        editor.kill_new("src/", true);
        send(&mut d, &mut editor, "C-u C-c s");
        list_directories(&mut editor);
        if into_first {
            yank(&mut d, &mut editor);
            list_directories(&mut editor);
        }
        send(&mut d, &mut editor, "RET");
        let prompt = editor.prompt().expect("the name's prompt");
        assert!(prompt.label().starts_with("Name:"), "{}", prompt.label());
        if into_first {
            send(&mut d, &mut editor, "a p i");
        } else {
            yank(&mut d, &mut editor);
        }
        send(&mut d, &mut editor, "RET");
        assert!(editor.prompt().is_none());
        assert!(
            last(&editor).ends_with(" secret"),
            "{into_first}: {}",
            last(&editor)
        );
    }
}
