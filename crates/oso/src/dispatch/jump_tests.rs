//! Scenario tests of jumps through the [`Dispatcher`] (ADR 0037, ADR 0116): their keys, their
//! keymap in place of the others, a key it does not bind ending the jump without running, a
//! digit at `avy-goto-line`'s labels, `avy-isearch`, `run-command`, and the actions on a
//! target: their echo, their undo step, their refusal and a keyboard macro's replay of one.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every
//! OS with no window.

use oso_core::editor::{Editor, Status};
use oso_core::jump::{Keys, Stage};

use super::motion_tests::{at, cursors, drain, send, text};

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

fn stage(editor: &Editor) -> Option<Stage> {
    editor.jump().map(|jump| jump.stage())
}

#[test]
fn m_j_reads_a_string_ret_shows_labels_and_a_label_jumps() {
    let (mut d, mut editor) = at("xab ab\nab\n", &[0]);
    assert!(send(&mut d, &mut editor, "M-j a b").redraw);
    assert_eq!(stage(&editor), Some(Stage::Reading));
    assert_eq!(echo(&editor), "Jump: ab");
    send(&mut d, &mut editor, "DEL b RET");
    assert_eq!(stage(&editor), Some(Stage::Labels));
    // Nearest first: 1 on the cursor's row, then 4, then 7 a row down.
    send(&mut d, &mut editor, "s");
    assert!(editor.jump().is_none());
    assert_eq!(cursors(&editor), [4]);
    assert_eq!(text(&editor), "xab ab\nab\n", "no key typed in the buffer");
}

#[test]
fn a_key_no_label_takes_or_the_keymap_does_not_bind_ends_the_jump_and_does_not_run() {
    let (mut d, mut editor) = at("ab ab\n", &[0]);
    send(&mut d, &mut editor, "M-j a RET z");
    assert!(editor.jump().is_none());
    assert_eq!(echo(&editor), "No such candidate");
    assert_eq!(
        (cursors(&editor), text(&editor)),
        (vec![0], "ab ab\n".into())
    );
    send(&mut d, &mut editor, "M-j a RET C-f");
    assert!(editor.jump().is_none());
    assert_eq!(cursors(&editor), [0], "`C-f` did not run");
    // While the string is read, too.
    send(&mut d, &mut editor, "M-j a C-f");
    assert!(editor.jump().is_none());
    assert_eq!(cursors(&editor), [0]);
    assert!(d.pending().is_empty());
}

#[test]
fn c_g_ends_a_jump_with_nothing_moved() {
    let (mut d, mut editor) = at("ab ab\n", &[0]);
    send(&mut d, &mut editor, "M-j a RET C-g");
    assert!(editor.jump().is_none());
    assert_eq!(cursors(&editor), [0]);
    assert_eq!(echo(&editor), "Quit");
}

#[test]
fn the_keys_set_label_and_two_keys_narrow_then_jump() {
    let (mut d, mut editor) = at("a a a\n", &[0]);
    editor.set_jump_keys(Keys::new("qe").unwrap());
    send(&mut d, &mut editor, "M-j a RET e");
    assert_eq!(stage(&editor), Some(Stage::Labels), "narrowed");
    send(&mut d, &mut editor, "e");
    assert_eq!(cursors(&editor), [4]);
}

#[test]
fn m_g_f_labels_lines_and_a_digit_reads_a_line_number() {
    let (mut d, mut editor) = at("one\ntwo\nthree\n", &[0]);
    send(&mut d, &mut editor, "M-g f");
    assert_eq!(stage(&editor), Some(Stage::Labels));
    send(&mut d, &mut editor, "s");
    assert_eq!(cursors(&editor), [4]);
    send(&mut d, &mut editor, "M-g f 3");
    assert!(editor.jump().is_none());
    let prompt = editor.prompt().expect("goto-line's prompt");
    assert_eq!(prompt.label(), "Go to line: ");
    let answer = editor.buffer(prompt.buffer()).unwrap().text().to_string();
    assert_eq!(answer, "3");
    send(&mut d, &mut editor, "RET");
    assert_eq!(cursors(&editor), [8]);
}

