//! Tests of `RET` and `TAB` in a prompt that reads a path while the listing of the directory
//! typed has not come, and the rows shown are still the directory's before: no such row is ever
//! given or put in (ADR 0087, ADR 0096).
//!
//! Must not depend on: threads or the file system.

use super::*;
use crate::minibuffer::PromptError;
use NameKind::{Directory as D, File as F};

/// A prompt at `/p/d/`, listed, whose text is then replaced with `typed`, in one edit as when it
/// is typed faster than its listing comes. `/p` is listed too, with `d` and `d.save` in it.
fn retyped(typed: &str) -> Editor {
    let mut editor = Editor::default();
    editor
        .open_file_prompt("Find file:", "file", "/p/d/", PathBuf::from("/p/d"))
        .unwrap();
    assert_eq!(editor.take_file_requests(), [PathBuf::from("/p/d")]);
    editor.file_listed(
        PathBuf::from("/p"),
        names(&[("d", D), ("d.save", D)]),
        false,
    );
    editor.file_listed(
        PathBuf::from("/p/d"),
        names(&[("Makefile", F), ("sub", D), ("new.md.orig", F)]),
        false,
    );
    assert_eq!(rows(&editor).len(), 3);
    retype(&mut editor, typed);
    editor
}

fn retype(editor: &mut Editor, text: &str) {
    let id = editor.prompt().unwrap().buffer();
    let end = editor.buffer(id).unwrap().text().len();
    editor.apply_edits(id, &[edit(0..end, text)]).unwrap();
    editor.match_completion();
}

fn given(editor: &mut Editor) -> PathBuf {
    match editor.take_prompt_outcome() {
        Some(Outcome::Answered { text, .. }) => PathBuf::from(text),
        _ => panic!(
            "no answer; the prompt says {:?}",
            editor.prompt().map(|p| p.message())
        ),
    }
}

fn save_listed(editor: &mut Editor) {
    assert_eq!(editor.take_file_requests(), [PathBuf::from("/p/d.save")]);
    editor.file_listed(
        PathBuf::from("/p/d.save"),
        names(&[("Makefile", F), ("sub", D)]),
        false,
    );
}

#[test]
fn ret_on_a_name_the_directory_before_has_too_gives_the_path_typed() {
    let mut editor = retyped("/p/d.save/Makefile");
    editor.submit_prompt().unwrap();
    assert_eq!(given(&mut editor), Path::new("/p/d.save/Makefile"));
}

#[test]
fn ret_on_a_new_name_a_row_before_matches_gives_the_path_typed() {
    let mut editor = retyped("/p/d.save/new.md");
    editor.submit_prompt().unwrap();
    assert_eq!(given(&mut editor), Path::new("/p/d.save/new.md"));
}

#[test]
fn ret_never_goes_into_or_gives_a_directory_of_the_listing_before() {
    for typed in ["/p/d.save/sub", "/p/d.save/su"] {
        let mut editor = retyped(typed);
        editor.submit_prompt().unwrap();
        assert_eq!(given(&mut editor), Path::new(typed));
    }
}

#[test]
fn tab_puts_no_row_of_the_listing_before_in() {
    for typed in ["/p/d.save/Make", "/p/d.save/su", "/p/d.save/"] {
        let mut editor = retyped(typed);
        assert_eq!(editor.insert_completion(), Err(PromptError::Invalid));
        assert_eq!(answer(&editor), typed);
        // Once listed, it takes a row of the directory typed.
        save_listed(&mut editor);
        editor.insert_completion().unwrap();
        assert!(answer(&editor).starts_with("/p/d.save/"));
        assert_ne!(answer(&editor), typed);
    }
}

#[test]
fn a_directory_typed_is_given_though_a_row_was_moved_to_before_it() {
    let mut editor = retyped("/p/d/");
    editor.move_completion(1).unwrap();
    // Nothing is typed after the last `/` in either, so no match runs between them.
    retype(&mut editor, "/p/d.save/");
    assert!(editor.prompt().unwrap().candidates().unwrap().on_input());
    editor.submit_prompt().unwrap();
    assert_eq!(given(&mut editor), Path::new("/p/d.save/"));
}

