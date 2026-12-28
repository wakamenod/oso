//! Tests of a float of text to read (ADR 0193): which float is one, what its owner's writes leave
//! where it was, a search in it, what a prompt over it shows beneath, and what closes it.
//!
//! Must not depend on: threads or the file system.

use proptest::prelude::*;

use super::super::tests::{RESULTS, editor_with};
use super::changed;
use crate::buffer::{BufferId, Mode};
use crate::editor::{Editor, MatchCells, Quit};
use crate::rope::Rope;
use crate::selection::{MarkActive, Selection, SelectionSet};
use crate::syntax::Highlights;
use crate::window::Screen;

const TEXT: &str = "zero\none\ntwo\nthree\n";

fn reading(text: &str) -> (Editor, BufferId) {
    let (mut editor, id) = editor_with(text);
    editor.open_buffer_float(id, RESULTS).unwrap();
    editor.follow_cursor();
    (editor, id)
}

/// Shows the region from `mark` to `cursor` in the selected window.
fn select(editor: &mut Editor, mark: usize, cursor: usize) {
    let index = editor.buffer_float_index().unwrap();
    let selection = Selection {
        mark: Some(mark),
        ..Selection::at(cursor)
    };
    let mut set = SelectionSet::from_parts(vec![selection], 0).unwrap();
    set.set_mark_active(MarkActive::Active);
    editor.windows[index].selections = set;
    editor.follow_cursor();
}

fn region(editor: &Editor) -> (Option<usize>, usize, bool) {
    let set = &editor.window().selections;
    let selection = set.primary();
    (
        selection.mark,
        selection.cursor,
        set.mark_active().is_active(),
    )
}

fn rewrite(editor: &mut Editor, id: BufferId, text: &str) {
    editor.rewrite_internal_text(id, text, Highlights::new(text.len()));
    assert_eq!(editor.buffer(id).unwrap().text().to_string(), text);
}

#[test]
fn prose_reads_and_a_list_does_not() {
    for (mode, reads) in [
        (Mode::Fundamental, true),
        (Mode::Jejeje, true),
        (Mode::SideQuestion, true),
        (Mode::Usage, true),
        (Mode::PageList, false),
        (Mode::SpacePulls, false),
        (Mode::Enghi, false),
        (Mode::Questions, false),
    ] {
        let (mut editor, _) = editor_with("");
        let id = editor.add_internal_buffer("*float*", mode);
        assert!(!editor.buffer_float_reads());
        editor.open_buffer_float(id, RESULTS).unwrap();
        assert_eq!(editor.buffer_float_reads(), reads, "{mode:?}");
        editor.close_buffer_float();
        assert!(!editor.buffer_float_reads());
    }
}

#[test]
fn output_leaves_a_moved_cursor_and_a_region_and_is_followed_at_the_end() {
    let (mut editor, id) = reading("");
    editor.append_internal_text(id, TEXT, &[]);
    assert_eq!(region(&editor), (None, TEXT.len(), false), "it follows");
    // A region that ends at the end stays, too.
    select(&mut editor, 5, TEXT.len());
    editor.append_internal_text(id, "four\n", &[]);
    editor.follow_cursor();
    assert_eq!(region(&editor), (Some(5), TEXT.len(), true));
    select(&mut editor, 5, 9);
    editor.append_internal_text(id, "five\n", &[]);
    assert_eq!(region(&editor), (Some(5), 9, true));
    // With no region, a cursor at the end follows again.
    let end = editor.buffer(id).unwrap().text().len();
    let index = editor.buffer_float_index().unwrap();
    editor.windows[index].selections = SelectionSet::new(end);
    editor.follow_cursor();
    editor.append_internal_text(id, "six\n", &[]);
    assert_eq!(region(&editor), (None, end + 4, false));
}

#[test]
fn a_rewrite_keeps_the_cursor_and_the_region_also_under_a_prompt() {
    let (mut editor, id) = reading("answer one\nWaiting 1 s\n");
    select(&mut editor, 7, 10);
    rewrite(&mut editor, id, "answer one\nWaiting 2 s\n");
    assert_eq!(region(&editor), (Some(7), 10, true));
    // Text put in before them carries them along.
    rewrite(&mut editor, id, "An answer one\nWaiting 2 s\n");
    let text = editor.buffer(id).unwrap().text().to_string();
    let (mark, cursor, shown) = region(&editor);
    assert_eq!((&text[mark.unwrap()..cursor], shown), ("one", true));
    let kind = crate::minibuffer::Kind::Text { history: None };
    editor.open_prompt("M-x ", kind).unwrap();
    rewrite(&mut editor, id, "An answer one\nThe answer\n");
    assert_eq!(editor.quit(), Quit::Prompt);
    editor.follow_cursor();
    assert_eq!(region(&editor), (mark, cursor, shown));
}

#[test]
fn a_rewrite_is_followed_from_the_end() {
    let (mut editor, id) = reading("");
    rewrite(&mut editor, id, "Waiting 1 s\n");
    assert_eq!(region(&editor).1, 12);
    rewrite(&mut editor, id, "The answer, whole\n");
    assert_eq!(region(&editor).1, 18);
    rewrite(&mut editor, id, "");
    assert_eq!(region(&editor).1, 0);
}

#[test]
fn a_search_goes_on_in_it_draws_there_and_quits_back() {
    let (mut editor, _) = reading(TEXT);
    let float = editor.window().id();
    editor.isearch_begin(false, false);
    editor.isearch_add("two");
    editor.follow_cursor();
    assert!(editor.buffer_float_reads(), "it still shows");
    assert_eq!(region(&editor).1, 12);
    let (mut screen, mut cells) = (Screen::default(), MatchCells::default());
    editor.buffer_float_screen(&mut screen);
    editor.isearch_cells(float, &screen, &mut cells);
    assert!(!cells.current.is_empty());
    assert_eq!(editor.quit(), Quit::Search);
    editor.follow_cursor();
    assert_eq!(region(&editor).1, 0);
    // One under way ends with the float.
    editor.isearch_begin(false, false);
    editor.isearch_add("one");
    editor.close_buffer_float();
    assert!(editor.isearch().is_none());
    assert_eq!(editor.buffer_float(), None);
}

#[test]
fn a_line_read_from_it_draws_none_of_its_text_beneath() {
    let (mut editor, _) = reading(TEXT);
    editor.open_line_prompt("Go to line: ", "lines").unwrap();
    editor.follow_cursor();
    assert!(editor.window_behind().is_none());
    assert_eq!(editor.quit(), Quit::Prompt);
    editor.follow_cursor();
    assert!(editor.buffer_float_reads());
    // From the window beneath, the prompt shows its lines as before.
    editor.close_buffer_float();
    editor.open_line_prompt("Go to line: ", "lines").unwrap();
    editor.follow_cursor();
    assert!(editor.window_behind().is_some());
}

#[test]
fn another_buffer_shown_beneath_closes_it() {
    let (mut editor, _) = reading(TEXT);
    let tiled = editor.tiled().0.id();
    let other = editor.add_internal_buffer("*other*", Mode::Fundamental);
    editor.show_in(tiled, other);
    editor.follow_cursor();
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(editor.window().buffer(), other);
}

proptest! {
    /// Putting the changed part of the new text in the old one's place gives the new text.
    #[test]
    fn the_changed_part_makes_the_new_text(old in "[abé日]{0,12}", new in "[abé日]{0,12}") {
        let (from, to) = changed(&Rope::from(old.as_str()), &new);
        let mut made = old.clone();
        made.replace_range(from, &new[to]);
        prop_assert_eq!(made, new);
    }
}
