//! `describe-bindings` (`C-h b`) and `describe-mode` (`C-h m`, `?`) through the [`Dispatcher`]
//! (ADR 0284): what `*Help*` lists of the keymaps active now, a key the user's keys bind, leave
//! undefined or lose to a mode, and where it shows.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, Mode};
use oso_core::command::Reach;
use oso_core::editor::Editor;
use oso_core::key::KeySequence;
use oso_core::keymap::Keymap;

use super::Dispatcher;
use super::args::Given;
use super::terminal_tests::send;
use crate::commands;

fn on(name: &str) -> (Dispatcher, Editor) {
    let mut buffer = Buffer::from_text(name, "abc\n");
    if name.ends_with(".md") {
        buffer.set_mode(Mode::Markdown);
    }
    (Dispatcher::new(), Editor::with_buffer(buffer))
}

/// A user keymap binding each of `bind` and leaving each of `unbind` undefined.
fn user(bind: &[(&str, &str)], unbind: &[&str]) -> Keymap {
    let mut keymap = Keymap::from_table(&commands::registry(), bind).unwrap();
    for keys in unbind {
        let keys: KeySequence = keys.parse().unwrap();
        keymap.unbind(&keys.0).unwrap();
    }
    keymap
}

/// `*Help*`, which shows in a window that is not selected, as help-mode's `describe-bindings`
/// and `describe-mode` leave it (ADR 0247).
fn help_buffer(editor: &Editor) -> &Buffer {
    let named = |id| editor.buffer(id).is_some_and(|b| b.name() == "*Help*");
    let window = (editor.windows()).find(|window| named(window.buffer()));
    let window = window.expect("a window shows *Help*");
    assert_ne!(editor.window().id(), window.id(), "not selected");
    editor.buffer(window.buffer()).unwrap()
}

/// `*Help*`'s text.
fn help(editor: &Editor) -> String {
    help_buffer(editor).text().to_string()
}

/// The lines of `text`'s section headed `title`, up to the next section.
fn section<'t>(text: &'t str, title: &str) -> Vec<&'t str> {
    let head = format!("{title}:");
    let mut lines = text.lines().skip_while(|line| *line != head).skip(1);
    let mut kept = Vec::new();
    for line in lines.by_ref() {
        if line.ends_with(':') && !line.starts_with(' ') && !line.contains("  ") {
            break;
        }
        kept.push(line);
    }
    assert!(!kept.is_empty(), "no section {title} in\n{text}");
    kept
}

#[test]
fn describe_bindings_lists_each_layer_and_marks_what_the_user_s_keys_take() {
    let (mut d, mut editor) = on("notes.txt");
    d.set_user_keymap(user(
        &[("C-b", "forward-char"), ("C-c a", "beginning-of-buffer")],
        &["C-x x"],
    ));
    send(&mut d, &mut editor, "C-h b");
    let text = help(&editor);
    let yours = text
        .find("Your keys ([keys.global]):")
        .expect("the user's section");
    let global = text.find("Global keys:").expect("the global section");
    assert!(yours < global, "the user's keys come first\n{text}");
    let mine = section(&text, "Your keys ([keys.global])");
    assert!(mine.contains(&"C-b             forward-char"), "{mine:?}");
    assert!(
        mine.contains(&"C-c a           beginning-of-buffer"),
        "{mine:?}"
    );
    // A prefix left undefined, once.
    assert!(mine.contains(&"C-x x           undefined"), "{mine:?}");
    let global = section(&text, "Global keys");
    for line in [
        "C-b             backward-char  (shadowed by your keys)",
        "C-c a           agents menu  (shadowed by your keys)",
        "C-x x g         revert-buffer  (shadowed by your keys)",
        "C-x x t         toggle-truncate-lines  (shadowed by your keys)",
        "C-f             forward-char",
        "C-x b           switch-to-buffer",
    ] {
        assert!(global.contains(&line), "{line} in {global:?}");
    }
    // Nothing ran: the cursor stays.
    assert_eq!(editor.window().selections.primary().cursor, 0);
}

