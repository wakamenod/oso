//! Tests of applying a list's changes to buffers (ADR 0368).
//!
//! Must not depend on: threads or the file system; each file is a buffer already.

use super::*;
use crate::buffer::Buffer;
use crate::editor::edit_tests::edit;
use crate::editor::results::tests::{asked, page, searching};
use crate::editor::{ResultLine, ResultsSearch};

/// The files `files` in buffers, and a list of their lines that hold `needle`, being edited.
pub(in crate::editor::results) fn listed(files: &[(&str, &str)]) -> (Editor, Vec<BufferId>) {
    listed_as(files, |_| {})
}

/// The same, each line as `with` makes it.
pub(in crate::editor::results) fn listed_as(
    files: &[(&str, &str)],
    with: impl Fn(&mut ResultLine),
) -> (Editor, Vec<BufferId>) {
    let mut editor = searching("needle");
    editor.list_search_results().unwrap();
    let search = asked(&mut editor);
    let ids: Vec<BufferId> = (files.iter())
        .map(|(path, text)| editor.add_buffer(Buffer::from_text(*path, text)))
        .collect();
    let mut lines = Vec::new();
    for ((path, _), &id) in files.iter().zip(&ids) {
        lines.extend(found(&editor, &search, path, id));
    }
    lines.iter_mut().for_each(with);
    let page = page(&search, lines);
    editor.results_found(search.buffer, search.generation, page);
    editor.edit_results().unwrap();
    (editor, ids)
}

/// The lines of the buffer `id`, at `path`, that hold `needle`, as a search reads them.
fn found(editor: &Editor, search: &ResultsSearch, path: &str, id: BufferId) -> Vec<ResultLine> {
    let buffer = editor.buffer(id).unwrap();
    let text = buffer.text();
    (text.lines().enumerate())
        .filter(|(_, line)| line.contains("needle"))
        .map(|(row, read)| {
            let mut line = ResultLine::new(path.into(), row + 1, read.as_bytes(), 0..1, false);
            line.read_from(ResultSource::Buffer(id, buffer.revision()));
            line.stands_between(neighbours(text, &search.hasher, row));
            line
        })
        .collect()
}

fn text(editor: &Editor, id: BufferId) -> String {
    editor.buffer(id).unwrap().text().to_string()
}

fn list(editor: &Editor) -> String {
    text(editor, editor.window().buffer())
}

/// Puts `with` in place of `what`, where the buffer `id` has it first.
pub(in crate::editor::results) fn replace(
    editor: &mut Editor,
    id: BufferId,
    what: &str,
    with: &str,
) {
    let at = text(editor, id).find(what).unwrap();
    editor
        .apply_edits(id, &[edit(at..at + what.len(), with)])
        .unwrap();
}

pub(in crate::editor::results) fn type_in_list(editor: &mut Editor, what: &str, with: &str) {
    let id = editor.window().buffer();
    // Past the first line, which says what was searched for.
    let shown = list(editor);
    let lines = shown.find('\n').unwrap();
    let at = lines + shown[lines..].find(what).unwrap();
    editor
        .apply_edits(id, &[edit(at..at + what.len(), with)])
        .unwrap();
}

/// Applies the list's changes as the host does, `files` in the buffers `ids`, with `between` run
/// after the lines were placed.
fn apply_with(editor: &mut Editor, ids: &[BufferId], between: impl FnOnce(&mut Editor)) {
    run_apply(editor, ids, between, |_, _| {});
}

/// Applies them, with `saved` run for each buffer changed, as its save.
pub(in crate::editor::results) fn apply_saved(
    editor: &mut Editor,
    ids: &[BufferId],
    saved: impl FnMut(&mut Editor, &mut ResultsChanged),
) {
    run_apply(editor, ids, |_| {}, saved);
}

