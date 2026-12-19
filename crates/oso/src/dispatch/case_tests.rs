//! The case commands and `C-i` through the [`Dispatcher`] with their keys (ADR 0214): `M-u`,
//! `M-l`, `M-c`, `C-x C-u` and `C-x C-l` with prefix arguments, several cursors and undo; `C-i`
//! as `TAB` in a buffer, after `C-x`, in a prompt and for `describe-key`, and as itself to a
//! terminal's program; isearch's `M-c` over `capitalize-word`.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use oso_core::editor::{Editor, Status};

use super::motion_tests::{at, cursors, drain, send, text};
use super::terminal_tests::{in_terminal, keys, sent};

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

#[test]
fn m_u_m_l_and_m_c_change_the_next_word_and_move_past_it() {
    let (mut d, mut editor) = at("hello world FOO", &[0]);
    send(&mut d, &mut editor, "M-u");
    assert_eq!(
        (text(&editor), cursors(&editor)),
        ("HELLO world FOO".into(), vec![5])
    );
    send(&mut d, &mut editor, "M-c");
    assert_eq!(
        (text(&editor), cursors(&editor)),
        ("HELLO World FOO".into(), vec![11])
    );
    send(&mut d, &mut editor, "M-l");
    assert_eq!(
        (text(&editor), cursors(&editor)),
        ("HELLO World foo".into(), vec![15])
    );
    // A negative argument changes the words before point, which stays.
    send(&mut d, &mut editor, "C-u - M-2 M-u");
    assert_eq!(
        (text(&editor), cursors(&editor)),
        ("HELLO WORLD FOO".into(), vec![15])
    );
    send(&mut d, &mut editor, "C-u - M-3 M-c");
    assert_eq!(
        (text(&editor), cursors(&editor)),
        ("Hello World Foo".into(), vec![15])
    );
    // Each command is one undo step.
    send(&mut d, &mut editor, "C-z");
    assert_eq!(text(&editor), "HELLO WORLD FOO");
}

#[test]
fn a_count_changes_that_many_words_at_every_cursor_as_one_undo_step() {
    let (mut d, mut editor) = at("aa bb\ncc dd\n", &[0, 6]);
    send(&mut d, &mut editor, "M-2 M-u");
    assert_eq!(text(&editor), "AA BB\nCC DD\n");
    assert_eq!(cursors(&editor), [5, 11]);
    send(&mut d, &mut editor, "C-z");
    assert_eq!(text(&editor), "aa bb\ncc dd\n");
}

#[test]
fn c_x_c_u_and_c_x_c_l_change_the_region_and_run_with_no_question() {
    let (mut d, mut editor) = at("abc def ghi", &[0]);
    send(&mut d, &mut editor, "C-SPC M-f M-f C-x C-u");
    assert_eq!(text(&editor), "ABC DEF ghi");
    assert_eq!(cursors(&editor), [7]);
    assert!(editor.prompt().is_none());
    send(&mut d, &mut editor, "C-x C-x C-x C-l");
    assert_eq!(text(&editor), "abc def ghi");
    assert_eq!(cursors(&editor), [0]);
    send(&mut d, &mut editor, "C-z");
    assert_eq!(text(&editor), "ABC DEF ghi");
}

#[test]
fn a_region_command_with_no_mark_says_so() {
    let (mut d, mut editor) = at("abc", &[0]);
    send(&mut d, &mut editor, "C-x C-u");
    assert_eq!(echo(&editor), "No mark set in this buffer");
    assert_eq!(text(&editor), "abc");
}

#[test]
fn isearch_s_m_c_toggles_its_case_fold_and_capitalizes_nothing() {
    let (mut d, mut editor) = at("abc abc\n", &[0]);
    send(&mut d, &mut editor, "C-s a M-c");
    drain(&mut editor);
    assert!(editor.isearch().is_some());
    send(&mut d, &mut editor, "RET");
    assert_eq!(text(&editor), "abc abc\n");
}

#[test]
fn c_i_runs_what_tab_runs_in_a_buffer_and_after_c_x() {
    let rigid = ("C-SPC C-n C-x TAB <right>", "C-SPC C-n C-x C-i <right>");
    for (tab, c_i) in [("TAB", "C-i"), ("C-u TAB", "C-u C-i"), rigid] {
        let (mut d, mut by_tab) = at("x\n  y\n", &[0]);
        send(&mut d, &mut by_tab, tab);
        let (mut d, mut by_c_i) = at("x\n  y\n", &[0]);
        send(&mut d, &mut by_c_i, c_i);
        assert_eq!(text(&by_c_i), text(&by_tab), "{c_i}");
        assert_eq!(cursors(&by_c_i), cursors(&by_tab), "{c_i}");
        assert_eq!(echo(&by_c_i), echo(&by_tab), "{c_i}");
    }
    // `C-x C-i` opens `indent-rigidly`'s keys, whose `<right>` moves the region's lines.
    let (mut d, mut editor) = at("x\n  y\n", &[0]);
    send(&mut d, &mut editor, rigid.1);
    assert_eq!(text(&editor), " x\n  y\n");
}

#[test]
fn c_i_completes_in_a_prompt_as_tab_does() {
    let (mut d, mut editor) = at("", &[0]);
    send(&mut d, &mut editor, "M-x g o t o - l C-i");
    let prompt = editor.prompt().unwrap();
    let answer = editor.buffer(prompt.buffer()).unwrap().text().to_string();
    assert_eq!(answer, "goto-line");
    send(&mut d, &mut editor, "C-g");
}

#[test]
fn c_i_goes_to_a_terminal_s_program_as_itself() {
    let (mut d, mut editor) = in_terminal();
    send(&mut d, &mut editor, "C-i TAB");
    assert_eq!(sent(&mut d, &mut editor), keys("C-i TAB"));
}

#[test]
fn describe_key_says_c_i_runs_what_tab_is_bound_to() {
    let (mut d, mut editor) = at("abc\n", &[0]);
    send(&mut d, &mut editor, "C-h k C-i");
    let help = editor.current().1.text().to_string();
    assert!(
        help.starts_with(
            "C-i runs the command indent-for-tab-command, bound to TAB, which C-i is as in Emacs."
        ),
        "{help}"
    );
    send(&mut d, &mut editor, "C-h k M-u");
    let help = editor.current().1.text().to_string();
    assert!(
        help.starts_with("M-u runs the command upcase-word.\n"),
        "{help}"
    );
}
