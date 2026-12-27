//! The saves of the buffers a list of search results changed (ADR 0368): none makes a file that is
//! gone again, or writes through what was put in its place.
//!
//! Must not depend on: the list itself, or how its changes are placed.

use oso_core::buffer::DiskState;

use super::*;

/// A job as [`job`]'s, of a save that makes no file that is gone again.
fn job_if_there(path: &Path, text: &str) -> SaveJob {
    let mut editor = visit(path);
    let id = editor.window().buffer();
    let edit = Replacement {
        range: 0..usize::MAX,
        text,
    };
    editor.apply_edits(id, &[edit]).unwrap();
    editor.start_save_if_there(id).unwrap();
    editor.take_save_jobs().pop().unwrap()
}

#[test]
fn a_save_of_a_lists_change_never_makes_a_deleted_file_again() {
    let scratch = Scratch::new("gone-kept");
    let path = scratch.file("notes.txt", b"old\n");
    // There, it is written as any.
    assert_written(&run(job_if_there(&path, "new\n")));
    assert_eq!(fs::read(&path).unwrap(), b"new\n");
    // Gone before the write.
    let late = job_if_there(&path, "newer\n");
    fs::remove_file(&path).unwrap();
    let report = run(late);
    assert!(matches!(report.outcome, Err(SaveError::Gone)), "{report:?}");
    assert_eq!(report.why(), Some("not saved: the file is gone"));
    // Said by the save, and not again by the look at the file after it.
    let mut editor = visit(&scratch.file("other.txt", b"old\n"));
    let id = editor.window().buffer();
    fs::remove_file(scratch.0.join("other.txt")).unwrap();
    apply(
        &mut editor,
        SaveReport {
            buffer: id,
            ..report
        },
    );
    editor.message("the summary");
    editor.files_seen(&[(id, DiskState::Gone)], true, |_| false);
    let said = kept_messages(&editor);
    assert_eq!(said.last().unwrap(), "the summary", "{said:?}");
    assert!(scratch.names().is_empty());
    // Gone while the text was written: looked at again right before the rename.
    let path = scratch.file("notes.txt", b"old\n");
    let job = job_if_there(&path, "new\n");
    let prepared = prepare(&job).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(matches!(prepared.commit(&job), Err(SaveError::Gone)));
    assert!(scratch.names().is_empty());
    // Another made there meanwhile is kept.
    let path = scratch.file("notes.txt", b"old\n");
    let job = job_if_there(&path, "new\n");
    fs::remove_file(&path).unwrap();
    fs::write(&path, b"another's text\n").unwrap();
    assert_conflict(&run(job));
    assert_eq!(fs::read(&path).unwrap(), b"another's text\n");
}

#[cfg(unix)]
#[test]
fn a_save_of_a_lists_change_goes_through_no_link_or_directory_put_in_the_files_place() {
    let scratch = Scratch::new("list-swapped");
    let other = scratch.file("other.txt", b"other\n");
    for link in [true, false] {
        let path = scratch.file("notes.txt", b"old\n");
        let early = job_if_there(&path, "new\n");
        let late = job_if_there(&path, "new\n");
        let prepared = prepare(&late).unwrap();
        fs::remove_file(&path).unwrap();
        if link {
            std::os::unix::fs::symlink(&other, &path).unwrap();
        } else {
            fs::create_dir(&path).unwrap();
        }
        // Before the write, and between it and the rename.
        let refused = |error: &SaveError| match error {
            SaveError::Elsewhere => link,
            SaveError::Conflict(_) => !link,
            _ => false,
        };
        let report = run(early);
        assert!(report.outcome.as_ref().is_err_and(refused), "{report:?}");
        let committed = prepared.commit(&late);
        assert!(committed.as_ref().is_err_and(refused), "{link}");
        assert_eq!(fs::read(&other).unwrap(), b"other\n");
        if link {
            fs::remove_file(&path).unwrap();
        }
    }
}
