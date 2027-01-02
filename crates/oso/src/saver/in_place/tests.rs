//! Writing a waited file in place, on a scratch directory that stands for the system's temporary one.
//!
//! Must not depend on: `app`, winit or the GPU.

use std::fs;
use std::io::{self, Write as _};
use std::os::unix::fs::{MetadataExt as _, symlink};
use std::path::{Path, PathBuf};

use oso_core::buffer::Replacement;
use oso_core::editor::{Editor, SaveJob};

use super::super::tests::{Scratch, visited};
use super::super::{SaveError, SaveReport, apply, run_with};
use super::{temporary_directories, write_among, write_text};

/// An editor whose buffer of `path` starts with `typed`, and the job of its save.
fn saving(path: &Path, typed: &str, waited: bool) -> (Editor, SaveJob) {
    let mut editor = Editor::with_buffer(visited(path));
    let id = editor.window().buffer();
    let waiting = waited.then(|| "*terminal*".to_owned());
    editor.buffer_mut(id).unwrap().set_waited_by(waiting);
    let edit = Replacement {
        range: 0..0,
        text: typed,
    };
    editor.apply_edits(id, &[edit]).unwrap();
    editor.start_save().unwrap();
    let job = editor.take_save_jobs().remove(0);
    (editor, job)
}

fn inode(path: &Path) -> u64 {
    fs::symlink_metadata(path).unwrap().ino()
}

/// How `job` goes below `directory`, by the words of its failure: `None` if it is not for here.
fn goes(job: &SaveJob, directory: &Path) -> Option<Result<(), SaveError>> {
    let written = write_among(job, &[directory.to_path_buf()], |file| {
        write_text(file, job)
    });
    written.map(|outcome| outcome.map(drop))
}

#[test]
fn the_same_file_holds_the_new_text_whether_longer_or_shorter() {
    for old in ["old\n", "a much longer text than what replaces it\n\n\n"] {
        let scratch = Scratch::new(&format!("in-place-{}", old.len()));
        let path = scratch.file("table", old.as_bytes());
        let before = inode(&path);
        let (_, job) = saving(&path, "new ", true);
        assert!(matches!(goes(&job, scratch.path()), Some(Ok(()))));
        assert_eq!(fs::read_to_string(&path).unwrap(), format!("new {old}"));
        assert_eq!(inode(&path), before);
        assert_eq!(scratch.names(), ["table"]);
    }
}

#[test]
fn a_text_cut_short_leaves_nothing_of_the_old_one() {
    let scratch = Scratch::new("in-place-short");
    let path = scratch.file("table", b"one\ntwo\nthree\n");
    let (mut editor, _) = saving(&path, "", true);
    let id = editor.window().buffer();
    editor.save_failed(id);
    let all = Replacement {
        range: 0..14,
        text: "x\n",
    };
    editor.apply_edits(id, &[all]).unwrap();
    editor.start_save().unwrap();
    let job = editor.take_save_jobs().remove(0);
    assert!(matches!(goes(&job, scratch.path()), Some(Ok(()))));
    assert_eq!(fs::read_to_string(&path).unwrap(), "x\n");
}

#[test]
fn only_a_waited_file_of_one_name_below_a_temporary_directory_is_written_so() {
    let scratch = Scratch::new("in-place-which");
    let path = scratch.file("table", b"old\n");
    let (_, unwaited) = saving(&path, "new ", false);
    assert!(goes(&unwaited, scratch.path()).is_none());
    let (_, elsewhere) = saving(&path, "new ", true);
    assert!(goes(&elsewhere, &scratch.path().join("other")).is_none());
    // A second name is another file's text too.
    fs::hard_link(&path, scratch.path().join("second")).unwrap();
    let (_, two) = saving(&path, "new ", true);
    assert!(goes(&two, scratch.path()).is_none());
    // One that is gone is made again, as any save does.
    fs::remove_file(scratch.path().join("second")).unwrap();
    let (_, gone) = saving(&path, "new ", true);
    fs::remove_file(&path).unwrap();
    assert!(goes(&gone, scratch.path()).is_none());
}

#[test]
fn a_name_switched_to_another_file_or_a_link_writes_nothing() {
    for link in [false, true] {
        let scratch = Scratch::new(&format!("in-place-switched-{link}"));
        let path = scratch.file("table", b"old\n");
        let (_, job) = saving(&path, "new ", true);
        // Of the same size, and as old.
        let other = scratch.file("other", b"his\n");
        let time = fs::metadata(&path).unwrap().modified().unwrap();
        let open = fs::File::options().write(true).open(&other).unwrap();
        open.set_modified(time).unwrap();
        fs::remove_file(&path).unwrap();
        if link {
            symlink(&other, &path).unwrap();
        } else {
            fs::rename(&other, &path).unwrap();
        }
        let ended = goes(&job, scratch.path());
        assert!(
            matches!(
                ended,
                Some(Err(SaveError::Conflict(_) | SaveError::Elsewhere))
            ),
            "{link}: {ended:?}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "his\n", "{link}");
    }
}

/// The name leads to the right file as it is looked at, and elsewhere as it is opened.
#[test]
fn a_name_switched_after_the_look_is_known_by_the_open_file() {
    for link in [false, true] {
        let scratch = Scratch::new(&format!("in-place-race-{link}"));
        let path = scratch.file("table", b"old\n");
        let (_, job) = saving(&path, "new ", true);
        let other = scratch.file("other", b"his\n");
        fs::remove_file(&path).unwrap();
        if link {
            symlink(&other, &path).unwrap();
        } else {
            fs::hard_link(&other, &path).unwrap();
        }
        let baseline = job.baseline.as_ref().unwrap();
        let ended = super::over(&job, baseline, |_| panic!("it was written"));
        assert!(ended.is_err(), "{link}");
        assert_eq!(fs::read_to_string(&other).unwrap(), "his\n", "{link}");
    }
}

#[test]
fn a_write_that_fails_half_way_says_so_and_the_buffer_keeps_its_text() {
    let scratch = Scratch::new("in-place-half");
    let path = scratch.file("table", b"old text\n");
    let (mut editor, job) = saving(&path, "new ", true);
    let id = editor.window().buffer();
    let directories = vec![PathBuf::from(scratch.path())];
    let report: SaveReport = run_with(job, |job| {
        let half = |mut file: &fs::File| {
            file.write_all(b"new")?;
            Err(io::Error::other("the disk is full"))
        };
        write_among(job, &directories, half).unwrap().map(Some)
    });
    assert!(report.failed());
    apply(&mut editor, report);
    let buffer = editor.buffer(id).unwrap();
    assert!(buffer.is_modified() && !buffer.is_saving());
    assert_eq!(buffer.text().to_string(), "new old text\n");
    let said = crate::commands::kept_messages(&editor);
    let last = said.last().unwrap();
    assert!(
        last.contains("the disk is full") && last.contains("half written"),
        "{last}"
    );
}

#[test]
fn the_systems_temporary_directories_are_real_places_below_the_root() {
    let directories = temporary_directories();
    assert!(!directories.is_empty());
    for directory in directories {
        assert_eq!(fs::canonicalize(&directory).unwrap(), directory);
        assert!(directory.parent().is_some());
    }
}
