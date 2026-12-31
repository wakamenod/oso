//! Tests of setting breakpoints at the cursors, of a closed file's, and of a project's list of them
//! (ADR 0371).
//!
//! Must not depend on: the host's threads or files.

use super::*;
use crate::buffer::{Baseline, DiskState, FileStamp};
use crate::display_map::TabWidth;
use crate::editor::edit_tests::edit;
use crate::editor::gutter::Gutter;
use crate::editor::{BuiltRow, LineMark};
use crate::load::decode_all;
use crate::selection::{Selection, SelectionSet};
use crate::window::ViewSize;

const CODE: &str = "one\ntwo\nthree\nfour\n";

pub(super) fn visiting(path: &str, place: &str, text: &str) -> Buffer {
    let mut buffer = Buffer::visiting(path.into());
    load(&mut buffer, place, text);
    buffer
}

pub(super) fn load(buffer: &mut Buffer, place: &str, text: &str) {
    buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
    buffer.judge_secret(Some(&[PathBuf::from(place)]));
    buffer.set_baseline(Baseline {
        location: place.into(),
        file: Some(FileStamp {
            modified: std::time::SystemTime::UNIX_EPOCH,
            len: text.len() as u64,
            mode: 0o644,
            identity: None,
        }),
    });
}

/// An editor on `/w/a.rs`, 4 rows high.
pub(super) fn on_a() -> (Editor, BufferId) {
    let mut editor = Editor::with_buffer(visiting("/w/a.rs", "/w/a.rs", CODE));
    editor.set_view_size(ViewSize::new(4, 20));
    let id = editor.window().buffer();
    (editor, id)
}

/// Puts a cursor at each of `offsets`.
pub(super) fn cursors(editor: &mut Editor, offsets: &[usize]) {
    let set =
        SelectionSet::from_parts(offsets.iter().map(|at| Selection::at(*at)).collect(), 0).unwrap();
    editor.current_mut().0.selections = set;
}

pub(super) fn rows(editor: &Editor, id: BufferId) -> Vec<usize> {
    editor.buffer(id).unwrap().breakpoints().to_vec()
}

fn dots(editor: &Editor) -> Vec<bool> {
    let mut gutter = Gutter::default();
    editor.gutter_into(editor.tiled().0.id(), &editor.screen_now(), &mut gutter);
    let there = |mark: &Option<LineMark>| *mark == Some(LineMark::Breakpoint);
    gutter.marks().iter().map(there).collect()
}

/// The names of the files listed, and their lines.
fn lines(places: &ListedPlaces) -> Vec<(&str, Vec<usize>)> {
    (places.files.iter())
        .map(|file| (&*file.name, file.at.iter().map(|(line, _)| *line).collect()))
        .collect()
}

#[test]
fn a_breakpoint_is_set_on_each_cursor_s_line_that_has_none_and_then_all_go() {
    let (mut editor, id) = on_a();
    cursors(&mut editor, &[5]);
    editor.toggle_breakpoints().unwrap();
    assert_eq!(rows(&editor, id), [1]);
    // Two on line 1, one on line 2, one on line 3.
    cursors(&mut editor, &[0, 2, 5, 9]);
    editor.toggle_breakpoints().unwrap();
    assert_eq!(rows(&editor, id), [0, 1, 2]);
    editor.toggle_breakpoints().unwrap();
    assert!(rows(&editor, id).is_empty());
}

#[test]
fn only_a_loaded_file_takes_one() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", CODE));
    assert!(editor.toggle_breakpoints().is_err());
    let loading = editor.add_buffer(Buffer::visiting("/w/b.rs".into()));
    editor.show(loading);
    assert!(editor.toggle_breakpoints().is_err());
    let internal = editor.add_internal_buffer("*x*", crate::buffer::Mode::Fundamental);
    editor.show(internal);
    assert!(editor.toggle_breakpoints().is_err());
}

#[test]
fn the_sign_column_comes_with_the_first_breakpoint_and_goes_with_the_last() {
    let (mut editor, id) = on_a();
    assert_eq!(editor.tiled_regions().gutter.columns, 0);
    assert!(dots(&editor).is_empty());
    cursors(&mut editor, &[5]);
    editor.toggle_breakpoints().unwrap();
    assert!(editor.fit_gutter());
    assert_eq!(editor.tiled_regions().gutter.columns, 1);
    assert_eq!(dots(&editor), [false, true, false, false]);
    editor.apply_edits(id, &[edit(0..0, "zero\n")]).unwrap();
    assert_eq!(dots(&editor), [false, false, true, false]);
    assert_eq!(rows(&editor, id), [2]);
    editor.toggle_breakpoints().unwrap();
    assert!(editor.fit_gutter());
    assert_eq!(editor.tiled_regions().gutter.columns, 0);
}

