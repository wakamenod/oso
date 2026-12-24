//! Tests of how tall a completion's float is (ADR 0076, as amended): as tall as its rows, with
//! its top and the answer where they are, and steady while a list is on its way.
//!
//! Must not depend on: threads or the file system; listings are made up.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::CompletionStyle;
use crate::complete::{Candidate, Name, NameKind, ROWS};
use crate::editor::Editor;
use crate::editor::edit_tests::edit;
use crate::frame::{CellRect, FrameSize};

fn editor() -> Editor {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 42,
        columns: 120,
    });
    editor
}

/// Puts `text` in the answer in place of what is there.
fn answer(editor: &mut Editor, text: &str) {
    let id = editor.prompt().unwrap().buffer();
    let end = editor.buffer(id).unwrap().text().len();
    editor.apply_edits(id, &[edit(0..end, text)]).unwrap();
    editor.match_completion();
}

/// The float's cells, its answer's cells and its rows of candidates.
fn float(editor: &Editor) -> (CellRect, CellRect, usize) {
    let regions = &editor.prompt_layout().unwrap().regions;
    (regions.outer, regions.inner, regions.candidates.rows)
}

fn rows(editor: &Editor) -> usize {
    float(editor).2
}

fn names(count: usize) -> Option<Arc<[Name]>> {
    Some(
        (0..count)
            .map(|index| Name {
                name: format!("file-{index:04}.txt"),
                kind: NameKind::File,
            })
            .collect(),
    )
}

/// Commands `a-0` to `a-19`, `b-0` to `b-2` and `c`.
fn commands() -> Arc<[Candidate]> {
    let a = (0..20).map(|n| format!("a-{n}"));
    let b = (0..3).map(|n| format!("b-{n}"));
    (a.chain(b).chain(["c".to_owned()]))
        .map(|name| Candidate::new(name, "", ""))
        .collect()
}

#[test]
fn the_float_is_as_tall_as_what_matches_and_neither_its_top_nor_the_answer_moves() {
    let mut editor = editor();
    editor
        .open_completion("M-x", "command", commands())
        .unwrap();
    let (full, inner, shown) = float(&editor);
    let around = 1 + crate::frame::ROOM_ROWS;
    assert_eq!(
        (shown, full.rows),
        (ROWS, ROWS + around),
        "the keys' row and the room"
    );
    for (text, want) in [
        ("^b-", 3),
        ("^c", 1),
        ("nothing", 0),
        ("^b-", 3),
        ("", ROWS),
    ] {
        answer(&mut editor, text);
        let (outer, answer, shown) = float(&editor);
        assert_eq!((shown, outer.rows), (want, want + around), "{text:?}");
        assert_eq!(answer, inner, "{text:?}: the answer stays");
        assert_eq!(
            CellRect { rows: 0, ..outer },
            CellRect { rows: 0, ..full },
            "{text:?}: so do the top and the sides"
        );
    }
}

#[test]
fn the_titles_of_groups_take_rows_too() {
    let mut editor = editor();
    let items = vec![
        Candidate::new("one", "", "").in_group("First"),
        Candidate::new("two", "", "").in_group("First"),
        Candidate::new("three", "", "").in_group("Second"),
    ];
    let style = CompletionStyle {
        given_order: true,
        ..CompletionStyle::default()
    };
    editor
        .open_completion_as("Go to", "go", items.into(), style)
        .unwrap();
    assert_eq!(rows(&editor), 5);
}

#[test]
fn a_list_with_a_preview_beside_it_is_full_while_anything_matches() {
    let mut editor = editor();
    let style = CompletionStyle {
        preview: true,
        ..CompletionStyle::default()
    };
    editor
        .open_completion_as("Mark", "mark", commands(), style)
        .unwrap();
    answer(&mut editor, "^c");
    assert_eq!(rows(&editor), ROWS);
    answer(&mut editor, "nothing");
    assert_eq!(rows(&editor), 0, "there is nothing to preview");
}

#[test]
fn a_list_on_its_way_keeps_the_rows_it_had() {
    let mut editor = editor();
    let directory = |name: &str| Name {
        name: name.to_owned(),
        kind: NameKind::Directory,
    };
    let root: Option<Arc<[Name]>> = Some([directory("a"), directory("b")].into());
    editor
        .open_file_prompt("Find file:", "file", "/a/", PathBuf::from("/"))
        .unwrap();
    assert_eq!(rows(&editor), 0, "no empty rows before the first listing");
    let list = |editor: &mut Editor, count| {
        // A directory not heard of yet is asked for once the one that holds it is listed.
        loop {
            let asked = editor.take_file_requests();
            if asked.is_empty() {
                break;
            }
            assert!(editor.files_pending());
            for directory in asked {
                let found = if directory == Path::new("/") {
                    root.clone()
                } else {
                    names(count)
                };
                editor.file_listed(directory, found, false);
            }
        }
        assert!(!editor.files_pending());
    };
    list(&mut editor, 3);
    assert_eq!(rows(&editor), 3);
    // Another directory's listing is asked for: the float waits as it was, then fits it.
    answer(&mut editor, "/b/");
    assert_eq!(rows(&editor), 3);
    list(&mut editor, 7);
    assert_eq!(rows(&editor), 7);
}

#[test]
fn a_list_that_comes_in_parts_only_grows_until_it_ends() {
    let mut editor = editor();
    editor
        .open_project_files(PathBuf::from("/work"), "work", "project-file")
        .unwrap();
    let generation = editor.take_walk_request().unwrap().generation;
    let paths = |from: usize, to: usize| (from..to).map(|n| format!("{n}.rs").into()).collect();
    editor.files_walked(generation, paths(0, 6), None);
    assert_eq!(rows(&editor), 6);
    answer(&mut editor, "0");
    assert_eq!(rows(&editor), 6, "the walk goes on");
    let end = crate::editor::WalkEnd { cut: false };
    editor.files_walked(generation, paths(6, 11), Some(end));
    assert_eq!(rows(&editor), 2, "it ended: 0.rs and 10.rs");
}

#[test]
fn a_list_a_worker_matches_keeps_its_rows_until_the_answer() {
    let mut editor = editor();
    let items = (0..6000)
        .map(|n| Candidate::new(format!("item-{n:04}"), "", ""))
        .collect();
    editor.open_completion("Item", "item", items).unwrap();
    while let Some(job) = editor.take_completion_job() {
        if let Some(done) = job.run() {
            editor.completion_reported(done);
        }
    }
    assert_eq!(rows(&editor), ROWS);
    answer(&mut editor, "item-0007");
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    assert!(candidates.pending(), "a worker matches it");
    assert_eq!(rows(&editor), ROWS);
    while let Some(job) = editor.take_completion_job() {
        if let Some(done) = job.run() {
            editor.completion_reported(done);
        }
    }
    assert_eq!(rows(&editor), 1);
}

#[test]
fn a_frame_made_shorter_cuts_the_list_and_a_taller_one_gives_it_back() {
    let mut editor = editor();
    editor
        .open_completion("M-x", "command", commands())
        .unwrap();
    for (frame, want) in [(12, 9), (42, ROWS)] {
        editor.set_frame_size(FrameSize {
            rows: frame,
            columns: 120,
        });
        assert_eq!(rows(&editor), want, "{frame} rows");
    }
}
