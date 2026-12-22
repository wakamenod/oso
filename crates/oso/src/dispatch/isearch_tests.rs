//! Scenario tests of isearch through the [`Dispatcher`] (ADR 0037, ADR 0082): its keymap in
//! place of the others, a key it does not bind ending the search and then running,
//! `run-command` doing the same, and a regexp's search (ADR 0116).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every
//! OS with no window.

use oso_core::editor::{Editor, Status};

use super::motion_tests::{at, cursors, drain, send, text};
use crate::commands::kept_messages;

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

#[test]
fn c_s_types_into_the_search_and_ret_ends_it() {
    let (mut d, mut editor) = at("one two two\n", &[0]);
    assert!(send(&mut d, &mut editor, "C-s t w").redraw);
    drain(&mut editor);
    assert_eq!(cursors(&editor), [6]);
    // A romaji string, which migemo searches for (ADR 0116).
    assert!(echo(&editor).starts_with("[migemo] I-search: tw"));
    send(&mut d, &mut editor, "C-s");
    drain(&mut editor);
    assert_eq!(cursors(&editor), [10]);
    send(&mut d, &mut editor, "RET");
    assert!(editor.isearch().is_none());
    assert_eq!(
        text(&editor),
        "one two two\n",
        "nothing was typed in the buffer"
    );
    assert_eq!(
        kept_messages(&editor).pop().as_deref(),
        Some("Mark saved where search started")
    );
}

#[test]
fn a_key_isearch_does_not_bind_ends_it_and_runs() {
    let (mut d, mut editor) = at("abc abc\n", &[0]);
    send(&mut d, &mut editor, "C-s b");
    drain(&mut editor);
    assert_eq!(cursors(&editor), [2]);
    let effects = send(&mut d, &mut editor, "C-f");
    assert!(effects.redraw, "the highlights go");
    assert!(editor.isearch().is_none());
    assert_eq!(cursors(&editor), [3]);
    // A prefix key ends it too, and then waits.
    send(&mut d, &mut editor, "C-s a C-x");
    assert!(editor.isearch().is_none());
    assert!(!d.pending().is_empty());
    send(&mut d, &mut editor, "C-g");
}

/// The strings searched for, the newest first.
fn history(editor: &Editor) -> Vec<&str> {
    editor
        .histories()
        .filter(|(name, _)| *name == "isearch")
        .flat_map(|(_, strings)| strings)
        .collect()
}

/// As in `emacs -Q` 32, where each of these but `C-u` ends the search first and puts its
/// string in `search-ring`; `C-u` leaves it on there (`isearch-allow-prefix`), and a key
/// after it ends it.
#[test]
fn every_key_that_moves_scrolls_or_opens_a_prompt_ends_the_search_and_keeps_its_string() {
    let lines = "one alpha two\n".repeat(60);
    let keys = "C-f C-b C-n C-p C-a C-e M-f M-b C-v M-v C-l M-< M-> C-SPC C-u <right> <left> \
        <up> <down> S-<right> <home> <end> <next> <prior> M-x M-%";
    for key in keys.split_whitespace().chain(["C-x b"]) {
        let (mut d, mut editor) = at(&lines, &[0]);
        send(&mut d, &mut editor, "C-s a l p h a");
        drain(&mut editor);
        assert_eq!(cursors(&editor), [9]);
        assert!(history(&editor).is_empty());
        send(&mut d, &mut editor, key);
        assert!(editor.isearch().is_none(), "{key} ends it");
        assert_eq!(history(&editor), ["alpha"], "{key}");
    }
    let (mut d, mut editor) = at(&lines, &[0]);
    send(&mut d, &mut editor, "C-s a l p h a");
    drain(&mut editor);
    send(&mut d, &mut editor, "C-g");
    assert!(editor.isearch().is_none());
    assert!(history(&editor).is_empty(), "C-g keeps none");
}

#[test]
fn c_r_searches_backward_and_del_steps_back() {
    let (mut d, mut editor) = at("ab ab ab\n", &[8]);
    send(&mut d, &mut editor, "C-r a b");
    drain(&mut editor);
    assert_eq!(cursors(&editor), [6]);
    send(&mut d, &mut editor, "C-r");
    drain(&mut editor);
    assert_eq!(cursors(&editor), [3]);
    send(&mut d, &mut editor, "DEL");
    drain(&mut editor);
    assert_eq!(cursors(&editor), [6]);
    send(&mut d, &mut editor, "DEL DEL");
    drain(&mut editor);
    assert_eq!(cursors(&editor), [8]);
    assert_eq!(editor.isearch().unwrap().string(), "");
}

#[test]
fn c_g_on_a_failing_search_says_no_quit_and_keeps_the_line() {
    let (mut d, mut editor) = at("abc\n", &[0]);
    send(&mut d, &mut editor, "C-s a b x");
    drain(&mut editor);
    assert!(echo(&editor).starts_with("Failing I-search: abx"));
    send(&mut d, &mut editor, "C-g");
    drain(&mut editor);
    assert!(
        echo(&editor).starts_with("[migemo] I-search: ab"),
        "{}",
        echo(&editor)
    );
    send(&mut d, &mut editor, "C-g");
    assert!(editor.isearch().is_none());
    assert_eq!(echo(&editor), "Quit");
    assert_eq!(cursors(&editor), [0]);
}

