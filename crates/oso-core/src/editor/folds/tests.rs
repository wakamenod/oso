//! Tests that a fold reaches every window on its buffer at once (ADR 0229): their rows, the
//! gutter's numbers and the modeline's line, wrapped or not.
//!
//! Must not depend on: `command` or `keymap`.

use crate::editor::edit_tests::editor_with;
use crate::editor::status::Status;
use crate::editor::wrap_tests::{fresh, rows, settle};
use crate::editor::{Editor, VisualAids};
use crate::selection::SelectionSet;
use crate::window::ViewSize;

const TEXT: &str = "* A\nbody1\nbody2\n* B\nb\n";

/// The rows of the selected window: where each starts.
fn starts(editor: &Editor) -> Vec<usize> {
    editor
        .screen_now()
        .rows()
        .iter()
        .map(|row| row.start)
        .collect()
}

#[test]
fn a_fold_joins_its_lines_into_one_row_and_unfolding_splits_them() {
    let (mut editor, id) = editor_with(TEXT);
    editor.set_view_size(ViewSize::new(10, 40));
    let revision = editor.buffer(id).unwrap().revision();
    assert_eq!(starts(&editor), [0, 4, 10, 16, 20, 22]);
    assert!(editor.fold(id, 3..15, " ▼"));
    assert_eq!(starts(&editor), [0, 16, 20, 22]);
    // Nothing of the text changed: syntax, servers and completion see the same revision.
    assert_eq!(editor.buffer(id).unwrap().revision(), revision);
    assert!(!editor.fold(id, 2..2, " ▼"));
    assert!(editor.unfold(id, 3..3));
    assert_eq!(starts(&editor), [0, 4, 10, 16, 20, 22]);
    assert!(!editor.unfold(id, 3..3));
}

#[test]
fn a_wrapped_window_takes_its_rows_again() {
    let text = format!("* A\n{}\n* B\n", "word ".repeat(30));
    let (mut editor, id) = editor_with(&text);
    editor.set_view_size(ViewSize::new(10, 30));
    assert!(editor.set_wraps(id, true));
    settle(&mut editor);
    assert!(editor.fold(id, 3..text.len() - 5, " ▼"));
    settle(&mut editor);
    assert_eq!(rows(&editor), fresh(&editor));
    assert_eq!(rows(&editor).len(), 3);
    assert!(editor.unfold(id, 3..3));
    settle(&mut editor);
    assert_eq!(rows(&editor), fresh(&editor));
}

#[test]
fn the_gutter_numbers_buffer_lines_and_skips_the_hidden_ones() {
    let (mut editor, id) = editor_with(TEXT);
    editor.set_view_size(ViewSize::new(10, 40));
    editor.set_visual_aids(VisualAids {
        line_numbers: true,
        ..VisualAids::default()
    });
    assert!(editor.fold(id, 3..15, " ▼"));
    let mut gutter = crate::editor::gutter::Gutter::default();
    editor.gutter_into(editor.tiled().0.id(), &editor.screen_now(), &mut gutter);
    let numbers: Vec<String> = gutter
        .rows()
        .map(|(text, _)| text.trim().to_owned())
        .collect();
    assert_eq!(numbers, ["1", "4", "5", "6"]);
}

#[test]
fn the_modeline_gives_the_buffer_line_and_column() {
    let (mut editor, id) = editor_with("* A\nbody1\nbody2YZ\n* B\n");
    editor.set_view_size(ViewSize::new(10, 40));
    assert!(editor.fold(id, 3..15, " ▼"));
    // After the placeholder, on the line the fold ends on: Emacs says 3:6 there.
    editor.current_mut().0.selections = SelectionSet::new(16);
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    assert!(status.modeline().contains("3:6"), "{}", status.modeline());
}

/// Many folds in one command, past its budget, leave rows a wrap job finishes, which then
/// are those a wrap from scratch gives (ADR 0229, 7).
#[test]
fn folds_past_the_budget_settle_to_the_rows_of_a_fresh_wrap() {
    let text: String = (0..400)
        .map(|i| {
            format!(
                "* heading {i} with some words\nbody {i} {}\n",
                "word ".repeat(12)
            )
        })
        .collect();
    let (mut editor, id) = editor_with(&text);
    editor.set_view_size(ViewSize::new(10, 24));
    assert!(editor.set_wraps(id, true));
    settle(&mut editor);
    let mut at = 0;
    for line in text.split_inclusive('\n').collect::<Vec<_>>().chunks(2) {
        let heading = line[0].len() - 1;
        let body = line[1].len() - 1;
        assert!(editor.fold(id, at + heading..at + heading + 1 + body, " ▼"));
        at += line[0].len() + line[1].len();
    }
    settle(&mut editor);
    assert_eq!(rows(&editor), fresh(&editor));
    assert_eq!(rows(&editor).len(), fresh(&editor).len());
}

#[test]
fn a_conceal_reaches_every_window_and_a_wrapped_one_takes_its_rows_again() {
    // `[[x][word]]`: 11 cells as typed, 4 shown.
    let text = format!("{}\n* B\n", "[[x][word]] ".repeat(12));
    let (mut editor, id) = editor_with(&text);
    editor.set_view_size(ViewSize::new(10, 30));
    assert!(editor.set_wraps(id, true));
    settle(&mut editor);
    let typed = rows(&editor).len();
    let revision = editor.buffer(id).unwrap().revision();
    let hidden: Vec<std::ops::Range<usize>> = (0..12)
        .flat_map(|link| {
            let at = link * 12;
            [at..at + 5, at + 9..at + 11]
        })
        .collect();
    assert!(editor.conceal(id, 0..1, &hidden));
    settle(&mut editor);
    assert_eq!(rows(&editor), fresh(&editor));
    assert!(rows(&editor).len() < typed);
    // Nothing of the text changed, and copy sees it as typed.
    assert_eq!(editor.buffer(id).unwrap().revision(), revision);
    assert_eq!(editor.buffer(id).unwrap().text().to_string(), text);
    // The same again changes nothing; none shows the line as typed again.
    assert!(!editor.conceal(id, 0..1, &hidden));
    assert!(editor.conceal(id, 0..1, &[]));
    settle(&mut editor);
    assert_eq!(rows(&editor), fresh(&editor));
    assert_eq!(rows(&editor).len(), typed);
}
