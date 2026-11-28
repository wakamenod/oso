//! Scenario tests of `imenu` run by keys (ADR 0190, step 7): the list, going to a row, a buffer
//! with none, and inside a prompt.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::{Editor, Status};
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::send;

const TEXT: &str = "# One\n\ntext\n\n## Two\n\nmore\n";

fn markdown(text: &str) -> (Dispatcher, Editor) {
    let mut buffer = Buffer::from_text("a.md", text);
    buffer.set_mode(Mode::Markdown);
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(24, 80));
    (Dispatcher::new(), editor)
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

#[test]
fn m_g_i_lists_the_defuns_and_goes_to_the_one_picked() {
    let (mut d, mut editor) = markdown(TEXT);
    send(&mut d, &mut editor, "M-g i");
    let prompt = editor.prompt().unwrap();
    assert_eq!(prompt.label(), "Imenu: ");
    let rows: Vec<String> = prompt
        .candidates()
        .unwrap()
        .shown(18)
        .map(|(_, candidate)| candidate.text().to_owned())
        .collect();
    assert_eq!(rows, ["1: # One", "5: ## Two"]);
    send(&mut d, &mut editor, "C-n RET");
    assert!(editor.prompt().is_none());
    let primary = editor.window().selections.primary();
    assert_eq!(primary.cursor, TEXT.find("## Two").unwrap());
    assert_eq!(primary.mark, Some(0), "the mark where it came from");
}

#[test]
fn m_g_i_in_a_buffer_with_no_defun_says_so() {
    let (mut d, mut editor) = markdown("just text\n");
    send(&mut d, &mut editor, "M-g i");
    assert!(editor.prompt().is_none());
    assert_eq!(echo(&editor), "No definitions");
}

#[test]
fn m_g_i_refuses_inside_a_prompt_and_c_g_forgets_its_list() {
    let (mut d, mut editor) = markdown(TEXT);
    send(&mut d, &mut editor, "M-g g M-g i");
    assert_eq!(
        editor.prompt().unwrap().message(),
        Some("Not in the minibuffer")
    );
    send(&mut d, &mut editor, "C-g C-g M-g i");
    assert!(editor.preview().is_some());
    send(&mut d, &mut editor, "C-g");
    assert_eq!(editor.preview(), None);
}