#[test]
fn text_from_the_socket_goes_into_the_search() {
    let (mut d, mut editor) = at("日本語\n", &[0]);
    send(&mut d, &mut editor, "C-s");
    d.insert_text(&mut editor, "本");
    drain(&mut editor);
    assert_eq!(editor.isearch().unwrap().string(), "本");
    assert_eq!(cursors(&editor), [6]);
    assert_eq!(text(&editor), "日本語\n");
}

#[test]
fn run_command_ends_a_search_unless_it_is_one_of_its_own() {
    let (mut d, mut editor) = at("abc abc\n", &[0]);
    send(&mut d, &mut editor, "C-s b");
    drain(&mut editor);
    let (_, result) = d.run_command(&mut editor, "isearch-repeat-forward", None);
    assert_eq!(result, Ok(()));
    drain(&mut editor);
    assert_eq!(cursors(&editor), [6]);
    let (effects, result) = d.run_command(&mut editor, "forward-char", None);
    assert_eq!(result, Ok(()));
    assert!(effects.redraw);
    assert!(editor.isearch().is_none());
    assert_eq!(cursors(&editor), [7]);
}

#[test]
fn c_m_s_searches_for_a_regexp_and_its_keys_repeat_and_turn_it() {
    let (mut d, mut editor) = at("tao two t.o\n", &[0]);
    send(&mut d, &mut editor, "C-M-s t . o");
    drain(&mut editor);
    assert_eq!(cursors(&editor), [3]);
    assert!(echo(&editor).starts_with("Regexp I-search: t.o"));
    send(&mut d, &mut editor, "C-M-s");
    drain(&mut editor);
    assert_eq!(cursors(&editor), [7]);
    send(&mut d, &mut editor, "C-s");
    drain(&mut editor);
    assert_eq!(cursors(&editor), [11]);
    send(&mut d, &mut editor, "M-r");
    drain(&mut editor);
    assert!(echo(&editor).starts_with("I-search: t.o"));
    assert_eq!(
        cursors(&editor),
        [11],
        "the literal string matches there too"
    );
    send(&mut d, &mut editor, "C-M-r");
    assert!(editor.isearch().is_some_and(|search| search.backward()));
    send(&mut d, &mut editor, "RET");
    // C-M-r starts a regexp search backward.
    send(&mut d, &mut editor, "C-M-r t . o");
    drain(&mut editor);
    assert!(echo(&editor).starts_with("Regexp I-search backward: t.o"));
    assert_eq!(cursors(&editor), [8]);
}

/// An input method's commit becomes the string, one step of it, whatever the buffer takes, and
/// a macro replays it (ADR 0158).
#[test]
fn a_commit_goes_into_the_search_in_a_read_only_buffer_and_a_macro_replays_it() {
    let (mut d, mut editor) = at("日本 日本語 日本語\n", &[0]);
    send(&mut d, &mut editor, "C-x ( C-s");
    assert!(d.types_text(&editor) && !d.reads_keys());
    d.begin_composition(&mut editor);
    assert!(editor.isearch().is_some(), "a composition ends no search");
    d.commit_text(&mut editor, "日本");
    d.commit_text(&mut editor, "語");
    drain(&mut editor);
    assert_eq!(cursors(&editor), [16]);
    send(&mut d, &mut editor, "DEL");
    drain(&mut editor);
    assert_eq!(editor.isearch().unwrap().string(), "日本");
    assert!(echo(&editor).starts_with("I-search: 日本 ["), "a literal");
    d.commit_text(&mut editor, "語");
    drain(&mut editor);
    send(&mut d, &mut editor, "RET C-x )");
    assert!(editor.isearch().is_none());
    send(&mut d, &mut editor, "C-x e");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while editor.macro_replaying() {
        d.replay(&mut editor, until);
        drain(&mut editor);
    }
    assert_eq!(cursors(&editor), [26]);
    assert_eq!(text(&editor), "日本 日本語 日本語\n");

    let mut editor = Editor::with_buffer(oso_core::buffer::Buffer::from_bytes("b", b"\xff ab"));
    assert!(editor.current().1.read_only().is_some());
    let mut d = super::Dispatcher::new();
    send(&mut d, &mut editor, "C-M-s");
    d.commit_text(&mut editor, "ab");
    drain(&mut editor);
    assert!(
        editor
            .isearch()
            .is_some_and(|search| search.regexp() && !search.failing())
    );
}

#[test]
fn a_click_ends_a_search_unless_something_else_holds_the_mouse_too() {
    let (mut d, mut editor) = at("abc abc\n", &[0]);
    assert!(!d.click_ends_isearch(&editor), "no search");
    send(&mut d, &mut editor, "C-s b");
    drain(&mut editor);
    assert!(d.click_ends_isearch(&editor));
    assert!(d.holds_the_mouse(&editor), "another button is dropped");
    send(&mut d, &mut editor, "C-c");
    assert!(!d.click_ends_isearch(&editor), "a key sequence");
    send(&mut d, &mut editor, "C-g M-j");
    assert!(editor.jump().is_some());
    assert!(!d.click_ends_isearch(&editor), "labels over the matches");
}
