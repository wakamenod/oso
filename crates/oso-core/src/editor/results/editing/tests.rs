//! Tests of editing a list of search results (ADR 0368).
//!
//! Must not depend on: threads or the file system.

use super::*;
use crate::buffer::{EditError, ReadOnly};
use crate::editor::edit_tests::edit;
use crate::editor::results::tests::{asked, page, search_for, searching};
use crate::editor::{KillRefused, ResultLine};
use crate::frame::FrameSize;
use crate::selection::{MarkActive, SelectionSet};

fn line(path: &str, line: usize, text: &[u8], secret: bool) -> ResultLine {
    ResultLine::new(path.into(), line, text, 0..1, secret)
}

/// A list filled with `lines`, not edited yet.
fn listed(lines: Vec<ResultLine>) -> Editor {
    let mut editor = searching("needle");
    editor.list_search_results().unwrap();
    let search = asked(&mut editor);
    let page = page(&search, lines);
    editor.results_found(search.buffer, search.generation, page);
    editor
}

/// A list of three lines in two files being edited.
fn being_edited() -> Editor {
    let mut editor = listed(vec![
        line("a.rs", 3, b"needle one", false),
        line("a.rs", 12, b"needle two", false),
        line("b.rs", 1, b"needle three", false),
    ]);
    editor.edit_results().unwrap();
    editor
}