#[test]
fn m_j_in_isearch_labels_its_matches_and_ends_it_at_the_one_chosen() {
    let (mut d, mut editor) = at("foo bar foo\n", &[0]);
    send(&mut d, &mut editor, "C-s f o o");
    drain(&mut editor);
    send(&mut d, &mut editor, "M-j");
    assert_eq!(stage(&editor), Some(Stage::Labels));
    assert!(editor.isearch().is_some());
    send(&mut d, &mut editor, "s");
    assert!(editor.isearch().is_none() && editor.jump().is_none());
    assert_eq!(cursors(&editor), [8]);
}

#[test]
fn a_jump_does_not_start_in_a_prompt() {
    let (mut d, mut editor) = at("a\n", &[0]);
    send(&mut d, &mut editor, "M-g g M-j");
    assert!(editor.jump().is_none());
}

#[test]
fn run_command_of_another_command_ends_a_jump() {
    let (mut d, mut editor) = at("ab\n", &[0]);
    send(&mut d, &mut editor, "M-j a");
    let (_, result) = d.run_command(&mut editor, "forward-char", None);
    assert_eq!(result, Ok(()));
    assert!(editor.jump().is_none());
    assert_eq!(cursors(&editor), [1]);
    send(&mut d, &mut editor, "M-j a");
    let (_, result) = d.run_command(&mut editor, "avy-show-labels", None);
    assert_eq!(result, Ok(()));
    assert_eq!(stage(&editor), Some(Stage::Labels));
}

#[test]
fn a_key_after_a_change_ended_the_labels_types_nothing_and_says_why() {
    let (mut d, mut editor) = at("ab abx\n", &[0]);
    send(&mut d, &mut editor, "M-j a RET");
    // Something the person did not do, such as a file still loading, changes the text.
    let id = editor.window().buffer();
    let edit = oso_core::buffer::Replacement {
        range: 6..6,
        text: "y",
    };
    editor.apply_edits(id, &[edit]).unwrap();
    assert!(editor.follow_text());
    send(&mut d, &mut editor, "s");
    assert!(editor.jump().is_none());
    assert_eq!(text(&editor), "ab abxy\n", "the label's key typed nothing");
    assert_eq!(echo(&editor), "Jump ended: the text changed");
}

#[test]
fn del_at_the_labels_ends_the_jump_as_any_other_key_there() {
    let (mut d, mut editor) = at("ab ab\n", &[0]);
    send(&mut d, &mut editor, "M-j a RET DEL");
    assert!(editor.jump().is_none());
    assert_eq!(echo(&editor), "No such candidate");
    assert_eq!(text(&editor), "ab ab\n");
}

#[test]
fn a_digit_after_a_labels_first_key_does_not_read_a_line_number() {
    let (mut d, mut editor) = at(&"x\n".repeat(20), &[0]);
    editor.set_jump_keys(Keys::new("12").unwrap());
    send(&mut d, &mut editor, "M-g f 1");
    assert_eq!(stage(&editor), Some(Stage::Labels), "narrowed");
    send(&mut d, &mut editor, "7");
    assert!(editor.prompt().is_none(), "no goto-line");
    assert!(editor.jump().is_none());
    assert_eq!(echo(&editor), "No such candidate");
}

#[test]
fn m_g_f_k_kills_a_line_and_one_undo_puts_it_back() {
    let (mut d, mut editor) = at("one\ntwo\nthree\n", &[0]);
    send(&mut d, &mut editor, "M-g f K");
    assert_eq!(echo(&editor), "Jump to a line  [kill line]");
    send(&mut d, &mut editor, "s");
    assert!(editor.jump().is_none());
    assert_eq!(text(&editor), "one\nthree\n");
    assert_eq!(cursors(&editor), [0], "it stays");
    send(&mut d, &mut editor, "C-z");
    assert_eq!(text(&editor), "one\ntwo\nthree\n", "one step");
}

