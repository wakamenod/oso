//! Tests of taking back what a list's last apply changed (ADR 0368, step 8).
//!
//! Must not depend on: threads or the file system; each file is a buffer already.

use super::*;
use crate::editor::edit_tests::edit;
use crate::editor::results::GiveBack;
use crate::editor::results::applying::tests::{applied, listed, replace, type_in_list};
use crate::frame::{FrameSize, Way};

const A: &str = "one\nneedle a\nneedle b\n";
const B: &str = "needle c\n";

fn text(editor: &Editor, id: BufferId) -> String {
    editor.buffer(id).unwrap().text().to_string()
}

/// Two files, with `needle` made `pin` in the first line of each, and the list.
fn changed() -> (Editor, Vec<BufferId>, BufferId) {
    let (mut editor, ids) = listed(&[("a.rs", A), ("b.rs", B)]);
    type_in_list(&mut editor, "needle a", "pin a");
    type_in_list(&mut editor, "needle c", "pin c");
    applied(&mut editor, &ids);
    let list = editor.window().buffer();
    (editor, ids, list)
}

/// Takes the last apply back as the host does, with `between` run before each file's turn.
fn take_back(editor: &mut Editor, mut between: impl FnMut(&mut Editor, usize)) -> Vec<usize> {
    let list = editor.window().buffer();
    let back = editor.results_to_take_back(list).unwrap();
    let placed = editor.judge_taking_back(&back);
    assert!(editor.hold_results_to_take_back(&back));
    let (mut outcomes, mut went, mut turns) = (Vec::new(), Vec::new(), Vec::new());
    for (at, mut placed) in placed.into_iter().enumerate() {
        between(editor, at);
        let after = editor.apply_results_to(&mut placed);
        outcomes.extend(placed.outcomes.iter().copied());
        if let Some((revision, text)) = after {
            turns.push(at);
            went.push(ResultsChanged {
                placed,
                revision,
                text,
                unsaved: None,
            });
        }
    }
    let applied = back.finish(&outcomes, &went);
    editor.results_taken_back(&back, applied);
    turns
}

#[test]
fn every_file_goes_back_and_the_list_reads_as_they_do() {
    let (mut editor, ids, list) = changed();
    let states: Vec<ContentId> = (ids.iter())
        .map(|id| editor.buffer(*id).unwrap().content_id())
        .collect();
    assert_eq!(take_back(&mut editor, |_, _| {}), [0, 1]);
    assert_eq!(
        (text(&editor, ids[0]), text(&editor, ids[1])),
        (A.into(), B.into())
    );
    assert_eq!(
        text(&editor, list),
        "Took back 2 lines in 2 files\n\na.rs\n    2  needle a\n    3  needle b\n\n\
         b.rs\n    1  needle c"
    );
    assert!(!editor.results_editing(list));
    assert!(editor.results_to_take_back(list).is_err(), "once");
    // A redo in a file brings its change again.
    editor.show(ids[0]);
    editor.redo().unwrap();
    assert_eq!(editor.buffer(ids[0]).unwrap().content_id(), states[0]);
    // The list can be edited and applied again.
    editor.show(list);
    editor.edit_results().unwrap();
    type_in_list(&mut editor, "needle c", "tack c");
    applied(&mut editor, &ids);
    assert_eq!(text(&editor, ids[1]), "tack c\n");
}

#[test]
fn what_a_save_added_after_the_change_goes_too() {
    let (mut editor, ids) = listed(&[("a.rs", "needle a")]);
    type_in_list(&mut editor, "needle a", "pin a ");
    let list = editor.window().buffer();
    crate::editor::results::applying::tests::apply_saved(&mut editor, &ids, |editor, changed| {
        // Its line end cleaned, and then a line break at its end, each a step of its own.
        for edit in [edit(5..6, ""), edit(5..5, "\n")] {
            editor.apply_edits(ids[0], &[edit]).unwrap();
        }
        let buffer = editor.buffer(ids[0]).unwrap();
        (changed.revision, changed.text) = (buffer.revision(), buffer.text().clone());
    });
    assert_eq!(text(&editor, ids[0]), "pin a\n");
    take_back(&mut editor, |_, _| {});
    assert_eq!(text(&editor, ids[0]), "needle a");
    assert!(text(&editor, list).ends_with("    1  needle a"));
}

#[test]
fn a_file_edited_since_stays_and_is_named_until_that_edit_is_undone() {
    let (mut editor, ids, list) = changed();
    replace(&mut editor, ids[0], "one", "two");
    assert_eq!(take_back(&mut editor, |_, _| {}), [1]);
    assert_eq!(text(&editor, ids[0]), "two\npin a\nneedle b\n");
    assert_eq!(text(&editor, ids[1]), B);
    assert_eq!(
        text(&editor, list),
        "Took back 1 line in 1 file, 1 refused\n\na.rs\n!   2  pin a\n       \
         its file was edited since the change\n    3  needle b\n\nb.rs\n    1  needle c"
    );
    assert!(!editor.results_editing(list));
    editor.show(ids[0]);
    editor.undo().unwrap();
    editor.show(list);
    assert_eq!(take_back(&mut editor, |_, _| {}), [0]);
    assert_eq!(text(&editor, ids[0]), A);
}

