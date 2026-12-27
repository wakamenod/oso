//! Tests of the list of one open file's lines (ADR 0368): what its search reads, which buffers have
//! none, and that it stays with its file once that is closed or renamed.
//!
//! Must not depend on: threads or the file system.

use std::path::Path;

use super::*;
use crate::buffer::{Baseline, FileStamp};
use crate::editor::edit_tests::edit;
use crate::editor::results::tests::{asked, page, search_for};
use crate::editor::{LinesEnd, ResultLine, ResultsSearch};

/// A buffer of the file at `path`, whose real place is `/real` and its name.
fn visiting(path: &str, text: &str) -> Buffer {
    let path = Path::new(path);
    let mut buffer = Buffer::visiting(path.to_path_buf());
    buffer.apply_load(crate::load::decode_all(text.as_bytes(), Default::default()));
    let location = Path::new("/real").join(path.file_name().unwrap());
    buffer.judge_secret(Some(std::slice::from_ref(&location)));
    buffer.set_baseline(Baseline {
        location,
        file: Some(stamp()),
    });
    buffer
}

fn stamp() -> FileStamp {
    FileStamp {
        modified: std::time::UNIX_EPOCH,
        len: 5,
        mode: 0,
        identity: Some((1, 7)),
    }
}

/// Types `text` in a search of the shown buffer's lines.
fn search_lines(editor: &mut Editor, text: &str) {
    editor.open_line_search("consult-line").unwrap();
    let id = editor.prompt().unwrap().buffer();
    editor.apply_edits(id, &[edit(0..0, text)]).unwrap();
    editor.match_completion();
}

/// The list of the lines of `a.rs` that hold `needle`, asked for.
fn listed() -> (Editor, BufferId, ResultsSearch) {
    let mut editor = Editor::with_buffer(visiting("/w/oso/a.rs", "one\nneedle\n"));
    let id = editor.window().buffer();
    search_lines(&mut editor, "needle");
    editor.list_search_results().unwrap();
    let search = asked(&mut editor);
    (editor, id, search)
}

/// Fills the list of `search` with the line `needle`, and types `x` in it.
fn typed(editor: &mut Editor, search: &ResultsSearch) {
    let line = ResultLine::new("a.rs".into(), 2, b"needle", 0..6, false);
    let page = page(search, vec![line]);
    editor.results_found(search.buffer, search.generation, page);
    editor.edit_results().unwrap();
    let at = editor.window().selections.primary().cursor;
    editor
        .apply_edits(search.buffer, &[edit(at..at, "x")])
        .unwrap();
}

#[test]
fn a_searchs_lines_become_the_files_list_and_only_its_text_is_searched() {
    let mut editor = Editor::with_buffer(visiting("/w/oso/a.rs", "needle\n"));
    let id = editor.window().buffer();
    let other = editor.add_buffer(visiting("/w/oso/b.rs", "needle\n"));
    editor.apply_edits(other, &[edit(0..0, "x")]).unwrap();
    search_lines(&mut editor, " needle ");
    let live = editor.take_line_search_request().unwrap();
    editor.list_search_results().unwrap();
    assert!(editor.prompt().is_none());
    let stopped = live.run(&mut |_| true);
    assert_eq!(stopped, LinesEnd::Stopped, "the prompt's search stops");
    let (_, list) = editor.current();
    assert_eq!(list.name(), "*search: a.rs*");
    assert!(list.withheld_from_agents());
    let kept = editor.histories().find(|(name, _)| *name == "consult-line");
    assert_eq!(kept.unwrap().1.collect::<Vec<_>>(), ["needle"]);
    let search = asked(&mut editor);
    assert!(search.unsaved.is_empty());
    let file = search.file.as_ref().unwrap();
    assert_eq!(
        (&*file.name, file.text.to_string()),
        ("a.rs", "needle\n".into())
    );
    assert_eq!(file.source, ResultSource::File(stamp()));
    // With an edit not saved, the buffer is what is known.
    editor.apply_edits(id, &[edit(0..0, "x")]).unwrap();
    editor.search_results_again().unwrap();
    let revision = editor.buffer(id).unwrap().revision();
    let file = asked(&mut editor).file.unwrap();
    assert_eq!(file.source, ResultSource::Buffer(id, revision));
    assert_eq!(file.text.to_string(), "xneedle\n");
}

