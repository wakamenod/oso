//! Tests of the lists of results (ADR 0368): made from a search's prompt, filled, searched again,
//! killed, and gone from.
//!
//! Must not depend on: threads or the file system.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use super::*;
use crate::buffer::{Baseline, Buffer};
use crate::editor::ProjectSearchRow;
use crate::editor::edit_tests::edit;
use crate::frame::Way;

/// An editor with a search of `/w/oso` for `text` open.
pub(super) fn searching(text: &str) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "plain\n"));
    search_for(&mut editor, text);
    editor
}

pub(super) fn search_for(editor: &mut Editor, text: &str) {
    search(editor, "/w/oso", "oso", text);
}

fn search(editor: &mut Editor, root: &str, name: &str, text: &str) {
    editor
        .open_project_search(PathBuf::from(root), name, "project-search")
        .unwrap();
    let id = editor.prompt().unwrap().buffer();
    editor.apply_edits(id, &[edit(0..0, text)]).unwrap();
    editor.match_completion();
}

fn line(path: &str, line: usize, text: &str) -> ResultLine {
    ResultLine::new(path.into(), line, text.as_bytes(), 0..1, false)
}

/// The page of `lines`, as the host builds it for `search`.
pub(in crate::editor) fn page(search: &ResultsSearch, lines: Vec<ResultLine>) -> ResultsPage {
    let heading = ResultsHeading {
        input: search.input.as_deref(),
        project: &search.name,
        cut: false,
        places: None,
    };
    ResultsPage::new(&heading, lines, &search.query)
}

/// The one search asked for.
pub(in crate::editor) fn asked(editor: &mut Editor) -> ResultsSearch {
    let mut searches = editor.take_results_searches();
    assert_eq!(searches.len(), 1);
    searches.pop().unwrap()
}

