//! Tests of the list of projects (ADR 0197): the rows the host keeps, the current project
//! last, rows a scan adds as they come, each text once, stale scans, what `RET` gives and what
//! the count says.
//!
//! Must not depend on: threads or the file system.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use super::WalkEnd;
use crate::buffer::{Baseline, Buffer};
use crate::complete::Candidate;
use crate::editor::Editor;
use crate::editor::edit_tests::edit;
use crate::minibuffer::{Outcome, PromptError};
use crate::project::{Found, RootIdentity};

const LIST: &str = "projects";

/// An editor whose home is `/u`, showing `/u/src/oso/main.rs` in the project at
/// `/u/src/oso`, with `known` the rows the host keeps for the list.
fn in_project(known: &[&str]) -> Editor {
    let path = "/u/src/oso/main.rs";
    let mut buffer = Buffer::visiting(PathBuf::from(path));
    buffer.set_baseline(Baseline {
        location: PathBuf::from(path),
        file: None,
    });
    buffer.judge_secret(Some(&[PathBuf::from(path)]));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_home(Some(PathBuf::from("/u")));
    let id = editor.tiled().0.buffer();
    let found = Found {
        root: RootIdentity {
            path: PathBuf::from("/u/src/oso"),
            identity: Some(crate::project::DirIdentity::Device {
                device: 1,
                inode: 7,
            }),
        },
        worktree_of: None,
        checked_main: None,
    };
    editor.set_buffer_project(id, Some(found));
    editor.set_listed(LIST, rows_of(known).into());
    editor
}

fn rows_of(texts: &[&str]) -> Vec<Candidate> {
    texts
        .iter()
        .map(|&text| Candidate::new(text, "", ""))
        .collect()
}

/// An editor with the list open over `known`, and the generation of its scan.
fn listing(known: &[&str]) -> (Editor, u64) {
    let mut editor = in_project(known);
    editor
        .open_project_list(LIST, "Switch to project:", "project")
        .unwrap();
    let request = editor.take_project_scan().unwrap();
    (editor, request.generation)
}

/// The rows the input matches, in the order they show.
fn rows(editor: &Editor) -> Vec<String> {
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    (0..candidates.len())
        .map(|place| candidates.get(place).unwrap().text().to_owned())
        .collect()
}

fn selected(editor: &Editor) -> Option<String> {
    let candidates = editor.prompt()?.candidates()?;
    Some(candidates.selected_candidate()?.text().to_owned())
}

fn typing(editor: &mut Editor, text: &str) {
    let id = editor.prompt().unwrap().buffer();
    let end = editor.buffer(id).unwrap().text().len();
    editor.apply_edits(id, &[edit(end..end, text)]).unwrap();
    editor.match_completion();
}

#[test]
fn the_list_opens_with_the_hosts_rows_the_current_project_last_and_asks_for_one_scan() {
    let mut editor = in_project(&["~/src/oso", "~/src/app", "~/notes", "~/src/app"]);
    editor
        .open_project_list(LIST, "Switch to project:", "project")
        .unwrap();
    assert_eq!(editor.prompt().unwrap().label(), "Switch to project:");
    assert_eq!(rows(&editor), ["~/src/app", "~/notes", "~/src/oso"]);
    assert_eq!(selected(&editor).as_deref(), Some("~/src/app"));
    assert!(editor.files_pending(), "the count shows …");
    let request = editor.take_project_scan().unwrap();
    assert_eq!(request.live.load(Ordering::Relaxed), request.generation);
    assert!(editor.take_project_scan().is_none(), "asked once");
}

#[test]
fn rows_found_go_before_the_current_project_each_once() {
    let (mut editor, generation) = listing(&["~/src/app", "~/src/oso"]);
    editor.projects_scanned(generation, rows_of(&["~/src/b", "~/src/app", "~/a"]), None);
    assert_eq!(rows(&editor), ["~/src/app", "~/src/b", "~/a", "~/src/oso"]);
    editor.projects_scanned(generation, rows_of(&["~/src/oso", "~/c"]), None);
    assert_eq!(
        rows(&editor),
        ["~/src/app", "~/src/b", "~/a", "~/c", "~/src/oso"]
    );
    assert!(editor.files_pending());
    editor.projects_scanned(generation, Vec::new(), Some(WalkEnd { cut: false }));
    assert!(!editor.files_pending());
    assert!(!editor.files_cut());
}