#[test]
fn a_mode_s_key_shadows_the_user_s_and_describe_mode_lists_the_mode_s_alone() {
    let (mut d, mut editor) = on("notes.md");
    d.set_user_keymap(user(&[("M-RET", "forward-char")], &[]));
    send(&mut d, &mut editor, "C-h b");
    let text = help(&editor);
    let major = section(&text, "Major mode Markdown");
    assert!(
        (major.iter()).any(|line| line.starts_with("M-RET           markdown-insert-list-item")),
        "{major:?}"
    );
    let mine = section(&text, "Your keys ([keys.global])");
    assert!(
        mine.contains(&"M-RET           forward-char  (shadowed by major mode Markdown)"),
        "{mine:?}"
    );
    // `describe-mode`: the major mode's keys with their summaries, and no global ones.
    send(&mut d, &mut editor, "C-x o C-x o C-h m");
    let text = help(&editor);
    assert!(text.starts_with("Major mode Markdown.\n"), "{text}");
    assert!(!text.contains("Global keys:"), "{text}");
    assert!(!text.contains("Your keys"), "{text}");
    let major = section(&text, "Major mode Markdown");
    let row = (major.iter()).find(|line| line.starts_with("M-RET "));
    let row = row.expect("M-RET is listed");
    assert!(row.contains("markdown-insert-list-item"), "{row}");
    assert!(
        row.ends_with(
            crate::commands::registry()
                .get(
                    crate::commands::registry()
                        .lookup("markdown-insert-list-item")
                        .unwrap()
                )
                .unwrap()
                .summary()
        ),
        "{row}"
    );
    assert!(
        text.ends_with(
            "C-h b lists every key that works here, the global ones and your own too.\n"
        )
    );
}

#[test]
fn describe_mode_in_a_mode_with_no_keys_says_so() {
    let (mut d, mut editor) = on("notes.txt");
    send(&mut d, &mut editor, "C-h m");
    let text = help(&editor);
    assert!(text.starts_with("Major mode Fundamental.\n"), "{text}");
    assert!(
        text.contains("\nMajor mode Fundamental:\n\nIt has no keys of its own.\n"),
        "{text}"
    );
}

#[test]
fn question_mark_in_a_review_describes_its_mode_from_the_live_keymaps() {
    let (mut editor, project) = crate::commands::review::tests::in_project(true);
    let review = crate::commands::review::tests::with_review(&mut editor, project);
    let buffer = editor.review_buffer(review).unwrap();
    let window = editor.window().id();
    editor.show_in(window, buffer);
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "?");
    let text = help(&editor);
    assert!(text.starts_with("Major mode Review.\n"), "{text}");
    let major = section(&text, "Major mode Review");
    for (keys, name) in crate::commands::review::KEYS {
        let row = format!("{keys} ");
        let found = (major.iter()).find(|line| line.starts_with(&row) && line.contains(name));
        assert!(found.is_some(), "{keys} {name} in {major:?}");
    }
    assert!(
        (major.iter()).any(|line| line.contains("review-next-hunk")
            && line.contains("Move every cursor to the header of the Nth next hunk")),
        "{major:?}"
    );
}

#[test]
fn question_mark_runs_describe_mode_in_each_list_that_had_its_own_table() {
    for (table, name) in [
        (crate::commands::review::KEYS, "review"),
        (crate::commands::review::FILES_KEYS, "files"),
        (crate::commands::review::COMMITS_KEYS, "commits"),
        (crate::commands::vcs::KEYS, "git status"),
        (crate::commands::agent_sessions::PULL_KEYS, "pulls"),
    ] {
        assert!(table.contains(&("?", "describe-mode")), "{name}");
    }
}

#[test]
fn an_agent_may_list_the_keys_and_read_them() {
    let (mut d, mut editor) = on("notes.txt");
    d.set_user_keymap(user(&[("C-c f", "forward-char")], &[]));
    for name in ["describe-bindings", "describe-mode"] {
        let ran = d.run_for_agent(&mut editor, name, Given::Nothing, Reach::Look);
        assert!(ran.is_ok_and(|(_, result)| result.is_ok()), "{name}");
    }
    assert!(!help_buffer(&editor).withheld_from_agents());
    let ran = d.run_for_agent(
        &mut editor,
        "describe-bindings",
        Given::Nothing,
        Reach::Look,
    );
    assert!(ran.is_ok_and(|(_, result)| result.is_ok()));
    assert!(help(&editor).contains("C-c f           forward-char"));
}

#[test]
fn the_keys_are_listed_where_secrets_may_be_as_they_read_no_key() {
    let path = PathBuf::from("/test/.env");
    let mut secret = Buffer::visiting(path.clone());
    secret.judge_secret(Some(&[path]));
    secret.finish_empty();
    let mut editor = Editor::with_buffer(secret);
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "C-h b");
    assert!(help(&editor).contains("C-f             forward-char"));
}