#[test]
fn a_file_edited_while_another_is_taken_back_is_judged_again_at_its_turn() {
    let (mut editor, ids, list) = changed();
    let turns = take_back(&mut editor, |editor, at| {
        if at == 1 {
            replace(editor, ids[1], "pin c", "mine");
        }
    });
    assert_eq!(turns, [0]);
    assert_eq!(
        (text(&editor, ids[0]), text(&editor, ids[1])),
        (A.into(), "mine\n".into())
    );
    let shown = text(&editor, list);
    assert!(
        shown.ends_with("!   1  pin c\n       its file was edited since the change"),
        "{shown}"
    );
}

#[test]
fn an_apply_that_changes_nothing_leaves_the_one_before_it_to_be_taken_back() {
    let (mut editor, ids) = listed(&[("a.rs", A), ("b.rs", B)]);
    replace(&mut editor, ids[1], "needle c", "other");
    type_in_list(&mut editor, "needle a", "pin a");
    type_in_list(&mut editor, "needle c", "pin c");
    applied(&mut editor, &ids);
    let list = editor.window().buffer();
    // The line refused is tried again, and is refused again.
    applied(&mut editor, &ids);
    let shown = text(&editor, list);
    assert!(shown.starts_with("Nothing changed, 1 refused"), "{shown}");
    editor.leave_results_editing().unwrap();
    assert_eq!(take_back(&mut editor, |_, _| {}), [0]);
    assert_eq!(
        (text(&editor, ids[0]), text(&editor, ids[1])),
        (A.into(), "other\n".into())
    );
    assert!(text(&editor, list).contains("    2  needle a\n    3  needle b"));

    // One that changes something takes its place.
    let (mut editor, ids, _) = changed();
    editor.edit_results().unwrap();
    type_in_list(&mut editor, "needle b", "pin b");
    applied(&mut editor, &ids);
    assert_eq!(take_back(&mut editor, |_, _| {}), [0]);
    assert_eq!(text(&editor, ids[0]), "one\npin a\nneedle b\n");
    assert_eq!(text(&editor, ids[1]), "pin c\n");
}

#[test]
fn a_closed_buffer_and_one_read_only_or_saving_now_are_refused() {
    let (mut editor, ids, list) = changed();
    editor.kill_buffer(ids[0]);
    editor.buffer_mut(ids[1]).unwrap().set_saving(true);
    assert!(take_back(&mut editor, |_, _| {}).is_empty());
    let shown = text(&editor, list);
    assert!(
        shown.starts_with("Nothing taken back, 2 refused"),
        "{shown}"
    );
    assert!(shown.contains("its file's buffer was closed"), "{shown}");
    assert!(shown.contains("its file is being saved"), "{shown}");
    editor.buffer_mut(ids[1]).unwrap().set_saving(false);
    assert_eq!(take_back(&mut editor, |_, _| {}), [1]);
}

#[test]
fn changes_not_applied_are_not_lost_and_a_list_made_anew_forgets() {
    let (mut editor, ids, list) = changed();
    editor.edit_results().unwrap();
    type_in_list(&mut editor, "needle b", "typed");
    assert_eq!(editor.results_to_take_back(list).unwrap_err(), EDITED);
    editor.give_back_results(GiveBack::All).unwrap();
    editor.leave_results_editing().unwrap();
    assert!(editor.results_to_take_back(list).is_ok());
    editor.search_results_again().unwrap();
    assert!(editor.results_to_take_back(list).is_err());
    assert_eq!(text(&editor, ids[1]), "pin c\n");
}

#[test]
fn a_window_on_a_file_keeps_its_cursor_by_its_text() {
    let (mut editor, ids, list) = changed();
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 80,
    });
    let other = editor.window().id();
    editor.split_window(Way::Down, true).unwrap();
    editor.show(ids[0]);
    let at = text(&editor, ids[0]).find("needle b").unwrap();
    editor.windows[editor.selected].selections = crate::selection::SelectionSet::new(at);
    let shown = editor.window().id();
    editor.select_window(other);
    assert_eq!(editor.window().buffer(), list);
    take_back(&mut editor, |_, _| {});
    let window = (editor.windows())
        .find(|window| window.id() == shown)
        .unwrap();
    assert_eq!(
        window.selections.primary().cursor,
        A.find("needle b").unwrap()
    );
}
