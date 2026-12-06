//! What an Org buffer shows around a cursor, through the [`Dispatcher`] (ADR 0228, step 10e):
//! typing, `RET`, `DEL` and `C-d` at a fold first show the entry there and go on or are
//! refused as Org's `org-fold-catch-invisible-edits` decides; a jump into a fold shows Org's
//! `ancestors` context, and a search that ends in one its `lineage` context. Which text each
//! detail shows is oso-core's, against Emacs (Org 9.8.10).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::{Editor, Status};
use oso_core::selection::{Selection, SelectionSet};
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::{cursors, send, text};

/// The document Emacs's runs below were printed for, in the corpus of oso-core's
/// `org/visibility/context`.
const TEXT: &str = "* A\nbody a\n** A1\nx1\n:LOG:\nl\n:END:\n** A2\nx2\n*** A21\ny\n* B\nb\n";

/// An Org buffer of `text`, folded as Org opens it, the cursor at `at`.
fn opened(text: &str, at: usize) -> (Dispatcher, Editor) {
    let mut buffer = Buffer::from_text("notes.org", text);
    assert!(buffer.set_mode(Mode::Org));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(20, 60));
    let id = editor.current().0.buffer();
    editor.org_opened(id);
    editor.current_mut().0.selections = SelectionSet::new(at);
    (Dispatcher::new(), editor)
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

/// What hides, as the corpus prints it: runs of hidden text, `START-END`, or `-`.
fn runs(editor: &Editor) -> String {
    let display = editor.current().1.display();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for fold in display.folds_in(0..editor.current().1.text().len()) {
        match runs.last_mut() {
            Some(last) if fold.range.start <= last.1 => last.1 = last.1.max(fold.range.end),
            _ => runs.push((fold.range.start, fold.range.end)),
        }
    }
    if runs.is_empty() {
        return "-".to_owned();
    }
    runs.iter()
        .map(|(start, end)| format!("{start}-{end}"))
        .collect::<Vec<_>>()
        .join(" ")
}

const UNFOLDING: &str = "Unfolding invisible region around point before editing";
const ABORTED: &str = "Edit in invisible region aborted, repeat to confirm with text visible";

#[test]
fn typing_and_ret_at_a_folded_headings_end_show_its_entry_and_go_on() {
    let (mut d, mut editor) = opened(TEXT, 3);
    assert_eq!(runs(&editor), "3-10 16-33 39-42 50-52 56-58");
    send(&mut d, &mut editor, "x");
    assert_eq!(echo(&editor), UNFOLDING);
    assert!(text(&editor).starts_with("* Ax\nbody a\n"));
    assert_eq!(runs(&editor), "17-34 40-43 51-53 57-59");
    let (mut d, mut editor) = opened(TEXT, 3);
    send(&mut d, &mut editor, "RET");
    assert_eq!(echo(&editor), UNFOLDING);
    assert!(text(&editor).starts_with("* A\n\nbody a\n"));
}

#[test]
fn del_at_a_folded_headings_end_deletes_and_c_d_is_refused_until_repeated() {
    let (mut d, mut editor) = opened(TEXT, 3);
    send(&mut d, &mut editor, "DEL");
    assert_eq!(echo(&editor), UNFOLDING);
    assert!(text(&editor).starts_with("* \nbody a\n"));
    let (mut d, mut editor) = opened(TEXT, 3);
    send(&mut d, &mut editor, "C-d");
    assert_eq!(echo(&editor), ABORTED);
    assert_eq!(text(&editor), TEXT, "no edit");
    assert_eq!(runs(&editor), "16-33 39-42 50-52 56-58", "the entry shows");
    send(&mut d, &mut editor, "C-d");
    assert!(text(&editor).starts_with("* Abody a\n"), "the repeat edits");
}

#[test]
fn del_just_past_a_fold_is_refused_and_shows_the_fold() {
    // Past A21's folded `y`, at the end of its row.
    let at = TEXT.find("y\n").unwrap() + 1;
    let (mut d, mut editor) = opened(TEXT, at);
    send(&mut d, &mut editor, "DEL");
    assert_eq!(echo(&editor), ABORTED);
    assert_eq!(text(&editor), TEXT);
    assert_eq!(cursors(&editor), [at]);
    assert_eq!(runs(&editor), "3-10 16-33 39-42 56-58");
}

#[test]
fn every_cursor_is_checked_and_one_refusal_refuses_the_command() {
    let past = TEXT.find("y\n").unwrap() + 1;
    let (mut d, mut editor) = opened(TEXT, 3);
    editor.current_mut().0.selections =
        SelectionSet::from_parts(vec![Selection::at(3), Selection::at(past)], 0).unwrap();
    send(&mut d, &mut editor, "x");
    assert_eq!(echo(&editor), ABORTED);
    assert_eq!(text(&editor), TEXT, "no cursor edits");
    assert_eq!(runs(&editor), "16-33 39-42 56-58", "both contexts show");
}

#[test]
fn a_jump_into_a_fold_shows_the_entry_and_the_headings_above() {
    let (mut d, mut editor) = opened(TEXT, 0);
    send(&mut d, &mut editor, "S-TAB");
    assert_eq!(runs(&editor), "3-52 56-58");
    send(&mut d, &mut editor, "M-g g 9 RET");
    assert_eq!(cursors(&editor), [TEXT.find("x2").unwrap()]);
    assert_eq!(runs(&editor), "3-33 43-52 56-58");
}

#[test]
fn a_search_ending_in_a_fold_shows_its_lineage() {
    let (mut d, mut editor) = opened(TEXT, 0);
    send(&mut d, &mut editor, "C-s x 2 RET");
    assert_eq!(cursors(&editor), [42]);
    assert_eq!(runs(&editor), "3-10 16-33 50-52 56-58");
    let (mut d, mut editor) = opened(TEXT, 0);
    send(&mut d, &mut editor, "S-TAB C-s x 1 RET");
    assert_eq!(cursors(&editor), [19]);
    assert_eq!(runs(&editor), "3-10 25-33 39-52 56-58");
}

#[test]
fn other_modes_neither_check_edits_nor_show_a_context() {
    let buffer = Buffer::from_text("notes.txt", TEXT);
    assert_eq!(buffer.mode(), Mode::Fundamental);
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(20, 60));
    let id = editor.current().0.buffer();
    assert!(editor.fold(id, 3..10, " ▼"));
    editor.current_mut().0.selections = SelectionSet::new(3);
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "C-d");
    assert_ne!(
        text(&editor),
        TEXT,
        "the edit is made, as forward-char counts it"
    );
    assert!(echo(&editor).is_empty());
}
