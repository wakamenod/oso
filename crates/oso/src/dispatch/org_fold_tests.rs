//! Org's visibility keys through the [`Dispatcher`] (ADR 0228, step 10): `TAB` cycles a
//! heading's subtree while it follows itself, cycles a plain list item the same way, toggles a
//! drawer and indents in body text;
//! `S-TAB` cycles the buffer, `C-u 2 S-TAB` shows two levels; `C-c C-TAB` opens an archived
//! subtree. Which text each state hides is oso-core's, against Emacs (Org 9.8.10).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::{Editor, Status};
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::{cursors, send, text};

const TEXT: &str = "* A\n:LOG:\nl\n:END:\nbody\n** A1\nx\n* B\nb\n";

fn at(needle: &str) -> usize {
    TEXT.find(needle).unwrap()
}

fn on(text: &str, at: usize) -> (Dispatcher, Editor) {
    let mut buffer = Buffer::from_text("notes.org", text);
    assert!(buffer.set_mode(Mode::Org));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(10, 60));
    editor.current_mut().0.selections = oso_core::selection::SelectionSet::new(at);
    (Dispatcher::new(), editor)
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

/// The outermost folds, as `(start, end, placeholder)`.
fn folds(editor: &Editor) -> Vec<(usize, usize, String)> {
    let display = editor.current().1.display();
    display
        .folds_in(0..editor.current().1.text().len())
        .map(|fold| {
            (
                fold.range.start,
                fold.range.end,
                fold.placeholder.to_owned(),
            )
        })
        .collect()
}

fn fold(start: usize, end: usize) -> (usize, usize, String) {
    (start, end, " ▼".to_owned())
}

#[test]
fn tab_on_a_heading_cycles_while_it_follows_itself() {
    let (mut d, mut editor) = on(TEXT, at(":LOG:"));
    // The drawer folded first stays folded through the cycle.
    send(&mut d, &mut editor, "TAB C-a C-p C-f");
    send(&mut d, &mut editor, "TAB");
    assert_eq!(echo(&editor), "FOLDED");
    assert_eq!(folds(&editor), [fold(3, at("\n* B"))]);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(echo(&editor), "CHILDREN");
    assert_eq!(
        folds(&editor),
        [
            fold(at(":LOG:") + 5, at(":END:") + 5),
            fold(at("** A1") + 5, at("\n* B"))
        ]
    );
    send(&mut d, &mut editor, "TAB");
    assert_eq!(echo(&editor), "SUBTREE");
    assert_eq!(folds(&editor), [fold(at(":LOG:") + 5, at(":END:") + 5)]);
    // Another command between: SUBTREE shows text, so `TAB` folds.
    send(&mut d, &mut editor, "C-f C-b TAB");
    assert_eq!(echo(&editor), "FOLDED");
    assert_eq!(text(&editor), TEXT, "no text changes");
}

#[test]
fn tab_on_a_drawer_toggles_it_and_in_body_text_indents() {
    let (mut d, mut editor) = on(TEXT, at(":LOG:"));
    send(&mut d, &mut editor, "TAB");
    assert_eq!(folds(&editor), [fold(at(":LOG:") + 5, at(":END:") + 5)]);
    send(&mut d, &mut editor, "TAB");
    assert!(folds(&editor).is_empty());
    let (mut d, mut editor) = on(TEXT, at("body"));
    send(&mut d, &mut editor, "TAB");
    // Off a heading `TAB` indents as `org-indent-line`: `body` is already at its column.
    assert_eq!(text(&editor), TEXT);
    assert!(folds(&editor).is_empty());
}

#[test]
fn s_tab_cycles_the_buffer_and_a_count_shows_that_many_levels() {
    let (mut d, mut editor) = on(TEXT, 0);
    // A drawer folded stays folded through the cycle; SHOW ALL keeps it.
    send(&mut d, &mut editor, "C-n TAB M-<");
    send(&mut d, &mut editor, "S-TAB");
    assert_eq!(echo(&editor), "OVERVIEW");
    assert_eq!(
        folds(&editor),
        [fold(3, at("\n* B")), fold(at("* B") + 3, TEXT.len() - 1)]
    );
    send(&mut d, &mut editor, "S-TAB");
    assert_eq!(echo(&editor), "CONTENTS...done");
    send(&mut d, &mut editor, "S-TAB");
    assert_eq!(echo(&editor), "SHOW ALL");
    assert_eq!(folds(&editor), [fold(at(":LOG:") + 5, at(":END:") + 5)]);
    send(&mut d, &mut editor, "C-u 2 S-TAB");
    assert_eq!(echo(&editor), "Content view to level: 2");
    assert_eq!(cursors(&editor), [0]);
}

#[test]
fn an_archived_subtree_stays_folded_until_c_c_c_tab() {
    let text = "* A :ARCHIVE:\nbody\n";
    let (mut d, mut editor) = on(text, 0);
    send(&mut d, &mut editor, "TAB TAB");
    assert_eq!(
        echo(&editor),
        "Subtree is archived and stays closed.  Use C-c C-<tab> to cycle it anyway."
    );
    assert_eq!(folds(&editor), [fold(13, text.len() - 1)]);
    send(&mut d, &mut editor, "C-c C-TAB");
    assert_eq!(echo(&editor), "SUBTREE (NO CHILDREN)");
    assert!(folds(&editor).is_empty());
}

/// The first document of oso-core's `org/visibility/item` corpus, whose runs below Emacs
/// printed.
const LIST: &str = "* H\n- a\n  body a\n  - a1\n    x\n  - a2\n- b\n  - b1\n\n- c\nafter\n";

#[test]
fn tab_on_a_list_item_cycles_it_while_it_follows_itself() {
    let (mut d, mut editor) = on(LIST, 4);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(echo(&editor), "FOLDED");
    assert_eq!(folds(&editor), [fold(7, 36)]);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(echo(&editor), "CHILDREN");
    assert_eq!(folds(&editor), [fold(23, 29)]);
    send(&mut d, &mut editor, "TAB");
    assert_eq!(echo(&editor), "SUBTREE");
    assert!(folds(&editor).is_empty());
    assert_eq!(cursors(&editor), [4], "the cursor stays");
    // An item with nothing under it, and body text, which indents.
    let (mut d, mut editor) = on(LIST, LIST.find("- a2").unwrap());
    send(&mut d, &mut editor, "TAB");
    assert_eq!(echo(&editor), "EMPTY ENTRY");
    let (mut d, mut editor) = on(LIST, LIST.find("body").unwrap());
    send(&mut d, &mut editor, "TAB");
    // Off an item's line `TAB` indents as `org-indent-line`: `body a` is already at the
    // item's text column.
    assert_eq!(text(&editor), LIST);
    assert!(folds(&editor).is_empty());
}

#[test]
fn a_bullet_in_a_source_block_is_not_an_item() {
    let text = "* H\n#+begin_src sh\n- x\n  y\n#+end_src\n";
    let (mut d, mut editor) = on(text, text.find("- x").unwrap());
    send(&mut d, &mut editor, "TAB");
    assert!(folds(&editor).is_empty());
    assert_ne!(echo(&editor), "FOLDED");
}
