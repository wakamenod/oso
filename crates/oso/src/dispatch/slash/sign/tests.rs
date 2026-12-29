//! Which `!` in a composer is marked as typed, and which send is a press (ADR 0374), with their keys.
//!
//! Must not depend on: `app` or winit; these drive the default dispatcher.

use oso_core::editor::{Editor, Status};

use crate::dispatch::Dispatcher;
use crate::dispatch::composer_tests::{actions, composer, text};
use crate::dispatch::motion_tests::send;
use crate::sessions::send::shell::SIGN;

/// Whether a press would run the draft as a command at once: its `!` is marked as typed (ADR 0374).
fn runs_at_once(editor: &Editor) -> bool {
    let id = editor.current().0.buffer();
    text(editor).starts_with('!') && editor.is_chosen(id, &SIGN)
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

/// Yanks the newest kill, as `C-y` does once the clipboard answered.
fn yank(d: &mut Dispatcher, editor: &mut Editor) {
    send(d, editor, "C-y");
    assert!(d.take_clipboard_request().is_some());
    d.clipboard_answered(editor, &oso_core::kill::FromClipboard::Own);
}

#[test]
fn a_sign_the_person_types_first_is_marked_and_stays_so_as_the_command_changes() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    send(&mut d, &mut editor, "! SPC l s");
    assert!(runs_at_once(&editor));
    send(&mut d, &mut editor, "DEL DEL p w d C-a C-f C-k l s");
    assert_eq!(text(&editor), "!ls");
    assert!(runs_at_once(&editor));
    // An input method's commit of it alone is the person's too.
    composer(&mut editor, "");
    d.commit_text(&mut editor, "!");
    assert!(runs_at_once(&editor));
    // Before what was there already.
    composer(&mut editor, "ls");
    send(&mut d, &mut editor, "C-a !");
    assert_eq!(text(&editor), "!ls");
    assert!(runs_at_once(&editor));
}

/// oso puts nothing of its own into a command, so no list of what it could put in opens there.
#[test]
fn no_list_of_references_opens_in_a_command() {
    for (keys, opens) in [
        ("! g i t SPC @", false),
        ("! SPC C-c .", false),
        ("SPC ! SPC @", true),
        ("g i t SPC @", true),
        ("C-c .", true),
    ] {
        let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
        composer(&mut editor, "");
        send(&mut d, &mut editor, keys);
        assert_eq!(editor.lists_references(), opens, "{keys}");
    }
    // The `@` is typed as any character, with nothing said.
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    send(&mut d, &mut editor, "! a SPC @");
    assert_eq!((&*text(&editor), &*echo(&editor)), ("!a @", ""));
    send(&mut d, &mut editor, "{ u }");
    assert_eq!(text(&editor), "!a @{u}");
    send(&mut d, &mut editor, "C-c .");
    assert_eq!(echo(&editor), "A shell command takes no reference");
}

#[test]
fn a_sign_that_the_person_did_not_type_first_is_not_marked() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    // Text of several characters at once: a paste that came as keys, a commit.
    composer(&mut editor, "");
    d.insert_text(&mut editor, "!ls");
    assert_eq!(text(&editor), "!ls");
    assert!(!runs_at_once(&editor), "text at once");
    // Typing on does not make it one, nor going to it.
    send(&mut d, &mut editor, "x C-a C-f y");
    assert_eq!(text(&editor), "!ylsx");
    assert!(!runs_at_once(&editor), "typed on");
    // Put there by oso: a draft brought back, a past message, a suggestion.
    composer(&mut editor, "!ls");
    send(&mut d, &mut editor, "C-e x");
    assert!(!runs_at_once(&editor), "put there");
    // Yanked.
    composer(&mut editor, "!ls");
    send(&mut d, &mut editor, "C-a C-k");
    assert_eq!(text(&editor), "");
    yank(&mut d, &mut editor);
    assert_eq!(text(&editor), "!ls");
    assert!(!runs_at_once(&editor), "yanked");
    // The sign alone, too: it was not typed.
    composer(&mut editor, "");
    editor.kill_new("!", false);
    yank(&mut d, &mut editor);
    send(&mut d, &mut editor, "l s");
    assert_eq!(text(&editor), "!ls");
    assert!(!runs_at_once(&editor), "the sign yanked");
    // Typed after a space, and after another word.
    composer(&mut editor, "");
    send(&mut d, &mut editor, "SPC ! l s");
    assert!(!runs_at_once(&editor), "after a space");
}

#[test]
fn a_typed_sign_that_goes_takes_its_mark_and_an_undo_brings_none_back() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    send(&mut d, &mut editor, "! l s C-a C-k");
    yank(&mut d, &mut editor);
    assert_eq!(text(&editor), "!ls");
    assert!(!runs_at_once(&editor), "killed and yanked");
    composer(&mut editor, "");
    send(&mut d, &mut editor, "! l s C-a C-k C-z");
    assert_eq!(text(&editor), "!ls");
    assert!(!runs_at_once(&editor), "undone");
}

#[test]
fn a_macros_sign_is_not_marked() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    send(&mut d, &mut editor, "C-x ( ! l s C-x )");
    assert!(runs_at_once(&editor), "typed as it is recorded");
    composer(&mut editor, "");
    send(&mut d, &mut editor, "C-x e");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while editor.macro_replaying() {
        d.replay(&mut editor, until);
    }
    assert_eq!(text(&editor), "!ls");
    assert!(!runs_at_once(&editor), "played");
}

/// A send that a macro plays or a held key repeats is no press, so it cannot be the second one.
#[test]
fn a_macros_send_and_a_held_keys_are_no_press() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "!ls");
    send(&mut d, &mut editor, "C-x ( C-c C-c C-x )");
    send(&mut d, &mut editor, "C-c C-c");
    assert!(d.pressed());
    send(&mut d, &mut editor, "C-x e");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while editor.macro_replaying() {
        d.replay(&mut editor, until);
    }
    assert_eq!(actions(&mut editor).len(), 3);
    assert!(!d.pressed(), "played");
    send(&mut d, &mut editor, "C-c C-c");
    assert!(d.pressed());
    d.set_key_repeats(true);
    send(&mut d, &mut editor, "C-c C-c");
    assert!(!d.pressed(), "held");
}
