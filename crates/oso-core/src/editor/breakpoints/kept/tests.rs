//! Tests of what the host is given to keep and what it gives back (ADR 0371).
//!
//! Must not depend on: the host's threads or files.

use super::super::tests::{self, cursors, load, rows};
use super::*;
use crate::buffer::BufferId;
use crate::editor::ResultLine;
use crate::editor::edit_tests::edit;
use crate::editor::results::tests::{asked, page};

const CODE: &str = "one\ntwo\nthree\nfour\n";

/// `path`, which begins with `/`, as an absolute one here: only a file at such a path is kept.
fn at(path: &str) -> String {
    let drive = if cfg!(windows) { "C:" } else { "" };
    format!("{drive}{path}")
}

fn visiting(path: &str, place: &str, text: &str) -> Buffer {
    tests::visiting(&at(path), &at(place), text)
}

/// An editor on `/w/a.rs`.
fn on_a() -> (Editor, BufferId) {
    let editor = Editor::with_buffer(visiting("/w/a.rs", "/w/a.rs", CODE));
    let id = editor.window().buffer();
    (editor, id)
}

/// What changed, each file with its rows, from 1.
fn changed(editor: &mut Editor) -> Vec<(PathBuf, Vec<usize>)> {
    (editor.take_changed_breakpoints().iter())
        .map(|one| {
            let rows = one.lines().iter().map(|line| line.row + 1).collect();
            (one.path().to_path_buf(), rows)
        })
        .collect()
}

fn one(path: &str, rows: &[usize]) -> Vec<(PathBuf, Vec<usize>)> {
    vec![(at(path).into(), rows.to_vec())]
}

fn lines_of(text: &str, rows: &[usize]) -> Vec<KeptLine> {
    let mut points = Breakpoints::default();
    for row in rows {
        points.toggle(*row);
    }
    points.kept(&Rope::from(text))
}

fn reopen(editor: &mut Editor, path: &str, text: &str) -> BufferId {
    let path = at(path);
    let id = editor.add_buffer(Buffer::visiting(path.clone().into()));
    load(editor.buffer_mut(id).unwrap(), &path, text);
    editor.loaded(id);
    id
}

#[test]
fn the_host_is_told_of_each_change_once_and_of_edits_only_where_there_are_breakpoints() {
    let (mut editor, id) = on_a();
    assert_eq!(changed(&mut editor), []);
    editor.apply_edits(id, &[edit(0..0, "new\n")]).unwrap();
    assert_eq!(changed(&mut editor), [], "a file with none");
    cursors(&mut editor, &[4]);
    editor.toggle_breakpoints().unwrap();
    assert_eq!(changed(&mut editor), one("/w/a.rs", &[2]));
    assert_eq!(changed(&mut editor), []);
    // Its row stays and the text of its line changes, so the mark does.
    let mark = |editor: &mut Editor| editor.take_changed_breakpoints()[0].lines()[0].mark;
    editor.apply_edits(id, &[edit(4..4, "x")]).unwrap();
    let first = mark(&mut editor);
    editor.apply_edits(id, &[edit(4..4, "y")]).unwrap();
    assert_ne!(first, mark(&mut editor));
    editor.toggle_breakpoints().unwrap();
    assert_eq!(changed(&mut editor), one("/w/a.rs", &[]));
}

#[test]
fn a_file_closed_right_after_is_told_of_and_one_that_may_hold_secrets_never() {
    let (mut editor, id) = on_a();
    editor.toggle_breakpoints().unwrap();
    editor.kill_buffer(id);
    assert_eq!(changed(&mut editor), one("/w/a.rs", &[1]));
    for (path, place) in [("/w/.env", "/w/.env"), ("/w/plain", "/w/.env")] {
        let mut secret = visiting(path, place, CODE);
        secret.toggle_breakpoint(1);
        secret.toggle_breakpoint(2);
        let id = editor.add_buffer(secret);
        assert_eq!(changed(&mut editor), [], "{path}");
        editor.kill_buffer(id);
        assert_eq!(changed(&mut editor), [], "{path}");
        // Taken away in the list, one of the two.
        let closed = &mut editor.closed_breakpoints;
        closed.delete(Path::new(&at(path)), 1).unwrap();
        assert_eq!(changed(&mut editor), [], "{path}");
    }
}

#[test]
fn what_was_read_goes_to_the_files_open_and_waits_for_the_others() {
    let (mut editor, a) = on_a();
    let mine = editor.add_buffer(visiting("/w/mine.rs", "/w/mine.rs", CODE));
    editor.buffer_mut(mine).unwrap().toggle_breakpoint(0);
    editor.remember_breakpoints(vec![
        (at("/w/a.rs").into(), lines_of("two\nthree", &[0])),
        (at("/w/mine.rs").into(), lines_of(CODE, &[3])),
        (at("/w/later.rs").into(), lines_of(CODE, &[2])),
        (at("/w/gone.rs").into(), Vec::new()),
    ]);
    assert_eq!(rows(&editor, a), [1], "found on its line");
    assert_eq!(rows(&editor, mine), [0], "set here before the read");
    let places = editor.breakpoint_places(Path::new(&at("/w")));
    assert_eq!(places.files.len(), 3);
    let later = reopen(&mut editor, "/w/later.rs", "new\none\ntwo\nthree\n");
    assert_eq!(rows(&editor, later), [3]);
}