#[test]
fn the_current_project_found_by_the_scan_goes_last() {
    let (mut editor, generation) = listing(&["~/src/app"]);
    assert_eq!(rows(&editor), ["~/src/app"]);
    editor.projects_scanned(generation, rows_of(&["~/src/oso", "~/b"]), None);
    assert_eq!(rows(&editor), ["~/src/app", "~/b", "~/src/oso"]);
    editor.projects_scanned(generation, rows_of(&["~/c"]), None);
    assert_eq!(rows(&editor), ["~/src/app", "~/b", "~/c", "~/src/oso"]);
}

#[test]
fn rows_found_match_the_input_and_keep_the_selection() {
    let (mut editor, generation) = listing(&["~/src/app", "~/notes", "~/src/oso"]);
    typing(&mut editor, "src");
    assert_eq!(rows(&editor), ["~/src/app", "~/src/oso"]);
    editor.move_completion(1).unwrap();
    assert_eq!(selected(&editor).as_deref(), Some("~/src/oso"));
    editor.projects_scanned(generation, rows_of(&["~/src/b", "~/docs"]), None);
    assert_eq!(rows(&editor), ["~/src/app", "~/src/b", "~/src/oso"]);
    assert_eq!(selected(&editor).as_deref(), Some("~/src/oso"));
}

#[test]
fn a_stale_scan_and_a_closed_prompt_are_dropped_and_stop_the_scan() {
    let (mut editor, old) = listing(&["~/a"]);
    editor.quit();
    editor
        .open_project_list(LIST, "Switch to project:", "project")
        .unwrap();
    let request = editor.take_project_scan().unwrap();
    assert!(request.generation > old);
    editor.projects_scanned(old, rows_of(&["~/stale"]), None);
    assert_eq!(
        rows(&editor),
        ["~/a"],
        "a scan not the newest list's is dropped"
    );
    editor.projects_scanned(request.generation, rows_of(&["~/new"]), None);
    assert_eq!(rows(&editor), ["~/a", "~/new"]);
    editor.quit();
    assert_ne!(request.live.load(Ordering::Relaxed), request.generation);
    editor.projects_scanned(request.generation, rows_of(&["~/late"]), None);
    assert!(editor.prompt().is_none());
}

#[test]
fn a_list_is_refused_while_one_is_open() {
    let (mut editor, _) = listing(&["~/a"]);
    assert_eq!(
        editor.open_project_list(LIST, "Switch to project:", "project"),
        Err(PromptError::Invalid)
    );
}

#[test]
fn ret_gives_the_rows_text_and_the_count_says_plus_at_the_limit() {
    let (mut editor, generation) = listing(&["~/src/app", "~/src/oso"]);
    editor.projects_scanned(
        generation,
        rows_of(&["/srv/x"]),
        Some(WalkEnd { cut: true }),
    );
    assert!(editor.files_cut());
    assert!(!editor.files_pending());
    editor.submit_prompt().unwrap();
    let Some(Outcome::Answered { text, .. }) = editor.take_prompt_outcome() else {
        panic!("answered");
    };
    assert_eq!(text, "~/src/app");
}

#[test]
fn ret_with_no_row_says_no_match() {
    let (mut editor, _) = listing(&[]);
    assert!(editor.submit_prompt().is_err());
    assert!(editor.prompt().is_some());
}

#[test]
fn a_row_found_again_gives_its_row_the_new_annotation() {
    let mut editor = in_project(&[]);
    editor.set_listed(LIST, vec![Candidate::new("~/a", "", "open")].into());
    editor
        .open_project_list(LIST, "Switch to project:", "project")
        .unwrap();
    let generation = editor.take_project_scan().unwrap().generation;
    editor.projects_scanned(generation, vec![Candidate::new("~/a", "", "")], None);
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    assert_eq!(candidates.total(), 1, "listed once");
    assert_eq!(candidates.get(0).unwrap().annotation(), "");
}

#[test]
fn opened_empty_the_first_row_stays_selected_as_rows_come_before_the_current_one() {
    let (mut editor, generation) = listing(&[]);
    editor.projects_scanned(generation, rows_of(&["~/src/oso"]), None);
    assert_eq!(selected(&editor).as_deref(), Some("~/src/oso"));
    editor.projects_scanned(generation, rows_of(&["~/a", "~/b"]), None);
    assert_eq!(rows(&editor), ["~/a", "~/b", "~/src/oso"]);
    assert_eq!(
        selected(&editor).as_deref(),
        Some("~/a"),
        "RET goes to another project"
    );
}