#[test]
fn a_dot_is_on_a_wrapped_line_s_first_row() {
    let text = "word word word word word word\nk\n";
    let mut editor = Editor::with_buffer(visiting("/w/a.rs", "/w/a.rs", text));
    editor.set_view_size(ViewSize::new(4, 20));
    let id = editor.window().buffer();
    editor.toggle_breakpoints().unwrap();
    editor.fit_gutter();
    assert!(editor.set_wraps(id, true));
    crate::editor::wrap_tests::settle(&mut editor);
    assert_eq!(dots(&editor)[..3], [true, false, false]);
}

#[test]
fn a_closed_file_s_come_back_as_it_loads_on_their_lines_or_as_rings() {
    let (mut editor, id) = on_a();
    cursors(&mut editor, &[0, 15]);
    editor.toggle_breakpoints().unwrap();
    editor.kill_buffer(id);
    assert_eq!(
        lines(&editor.breakpoint_places(Path::new("/w"))),
        [("a.rs", vec![1, 4])]
    );
    let id = editor.add_buffer(Buffer::visiting("/w/a.rs".into()));
    editor.loaded(id);
    assert!(rows(&editor, id).is_empty(), "nothing is loaded yet");
    load(editor.buffer_mut(id).unwrap(), "/w/a.rs", "new\none\ntwo");
    editor.loaded(id);
    assert_eq!(rows(&editor, id), [1, 2]);
    assert_eq!(
        lines(&editor.breakpoint_places(Path::new("/w"))),
        [("a.rs", vec![2, 3])]
    );
    editor.show(id);
    // A ring with no program there, and its words at the cursor.
    let mut gutter = Gutter::default();
    editor.gutter_into(editor.tiled().0.id(), &editor.screen_now(), &mut gutter);
    let marks = &gutter.marks()[..3];
    assert_eq!(
        marks,
        [None, Some(LineMark::Breakpoint), Some(LineMark::NotPlaced)]
    );
    cursors(&mut editor, &[8]);
    let why = editor.breakpoint_not_placed_at_point();
    assert_eq!(why, Some("the line is not the one it was set on"));
}

#[test]
fn the_files_closed_first_are_forgotten_past_the_most() {
    let mut closed = ClosedBreakpoints::default();
    for n in 0..=MAX_CLOSED {
        let path = format!("/w/{n}.rs");
        let mut buffer = visiting(&path, &path, CODE);
        buffer.toggle_breakpoint(1);
        closed.keep(&mut buffer);
        closed.keep(&mut buffer);
    }
    assert_eq!(closed.files.len(), MAX_CLOSED);
    assert_eq!(closed.take(Path::new("/w/0.rs")), None);
    let one = closed.take(Path::new("/w/1.rs")).unwrap();
    assert_eq!(one.iter().map(|line| line.row).collect::<Vec<_>>(), [1]);
}

#[test]
fn a_project_s_are_listed_by_path_open_ones_first_and_secrets_counted() {
    let (mut editor, a) = on_a();
    let mut add = |path: &str, place: &str| {
        let mut buffer = visiting(path, place, CODE);
        buffer.toggle_breakpoint(2);
        editor.add_buffer(buffer)
    };
    let closed = add("/w/0.rs", "/w/0.rs");
    add("/v/b.rs", "/v/b.rs");
    add("/w/.env", "/w/.env");
    // Typed as another path, but there.
    add("/link/c.rs", "/w/c.rs");
    editor.kill_buffer(closed);
    editor.show(a);
    editor.toggle_breakpoints().unwrap();
    let places = editor.breakpoint_places(Path::new("/w"));
    let wanted = [
        ("/link/c.rs", vec![3]),
        ("a.rs", vec![1]),
        ("0.rs", vec![3]),
    ];
    assert_eq!(lines(&places), wanted);
    assert_eq!(places.left_out, 1);
    assert!(places.files[1].open.is_some() && places.files[2].open.is_none());
}

#[test]
fn the_list_opens_in_a_buffer_agents_do_not_read_and_is_made_again() {
    let (mut editor, a) = on_a();
    assert!(editor.list_breakpoints().is_err(), "none yet");
    editor.toggle_breakpoints().unwrap();
    editor.list_breakpoints().unwrap();
    let (_, list) = editor.current();
    assert!(list.name().starts_with("*breakpoints: "), "{}", list.name());
    assert!(list.withheld_from_agents());
    let asked = |editor: &mut Editor| {
        let search = editor.take_results_searches().pop().unwrap();
        lines(&search.places.unwrap()).len()
    };
    assert_eq!(asked(&mut editor), 1);
    let list = editor.window().buffer();
    editor.show(a);
    editor.toggle_breakpoints().unwrap();
    editor.show(list);
    editor.search_results_again().unwrap();
    assert_eq!(asked(&mut editor), 0, "an empty list");
}

#[test]
fn a_fold_shows_the_dots_of_what_it_hides_as_one() {
    let (mut editor, id) = on_a();
    cursors(&mut editor, &[5, 9]);
    editor.toggle_breakpoints().unwrap();
    editor.fit_gutter();
    assert!(editor.fold(id, 3..13, "…"));
    assert_eq!(dots(&editor)[..2], [true, false]);
}

