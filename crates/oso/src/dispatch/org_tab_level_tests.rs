//! `TAB` at an empty Org heading's end and on an empty plain list item, through the
//! [`Dispatcher`] (ADR 0228, Org's `TAB` indentation): the heading's level and the item's place
//! cycle while `TAB` follows itself, the list is written back as Org writes it, one `TAB` is
//! one undo step, and every cursor moves. What each `TAB` does is oso-core's, against Emacs
//! (Org 9.8.10); the texts and cursors below are what Emacs printed.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::{Editor, Status};
use oso_core::selection::{Selection, SelectionSet};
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

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

#[test]
fn tab_on_an_empty_item_moves_it_in_and_back_while_it_follows_itself() {
    let list = "* H\n- a\n  - b\n  - \n";
    let (mut d, mut editor) = on(list, 18);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(text(&editor), "* H\n- a\n  - b\n    - \n");
    assert_eq!(cursors(&editor), [20]);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(text(&editor), "* H\n- a\n  - b\n- \n");
    assert_eq!(cursors(&editor), [16]);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(text(&editor), list, "back where it was");
    assert_eq!(cursors(&editor), [18]);
    // One `TAB`, one step.
    send(&mut d, &mut editor, "C-z");
    assert_eq!(text(&editor), "* H\n- a\n  - b\n- \n");
}

#[test]
fn the_list_is_written_back_as_org_writes_it() {
    let (mut d, mut editor) = on("* H\n1. a\n2. \n3. c\n", 12);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(text(&editor), "* H\n1. a\n   1. \n2. c\n", "counted again");
    assert_eq!(cursors(&editor), [15]);
    let (mut d, mut editor) = on("* H\n- [ ] a\n  - [X] b\n  - [ ]\n", 29);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(
        text(&editor),
        "* H\n- [ ] a\n  - [ ] b\n    - [ ]\n",
        "the parent's box from its child's"
    );
}

#[test]
fn an_item_with_nowhere_to_go_says_so_and_a_full_one_cycles() {
    let (mut d, mut editor) = on("* H\n- \n", 6);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(echo(&editor), "Cannot move item");
    assert_eq!(text(&editor), "* H\n- \n");
    let (mut d, mut editor) = on("* H\n- a\n  b\n", 7);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(echo(&editor), "FOLDED");
}

#[test]
fn tab_at_an_empty_headings_end_cycles_its_level() {
    let (mut d, mut editor) = on("* H\n** \n", 7);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(text(&editor), "* H\n* \n");
    assert_eq!(cursors(&editor), [6]);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(text(&editor), "* H\n** \n");
    assert_eq!(cursors(&editor), [7]);
    // At its start it cycles the heading, as Org does.
    let (mut d, mut editor) = on("* H\n** \n", 4);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(text(&editor), "* H\n** \n");
}

#[test]
fn every_cursor_on_an_empty_item_moves_in_one_step() {
    let list = "* H\n- a\n- \n* G\n- b\n- \n";
    let (mut d, mut editor) = on(list, 10);
    editor.current_mut().0.selections =
        SelectionSet::from_parts(vec![Selection::at(10), Selection::at(21)], 0).unwrap();
    send(&mut d, &mut editor, "TAB");
    assert_eq!(text(&editor), "* H\n- a\n  - \n* G\n- b\n  - \n");
    assert_eq!(cursors(&editor), [12, 25]);
    send(&mut d, &mut editor, "C-z");
    assert_eq!(text(&editor), list);
}
