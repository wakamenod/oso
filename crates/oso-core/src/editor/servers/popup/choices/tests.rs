//! Tests of the list of a stop's values (ADR 0379, step 6): when it opens, what each key takes, mirrors and
//! several cursors, and what closes it.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use std::ops::Range;

use crate::buffer::{Buffer, Replacement};
use crate::editor::Editor;
use crate::selection::SelectionSet;
use crate::window::ViewSize;

const VALUES: [&str; 3] = ["public", "private", "protected"];

/// A stop with one place.
fn one(place: Range<usize>) -> Vec<Range<usize>> {
    std::iter::once(place).collect()
}

/// An editor whose text is `public class a: public` and `end`, a snippet whose first stop offers
/// [`VALUES`] at both its places, and whose second is `a`.
fn filling() -> Editor {
    let text = "public class a: public\nend\n";
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", text));
    editor.current_mut().0.selections = SelectionSet::new(22);
    let stops = [vec![0..6, 16..22], one(13..14), one(22..22)];
    let values = VALUES.map(str::to_owned).to_vec();
    editor.start_snippet_with(&[(0..22, &stops)], &[(0, values)]);
    editor
}

fn rows(editor: &Editor) -> Vec<(bool, String)> {
    let rows = editor
        .completion_popup()
        .into_iter()
        .flat_map(|popup| popup.rows());
    rows.map(|(selected, row)| (selected, row.text().to_owned()))
        .collect()
}

fn selected(editor: &Editor) -> Option<String> {
    (rows(editor).into_iter()).find_map(|(selected, row)| selected.then_some(row))
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

/// The primary cursor's region.
fn region(editor: &Editor) -> String {
    text(editor)[editor.window().selections.primary().range()].to_owned()
}

/// Types `typed` at every cursor, over what is selected, as the command does.
fn types(editor: &mut Editor, typed: &str) {
    let id = editor.window().buffer();
    let selections = &editor.window().selections;
    let over = selections.mark_active().is_active();
    let edits: Vec<_> = (selections.iter())
        .map(|one| Replacement {
            range: if over {
                one.range()
            } else {
                one.cursor..one.cursor
            },
            text: typed,
        })
        .collect();
    editor.apply_edits(id, &edits).unwrap();
    after(editor);
}

/// What follows each command.
fn after(editor: &mut Editor) {
    editor.follow_completion_popup();
    editor.follow_snippet();
}

#[test]
fn coming_to_a_choice_opens_its_values_with_the_one_there_selected() {
    let mut editor = filling();
    after(&mut editor);
    let all = rows(&editor);
    assert_eq!(all.len(), 3);
    assert_eq!(selected(&editor).unwrap(), "public");
    assert!(
        editor.completion_preview().is_none(),
        "nothing is changed yet"
    );
    // `TAB` keeps it, and the next stop is none.
    editor.completion_popup_insert_or_next().unwrap();
    after(&mut editor);
    assert!(rows(&editor).is_empty());
    assert_eq!(region(&editor), "a");
    assert_eq!(text(&editor), "public class a: public\nend\n");
}

#[test]
fn after_a_move_tab_takes_the_value_at_each_place_and_goes_on() {
    let mut editor = filling();
    after(&mut editor);
    editor.completion_popup_move(1);
    after(&mut editor);
    assert_eq!(selected(&editor).unwrap(), "private");
    assert!(editor.completion_preview().is_some());
    editor.completion_popup_insert_or_next().unwrap();
    after(&mut editor);
    assert_eq!(text(&editor), "private class a: private\nend\n");
    assert_eq!(region(&editor), "a");
    assert!(rows(&editor).is_empty());
    // Back there, it is the one selected, and the first can be taken again.
    editor.snippet_previous();
    after(&mut editor);
    assert_eq!(selected(&editor).unwrap(), "private");
    editor.completion_popup_move(-1);
    after(&mut editor);
    editor.completion_popup_insert_or_next().unwrap();
    assert_eq!(text(&editor), "public class a: public\nend\n");
}

#[test]
fn ret_takes_the_value_and_stays() {
    let mut editor = filling();
    after(&mut editor);
    editor.completion_popup_move(-1);
    after(&mut editor);
    editor.completion_popup_insert().unwrap();
    after(&mut editor);
    assert_eq!(text(&editor), "protected class a: protected\nend\n");
    assert!(rows(&editor).is_empty());
    assert_eq!(editor.window().selections.primary().cursor, 9);
    assert!(editor.snippet_filling());
    // The list opens again when asked for.
    assert!(editor.offer_choices());
    assert_eq!(selected(&editor).unwrap(), "protected");
}

#[test]
fn typing_narrows_and_a_text_of_ones_own_closes_the_list() {
    let mut editor = filling();
    after(&mut editor);
    types(&mut editor, "pr");
    assert_eq!(rows(&editor).len(), 2);
    types(&mut editor, "i");
    assert_eq!(selected(&editor).unwrap(), "private");
    editor.completion_popup_insert().unwrap();
    after(&mut editor);
    assert_eq!(text(&editor), "private class a: private\nend\n");

    let mut editor = filling();
    after(&mut editor);
    types(&mut editor, "p");
    // What is typed stays, as in any stop.
    editor.completion_popup_insert_or_next().unwrap();
    after(&mut editor);
    assert_eq!(text(&editor), "p class a: p\nend\n");

    let mut editor = filling();
    after(&mut editor);
    types(&mut editor, "x");
    assert!(rows(&editor).is_empty());
    assert_eq!(text(&editor), "x class a: x\nend\n");
}

#[test]
fn a_value_that_is_no_word_is_matched_from_the_stop_s_start() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a-b x"));
    editor.current_mut().0.selections = SelectionSet::new(3);
    let stops = [one(0..3), one(3..3)];
    let values = ["a-b", "a-c d", "--"].map(str::to_owned).to_vec();
    editor.start_snippet_with(&[(0..3, &stops)], &[(0, values)]);
    after(&mut editor);
    types(&mut editor, "a-c ");
    assert_eq!(selected(&editor).unwrap(), "a-c d");
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "a-c d x");
}

