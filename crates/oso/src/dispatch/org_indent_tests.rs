//! Org's indentation through the [`Dispatcher`] (ADR 0228, Org's `TAB` indentation): `TAB`
//! where Org neither cycles nor moves anything indents the line as `org-indent-line`, `RET`
//! indents the line it opens so, and `C-M-\` and `TAB` with a region shown indent it as
//! `org-indent-region`; a src block's code goes by its language (ADR 0242). The columns are
//! oso-core's, matched against Emacs (Org 9.8.10).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::selection::SelectionSet;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::{cursors, send, text};

fn on(text: &str, at: usize) -> (Dispatcher, Editor) {
    let mut buffer = Buffer::from_text("notes.org", text);
    assert!(buffer.set_mode(Mode::Org));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(10, 60));
    editor.current_mut().0.selections = SelectionSet::new(at);
    (Dispatcher::new(), editor)
}

#[test]
fn tab_on_a_line_of_an_items_text_takes_the_items_text_column() {
    let (mut d, mut editor) = on("* H\n- a\n    b\n", 8);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(text(&editor), "* H\n- a\n  b\n");
    assert_eq!(cursors(&editor), [10], "past the indentation");
    // A second `TAB` changes nothing.
    send(&mut d, &mut editor, "TAB");
    assert_eq!(text(&editor), "* H\n- a\n  b\n");
}

#[test]
fn tab_in_a_sections_text_goes_to_the_margin_and_keeps_the_cursor_in_the_text() {
    let (mut d, mut editor) = on("* H\n    text\n", 10);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(text(&editor), "* H\ntext\n");
    assert_eq!(cursors(&editor), [6], "still after `te`");
}

#[test]
fn a_src_blocks_code_is_indented_by_its_language() {
    // Content indentation 2, as in Org (ADR 0242).
    let (mut d, mut editor) = on("* H\n#+begin_src sh\n    x\n#+end_src\n", 19);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(text(&editor), "* H\n#+begin_src sh\n  x\n#+end_src\n");
    assert_eq!(cursors(&editor), [21], "past the indentation");
    let (mut d, mut editor) = on("* H\n#+begin_src sh\nif a; then\n#+end_src\n", 29);
    send(&mut d, &mut editor, "RET");
    assert_eq!(
        text(&editor),
        "* H\n#+begin_src sh\n  if a; then\n    \n#+end_src\n"
    );
    assert_eq!(cursors(&editor), [36]);
}

#[test]
fn ret_indents_the_line_it_opens_as_org_does() {
    let (mut d, mut editor) = on("* H\n- a", 7);
    send(&mut d, &mut editor, "RET");
    assert_eq!(text(&editor), "* H\n- a\n  ");
    assert_eq!(cursors(&editor), [10]);
    let (mut d, mut editor) = on("* H\ntext", 8);
    send(&mut d, &mut editor, "RET");
    assert_eq!(text(&editor), "* H\ntext\n");
}

#[test]
fn c_m_backslash_indents_the_region_as_org_indent_region_does() {
    let (mut d, mut editor) = on("* H\n  text\n   more\n- a\n      b\n", 0);
    send(&mut d, &mut editor, "C-SPC M-> C-M-\\");
    assert_eq!(text(&editor), "* H\ntext\nmore\n- a\n  b\n");
    // One step.
    send(&mut d, &mut editor, "C-z");
    assert_eq!(text(&editor), "* H\n  text\n   more\n- a\n      b\n");
}

#[test]
fn tab_with_a_region_shown_off_a_heading_indents_the_region() {
    let (mut d, mut editor) = on("* H\n   body\n  more\n", 4);
    send(&mut d, &mut editor, "C-SPC M-> TAB");
    assert_eq!(text(&editor), "* H\nbody\nmore\n");
}