#[test]
fn an_adapter_is_asked_for_the_rows_built_and_a_stop_is_shown_on_the_row_now() {
    let (mut editor, id) = on_a();
    let (w, a) = (Path::new("/w"), Path::new("/w/a.rs"));
    cursors(&mut editor, &[8]);
    editor.toggle_breakpoints().unwrap();
    assert_eq!(editor.breakpoints_changed(), 1);
    let sent = editor.breakpoints_as_built(w);
    assert!(sent[0].1[0].built.is_err(), "no text is kept: {sent:?}");
    assert_eq!(editor.line_since_built(a, 2), (2, false));

    let seen: Vec<_> = (editor.keep_built_texts(w).into_iter())
        .map(|file| {
            let state =
                DiskState::File(editor.buffer(id).unwrap().baseline().unwrap().file.unwrap());
            (file, state, state)
        })
        .collect();
    editor.built_files_seen(&seen);
    editor.apply_edits(id, &[edit(0..0, "new\n")]).unwrap();
    assert_eq!(rows(&editor, id), [3]);
    let (row, built, condition) = (3, Ok(2), None);
    let one = BuiltRow {
        row,
        built,
        condition,
    };
    assert_eq!(editor.breakpoints_as_built(w), [(a.to_owned(), vec![one])]);
    assert_eq!(editor.line_since_built(a, 2), (3, false));
    assert_eq!(editor.line_since_built(Path::new("/w/b.rs"), 2), (2, false));
    assert!(editor.breakpoints_as_built(Path::new("/v")).is_empty());
    // An edit moves a breakpoint and sets none.
    assert_eq!(editor.breakpoints_changed(), 1);
}

/// The rows with a condition, and it.
fn conditions(editor: &Editor, id: BufferId) -> Vec<(usize, String)> {
    let of = editor.buffer(id).unwrap().breakpoint_conditions().iter();
    of.map(|(row, of)| (*row, of.as_str().to_owned())).collect()
}

fn on(row: usize, text: &str) -> (usize, String) {
    (row, text.into())
}

#[test]
fn a_condition_is_for_each_cursor_s_line_and_goes_alone_or_with_its_breakpoint() {
    let (mut editor, id) = on_a();
    assert!(
        editor.set_breakpoint_conditions("  ").is_err(),
        "no breakpoint"
    );
    assert!(rows(&editor, id).is_empty());
    cursors(&mut editor, &[5]);
    editor.toggle_breakpoints().unwrap();
    cursors(&mut editor, &[5, 9]);
    editor.set_breakpoint_conditions(" i == 5 ").unwrap();
    assert_eq!(rows(&editor, id), [1, 2], "one is set where there is none");
    assert_eq!(conditions(&editor, id), [on(1, "i == 5"), on(2, "i == 5")]);
    assert_eq!(editor.breakpoints_changed(), 2);
    assert!(editor.set_breakpoint_conditions("a\nb").is_err());
    assert!(editor.set_breakpoint_conditions(&"x".repeat(1025)).is_err());
    assert_eq!(
        conditions(&editor, id).len(),
        2,
        "one refused changes nothing"
    );

    cursors(&mut editor, &[9]);
    editor.set_breakpoint_conditions("j").unwrap();
    let at = editor.breakpoint_condition_at_point().unwrap();
    assert_eq!(at.as_str(), "j");
    editor.set_breakpoint_conditions("").unwrap();
    assert_eq!(rows(&editor, id), [1, 2], "the breakpoint stays");
    assert_eq!(conditions(&editor, id), [on(1, "i == 5")]);
    assert!(editor.breakpoint_condition_at_point().is_none());

    cursors(&mut editor, &[5]);
    editor.toggle_breakpoints().unwrap();
    editor.toggle_breakpoints().unwrap();
    assert_eq!(rows(&editor, id), [1, 2]);
    assert!(conditions(&editor, id).is_empty(), "a new one has none");
}

#[test]
fn a_condition_comes_back_with_a_closed_file_and_stands_in_the_list() {
    let (mut editor, id) = on_a();
    cursors(&mut editor, &[5]);
    editor.set_breakpoint_conditions("i == 5").unwrap();
    let said = |editor: &Editor| -> Vec<_> {
        let places = editor.breakpoint_places(Path::new("/w"));
        places.files[0].said.clone()
    };
    let wanted = ListedMessage::new(Severity::Information, "if i == 5").unwrap();
    assert_eq!(said(&editor), [(2, wanted.clone())]);
    editor.kill_buffer(id);
    assert_eq!(said(&editor), [(2, wanted)]);
    let id = editor.add_buffer(Buffer::visiting("/w/a.rs".into()));
    load(editor.buffer_mut(id).unwrap(), "/w/a.rs", "new\none\ntwo\n");
    editor.loaded(id);
    assert_eq!(conditions(&editor, id), [on(2, "i == 5")]);
}