#[test]
fn m_j_k_kills_a_word_and_one_undo_puts_it_back() {
    let (mut d, mut editor) = at("one two\n", &[0]);
    send(&mut d, &mut editor, "M-j t w RET k");
    assert_eq!(echo(&editor), "Jump: tw  [kill expression]");
    send(&mut d, &mut editor, "a");
    assert!(editor.jump().is_none());
    assert_eq!(text(&editor), "one \n");
    assert_eq!(cursors(&editor), [0], "it stays");
    send(&mut d, &mut editor, "C-z");
    assert_eq!(text(&editor), "one two\n", "one step");
}

#[test]
fn an_expression_action_with_none_at_the_target_says_so() {
    let (mut d, mut editor) = at("(a)\n", &[0]);
    for (keys, message) in [
        ("M-j ) RET k a", "Containing expression ends prematurely"),
        ("M-g f t s", "No expression there"),
    ] {
        send(&mut d, &mut editor, keys);
        assert!(editor.jump().is_none(), "{keys}");
        assert!(echo(&editor).contains(message), "{}", echo(&editor));
        assert_eq!(text(&editor), "(a)\n");
        assert!(editor.kill_ring().is_empty());
    }
}

#[test]
fn action_keys_type_the_string_while_it_is_read_and_act_at_the_labels() {
    let (mut d, mut editor) = at("a Kb\nKb\n", &[0]);
    send(&mut d, &mut editor, "M-j K b RET W");
    assert_eq!(echo(&editor), "Jump: Kb  [copy line]");
    send(&mut d, &mut editor, "s");
    assert_eq!(text(&editor), "a Kb\nKb\n");
    assert_eq!(cursors(&editor), [0]);
    let write = editor.take_clipboard_write().expect("for the clipboard");
    assert_eq!(write.text(), "Kb\n");
    // `SPC` while the string is read is a character of it, too.
    send(&mut d, &mut editor, "M-j a SPC");
    assert_eq!(echo(&editor), "Jump: a ");
    send(&mut d, &mut editor, "C-g");
}

#[test]
fn spc_at_the_labels_sets_the_region_to_the_target() {
    let (mut d, mut editor) = at("one\ntwo\n", &[1]);
    send(&mut d, &mut editor, "M-g f SPC s");
    let set = &editor.window().selections;
    assert!(set.mark_active().is_active());
    assert_eq!((set.primary().mark, set.primary().cursor), (Some(1), 4));
}

#[test]
fn an_action_that_cannot_act_says_why_and_changes_nothing() {
    let (mut d, mut editor) = at("one\ntwo\n", &[0]);
    let id = editor.add_internal_buffer("*Report*", oso_core::buffer::Mode::Fundamental);
    editor.set_internal_text(id, "one\ntwo\n");
    editor.show(id);
    send(&mut d, &mut editor, "M-g f T s");
    assert!(editor.jump().is_none());
    assert!(
        echo(&editor).contains("Buffer is read-only"),
        "{}",
        echo(&editor)
    );
    assert_eq!(text(&editor), "one\ntwo\n");
    assert!(editor.kill_ring().is_empty());
}

#[test]
fn a_keyboard_macro_replays_an_action() {
    let (mut d, mut editor) = at("a\nb\nc\nd\n", &[0]);
    send(&mut d, &mut editor, "C-x ( M-g f K a C-x )");
    assert_eq!(text(&editor), "b\nc\nd\n");
    send(&mut d, &mut editor, "C-x e");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while editor.macro_replaying() {
        d.replay(&mut editor, until);
    }
    assert_eq!(text(&editor), "c\nd\n");
}