#[test]
fn a_row_of_the_listing_before_moved_to_is_refused() {
    let mut editor = retyped("/p/d.save/");
    editor.move_completion(1).unwrap();
    assert_eq!(editor.submit_prompt(), Err(PromptError::Invalid));
    assert_eq!(editor.insert_completion(), Err(PromptError::Invalid));
    assert_eq!(answer(&editor), "/p/d.save/", "open, as it was");
    assert_eq!(editor.prompt().unwrap().message(), Some("Not listed yet"));
    // What is typed can still be given.
    editor.submit_typed().unwrap();
    assert_eq!(given(&mut editor), Path::new("/p/d.save/"));
}

#[test]
fn the_rows_are_awaited_until_the_directory_typed_is_listed() {
    for typed in ["/p/d.save/Makefile", "/p/d.save/new.md", "/p/d.save/"] {
        let mut editor = retyped(typed);
        assert!(editor.rows_awaited(), "{typed}");
        save_listed(&mut editor);
        assert!(!editor.rows_awaited(), "{typed}");
    }
    // Not for the last name alone, whose directory is listed.
    assert!(!retyped("/p/d/other").rows_awaited());
}

#[test]
fn a_directory_that_is_not_there_ends_the_wait_and_gives_the_path_typed() {
    let mut editor = retyped("/p/d.save/Makefile");
    editor.take_file_requests();
    editor.file_listed(PathBuf::from("/p/d.save"), None, false);
    assert!(!editor.rows_awaited());
    assert!(rows(&editor).is_empty());
    editor.submit_prompt().unwrap();
    assert_eq!(given(&mut editor), Path::new("/p/d.save/Makefile"));
}

#[test]
fn a_long_list_being_built_or_whose_build_failed_gives_no_row_before_it() {
    let many: Arc<[Name]> = (0..6000)
        .map(|index| Name {
            name: format!("Makefile-{index}"),
            kind: F,
        })
        .collect();
    for failed in [false, true] {
        let mut editor = retyped("/p/d.save/Makefile");
        editor.take_file_requests();
        editor.file_listed(PathBuf::from("/p/d.save"), Some(Arc::clone(&many)), false);
        assert!(editor.completion_pending(), "built on the worker");
        if failed {
            editor.completion_failed();
            assert!(!editor.completion_pending());
        }
        assert_eq!(editor.insert_completion(), Err(PromptError::Invalid));
        editor.submit_prompt().unwrap();
        assert_eq!(given(&mut editor), Path::new("/p/d.save/Makefile"));
    }
}

#[test]
fn a_list_whose_build_failed_is_built_again_as_more_is_typed() {
    let many: Arc<[Name]> = (0..6000)
        .map(|index| Name {
            name: format!("file-{index:04}"),
            kind: F,
        })
        .collect();
    let mut editor = retyped("/p/d.save/file-004");
    editor.take_file_requests();
    editor.file_listed(PathBuf::from("/p/d.save"), Some(many), false);
    editor.completion_failed();
    while editor.take_completion_job().is_some() {}
    typing(&mut editor, "2");
    for _ in 0..4 {
        let Some(job) = editor.take_completion_job() else {
            break;
        };
        if let Some(report) = job.run() {
            editor.completion_reported(report);
        }
    }
    assert!(!editor.completion_pending());
    assert_eq!(rows(&editor), ["file-0042"]);
    editor.submit_prompt().unwrap();
    assert_eq!(given(&mut editor), Path::new("/p/d.save/file-0042"));
}

#[test]
fn a_directory_prompt_takes_no_row_of_the_listing_before() {
    let mut editor = Editor::default();
    editor
        .open_directory_prompt("In directory:", "dir", "/p/d/", PathBuf::from("/p/d"))
        .unwrap();
    editor.take_file_requests();
    editor.file_listed(
        PathBuf::from("/p"),
        names(&[("d", D), ("d.save", D)]),
        false,
    );
    editor.file_listed(PathBuf::from("/p/d"), names(&[("sub", D)]), false);
    retype(&mut editor, "/p/d.save/su");
    assert!(editor.rows_awaited());
    assert_eq!(editor.insert_completion(), Err(PromptError::Invalid));
    assert_eq!(answer(&editor), "/p/d.save/su");
    save_listed(&mut editor);
    editor.insert_completion().unwrap();
    assert_eq!(answer(&editor), "/p/d.save/sub/");
}
