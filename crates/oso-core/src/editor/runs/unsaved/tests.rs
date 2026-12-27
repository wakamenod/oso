//! Tests of the unsaved files of a run's root (ADR 0361).
//!
//! Must not depend on: files; the saves end where a test says.

use std::path::{Path, PathBuf};

use super::RunUnsaved;
use crate::buffer::{Buffer, BufferId, FileStamp, Replacement};
use crate::editor::Editor;
use crate::project::{Found, RootIdentity};

/// Opens `path`, of the project at `project` if it is in one, with an unsaved edit.
fn open(editor: &mut Editor, path: &str, project: Option<&str>) -> BufferId {
    let mut buffer = Buffer::visiting(PathBuf::from(path));
    buffer.finish_empty();
    let id = editor.add_buffer(buffer);
    if let Some(root) = project {
        let found = Found {
            root: RootIdentity {
                path: root.into(),
                identity: None,
            },
            worktree_of: None,
            checked_main: None,
        };
        editor.set_buffer_project(id, Some(found));
    }
    edit(editor, id);
    id
}

fn edit(editor: &mut Editor, id: BufferId) {
    let one = Replacement {
        range: 0..0,
        text: "x",
    };
    editor.apply_edits(id, &[one]).unwrap();
}

/// Ends the save of `id` well.
fn saved(editor: &mut Editor, id: BufferId) {
    let content = (editor.take_save_jobs().iter())
        .find(|job| job.buffer == id)
        .map(|job| job.content)
        .unwrap();
    editor.save_finished(id, content, stamp());
}

fn stamp() -> FileStamp {
    FileStamp {
        modified: std::time::SystemTime::UNIX_EPOCH,
        len: 1,
        mode: 0,
        identity: None,
    }
}

fn files(files: &[BufferId]) -> RunUnsaved {
    RunUnsaved {
        saving: false,
        files: files.to_vec(),
    }
}

const SHOP: &str = "/work/shop";

#[test]
fn a_root_s_files_are_its_project_s_and_no_worktree_s_under_it() {
    let mut editor = Editor::default();
    let scratch = editor.window().buffer();
    edit(&mut editor, scratch);
    let one = open(&mut editor, "/work/shop/a.rs", Some(SHOP));
    let tree = "/work/shop/.trees/fix";
    let other = open(&mut editor, "/work/shop/.trees/fix/a.rs", Some(tree));
    let alone = open(&mut editor, "/notes/x/a.txt", None);
    assert_eq!(editor.run_unsaved(Path::new(SHOP)), files(&[one]));
    assert_eq!(editor.run_unsaved(Path::new(tree)), files(&[other]));
    // In no project, all that is under the directory, and no directory of a like name.
    assert_eq!(editor.run_unsaved(Path::new("/notes")), files(&[alone]));
    assert_eq!(editor.run_unsaved(Path::new("/note")), files(&[]));
}

#[test]
fn a_file_that_is_being_saved_is_waited_for() {
    let mut editor = Editor::default();
    let id = open(&mut editor, "/work/shop/a.rs", Some(SHOP));
    editor.start_save_of(id).unwrap();
    let unsaved = editor.run_unsaved(Path::new(SHOP));
    assert_eq!((unsaved.saving, unsaved.files), (true, vec![]));
    saved(&mut editor, id);
    assert_eq!(editor.run_unsaved(Path::new(SHOP)), files(&[]));
}

#[test]
fn the_saves_before_a_run_are_told_of_once_all_have_ended() {
    let mut editor = Editor::default();
    let root = Path::new(SHOP);
    let one = open(&mut editor, "/work/shop/a.rs", Some(SHOP));
    let two = open(&mut editor, "/work/shop/b.rs", Some(SHOP));
    editor.save_for_run(root);
    let jobs = editor.take_save_jobs();
    assert_eq!(jobs.len(), 2);
    assert_eq!(editor.run_saved(root), None);
    editor.save_finished(one, jobs[0].content, stamp());
    assert_eq!(editor.run_saved(root), None);
    // One typed in since is saved as it was when the person agreed.
    edit(&mut editor, one);
    editor.save_finished(two, jobs[1].content, stamp());
    assert_eq!(editor.run_saved(root), Some(vec![]));
    assert_eq!(editor.run_saved(root), None, "told once");
}

#[test]
fn a_save_that_failed_and_a_file_changed_on_disk_are_told_of() {
    let mut editor = Editor::default();
    let root = Path::new(SHOP);
    let one = open(&mut editor, "/work/shop/a.rs", Some(SHOP));
    let two = open(&mut editor, "/work/shop/b.rs", Some(SHOP));
    // An earlier save found it changed: it is not saved over.
    editor.start_save_of(two).unwrap();
    editor.save_failed(two);
    editor.file_changed_on_disk(two);
    editor.may_save_over(two, stamp());
    drop(editor.take_save_jobs());
    editor.save_for_run(root);
    let jobs: Vec<BufferId> = (editor.take_save_jobs().iter())
        .map(|job| job.buffer)
        .collect();
    assert_eq!(jobs, [one]);
    editor.save_failed(one);
    assert_eq!(editor.run_saved(root), Some(vec![two, one]));
}