/// Lists a search for `needle`, filled with `lines`.
fn listed(lines: Vec<ResultLine>) -> Editor {
    let mut editor = searching("needle");
    editor.list_search_results().unwrap();
    let search = asked(&mut editor);
    let page = page(&search, lines);
    editor.results_found(search.buffer, search.generation, page);
    editor
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

/// The line the cursor is on, from 0.
fn row(editor: &Editor) -> usize {
    let (window, buffer) = editor.current();
    (buffer.text())
        .offset_to_point(window.selections.primary().cursor)
        .row
}

#[test]
fn a_searchs_prompt_becomes_a_read_only_list_withheld_from_agents() {
    let mut editor = searching(" needle ");
    let live = editor.take_search_request().unwrap();
    editor.list_search_results().unwrap();
    assert!(editor.prompt().is_none());
    assert_ne!(live.live.load(Ordering::Relaxed), live.generation);
    let (_, buffer) = editor.current();
    assert_eq!(buffer.name(), "*search: oso*");
    assert_eq!(buffer.mode(), Mode::SearchResults);
    assert!(buffer.read_only().is_some() && buffer.withheld_from_agents());
    assert_eq!(text(&editor), "Searching…");
    // No command runs for the prompt, and what was typed is kept.
    assert!(editor.take_prompt_outcome().is_none());
    let kept = editor
        .histories()
        .find(|(name, _)| *name == "project-search");
    assert_eq!(kept.unwrap().1.collect::<Vec<_>>(), ["needle"]);
    let search = asked(&mut editor);
    assert_eq!(search.root, PathBuf::from("/w/oso"));
    assert_eq!(search.input.as_deref(), Some("needle"));
    let page = page(&search, vec![line("a.rs", 7, "needle")]);
    editor.results_found(search.buffer, search.generation, page);
    assert!(text(&editor).ends_with("a.rs\n    7  needle"));
    // On the text of the first line found, whose faces show.
    let (window, buffer) = editor.current();
    let cursor = window.selections.primary().cursor;
    assert!(buffer.text().to_string()[cursor..].starts_with("needle"));
    assert!(buffer.highlights().unwrap().at(cursor).is_some());
}

#[test]
fn too_little_typed_or_another_prompt_lists_nothing_and_stays() {
    let mut editor = searching("n");
    assert!(editor.list_search_results().is_err());
    assert!(editor.prompt().is_some());
    assert!(editor.take_results_searches().is_empty());
    let mut editor = Editor::default();
    assert!(editor.list_search_results().is_err());
}

#[test]
fn a_selected_row_of_a_secret_file_keeps_the_input_out_of_the_history() {
    let mut editor = searching("needle");
    let request = editor.take_search_request().unwrap();
    let row = ProjectSearchRow {
        path: ".env".into(),
        line: 1,
        offset: 0,
        column: 0,
        text: "".into(),
        secret: true,
    };
    editor.rows_found(request.generation, vec![row], None);
    editor.list_search_results().unwrap();
    let mut kept = editor
        .histories()
        .filter(|(name, _)| *name == "project-search");
    assert!(kept.all(|(_, mut entries)| entries.next().is_none()));
}

#[test]
fn a_project_has_one_list_and_another_project_its_own() {
    let mut editor = listed(vec![line("a", 1, "needle")]);
    let first = editor.window().buffer();
    search(&mut editor, "/w/oso", "oso", "other");
    editor.list_search_results().unwrap();
    assert_eq!(editor.window().buffer(), first);
    assert_eq!(asked(&mut editor).input.as_deref(), Some("other"));
    // The old rows lead nowhere while the new ones are looked for.
    assert!(editor.result_at_cursor().is_err());
    search(&mut editor, "/x/oso", "oso", "needle");
    editor.list_search_results().unwrap();
    assert_ne!(editor.window().buffer(), first);
}

#[test]
fn a_page_of_a_search_another_took_the_place_of_is_dropped() {
    let mut editor = searching("needle");
    editor.list_search_results().unwrap();
    let old = asked(&mut editor);
    search(&mut editor, "/w/oso", "oso", "other");
    editor.list_search_results().unwrap();
    let new = asked(&mut editor);
    assert_ne!(old.live.load(Ordering::Relaxed), old.generation);
    assert_eq!(new.live.load(Ordering::Relaxed), new.generation);
    let late = page(&old, vec![line("a", 1, "needle")]);
    editor.results_found(old.buffer, old.generation, late);
    assert_eq!(text(&editor), "Searching…");
}

#[test]
fn searching_again_keeps_the_text_until_then_and_the_cursor_on_its_line() {
    let mut editor = listed(vec![
        line("a", 1, "needle"),
        line("b", 5, "needle"),
        line("b", 9, "needle"),
    ]);
    editor.move_by_result_files(1).unwrap();
    let before = text(&editor);
    editor.search_results_again().unwrap();
    let search = asked(&mut editor);
    assert_eq!(text(&editor), before);
    // The file before it went, and a line came before its own.
    let page = page(
        &search,
        vec![
            line("b", 2, "needle"),
            line("b", 5, "needle"),
            line("b", 9, "needle"),
        ],
    );
    editor.results_found(search.buffer, search.generation, page);
    assert_eq!(editor.result_at_cursor().unwrap().line, 5);
}

#[test]
fn killing_the_list_stops_its_search() {
    let mut editor = searching("needle");
    editor.list_search_results().unwrap();
    let search = asked(&mut editor);
    editor.kill_buffer(search.buffer);
    assert!(editor.buffer(search.buffer).is_none());
    assert!(editor.take_results_searches().is_empty());
    assert_ne!(search.live.load(Ordering::Relaxed), search.generation);
    let page = page(&search, Vec::new());
    editor.results_found(search.buffer, search.generation, page);
}

#[test]
fn a_file_with_unsaved_edits_goes_with_the_search_and_a_saved_one_does_not() {
    let visiting = |path: &str| {
        let mut buffer = Buffer::visiting(PathBuf::from(path));
        buffer.apply_load(crate::load::decode_all(b"", Default::default()));
        buffer
    };
    let mut editor = Editor::with_buffer(visiting("/w/oso/src/a.rs"));
    let edited = editor.window().buffer();
    editor.apply_edits(edited, &[edit(0..0, "needle")]).unwrap();
    let baseline = Baseline {
        location: PathBuf::from("/real/a.rs"),
        file: None,
    };
    editor.buffer_mut(edited).unwrap().set_baseline(baseline);
    editor.add_buffer(visiting("/w/oso/src/b.rs"));
    let outside = editor.add_buffer(visiting("/w/other/c.rs"));
    editor
        .apply_edits(outside, &[edit(0..0, "needle")])
        .unwrap();
    search(&mut editor, "/w/oso", "oso", "needle");
    editor.list_search_results().unwrap();
    let unsaved = asked(&mut editor).unsaved;
    let places: Vec<_> = (unsaved.iter())
        .map(|text| (text.place.to_str().unwrap(), text.text.to_string()))
        .collect();
    // The host tells which are in the project. A place known to be real is the one given.
    let expected = [("/real/a.rs", "needle"), ("/w/other/c.rs", "needle")];
    assert_eq!(
        places,
        expected.map(|(place, text)| (place, text.to_owned()))
    );
}

#[test]
fn a_line_leads_to_its_place_and_moving_by_files_says_where_they_end() {
    let mut editor = listed(vec![line("src/a", 1, "needle"), line("src/b", 5, "needle")]);
    assert_eq!(row(&editor), 3);
    let visit = editor.result_at_cursor().unwrap();
    assert_eq!((visit.path, visit.line), (PathBuf::from("/w/oso/src/a"), 1));
    editor.move_by_result_files(1).unwrap();
    assert_eq!(row(&editor), 6);
    assert_eq!(
        editor.move_by_result_files(1),
        Err("No file after this one")
    );
    editor.move_by_result_files(-1).unwrap();
    assert_eq!(
        editor.move_by_result_files(-1),
        Err("No file before this one")
    );
    editor.show_result().unwrap();
    assert_eq!(editor.take_result_shows().len(), 1);
    editor.current_mut().0.selections = SelectionSet::new(0);
    assert_eq!(editor.show_result(), Err("No result on this line"));
}

#[test]
fn elsewhere_a_lists_commands_say_so() {
    let mut editor = Editor::default();
    assert!(editor.result_at_cursor().is_err());
    assert!(editor.search_results_again().is_err());
    assert!(editor.move_by_result_files(1).is_err());
}

#[test]
fn a_page_moves_the_cursor_of_every_window_that_shows_the_list_and_of_no_other() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "plain\n"));
    editor.set_view_size(crate::window::ViewSize::new(40, 80));
    let plain = editor.window().id();
    let first = editor.split_window(Way::Down, true).unwrap();
    search(&mut editor, "/w/oso", "oso", "needle");
    editor.list_search_results().unwrap();
    let second = editor.split_window(Way::Down, true).unwrap();
    let search = asked(&mut editor);
    let page = page(&search, vec![line("a", 1, "needle")]);
    editor.results_found(search.buffer, search.generation, page);
    let cursor = |id| {
        let window = editor.window_by_id(id).unwrap();
        window.selections.primary().cursor
    };
    assert!(cursor(first) > 0);
    assert_eq!(cursor(first), cursor(second));
    assert_eq!(cursor(plain), 0);
}