fn id(editor: &Editor) -> BufferId {
    editor.current().0.buffer()
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

/// Puts `with` in place of `what`, where the list has it first.
fn replace(editor: &mut Editor, what: &str, with: &str) -> Result<(), EditError> {
    let at = text(editor).find(what).unwrap();
    editor.apply_edits(id(editor), &[edit(at..at + what.len(), with)])
}

const REFUSED: Result<(), EditError> = Err(EditError::ReadOnly(ReadOnly::Field));

#[test]
fn only_a_found_lines_text_takes_typing() {
    let mut editor = being_edited();
    assert!(editor.results_editing(id(&editor)));
    replace(&mut editor, "one", "1").unwrap();
    assert!(text(&editor).contains("    3  needle 1\n"));
    assert_eq!(replace(&mut editor, "a.rs", "c.rs"), REFUSED, "a heading");
    assert_eq!(replace(&mut editor, "12  ", "13  "), REFUSED, "a number");
    assert_eq!(replace(&mut editor, "two\n", "two"), REFUSED, "a join");
    assert_eq!(replace(&mut editor, "two", "t\nwo"), REFUSED, "a new line");
    assert_eq!(editor.results_changed(), Ok(1));
    let mut status = crate::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    let modeline = status.modeline();
    assert!(modeline.contains("Editable Search"), "{modeline}");
}

#[test]
fn what_is_typed_at_a_lines_start_does_not_look_like_its_number() {
    let mut editor = being_edited();
    let at = text(&editor).find("needle one").unwrap();
    editor
        .apply_edits(id(&editor), &[edit(at..at, "new ")])
        .unwrap();
    let faces = editor.current().1.highlights().unwrap();
    assert_eq!(faces.at(at), None);
}

#[test]
fn a_line_that_does_not_show_as_its_file_has_it_takes_no_typing() {
    let long = "needle".repeat(1000);
    let mut sealed = line("d.rs", 1, b"needle sealed", false);
    sealed.seal();
    let mut editor = listed(vec![
        line("a.rs", 1, b"needle whole", false),
        line("a.rs", 2, b"needle\rreturn", false),
        line("a.rs", 3, b"needle \xff byte", false),
        line("b.rs", 1, long.as_bytes(), false),
        line("c.rs", 1, b"needle", true),
        sealed,
    ]);
    editor.edit_results().unwrap();
    for word in ["return", "byte", "needleneedle", "secrets", "sealed"] {
        assert_eq!(replace(&mut editor, word, "x"), REFUSED, "{word}");
    }
    replace(&mut editor, "whole", "x").unwrap();
}

#[test]
fn a_list_with_no_line_to_edit_or_still_searched_for_is_not_edited() {
    let mut editor = listed(vec![line(".env", 1, b"needle", true)]);
    assert!(editor.edit_results().is_err());
    assert!(!editor.results_editing(id(&editor)));
    let mut editor = searching("needle");
    editor.list_search_results().unwrap();
    assert_eq!(editor.edit_results(), Err("Still searching"));
}

#[test]
fn leaving_gives_every_line_its_text_back() {
    let mut editor = being_edited();
    let before = text(&editor);
    replace(&mut editor, "one", "1").unwrap();
    replace(&mut editor, "three", "").unwrap();
    assert_eq!(editor.results_changed(), Ok(2));
    let row = |editor: &Editor| {
        let (window, buffer) = editor.current();
        let cursor = window.selections.primary().cursor;
        buffer.text().offset_to_point(cursor).row
    };
    let at = text(&editor).find("needle two").unwrap();
    editor.windows[editor.selected].selections = SelectionSet::new(at);
    let on = row(&editor);
    editor.leave_results_editing().unwrap();
    assert_eq!(text(&editor), before);
    assert_eq!(row(&editor), on, "the cursor stays on its line");
    // The matches are marked again, where text went too.
    let faces = editor.current().1.highlights().unwrap();
    assert!(faces.at(before.find("needle three").unwrap()).is_some());
    // And once more, as the text to put back is kept.
    editor.edit_results().unwrap();
    replace(&mut editor, "one", "1").unwrap();
    editor.leave_results_editing().unwrap();
    assert_eq!(text(&editor), before);
    assert!(!editor.results_editing(id(&editor)));
    assert!(replace(&mut editor, "one", "1").is_err(), "read-only again");
    assert!(editor.leave_results_editing().is_err());
}

#[test]
fn giving_back_goes_on_editing_and_undo_takes_it_back() {
    let mut editor = being_edited();
    let before = text(&editor);
    assert!(editor.give_back_results(GiveBack::All).is_err());
    replace(&mut editor, "one", "1").unwrap();
    replace(&mut editor, "two", "2").unwrap();
    let edited = text(&editor);
    assert_eq!(editor.give_back_results(GiveBack::All), Ok(2));
    assert_eq!(text(&editor), before);
    assert!(editor.results_editing(id(&editor)));
    assert_eq!(editor.results_unapplied().count(), 0);
    editor.undo().unwrap();
    assert_eq!(text(&editor), edited);
    assert_eq!(editor.results_unapplied().count(), 1);
}

#[test]
fn giving_back_here_takes_the_cursors_line_or_those_the_region_touches() {
    let mut editor = being_edited();
    for (what, with) in [("one", "1"), ("two", "2"), ("three", "3")] {
        replace(&mut editor, what, with).unwrap();
    }
    let at = |editor: &Editor, what: &str| text(editor).find(what).unwrap();
    let cursor = at(&editor, "needle 2");
    editor.windows[editor.selected].selections = SelectionSet::new(cursor);
    assert_eq!(editor.give_back_results(GiveBack::Region), Ok(1));
    assert!(text(&editor).contains("needle two"));
    assert!(editor.give_back_results(GiveBack::Region).is_err());
    // From the first line to the start of the third's, which it does not touch.
    let first = at(&editor, "needle 1");
    let third = {
        let text = editor.current().1.text();
        text.line_start(text.offset_to_point(at(&editor, "needle 3")).row)
    };
    let mut set = SelectionSet::new(third);
    set.push_primary_mark(first);
    set.set_mark_active(MarkActive::Active);
    editor.windows[editor.selected].selections = set;
    assert_eq!(editor.give_back_results(GiveBack::Region), Ok(1));
    assert!(text(&editor).contains("needle one") && text(&editor).contains("needle 3"));
}

#[test]
fn no_search_takes_the_place_of_what_was_typed() {
    let mut editor = listed(vec![line("a.rs", 3, b"needle one", false)]);
    editor.search_results_again().unwrap();
    let late = asked(&mut editor);
    editor.edit_results().unwrap();
    replace(&mut editor, "one", "1").unwrap();
    let typed = text(&editor);
    let other = page(&late, vec![line("z.rs", 1, b"needle z", false)]);
    editor.results_found(late.buffer, late.generation, other);
    assert_eq!(text(&editor), typed);
    assert_eq!(editor.search_results_again(), Err(EDITED));
    search_for(&mut editor, "other");
    assert_eq!(editor.list_search_results(), Err(EDITED));
    assert!(editor.prompt().is_some(), "the prompt stays");
}

#[test]
fn a_list_typed_back_to_its_text_is_searched_again() {
    let mut editor = being_edited();
    replace(&mut editor, "one", "1").unwrap();
    replace(&mut editor, "needle 1", "needle one").unwrap();
    editor.search_results_again().unwrap();
    assert!(!editor.results_editing(id(&editor)));
}

#[test]
fn killing_and_an_exit_ask_while_changes_are_not_applied() {
    let mut editor = being_edited();
    let list = id(&editor);
    assert_eq!(editor.confirm_exit(false), Ok(()));
    replace(&mut editor, "one", "1").unwrap();
    assert_eq!(editor.confirm_exit(false).unwrap_err().modified, 1);
    // Typed on since the question: it asks again.
    replace(&mut editor, "two", "2").unwrap();
    assert!(editor.confirm_exit(true).is_err());
    assert_eq!(editor.confirm_exit(true), Ok(()));
    let refused = editor.kill_by_person(list, false);
    assert_eq!(refused, Err(KillRefused::Modified));
    editor.leave_results_editing().unwrap();
    assert_eq!(editor.confirm_exit(false), Ok(()));
    assert_eq!(editor.kill_by_person(list, false), Ok(()));
}

#[test]
fn a_changed_lines_row_has_a_band() {
    let mut editor = being_edited();
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 60,
    });
    let window = editor.tiled().0.id();
    let bands = |editor: &Editor| {
        let mut screen = Screen::default();
        editor.screen_of(window, &mut screen);
        let mut bands = Vec::new();
        editor.results_changed_cells(window, &screen, &mut bands);
        bands
    };
    assert!(bands(&editor).is_empty());
    replace(&mut editor, "two", "2").unwrap();
    let rows: Vec<usize> = bands(&editor).iter().map(|band| band.row).collect();
    assert_eq!(rows, [4]);
    editor.undo().unwrap();
    assert!(bands(&editor).is_empty());
}
