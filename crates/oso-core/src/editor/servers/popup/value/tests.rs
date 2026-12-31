//! Tests of an item that takes in the value it stands on (ADR 0379): the value goes, at the primary
//! cursor only, whatever was typed since, in one step to undo; and an added line is told apart from it.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use super::super::CompletionPopupItem;
use super::super::insert::tests::{at, item, open, selected, template, text};
use crate::buffer::Replacement;
use crate::editor::Editor;
use crate::selection::SelectionSet;

/// `item` with an edit that takes `value` away, which stands at its first place in `marked`.
fn taking(mut item: CompletionPopupItem, marked: &str, value: &str) -> CompletionPopupItem {
    let start = marked.find(value).unwrap();
    item.extra.push((start..start + value.len(), "".into()));
    item
}

fn with_line(mut item: CompletionPopupItem) -> CompletionPopupItem {
    item.extra.push((0..0, "use a;\n".into()));
    item
}

fn cursors(editor: &Editor) -> Vec<usize> {
    let cursors = editor.window().selections.iter();
    cursors.map(|selection| selection.cursor).collect()
}

fn insert(editor: &mut Editor) {
    editor.begin_undo_group();
    editor.completion_popup_insert().unwrap();
    editor.end_undo_group();
}

fn write(editor: &mut Editor, typed: &str) {
    let cursor = editor.window().selections.primary().cursor;
    let id = editor.window().buffer();
    let edit = Replacement {
        range: cursor..cursor,
        text: typed,
    };
    editor.apply_edits(id, &[edit]).unwrap();
}

#[test]
fn the_value_goes_into_the_item_and_comes_back_in_one_undo() {
    let marked = "x;\nc.size.so|;";
    let mut editor = at(marked);
    let some = item("some", "Some(c.size)");
    open(&mut editor, false, vec![taking(some, marked, "c.size.")]).unwrap();
    insert(&mut editor);
    assert_eq!(text(&editor), "x;\nSome(c.size);");
    assert_eq!(cursors(&editor), [15]);
    editor.undo().unwrap();
    assert_eq!(text(&editor), "x;\nc.size.so;");
    // With a stop, which is gone to.
    let mut editor = at(marked);
    let some = item("some", "let «name» = c.size");
    open(&mut editor, false, vec![taking(some, marked, "c.size.")]).unwrap();
    insert(&mut editor);
    assert_eq!(text(&editor), "x;\nlet name = c.size;");
    assert_eq!(selected(&editor), "name");
}

#[test]
fn what_is_typed_after_the_popup_opened_is_no_part_of_the_value() {
    let marked = "x;\nwords.|";
    let mut editor = at(marked);
    let len = item("len!", "len(words)");
    open(
        &mut editor,
        true,
        vec![taking(len, marked, "words."), item("cap", "cap")],
    )
    .unwrap();
    write(&mut editor, "l");
    write(&mut editor, "e");
    insert(&mut editor);
    assert_eq!(text(&editor), "x;\nlen(words)");
}

#[test]
fn with_several_cursors_it_goes_in_at_the_primary_and_its_line_once() {
    let marked = "x;\nc.size.so|;\nd.size.so|;";
    let mut editor = at(marked);
    let some = with_line(item("some", "Some(«c.size»)"));
    open(&mut editor, false, vec![taking(some, marked, "c.size.")]).unwrap();
    insert(&mut editor);
    assert_eq!(text(&editor), "use a;\nx;\nSome(c.size);\nd.size.so;");
    assert_eq!(selected(&editor), "c.size");
    editor.snippet_next();
    assert_eq!(
        cursors(&editor),
        [22, 33],
        "the other comes back at the end"
    );
    editor.undo().unwrap();
    assert_eq!(text(&editor), "x;\nc.size.so;\nd.size.so;", "one step");
    // The primary is not always the first: after `C-x SPC` it is where the region ended.
    let marked = "x;\nd.size.so|;\nc.size.so|;";
    let mut editor = at(marked);
    let both = editor.window().selections.as_slice().to_vec();
    editor.current_mut().0.selections = SelectionSet::from_parts(both, 1).unwrap();
    let mut some = item("some", "Some(«c.size»)");
    some.extra = vec![(14..21, "".into())];
    open(&mut editor, false, vec![some]).unwrap();
    insert(&mut editor);
    assert_eq!(text(&editor), "x;\nd.size.so;\nSome(c.size);");
    assert_eq!(selected(&editor), "c.size");
}

