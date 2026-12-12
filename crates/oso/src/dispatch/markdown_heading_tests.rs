//! Markdown's heading motion keys through the [`Dispatcher`] (ADR 0286, PR 1): `C-c C-n`,
//! `C-c C-p`, `C-c C-f`, `C-c C-b` and `C-c C-u` with counts, at several cursors, past a `#`
//! line in fenced code, and the errors `C-c C-u` signals after moving.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::{Editor, Status};
use oso_core::selection::{Selection, SelectionSet};
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::{cursors, send};

const TEXT: &str =
    "intro\n# A\na\n## A1\nx\n```sh\n# a comment\n```\n### A11\ny\n## A2\nz\n# B\nb\n";

fn at(needle: &str) -> usize {
    TEXT.find(needle).unwrap()
}

fn on(cursors: &[usize]) -> (Dispatcher, Editor) {
    let mut buffer = Buffer::from_text("notes.md", TEXT);
    assert!(buffer.set_mode(Mode::Markdown));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(10, 60));
    let selections = cursors.iter().map(|&at| Selection::at(at)).collect();
    editor.current_mut().0.selections = SelectionSet::from_parts(selections, 0).unwrap();
    (Dispatcher::new(), editor)
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

#[test]
fn c_c_c_n_and_c_c_c_p_go_by_headings_past_fenced_code() {
    let (mut d, mut editor) = on(&[0]);
    send(&mut d, &mut editor, "C-c C-n");
    assert_eq!(cursors(&editor), [at("# A")]);
    send(&mut d, &mut editor, "C-u 2 C-c C-n");
    assert_eq!(
        cursors(&editor),
        [at("### A11")],
        "the comment in the fence is passed"
    );
    send(&mut d, &mut editor, "C-c C-p");
    assert_eq!(cursors(&editor), [at("## A1")]);
    // Past the last heading, the end; before the first, the start.
    send(&mut d, &mut editor, "C-u 9 C-c C-n");
    assert_eq!(cursors(&editor), [TEXT.len()]);
    send(&mut d, &mut editor, "C-u 9 C-c C-p");
    assert_eq!(cursors(&editor), [0]);
}

#[test]
fn c_c_c_f_and_c_c_c_b_stay_under_the_parent_and_c_c_c_u_goes_up() {
    let (mut d, mut editor) = on(&[at("x")]);
    send(&mut d, &mut editor, "C-c C-f");
    assert_eq!(cursors(&editor), [at("## A2")]);
    // The last under `# A`: it stays.
    send(&mut d, &mut editor, "C-c C-f");
    assert_eq!(cursors(&editor), [at("## A2")]);
    send(&mut d, &mut editor, "C-c C-b");
    assert_eq!(cursors(&editor), [at("## A1")]);
    // From text under `### A11`, up to the heading that one is under.
    let (mut d, mut editor) = on(&[at("y")]);
    send(&mut d, &mut editor, "C-c C-u");
    assert_eq!(cursors(&editor), [at("## A1")]);
    send(&mut d, &mut editor, "C-c C-u");
    assert_eq!(cursors(&editor), [at("# A")]);
}

#[test]
fn c_c_c_u_moves_then_says_why_it_goes_no_further() {
    let (mut d, mut editor) = on(&[at("a\n")]);
    send(&mut d, &mut editor, "C-c C-u");
    assert_eq!(cursors(&editor), [at("# A")]);
    assert_eq!(echo(&editor), "Already at top level of the outline");
    let (mut d, mut editor) = on(&[2]);
    send(&mut d, &mut editor, "C-c C-u");
    assert_eq!(cursors(&editor), [0]);
    assert_eq!(echo(&editor), "Before first heading");
}

#[test]
fn each_cursor_moves() {
    let (mut d, mut editor) = on(&[at("a\n"), at("y")]);
    send(&mut d, &mut editor, "C-c C-n");
    assert_eq!(cursors(&editor), [at("## A1"), at("## A2")]);
}

#[test]
fn other_modes_keep_their_own_c_c_c_n() {
    let mut buffer = Buffer::from_text("notes.txt", TEXT);
    assert!(buffer.set_mode(Mode::Fundamental) || buffer.mode() == Mode::Fundamental);
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(10, 60));
    send(&mut Dispatcher::new(), &mut editor, "C-c C-n");
    assert_eq!(cursors(&editor), [0]);
}