fn run_apply(
    editor: &mut Editor,
    ids: &[BufferId],
    between: impl FnOnce(&mut Editor),
    mut saved: impl FnMut(&mut Editor, &mut ResultsChanged),
) {
    let apply = editor.results_to_apply().unwrap().unwrap();
    let mut targets: Vec<ResultsTarget> = Vec::new();
    for file in apply.files() {
        let id = ids[file.file];
        if let Some(target) = targets.iter_mut().find(|target| target.buffer == id) {
            target.files.push(file.file);
            continue;
        }
        let buffer = editor.buffer(id).unwrap();
        targets.push(ResultsTarget {
            buffer: id,
            revision: buffer.revision(),
            text: buffer.text().clone(),
            stamp: None,
            files: vec![file.file],
        });
    }
    let placed: Vec<PlacedFile> = targets.iter().map(|target| apply.place(target)).collect();
    between(editor);
    assert!(editor.hold_results(&apply));
    let (mut outcomes, mut changed) = (Vec::new(), Vec::new());
    for mut placed in placed {
        let after = editor.apply_results_to(&mut placed);
        outcomes.extend(placed.outcomes.iter().copied());
        if let Some((revision, text)) = after {
            changed.push(ResultsChanged {
                placed,
                revision,
                text,
                unsaved: None,
            });
        }
    }
    for changed in &mut changed {
        saved(editor, changed);
    }
    let applied = apply.finish(&outcomes, &changed);
    editor.results_applied(&apply, applied);
}

fn apply(editor: &mut Editor, ids: &[BufferId]) {
    apply_with(editor, ids, |_| {});
}

/// Applies the changes of the list to the files in the buffers `ids`.
pub(in crate::editor::results) fn applied(editor: &mut Editor, ids: &[BufferId]) {
    apply(editor, ids);
}

#[test]
fn changed_lines_go_to_their_files_and_the_list_says_so() {
    let (mut editor, ids) = listed(&[("a.rs", "one\nneedle a\nneedle b\n"), ("b.rs", "needle c")]);
    type_in_list(&mut editor, "needle a", "pin a");
    type_in_list(&mut editor, "needle c", "pin c");
    apply(&mut editor, &ids);
    assert_eq!(text(&editor, ids[0]), "one\npin a\nneedle b\n");
    assert_eq!(text(&editor, ids[1]), "pin c");
    assert_eq!(
        list(&editor),
        "Changed 2 lines in 2 files\n\n\
         a.rs\n\u{2713}   2  pin a\n    3  needle b\n\n\
         b.rs\n\u{2713}   1  pin c"
    );
    assert!(!editor.results_editing(editor.window().buffer()));
    assert!(editor.buffer(ids[0]).unwrap().is_modified());
}

#[test]
fn with_nothing_changed_there_is_nothing_to_apply() {
    let (mut editor, _) = listed(&[("a.rs", "needle\n")]);
    assert!(editor.results_to_apply().unwrap().is_none());
    editor.leave_results_editing().unwrap();
    assert!(editor.results_to_apply().is_err());
}

#[test]
fn a_refused_line_keeps_what_was_typed_and_can_be_applied_once_it_stands_again() {
    let (mut editor, ids) = listed(&[("a.rs", "one\nneedle a\ntwo\nneedle b\n")]);
    replace(&mut editor, ids[0], "needle a", "other");
    type_in_list(&mut editor, "needle a", "pin a");
    type_in_list(&mut editor, "needle b", "pin b");
    apply(&mut editor, &ids);
    assert_eq!(text(&editor, ids[0]), "one\nother\ntwo\npin b\n");
    assert_eq!(
        list(&editor),
        "Changed 1 line in 1 file, 1 refused\n\n\
         a.rs\n!   2  pin a\n       the line changed since the search\n\
         \u{2713}   4  pin b"
    );
    let id = editor.window().buffer();
    assert!(editor.results_editing(id));
    assert_eq!(editor.results_changed(), Ok(1));
    assert!(editor.buffer(id).unwrap().is_modified());
    // Put back as it was found, the line is there again.
    replace(&mut editor, ids[0], "other", "needle a");
    apply(&mut editor, &ids);
    assert_eq!(text(&editor, ids[0]), "one\npin a\ntwo\npin b\n");
    assert!(!editor.results_editing(id));
}

#[test]
fn a_refused_line_whose_number_another_took_keeps_its_own_text() {
    let (mut editor, ids) = listed(&[("a.rs", "x\nneedle a\ny\nneedle b\nz\n")]);
    type_in_list(&mut editor, "needle a", "pin a");
    type_in_list(&mut editor, "needle b", "pin b");
    // The first is gone, and the second stands on its number.
    replace(&mut editor, ids[0], "x\nneedle a\n", "");
    replace(&mut editor, ids[0], "y\n", "w\ny\n");
    replace(&mut editor, ids[0], "w\ny\n", "y\n");
    apply(&mut editor, &ids);
    assert_eq!(text(&editor, ids[0]), "y\npin b\nz\n");
    let shown = list(&editor);
    assert!(shown.contains("\u{2713}   2  pin b"), "{shown}");
    assert!(shown.contains("!   2  pin a"), "{shown}");
}

