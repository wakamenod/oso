//! `describe-function` (`C-h f`), `where-is` (`C-h w`) and `apropos-command` (`C-h a`) through
//! the [`Dispatcher`] (ADR 0290): the names they complete over, the keys they find in the
//! keymaps active now, the user's among them, where they show, what the agent channel may give
//! them, and the commands the host hides.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::sync::Arc;

use oso_core::buffer::{Buffer, Mode};
use oso_core::command::Reach;
use oso_core::editor::{Editor, Status};
use oso_core::keymap::Keymap;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::args::Given;
use super::terminal_tests::send;
use crate::commands;

fn on(name: &str) -> (Dispatcher, Editor) {
    let mut buffer = Buffer::from_text(name, "abc\n");
    if name.ends_with(".md") {
        buffer.set_mode(Mode::Markdown);
    }
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(30, 200));
    (Dispatcher::new(), editor)
}

/// The keys that type `text`, a space as `SPC`.
fn typing(text: &str) -> String {
    let key = |c: char| match c {
        ' ' => "SPC".to_owned(),
        c => c.to_string(),
    };
    text.chars().map(key).collect::<Vec<_>>().join(" ")
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

/// The text of the buffer named `name` and whether the selected window shows it.
fn shown(editor: &Editor, name: &str) -> Option<(String, bool)> {
    let named = |id| editor.buffer(id).is_some_and(|b| b.name() == name);
    let window = (editor.windows()).find(|window| named(window.buffer()))?;
    let text = editor.buffer(window.buffer())?.text().to_string();
    Some((text, editor.window().id() == window.id()))
}

/// The user's keys, binding each of `bind`.
fn user(bind: &[(&str, &str)]) -> Keymap {
    Keymap::from_table(&commands::registry(), bind).unwrap()
}

#[test]
fn c_h_f_completes_over_every_command_and_describes_one_with_its_keys_selected() {
    let (mut d, mut editor) = on("notes.txt");
    d.set_user_keymap(user(&[("C-c f", "forward-char")]));
    send(&mut d, &mut editor, "C-h f");
    let prompt = editor.prompt().expect("a prompt reads the name");
    assert_eq!(prompt.label(), "Describe function: ");
    // Every command, unlike `M-x`: one bound only in another mode's keymap too.
    let total = prompt.candidates().unwrap().total();
    assert_eq!(total, d.registry.iter().count(), "{total} commands");
    send(
        &mut d,
        &mut editor,
        &format!("{} RET", typing("forward-char")),
    );
    assert!(editor.prompt().is_none());
    let (text, selected) = shown(&editor, "*Help*").expect("*Help* shows");
    assert!(selected, "C-h f selects *Help*, as helpful does");
    assert!(
        text.starts_with(
            "forward-char is a command.\n\nIt is bound to C-f, <right> and C-c f.\n\n"
        ),
        "{text}"
    );
    assert!(text.contains("Move point N characters forward"), "{text}");
    // Nothing ran: the cursor stays.
    let selected = editor.window().id();
    let other = (editor.windows()).find(|w| w.id() != selected).unwrap();
    assert_eq!(other.selections.primary().cursor, 0);
}

#[test]
fn a_command_with_no_key_here_says_m_x_runs_it() {
    let (mut d, mut editor) = on("notes.txt");
    let ran = d.run_for_agent(
        &mut editor,
        "describe-function",
        Given::Text("markdown-insert-list-item"),
        Reach::Look,
    );
    assert!(ran.is_ok_and(|(_, result)| result.is_ok()));
    let (text, _) = shown(&editor, "*Help*").unwrap();
    assert!(
        text.contains("It is not bound to any key here; M-x markdown-insert-list-item runs it.\n"),
        "{text}"
    );
    // In Markdown, its mode's key runs it.
    let (mut d, mut editor) = on("notes.md");
    send(&mut d, &mut editor, "C-h w");
    send(
        &mut d,
        &mut editor,
        &format!("{} RET", typing("markdown-insert-list-item")),
    );
    assert_eq!(echo(&editor), "markdown-insert-list-item is on M-RET");
}

#[test]
fn c_h_w_says_the_keys_in_the_echo_area_the_user_s_among_them() {
    let (mut d, mut editor) = on("notes.txt");
    d.set_user_keymap(user(&[("C-c b", "switch-to-buffer")]));
    send(&mut d, &mut editor, "C-h w");
    assert_eq!(editor.prompt().unwrap().label(), "Where is command: ");
    send(
        &mut d,
        &mut editor,
        &format!("{} RET", typing("switch-to-buffer")),
    );
    assert_eq!(echo(&editor), "switch-to-buffer is on C-c b, C-x b");
    assert!(shown(&editor, "*Help*").is_none(), "no buffer");
    send(&mut d, &mut editor, "C-h w");
    send(
        &mut d,
        &mut editor,
        &format!("{} RET", typing("describe-function")),
    );
    assert_eq!(echo(&editor), "describe-function is on C-h f");
}

#[test]
fn c_h_a_lists_the_matches_with_keys_and_summaries_unselected() {
    let (mut d, mut editor) = on("notes.txt");
    send(&mut d, &mut editor, "C-h a");
    assert_eq!(
        editor.prompt().unwrap().label(),
        "Search for a command (word list or regexp): "
    );
    send(
        &mut d,
        &mut editor,
        &format!("{} RET", typing("^forward-(char|word)$")),
    );
    let (text, selected) = shown(&editor, "*Apropos*").expect("*Apropos* shows");
    assert!(
        !selected,
        "the selection stays, as Emacs's apropos leaves it"
    );
    let lines: Vec<&str> = text.lines().collect();
    let char_row = format!("{:<30}C-f, <right>", "forward-char ");
    let word_row = format!("{:<30}M-f, C-<right>, M-<right>", "forward-word ");
    assert_eq!(lines[2], char_row, "{text}");
    assert!(
        lines[3].starts_with("  Move point N characters forward"),
        "{text}"
    );
    assert_eq!(lines[4], word_row, "{text}");
    assert_eq!(lines.len(), 6, "{text}");
    // Two words: names with both.
    send(&mut d, &mut editor, "C-h a");
    send(
        &mut d,
        &mut editor,
        &format!("{} RET", typing("kill region")),
    );
    let (text, _) = shown(&editor, "*Apropos*").unwrap();
    assert!(text.contains("\nkill-region-or-backward-word "), "{text}");
    assert!(!text.contains("\nkill-line "), "{text}");
    // No match, and a bad regexp, say so.
    send(&mut d, &mut editor, "C-h a");
    send(&mut d, &mut editor, &format!("{} RET", typing("zzzqqq")));
    assert_eq!(echo(&editor), "No apropos matches");
    send(&mut d, &mut editor, "C-h a");
    send(&mut d, &mut editor, &format!("{} RET", typing("find[")));
    assert_eq!(echo(&editor), "Invalid regexp");
}

#[test]
fn the_agent_channel_gives_a_registered_name_as_text() {
    let (mut d, mut editor) = on("notes.txt");
    let ran = d.run_for_agent(
        &mut editor,
        "where-is",
        Given::Text("no-such-command"),
        Reach::Look,
    );
    assert_eq!(
        ran.err().map(|refused| refused.0),
        Some("where-is: no command by that name".to_owned())
    );
    let ran = d.run_for_agent(&mut editor, "where-is", Given::Nothing, Reach::Look);
    assert!(ran.is_err());
    let ran = d.run_for_agent(
        &mut editor,
        "where-is",
        Given::Text("forward-char"),
        Reach::Look,
    );
    assert!(ran.is_ok_and(|(_, result)| result.is_ok()));
    assert_eq!(echo(&editor), "forward-char is on C-f, <right>");
    let ran = d.run_for_agent(
        &mut editor,
        "apropos-command",
        Given::Text("find-file"),
        Reach::Look,
    );
    assert!(ran.is_ok_and(|(_, result)| result.is_ok()));
    let (text, _) = shown(&editor, "*Apropos*").unwrap();
    assert!(text.contains("\nfind-file "), "{text}");
}

#[test]
fn a_command_the_host_hides_is_not_there() {
    let (mut d, mut editor) = on("notes.txt");
    editor.set_hidden_commands(Arc::from(["find-file"].as_slice()));
    send(&mut d, &mut editor, "C-h f");
    let candidates = editor.prompt().unwrap().candidates().unwrap().total();
    assert_eq!(candidates, d.registry.iter().count() - 1);
    send(&mut d, &mut editor, "C-g");
    let ran = d.run_for_agent(
        &mut editor,
        "describe-function",
        Given::Text("find-file"),
        Reach::Look,
    );
    assert!(ran.is_err());
    let ran = d.run_for_agent(
        &mut editor,
        "apropos-command",
        Given::Text("find-file$"),
        Reach::Look,
    );
    assert!(ran.is_ok_and(|(_, result)| result.is_ok()));
    let (text, _) = shown(&editor, "*Apropos*").unwrap();
    assert!(!text.contains("\nfind-file "), "{text}");
    assert!(text.contains("\nproject-find-file "), "{text}");
}

#[test]
fn they_run_where_secrets_may_be_as_they_read_no_key() {
    let path = std::path::PathBuf::from("/test/.env");
    let mut secret = Buffer::visiting(path.clone());
    secret.judge_secret(Some(&[path]));
    secret.finish_empty();
    let mut editor = Editor::with_buffer(secret);
    editor.set_view_size(ViewSize::new(30, 200));
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "C-h w");
    send(
        &mut d,
        &mut editor,
        &format!("{} RET", typing("forward-char")),
    );
    assert_eq!(echo(&editor), "forward-char is on C-f, <right>");
}