#[test]
fn an_item_with_only_a_line_to_add_goes_in_at_every_cursor() {
    let mut editor = at("x;\nc.so|;\nd.so|;");
    let some = with_line(item("some", "some(«a»)"));
    open(&mut editor, false, vec![some]).unwrap();
    insert(&mut editor);
    assert_eq!(text(&editor), "use a;\nx;\nc.some(a);\nd.some(a);");
    editor.undo().unwrap();
    assert_eq!(text(&editor), "x;\nc.so;\nd.so;", "one step");
}

#[test]
fn an_edit_of_the_line_above_is_no_value() {
    let marked = "#include <a>\nso|;\nso|;";
    let mut editor = at(marked);
    let mut some = item("some", "some(«a»)");
    some.extra = vec![(0..13, "#include <a>\n#include <b>\n".into())];
    open(&mut editor, false, vec![some]).unwrap();
    insert(&mut editor);
    let after = "#include <a>\n#include <b>\nsome(a);\nsome(a);";
    assert_eq!(text(&editor), after);
}

#[test]
fn its_lines_are_indented_as_the_line_the_value_starts_in() {
    let marked = "{\n    a\n        .b.ma|";
    let mut editor = at(marked);
    let mut row = template("match a.b {\n    «_» => {}\n}");
    row.label = "match".into();
    open(
        &mut editor,
        false,
        vec![taking(row, marked, "a\n        .b.")],
    )
    .unwrap();
    insert(&mut editor);
    assert_eq!(text(&editor), "{\n    match a.b {\n        _ => {}\n    }");
}

#[test]
fn off_the_first_row_another_key_puts_in_what_is_drawn_or_leaves_the_text_as_typed() {
    let marked = "x;\nc.size.so|;";
    let rows = |text| {
        let some = taking(item("some", text), marked, "c.size.");
        vec![item("so", "so"), some]
    };
    let mut editor = at(marked);
    open(&mut editor, false, rows("Some(c.size)")).unwrap();
    editor.completion_popup_move(1);
    let shown = editor.completion_preview().unwrap();
    assert_eq!((shown.text(), shown.hides()), ("Some(c.size)", 9));
    editor.commit_completion_preview();
    assert_eq!(text(&editor), "x;\nSome(c.size);");
    let mut editor = at(marked);
    open(&mut editor, false, rows("let «name» = c.size")).unwrap();
    editor.completion_popup_move(1);
    assert!(editor.completion_preview().is_none());
    editor.commit_completion_preview();
    assert_eq!(text(&editor), "x;\nc.size.so;", "the value is not lost");
}

#[test]
fn the_key_for_the_name_puts_it_in_whole_before_an_opener_too() {
    let marked = "x;\nc.size.db|(1);";
    let mut editor = at(marked);
    let row = taking(item("dbg", "dbg!(«c.size»)"), marked, "c.size.");
    open(&mut editor, false, vec![row]).unwrap();
    assert!(!editor.completion_popup_names());
    editor.completion_popup_insert_name().unwrap();
    assert_eq!(text(&editor), "x;\ndbg!(c.size)(1);");
    // With several cursors, at the primary only.
    let marked = "x;\nc.size.db|;\nd.size.db|;";
    let mut editor = at(marked);
    let row = taking(item("dbg", "dbg!(«c.size»)"), marked, "c.size.");
    open(&mut editor, false, vec![row]).unwrap();
    assert!(!editor.completion_popup_names());
    editor.completion_popup_insert_name().unwrap();
    assert_eq!(text(&editor), "x;\ndbg!(c.size);\nd.size.db;");
    assert_eq!(selected(&editor), "c.size");
}
