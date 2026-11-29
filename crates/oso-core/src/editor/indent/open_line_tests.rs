//! Tests of `C-o`'s `open-line` at the cursors: the breaks after each cursor, the cursors and
//! the mark left before them, CRLF, several cursors, undo, the limit and read-only buffers.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use proptest::prelude::*;

use super::super::edit_tests::{cursors, second_window};
use super::tests::{LIMIT, command, editor_in, marked};
use crate::buffer::{Buffer, EditError, Mode};
use crate::editor::Editor;
use crate::selection::{MarkActive, SelectionSet};

/// A selection set of one cursor at `cursor` with its mark at `mark`, shown if `shown`.
fn with_mark(cursor: usize, mark: usize, shown: bool) -> SelectionSet {
    let mut set = SelectionSet::new(cursor);
    set.update(|selection| {
        selection.mark = Some(mark);
        Ok::<(), ()>(())
    });
    if shown {
        set.set_mark_active(MarkActive::Active);
    }
    set
}

/// The mark of each selection of the selected window.
fn marks(editor: &Editor) -> Vec<Option<usize>> {
    editor.windows[0]
        .selections
        .iter()
        .map(|s| s.mark)
        .collect()
}

#[test]
fn breaks_go_after_each_cursor_which_stays() {
    let cases = [
        ("ab|cd", 1, "ab|\ncd"),
        ("|abc", 1, "|\nabc"),
        ("abc|", 1, "abc|\n"),
        ("ab|cd", 3, "ab|\n\n\ncd"),
        // No indentation, whatever the mode's rules.
        ("fn f() {|}", 1, "fn f() {|\n}"),
        ("a|b\nc|d", 1, "a|\nb\nc|\nd"),
    ];
    for (before, times, after) in cases {
        let (mut editor, id) = editor_in(Mode::Rust, before);
        let done = command(&mut editor, |editor| editor.open_line("\n", times, LIMIT));
        assert_eq!(done, Ok(true), "{before:?}");
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
}

#[test]
fn a_crlf_file_gets_its_own_break() {
    let (mut editor, id) = editor_in(Mode::Fundamental, "a|b\r\n");
    let done = command(&mut editor, |editor| editor.open_line("\r\n", 2, LIMIT));
    assert_eq!(done, Ok(true));
    assert_eq!(marked(&editor, id), "a|\r\n\r\nb\r\n");
}

#[test]
fn one_undo_takes_it_back_with_the_cursors() {
    let (mut editor, id) = editor_in(Mode::Fundamental, "a|b c|d");
    command(&mut editor, |editor| editor.open_line("\n", 2, LIMIT)).unwrap();
    assert_eq!(marked(&editor, id), "a|\n\nb c|\n\nd");
    editor.undo().unwrap();
    assert_eq!(marked(&editor, id), "a|b c|d");
    editor.redo().unwrap();
    assert_eq!(marked(&editor, id), "a|\n\nb c|\n\nd");
}

#[test]
fn a_count_of_zero_changes_nothing() {
    let (mut editor, id) = editor_in(Mode::Fundamental, "a|b");
    let done = command(&mut editor, |editor| editor.open_line("\n", 0, LIMIT));
    assert_eq!(done, Ok(true));
    assert_eq!(marked(&editor, id), "a|b");
    assert_eq!(editor.buffer(id).unwrap().undo_lens(), (0, 0));
}

#[test]
fn past_the_limit_nothing_changes() {
    let (mut editor, id) = editor_in(Mode::Fundamental, "a|b|c");
    // Two cursors of three bytes each would be six.
    let done = command(&mut editor, |editor| editor.open_line("\n", 3, 5));
    assert_eq!(done, Ok(false));
    assert_eq!(marked(&editor, id), "a|b|c");
    let done = command(&mut editor, |editor| {
        editor.open_line("\n", usize::MAX, LIMIT)
    });
    assert_eq!(done, Ok(false));
    assert_eq!(marked(&editor, id), "a|b|c");
}

#[test]
fn a_read_only_buffer_is_refused() {
    let mut editor = Editor::with_buffer(Buffer::from_bytes("bad", b"a\xff"));
    let id = editor.window().buffer();
    let done = command(&mut editor, |editor| editor.open_line("\n", 1, LIMIT));
    assert!(matches!(done, Err(EditError::ReadOnly(_))), "{done:?}");
    assert_eq!(editor.buffer(id).unwrap().undo_lens(), (0, 0));
}

#[test]
fn the_region_stays_in_the_text_but_is_no_longer_shown() {
    let (mut editor, id) = editor_in(Mode::Fundamental, "|abcd");
    // The mark at 1, the cursor at 3, the region shown.
    editor.windows[0].selections = with_mark(3, 1, true);
    command(&mut editor, |editor| editor.open_line("\n", 1, LIMIT)).unwrap();
    assert_eq!(marked(&editor, id), "abc|\nd");
    assert_eq!(marks(&editor), [Some(1)]);
    assert!(!editor.windows[0].selections.mark_active().is_active());
    // A mark after the cursor stays on its character.
    editor.windows[0].selections = with_mark(1, 3, false);
    command(&mut editor, |editor| editor.open_line("\n", 1, LIMIT)).unwrap();
    assert_eq!(marked(&editor, id), "a|\nbc\nd");
    assert_eq!(marks(&editor), [Some(4)]);
}

#[test]
fn a_mark_at_the_cursor_stays_before_the_breaks() {
    let (mut editor, id) = editor_in(Mode::Fundamental, "|ab");
    editor.windows[0].selections = with_mark(1, 1, false);
    command(&mut editor, |editor| editor.open_line("\n", 1, LIMIT)).unwrap();
    assert_eq!(marked(&editor, id), "a|\nb");
    assert_eq!(marks(&editor), [Some(1)]);
}

#[test]
fn another_window_on_the_buffer_keeps_its_place_in_the_text() {
    let (mut editor, id) = editor_in(Mode::Fundamental, "ab|cd");
    let other = second_window(&mut editor, id, &[2, 3]);
    command(&mut editor, |editor| editor.open_line("\n", 1, LIMIT)).unwrap();
    // The other window's cursors were before and after `c`, and still are.
    assert_eq!(cursors(&editor.windows[other]), [2, 4]);
}

proptest! {
    #[test]
    fn every_cursor_stays_before_its_breaks(
        text in "[a-c\n]{0,12}",
        picks in proptest::collection::vec(0usize..13, 1..4),
        times in 0usize..3,
    ) {
        let mut at: Vec<usize> = picks.into_iter().map(|p| p.min(text.len())).collect();
        at.sort_unstable();
        at.dedup();
        let mut marked_text = text.clone();
        for &offset in at.iter().rev() {
            marked_text.insert(offset, '|');
        }
        let (mut editor, id) = editor_in(Mode::Fundamental, &marked_text);
        command(&mut editor, |editor| editor.open_line("\n", times, LIMIT)).unwrap();
        let breaks = "\n".repeat(times);
        let mut expected = text.clone();
        for &offset in at.iter().rev() {
            expected.insert_str(offset, &format!("|{breaks}"));
        }
        prop_assert_eq!(marked(&editor, id), expected);
    }
}
