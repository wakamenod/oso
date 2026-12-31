//! Tests of `TAB` with the popup open while a snippet is filled in (ADR 0379): it leaves what is
//! typed and goes on, until the person moves in the list.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use super::tests::{at, open, plain, selected, text, typed_in_a_stop};
use super::*;

#[test]
fn in_a_stop_an_item_typed_whole_goes_on_to_the_next_with_no_edit() {
    let mut editor = typed_in_a_stop("int", vec![plain("int"), plain("int8_t")]);
    let mark = editor.current().1.undo_mark();
    editor.completion_popup_insert_or_next().unwrap();
    assert!(editor.completion_popup().is_none());
    assert_eq!(text(&editor), "add(int, int b)");
    assert_eq!(selected(&editor), "int b");
    assert_eq!(editor.current().1.undo_mark(), mark, "nothing to undo");
    // Inserting it, as `RET` does, stays in the stop.
    let mut editor = typed_in_a_stop("int", vec![plain("int"), plain("int8_t")]);
    editor.completion_popup_insert().unwrap();
    assert_eq!(selected(&editor), "");
    assert!(editor.snippet_filling());
}

/// The author, 2026-12-31.
#[test]
fn in_a_stop_what_is_typed_stays_and_goes_on_until_the_person_moves_in_the_list() {
    let rows = || vec![plain("int"), plain("int8_t")];
    let on = |word: &str, moves: &[isize]| {
        let mut editor = typed_in_a_stop(word, rows());
        for &by in moves {
            editor.completion_popup_move(by);
        }
        let on = editor.completion_popup_tab_goes_on();
        editor.completion_popup_insert_or_next().unwrap();
        assert!(editor.completion_popup().is_none());
        (on, text(&editor), selected(&editor))
    };
    let said = |on: bool, text: &str, selected: &str| (on, text.into(), selected.into());
    assert_eq!(on("in", &[]), said(true, "add(in, int b)", "int b"));
    assert_eq!(on("in", &[1]), said(false, "add(int8_t, int b)", ""));
    // Back at the first row it is chosen too.
    assert_eq!(on("in", &[1, -1]), said(false, "add(int, int b)", ""));
    // Typing on after moving is not moved.
    let mut editor = typed_in_a_stop("in", rows());
    editor.completion_popup_move(1);
    editor.completion_popup_move(-1);
    let id = editor.window().buffer();
    let t = Replacement {
        range: 6..6,
        text: "t",
    };
    editor.apply_edits(id, &[t]).unwrap();
    editor.follow_completion_popup();
    assert!(editor.completion_popup_tab_goes_on());
    // `RET` puts in the first row.
    let mut editor = typed_in_a_stop("in", rows());
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "add(int, int b)");
}

#[test]
fn in_a_stop_a_line_that_a_word_typed_whole_brings_goes_in_and_the_cursor_goes_on() {
    let mut line = plain("int");
    line.extra = vec![(0..0, "use a;\n".into())];
    let mut editor = typed_in_a_stop("int", vec![line, plain("int8_t")]);
    editor.completion_popup_insert_or_next().unwrap();
    assert_eq!(text(&editor), "use a;\nadd(int, int b)");
    assert_eq!(selected(&editor), "int b");
}

#[test]
fn with_nothing_being_filled_in_the_first_item_goes_in() {
    for word in ["int|", "in|"] {
        let mut editor = at(word);
        open(&mut editor, false, vec![plain("int"), plain("int8_t")]).unwrap();
        assert!(!editor.completion_popup_tab_goes_on());
        editor.completion_popup_insert_or_next().unwrap();
        assert_eq!(text(&editor), "int");
        assert!(editor.completion_popup().is_none());
    }
}

#[test]
fn a_line_that_comes_after_going_on_is_still_added() {
    let mut editor = typed_in_a_stop("int", vec![plain("int"), plain("int8_t")]);
    assert_eq!(editor.take_completion_resolve(), Some((1, 0)));
    let revision = editor.ask_at().revision;
    editor.completion_popup_insert_or_next().unwrap();
    let extra = vec![(0..0, "use a;\n".to_owned())];
    assert!(editor.completion_resolved((1, 0), revision, extra));
    assert_eq!(text(&editor), "use a;\nadd(int, int b)");
    assert_eq!(selected(&editor), "int b", "where the cursor went");
}

#[test]
fn the_list_keeps_its_size_as_the_person_moves_in_it() {
    let mut editor = typed_in_a_stop("in", vec![plain("int"), plain("int8_t")]);
    let size = |editor: &mut Editor| {
        let mut screen = crate::window::Screen::default();
        editor.screen(&mut screen);
        let regions = editor.completion_popup_regions(&screen).unwrap();
        assert!(regions.keys_row().is_some());
        (regions.outer, regions.inner)
    };
    let before = size(&mut editor);
    assert_eq!((before.1.rows, before.1.columns), (2, 10));
    editor.completion_popup_move(1);
    assert_eq!(size(&mut editor), before);
}