#[test]
fn nothing_typed_lists_a_files_lines_though_a_projects_search_needs_more() {
    let mut editor = Editor::with_buffer(visiting("/w/oso/a.rs", "one\n"));
    search_lines(&mut editor, "");
    editor.list_search_results().unwrap();
    assert_eq!(asked(&mut editor).input.as_deref(), Some(""));
}

#[test]
fn a_buffer_with_no_file_one_that_loads_and_one_that_may_hold_secrets_have_no_list() {
    let mut loading = Buffer::visiting("/w/oso/a.rs".into());
    loading.judge_secret(Some(&["/w/oso/a.rs".into()]));
    for (buffer, why) in [
        (Buffer::from_text("t", "needle\n"), "Only a file's lines"),
        (loading, "still loading"),
        (visiting("/w/oso/.env", "KEY=needle\n"), "may hold secrets"),
    ] {
        let mut editor = Editor::with_buffer(buffer);
        search_lines(&mut editor, "needle");
        let refused = editor.list_search_results().unwrap_err();
        assert!(refused.contains(why), "{refused}");
        assert!(editor.prompt().is_some(), "{why}: the prompt stays");
        assert!(editor.take_results_searches().is_empty());
    }
}

#[test]
fn a_file_has_one_list_beside_its_directorys_and_another_files() {
    let (mut editor, id, search) = listed();
    let first = search.buffer;
    editor.show(id);
    search_lines(&mut editor, "one");
    editor.list_search_results().unwrap();
    assert_eq!(editor.window().buffer(), first);
    let search = asked(&mut editor);
    // With changes in it, another search leaves it, and the prompt stays.
    typed(&mut editor, &search);
    editor.show(id);
    search_lines(&mut editor, "needle");
    assert!(editor.list_search_results().is_err());
    assert!(editor.prompt().is_some());
    editor.quit();
    // A project at the file's directory, and another file there, have their own.
    search_for(&mut editor, "needle");
    editor.list_search_results().unwrap();
    let project = editor.window().buffer();
    let other = editor.add_buffer(visiting("/w/oso/b.rs", "needle\n"));
    editor.show(other);
    search_lines(&mut editor, "needle");
    editor.list_search_results().unwrap();
    let other = editor.window().buffer();
    assert!(first != project && first != other && project != other);
}

#[test]
fn a_change_goes_to_the_buffer_listed_and_a_line_leads_to_where_its_file_is_now() {
    let (mut editor, id, search) = listed();
    typed(&mut editor, &search);
    let apply = editor.results_to_apply().unwrap().unwrap();
    let file = ListedFile {
        buffer: id,
        place: "/real/a.rs".into(),
    };
    assert_eq!(apply.listed_file(), Some(&file));
    let leads = |editor: &Editor| editor.result_at_cursor().unwrap().path;
    assert_eq!(leads(&editor), Path::new("/w/oso/a.rs"));
    editor.kill_buffer(id);
    assert_eq!(leads(&editor), Path::new("/w/oso/a.rs"));
}

#[test]
fn searching_again_needs_the_file_open_and_takes_the_buffer_it_is_in_now() {
    let (mut editor, id, search) = listed();
    let page = page(&search, Vec::new());
    editor.results_found(search.buffer, search.generation, page);
    editor.kill_buffer(id);
    let why = editor.search_results_again().unwrap_err();
    assert!(why.contains("was closed"), "{why}");
    assert!(editor.take_results_searches().is_empty());
    editor.add_buffer(visiting("/w/oso/a.rs", "another needle\n"));
    editor.search_results_again().unwrap();
    let file = asked(&mut editor).file.unwrap();
    assert_eq!(file.text.to_string(), "another needle\n");
}