#[test]
fn neighbouring_lines_are_applied_one_after_the_other() {
    let (mut editor, ids) = listed(&[("a.rs", "needle a\nneedle b\nneedle c\n")]);
    for (between, (what, with)) in [
        ("needle a", "pin a"),
        ("needle b", "pin b"),
        ("needle c", "pin c"),
    ]
    .into_iter()
    .enumerate()
    {
        type_in_list(&mut editor, what, with);
        // An edit elsewhere makes the place looked for by its neighbours.
        if between == 1 {
            replace(&mut editor, ids[0], "pin a", "new\npin a");
        }
        apply(&mut editor, &ids);
        assert!(
            list(&editor).contains("Changed 1 line"),
            "{}",
            list(&editor)
        );
        if with != "pin c" {
            editor.edit_results().unwrap();
        }
    }
    assert_eq!(text(&editor, ids[0]), "new\npin a\npin b\npin c\n");
}

#[test]
fn neighbouring_lines_change_together() {
    let (mut editor, ids) = listed(&[("a.rs", "needle a\nneedle b\nneedle c\n")]);
    replace(&mut editor, ids[0], "needle a", "0\nneedle a");
    // The first line begins the file no more, so only it is refused.
    for name in ["a", "b", "c"] {
        type_in_list(
            &mut editor,
            &format!("needle {name}"),
            &format!("pin {name}"),
        );
    }
    apply(&mut editor, &ids);
    assert_eq!(text(&editor, ids[0]), "0\nneedle a\npin b\npin c\n");
}

#[test]
fn all_other_bytes_stay() {
    for (before, after) in [
        ("a\r\nneedle\r\nb\r\n", "a\r\npin\r\nb\r\n"),
        ("a\r\nneedle\nb\r\n", "a\r\npin\nb\r\n"),
        ("\tneedle\t \n\n\n", "\tpin\t \n\n\n"),
        ("a\nneedle", "a\npin"),
        ("needle", "pin"),
        ("needle\n", "pin\n"),
    ] {
        let (mut editor, ids) = listed(&[("a.rs", before)]);
        let whole = editor.buffer(ids[0]).unwrap().text().to_string();
        assert_eq!(whole, before);
        type_in_list(&mut editor, "needle", "pin");
        apply(&mut editor, &ids);
        assert_eq!(text(&editor, ids[0]), after);
    }
}

#[test]
fn a_buffers_changes_are_one_undo_step() {
    let (mut editor, ids) = listed(&[("a.rs", "needle a\nx\nneedle b\n")]);
    type_in_list(&mut editor, "needle a", "pin a");
    type_in_list(&mut editor, "needle b", "pin b");
    apply(&mut editor, &ids);
    editor.show(ids[0]);
    editor.undo().unwrap();
    assert_eq!(text(&editor, ids[0]), "needle a\nx\nneedle b\n");
}

#[test]
fn a_buffer_edited_after_its_lines_were_placed_is_not_changed() {
    let (mut editor, ids) = listed(&[("a.rs", "needle a\n"), ("b.rs", "needle b\n")]);
    type_in_list(&mut editor, "needle a", "pin a");
    type_in_list(&mut editor, "needle b", "pin b");
    let first = ids[0];
    apply_with(&mut editor, &ids, |editor| {
        editor.apply_edits(first, &[edit(0..0, "0")]).unwrap();
    });
    assert_eq!(text(&editor, ids[0]), "0needle a\n");
    assert_eq!(text(&editor, ids[1]), "pin b\n");
    assert!(list(&editor).contains(MOVED), "{}", list(&editor));
}

#[test]
fn one_file_under_two_paths_is_changed_once_or_refused() {
    for (second, reads) in [("pin", "pin\n"), ("nail", "needle\n")] {
        let (mut editor, ids) = listed(&[("a.rs", "needle\n"), ("b.rs", "needle\n")]);
        // Both paths lead to the first buffer.
        let ids = [ids[0], ids[0]];
        replace(&mut editor, ids[0], "needle", "needle ");
        replace(&mut editor, ids[0], "needle ", "needle");
        type_in_list(&mut editor, "needle", "pin");
        // The first is found under `pin` no more.
        let at = list(&editor).rfind("needle").unwrap();
        let id = editor.window().buffer();
        editor.apply_edits(id, &[edit(at..at + 6, second)]).unwrap();
        apply(&mut editor, &ids);
        assert_eq!(text(&editor, ids[0]), reads);
        assert_eq!(
            list(&editor).matches(TWO_WAYS).count(),
            if second == "pin" { 0 } else { 2 }
        );
    }
}