/// A typed `(` brings its `)`, which stands after the cursor in the stop.
#[test]
fn a_value_takes_the_place_of_what_is_after_the_cursor_too() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "pub(s) x"));
    editor.current_mut().0.selections = SelectionSet::new(6);
    let stops = [one(0..6), one(6..6)];
    let values = ["pub", "pub(super)"].map(str::to_owned).to_vec();
    editor.start_snippet_with(&[(0..6, &stops)], &[(0, values)]);
    editor.current_mut().0.selections = SelectionSet::new(5);
    assert!(editor.offer_choices());
    assert_eq!(selected(&editor).unwrap(), "pub(super)");
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "pub(super) x");
}

#[test]
fn each_copy_gets_the_value_and_leaving_the_stop_closes_the_list() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "on\non\nend"));
    let mut cursors = SelectionSet::new(2);
    cursors.put([2, 5].map(crate::selection::Selection::at).to_vec(), 1);
    editor.current_mut().0.selections = cursors;
    let stops = [one(0..2), one(2..2)];
    let values = ["on", "off"].map(str::to_owned).to_vec();
    editor.start_snippet_with(&[(0..2, &stops), (3..5, &stops)], &[(0, values)]);
    after(&mut editor);
    editor.completion_popup_move(1);
    after(&mut editor);
    editor.completion_popup_insert().unwrap();
    after(&mut editor);
    assert_eq!(text(&editor), "off\noff\nend");

    let mut editor = filling();
    after(&mut editor);
    editor.current_mut().0.selections = SelectionSet::new(25);
    after(&mut editor);
    assert!(rows(&editor).is_empty());
}

/// Its preview is then shorter than the text it is drawn over, and the cursor's box before its place.
#[test]
fn a_value_shorter_than_the_one_there_is_previewed_where_the_view_shows_it() {
    for columns in [40, 7] {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.sh", "env bash"));
        editor.set_view_size(ViewSize::new(3, columns));
        editor.current_mut().0.selections = SelectionSet::new(8);
        let values = ["bash", "sh"].map(str::to_owned).to_vec();
        editor.start_snippet_with(&[(0..8, &[one(4..8), one(8..8)])], &[(0, values)]);
        assert!(editor.offer_choices());
        editor.follow_cursor();
        editor.completion_popup_move(1);
        assert!(editor.completion_preview().is_some());
        editor.follow_cursor();
        let left = editor.window().scroll().left;
        assert!((left..left + columns).contains(&6), "{columns}: {left}");
        editor.completion_popup_insert_or_next().unwrap();
        editor.follow_cursor();
        assert_eq!(text(&editor), "env sh");
        assert_eq!(editor.window().selections.primary().cursor, 6);
    }
}