#[test]
fn the_files_closed_here_stay_past_the_most_and_the_newest_read_fill_the_rest() {
    let (mut editor, id) = on_a();
    editor.toggle_breakpoints().unwrap();
    editor.kill_buffer(id);
    let read = (0..=MAX_CLOSED).map(|n| (at(&format!("/w/{n}.rs")).into(), lines_of(CODE, &[1])));
    editor.remember_breakpoints(read.collect());
    let files = &editor.closed_breakpoints.files;
    assert_eq!(files.len(), MAX_CLOSED);
    assert_eq!(files.last().unwrap().path, Path::new(&at("/w/a.rs")));
    assert_eq!(files[MAX_CLOSED - 2].path, Path::new(&at("/w/0.rs")));
}

/// Fills in the list asked for, as the host does.
fn fill(editor: &mut Editor) {
    let search = asked(editor);
    let lines = (search.places.iter().flat_map(|places| &places.files))
        .flat_map(|file| {
            let line = |(line, _): &(usize, _)| {
                let text = CODE.lines().nth(line - 1).unwrap();
                ResultLine::new(file.name.clone(), *line, text.as_bytes(), 0..0, false)
            };
            file.at.iter().map(line)
        })
        .collect();
    let page = page(&search, lines);
    editor.results_found(search.buffer, search.generation, page);
}

/// The list of breakpoints at the cursor's line `row`, as the host fills it in.
fn list_at(editor: &mut Editor, row: usize) {
    editor.list_breakpoints().unwrap();
    fill(editor);
    let at = editor.current().1.text().line_start(row);
    cursors(editor, &[at]);
}

#[test]
fn one_is_taken_away_in_the_list_open_or_closed() {
    let (mut editor, a) = on_a();
    cursors(&mut editor, &[0, 5]);
    editor.toggle_breakpoints().unwrap();
    assert!(editor.delete_listed_breakpoint().is_err(), "in a file");
    let mut b = visiting("/w/b.rs", "/w/b.rs", CODE);
    b.toggle_breakpoint(2);
    let b = editor.add_buffer(b);
    editor.kill_buffer(b);
    changed(&mut editor);
    let times = editor.breakpoints_changed();

    // A heading, one line of each breakpoint, a blank line, and the next.
    list_at(&mut editor, 0);
    let text = editor.current().1.text().to_string();
    assert_eq!(
        editor.delete_listed_breakpoint(),
        Err("No breakpoint on this line"),
        "{text}"
    );
    let row_of = |text: &str, wanted: &str| {
        text.lines()
            .position(|line| line.contains(wanted))
            .unwrap_or_else(|| panic!("{text}"))
    };
    let two = editor.current().1.text().line_start(row_of(&text, "two"));
    cursors(&mut editor, &[two]);
    editor.delete_listed_breakpoint().unwrap();
    assert_eq!(rows(&editor, a), [0]);
    assert_eq!(changed(&mut editor), one("/w/a.rs", &[1]));
    assert_eq!(
        editor.breakpoints_changed(),
        times + 1,
        "a debugger is told"
    );

    fill(&mut editor);
    let last = editor.current().1.text().line_count();
    let at = (0..last).rev().find(|row| {
        let start = editor.current().1.text().line_start(*row);
        cursors(&mut editor, &[start]);
        editor
            .listed_breakpoint()
            .is_ok_and(|(path, _)| path == Path::new(&at("/w/b.rs")))
    });
    assert!(at.is_some());
    editor.delete_listed_breakpoint().unwrap();
    assert_eq!(changed(&mut editor), one("/w/b.rs", &[]));
    assert!(editor.closed_breakpoints.files.is_empty());
}

#[test]
fn none_is_taken_away_in_a_file_that_is_being_read_again() {
    let (mut editor, a) = on_a();
    cursors(&mut editor, &[5]);
    editor.toggle_breakpoints().unwrap();
    list_at(&mut editor, 0);
    let text = editor.current().1.text().to_string();
    let row = text.lines().position(|line| line.contains("two")).unwrap();
    let at = editor.current().1.text().line_start(row);
    cursors(&mut editor, &[at]);
    let part = crate::load::LoadSnapshot {
        done: false,
        ..crate::load::decode_all(b"x", crate::display_map::TabWidth::default())
    };
    editor.buffer_mut(a).unwrap().apply_load(part);
    assert_eq!(editor.delete_listed_breakpoint(), Err(super::super::LOADS));
    // Killed before the rest came: kept as it was set.
    let was = rows(&editor, a);
    editor.kill_buffer(a);
    let kept = &editor.closed_breakpoints.files[0].lines;
    assert_eq!(kept.iter().map(|line| line.row).collect::<Vec<_>>(), was);
    assert!(kept[0].mark.is_some());
}