#[test]
fn a_list_takes_no_typing_while_its_buffers_change_and_one_edited_before_is_not_applied() {
    let (mut editor, _) = listed(&[("a.rs", "needle a\nneedle b\n")]);
    type_in_list(&mut editor, "needle a", "pin a");
    let id = editor.window().buffer();
    let older = editor.results_to_apply().unwrap().unwrap();
    type_in_list(&mut editor, "needle b", "pin b");
    assert!(!editor.hold_results(&older));
    let apply = editor.results_to_apply().unwrap().unwrap();
    assert!(editor.hold_results(&apply));
    let at = list(&editor).find("pin b").unwrap();
    assert!(editor.apply_edits(id, &[edit(at..at, "x")]).is_err());
    // What was typed still counts, so that killing the list asks.
    assert!(editor.buffer(id).unwrap().is_modified());
}

#[test]
fn a_file_not_saved_says_why_beside_its_path_and_a_cleaned_line_reads_as_saved() {
    let (mut editor, ids) = listed(&[("a.rs", "needle a\n"), ("b.rs", "needle b\n")]);
    type_in_list(&mut editor, "needle a", "pin a  ");
    type_in_list(&mut editor, "needle b", "pin b");
    apply_saved(&mut editor, &ids, |editor, changed| {
        if changed.placed.buffer == ids[1] {
            changed.unsaved = Some("not saved: the file is gone");
            return;
        }
        // As a save cleans the end of an edited line.
        replace(editor, ids[0], "pin a  ", "pin a");
        let buffer = editor.buffer(ids[0]).unwrap();
        (changed.revision, changed.text) = (buffer.revision(), buffer.text().clone());
    });
    assert_eq!(
        list(&editor),
        "Changed 2 lines in 2 files, 1 not saved\n\n\
         a.rs\n\u{2713}   1  pin a\n\n\
         b.rs  not saved: the file is gone\n\u{2713}   1  pin b"
    );
    // The next apply finds the lines as they were left.
    editor.edit_results().unwrap();
    type_in_list(&mut editor, "pin a", "tack a");
    apply(&mut editor, &ids);
    assert_eq!(text(&editor, ids[0]), "tack a\n");
    // One whose file was not saved too: its buffer holds the change.
    editor.edit_results().unwrap();
    type_in_list(&mut editor, "pin b", "tack b");
    apply(&mut editor, &ids);
    assert_eq!(text(&editor, ids[1]), "tack b\n");
    assert!(list(&editor).starts_with("Changed 1 line in 1 file\n"));
}

#[test]
fn what_the_save_adds_is_an_undo_step_of_its_own() {
    let mut buffer = Buffer::visiting("/p/a.rs".into());
    buffer.apply_load(crate::load::decode_all(b"needle a", Default::default()));
    let mut editor = Editor::with_buffer(buffer);
    let id = editor.window().buffer();
    replace(&mut editor, id, "needle a", "pin a");
    editor.start_save_if_there(id).unwrap();
    let job = editor.take_save_jobs().pop().unwrap();
    assert!(job.only_if_there);
    assert_eq!(text(&editor, id), "pin a\n");
    editor.undo().unwrap();
    assert_eq!(text(&editor, id), "pin a");
    editor.undo().unwrap();
    assert_eq!(text(&editor, id), "needle a");
}

#[test]
fn lines_that_read_as_typed_already_are_not_counted_as_changed() {
    let (mut editor, ids) = listed(&[("a.rs", "needle a\n"), ("b.rs", "needle b\n")]);
    type_in_list(&mut editor, "needle a", "pin a");
    replace(&mut editor, ids[0], "needle a", "pin a");
    apply(&mut editor, &ids);
    assert!(list(&editor).starts_with("Nothing changed, 1 reads so already\n"));
    assert!(list(&editor).contains("\u{2713}   1  pin a\n"));
    // Beside one that changes, each is counted apart.
    editor.edit_results().unwrap();
    type_in_list(&mut editor, "pin a", "tack a");
    type_in_list(&mut editor, "needle b", "tack b");
    replace(&mut editor, ids[0], "pin a", "tack a");
    apply(&mut editor, &ids);
    assert!(list(&editor).starts_with("Changed 1 line in 1 file, 1 reads so already\n"));
}
