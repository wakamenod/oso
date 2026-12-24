//! Tests of the prompt that reads a path, with listings made up.
//!
//! Must not depend on: threads or the file system.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::super::edit_tests::edit;
use crate::complete::path::{Name, NameKind};
use crate::editor::Editor;
use crate::minibuffer::Outcome;

mod pending;
mod rows;

pub(super) fn names(entries: &[(&str, NameKind)]) -> Option<Arc<[Name]>> {
    Some(
        entries
            .iter()
            .map(|(name, kind)| Name {
                name: (*name).to_owned(),
                kind: *kind,
            })
            .collect(),
    )
}

/// An editor with a prompt for a path open at `~/`, home being `/home/me`, its listing given.
fn prompt() -> Editor {
    let mut editor = Editor::default();
    editor.set_home(Some(PathBuf::from("/home/me")));
    editor
        .open_file_prompt("Find file:", "file", "~/", PathBuf::from("/work"))
        .unwrap();
    assert_eq!(editor.take_file_requests(), [PathBuf::from("/home/me")]);
    assert!(editor.files_pending());
    use NameKind::{Directory as D, File as F};
    editor.file_listed(
        PathBuf::from("/home/me"),
        names(&[("notes", D), ("todo.md", F), (".config", D)]),
        false,
    );
    editor
}

pub(super) fn rows(editor: &Editor) -> Vec<String> {
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    candidates
        .shown(18)
        .map(|(_, candidate)| candidate.text().to_owned())
        .collect()
}

pub(super) fn answer(editor: &Editor) -> String {
    let id = editor.prompt().unwrap().buffer();
    editor.buffer(id).unwrap().text().to_string()
}

pub(super) fn typing(editor: &mut Editor, text: &str) {
    let id = editor.prompt().unwrap().buffer();
    let end = editor.buffer(id).unwrap().text().len();
    editor.apply_edits(id, &[edit(end..end, text)]).unwrap();
    editor.match_completion();
}

#[test]
fn a_listing_fills_the_list_without_hidden_names() {
    let editor = prompt();
    assert!(!editor.files_pending());
    assert_eq!(rows(&editor), ["notes/", "todo.md"]);
    assert_eq!(editor.file_directory(), Some(Path::new("/home/me")));
}

#[test]
fn the_last_segment_is_matched_and_a_new_directory_is_asked_for() {
    let mut editor = prompt();
    typing(&mut editor, "do");
    assert_eq!(rows(&editor), ["todo.md"], "the matcher over names only");
    typing(&mut editor, "/");
    assert_eq!(
        editor.take_file_requests(),
        Vec::<PathBuf>::new(),
        "no todo.md/ to list"
    );
}

#[test]
fn tab_puts_the_whole_path_in_and_ret_on_a_directory_goes_into_it() {
    let mut editor = prompt();
    // `~/` is selected, and `TAB` puts the first row in, as vertico's does.
    editor.insert_completion().unwrap();
    assert_eq!(answer(&editor), "~/notes/");
    assert_eq!(
        editor.take_file_requests(),
        [PathBuf::from("/home/me/notes")]
    );
    editor.file_listed(
        PathBuf::from("/home/me/notes"),
        names(&[("plan.md", NameKind::File)]),
        false,
    );
    assert_eq!(rows(&editor), ["plan.md"]);
    editor.move_completion(1).unwrap();
    editor.submit_prompt().unwrap();
    let Some(Outcome::Answered { text, .. }) = editor.take_prompt_outcome() else {
        panic!("answered");
    };
    assert_eq!(Path::new(&text), Path::new("/home/me/notes/plan.md"));
}

#[test]
fn ret_on_a_directory_goes_into_it_and_stays_open() {
    let mut editor = prompt();
    editor.move_completion(1).unwrap();
    editor.submit_prompt().unwrap();
    assert!(editor.prompt().is_some());
    assert_eq!(answer(&editor), "~/notes/");
}

#[test]
fn a_path_that_matches_nothing_is_given_as_typed() {
    let mut editor = prompt();
    typing(&mut editor, "new.md");
    assert!(rows(&editor).is_empty());
    editor.submit_prompt().unwrap();
    let Some(Outcome::Answered { text, .. }) = editor.take_prompt_outcome() else {
        panic!("answered");
    };
    assert_eq!(Path::new(&text), Path::new("/home/me/new.md"));
}

#[test]
fn m_ret_gives_what_is_typed_while_a_name_matches() {
    let mut editor = prompt();
    typing(&mut editor, "to");
    editor.submit_typed().unwrap();
    let Some(Outcome::Answered { text, .. }) = editor.take_prompt_outcome() else {
        panic!("answered");
    };
    assert_eq!(Path::new(&text), Path::new("/home/me/to"));
}

#[test]
fn a_directory_that_cannot_be_read_says_so_and_lists_nothing() {
    let mut editor = Editor::default();
    editor
        .open_file_prompt("Find file:", "file", "/locked/", PathBuf::from("/work"))
        .unwrap();
    // The directory it starts in is known, so the one above it needs no listing.
    assert_eq!(editor.take_file_requests(), [PathBuf::from("/locked")]);
    editor.file_listed(PathBuf::from("/locked"), None, false);
    assert!(rows(&editor).is_empty());
    assert_eq!(editor.prompt().unwrap().message(), Some("Cannot list it"));
}

#[test]
fn a_listing_after_the_prompt_closed_changes_nothing() {
    let mut editor = prompt();
    editor.quit();
    editor.file_listed(PathBuf::from("/home/me/notes"), names(&[]), false);
    assert!(editor.prompt().is_none());
    assert_eq!(editor.take_file_requests(), Vec::<PathBuf>::new());
}

/// Answers every listing the prompt asks for from `tree`, a listing cut short where `cut`.
fn serve(editor: &mut Editor, tree: &[(&str, &[(&str, NameKind)])], cut: bool) {
    for _ in 0..8 {
        let asked = editor.take_file_requests();
        if asked.is_empty() {
            return;
        }
        for directory in asked {
            let listed = tree
                .iter()
                .find(|(path, _)| Path::new(path) == directory)
                .and_then(|(_, entries)| names(entries));
            editor.file_listed(directory, listed, cut);
        }
    }
}

#[test]
fn only_the_name_is_matched_beside_the_directories_that_tell_rows_apart() {
    use NameKind::{Directory as D, File as F};
    let mut editor = Editor::default();
    editor
        .open_file_prompt("Find file:", "file", "/h/", PathBuf::from("/"))
        .unwrap();
    typing(&mut editor, "D/");
    let tree: &[(&str, &[(&str, NameKind)])] = &[
        ("/", &[("h", D)]),
        ("/h", &[("Desktop", D), ("Documents", D)]),
        ("/h/Desktop", &[("a.txt", F)]),
        ("/h/Documents", &[("b.md", F)]),
    ];
    serve(&mut editor, tree, false);
    assert_eq!(rows(&editor), ["b.md", "a.txt"], "shorter first");
    typing(&mut editor, "t");
    assert_eq!(
        rows(&editor),
        ["a.txt"],
        "not every row for the t of Desktop"
    );
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    assert_eq!(candidates.get(0).unwrap().annotation(), "Desktop/");
}

#[test]
fn a_listing_no_plan_waits_for_keeps_the_selection_where_it_is() {
    let mut editor = prompt();
    editor.move_completion(2).unwrap();
    editor.file_listed(PathBuf::from("/elsewhere"), names(&[]), false);
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    assert_eq!(
        candidates.selected_candidate().map(|c| c.text()),
        Some("todo.md")
    );
}

#[test]
fn a_question_over_the_prompt_keeps_it_open_for_its_listings() {
    let mut editor = prompt();
    editor.ask("Go on?", "keyboard-quit").unwrap();
    assert!(editor.file_prompt_open());
    assert!(!editor.files_pending());
}

#[test]
fn a_listing_cut_short_shows_in_the_count() {
    let mut editor = Editor::default();
    editor
        .open_file_prompt("Find file:", "file", "/big/", PathBuf::from("/"))
        .unwrap();
    let tree: &[(&str, &[(&str, NameKind)])] = &[
        ("/", &[("big", NameKind::Directory)]),
        ("/big", &[("a", NameKind::File)]),
    ];
    serve(&mut editor, tree, true);
    assert!(editor.files_cut());
}

pub(super) fn looked(word: &str, bytes: u64, directory: bool) -> crate::editor::Looked {
    crate::editor::Looked {
        word: word.to_owned(),
        bytes,
        directory,
        ..crate::editor::Looked::default()
    }
}

#[test]
fn the_rows_shown_are_looked_at_once_and_their_annotations_fill_in() {
    let mut editor = prompt();
    let asked = editor.take_file_looks();
    assert_eq!(
        asked,
        [(
            PathBuf::from("/home/me"),
            vec!["notes".to_owned(), "todo.md".to_owned()]
        )]
    );
    assert!(editor.take_file_looks().is_empty(), "once");
    editor.move_completion(2).unwrap();
    let home = Path::new("/home/me");
    editor.file_looked(
        home,
        vec![("todo.md".to_owned(), looked("another user's", 12, false))],
    );
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    let todo = candidates.get(1).unwrap();
    assert_eq!(todo.annotation(), "another user's");
    assert_eq!(
        candidates.selected_candidate().map(|c| c.text()),
        Some("todo.md"),
        "the selection stays"
    );
}

#[test]
fn a_link_looked_at_as_a_directory_is_gone_into() {
    let mut editor = Editor::default();
    editor
        .open_file_prompt("Find file:", "file", "/r/", PathBuf::from("/"))
        .unwrap();
    editor.take_file_requests();
    editor.file_listed(
        PathBuf::from("/r"),
        names(&[("to-dir", NameKind::Link)]),
        false,
    );
    editor.file_looked(
        Path::new("/r"),
        vec![("to-dir".to_owned(), looked("", 0, true))],
    );
    assert_eq!(
        rows(&editor),
        ["to-dir/"],
        "a link to a directory reads as one"
    );
    editor.move_completion(1).unwrap();
    editor.submit_prompt().unwrap();
    assert!(editor.prompt().is_some(), "went into it");
    assert_eq!(answer(&editor), "/r/to-dir/");
}

#[test]
fn a_file_a_look_found_large_is_remembered_so_opening_it_asks() {
    let mut editor = prompt();
    editor.move_completion(2).unwrap();
    let home = Path::new("/home/me");
    editor.file_looked(
        home,
        vec![("todo.md".to_owned(), looked("", 3 << 30, false))],
    );
    editor.submit_prompt().unwrap();
    assert_eq!(
        editor.large_file(Path::new("/home/me/todo.md")),
        Some(3 << 30)
    );
}

#[test]
fn a_buffer_that_loaded_the_file_another_has_is_found_by_its_identity() {
    use crate::buffer::{Baseline, Buffer, FileStamp};
    let stamp = FileStamp {
        modified: std::time::SystemTime::UNIX_EPOCH,
        len: 1,
        mode: 0o644,
        identity: Some((1, 42)),
    };
    let visiting = |path: &str| {
        let mut buffer = Buffer::visiting(PathBuf::from(path));
        buffer.finish_empty();
        buffer.set_baseline(Baseline {
            location: PathBuf::from(path),
            file: Some(stamp),
        });
        buffer
    };
    let mut editor = Editor::default();
    let first = editor.add_buffer(visiting("/a/notes.md"));
    let second = editor.add_buffer(visiting("/b/link.md"));
    assert_eq!(editor.visiting_same_file(second), Some(first));
    let third = editor.add_buffer(Buffer::from_text("other", ""));
    assert_eq!(editor.visiting_same_file(third), None, "no file");
    // An open the agent channel has not shown yet is left to its checks: it neither gives way
    // to the person's buffer nor is found as the one open, by its identity or its path.
    let mut agents = visiting("/c/again.md");
    agents.mark_opened_by_agent();
    agents.set_agent_pending(true);
    let agents = editor.add_buffer(agents);
    assert_eq!(editor.visiting_same_file(agents), None, "nothing dropped");
    editor.kill_buffer(first);
    assert_eq!(editor.visiting_same_file(second), None, "not found");
    editor.request_visit(PathBuf::from("/c/again.md"), 0);
    assert_eq!(editor.take_visits().len(), 1, "a load of its own");
    // Once the channel has shown it, it is the buffer of its file like any other.
    editor.buffer_mut(agents).unwrap().set_agent_pending(false);
    assert_eq!(editor.visiting_same_file(second), Some(agents));
    let count = editor.buffers().count();
    editor.request_visit(PathBuf::from("/c/again.md"), 0);
    assert!(editor.take_visits().is_empty(), "no second buffer");
    assert_eq!(editor.buffers().count(), count);
    assert_eq!(editor.window().buffer(), agents, "shown");
}

/// The answer the innermost prompt gave, which closed it.
fn answered(editor: &mut Editor) -> String {
    let Some(Outcome::Answered { text, .. }) = editor.take_prompt_outcome() else {
        panic!("answered");
    };
    text
}

#[test]
fn a_directory_typed_is_selected_so_ret_gives_it() {
    // As vertico's `vertico-preselect` `directory`: `C-x C-f RET` gives the directory (ADR 0141).
    let mut editor = prompt();
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    assert!(candidates.on_input(), "~/ is selected");
    assert_eq!(candidates.selected(), None);
    editor.submit_prompt().unwrap();
    let text = answered(&mut editor);
    assert_eq!(PathBuf::from(&text), Path::new("/home/me"));
    assert!(text.ends_with('/'), "{text}");
}

#[test]
fn a_name_typed_selects_the_first_match_and_deleting_it_the_directory_again() {
    let mut editor = prompt();
    typing(&mut editor, "do");
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    assert!(!candidates.on_input());
    assert_eq!(
        candidates.selected_candidate().map(|c| c.text()),
        Some("todo.md")
    );
    let id = editor.prompt().unwrap().buffer();
    let end = editor.buffer(id).unwrap().text().len();
    editor.apply_edits(id, &[edit(end - 2..end, "")]).unwrap();
    editor.match_completion();
    assert!(editor.prompt().unwrap().candidates().unwrap().on_input());
}

#[test]
fn c_n_from_the_directory_goes_to_its_first_name_and_c_p_back() {
    let mut editor = prompt();
    editor.move_completion(1).unwrap();
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    assert_eq!(
        candidates.selected_candidate().map(|c| c.text()),
        Some("notes/")
    );
    editor.move_completion(-1).unwrap();
    assert!(editor.prompt().unwrap().candidates().unwrap().on_input());
}

#[test]
fn a_directory_gone_into_is_selected_too() {
    let mut editor = prompt();
    editor.move_completion(1).unwrap();
    editor.submit_prompt().unwrap();
    assert_eq!(answer(&editor), "~/notes/");
    editor.take_file_requests();
    editor.file_listed(
        PathBuf::from("/home/me/notes"),
        names(&[("plan.md", NameKind::File)]),
        false,
    );
    assert!(editor.prompt().unwrap().candidates().unwrap().on_input());
    editor.submit_prompt().unwrap();
    assert_eq!(
        PathBuf::from(answered(&mut editor)),
        Path::new("/home/me/notes")
    );
}

#[test]
fn a_row_moved_to_stays_selected_when_the_listing_comes_again() {
    let mut editor = Editor::default();
    editor
        .open_file_prompt("Find file:", "file", "/r/", PathBuf::from("/"))
        .unwrap();
    editor.take_file_requests();
    use NameKind::File as F;
    editor.file_listed(PathBuf::from("/r"), names(&[("a", F), ("b", F)]), false);
    editor.move_completion(1).unwrap();
    // A listing that grows the list builds it anew, which would select `/r/` again.
    editor.file_listed(
        PathBuf::from("/r"),
        names(&[("a", F), ("b", F), ("c", F)]),
        false,
    );
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    assert_eq!(candidates.selected_candidate().map(|c| c.text()), Some("a"));
}

#[test]
fn a_file_named_with_dot_dot_is_given_with_none_as_find_file_expands_it() {
    // `C-x C-f` from a file's directory: `notes/../todo` names `~/todo.md`, which is visited
    // and kept in the recent files by that name (ADR 0148).
    use NameKind::File as F;
    let mut editor = prompt();
    typing(&mut editor, "notes/../to");
    serve(
        &mut editor,
        &[("/home/me/notes/..", &[("todo.md", F)])],
        false,
    );
    assert_eq!(rows(&editor).len(), 1);
    editor.submit_prompt().unwrap();
    assert_eq!(
        PathBuf::from(answered(&mut editor)),
        Path::new("/home/me/todo.md")
    );
    // A new file the same.
    let mut editor = prompt();
    typing(&mut editor, "./notes/../new.md");
    serve(&mut editor, &[("/home/me/notes/..", &[])], false);
    editor.submit_prompt().unwrap();
    assert_eq!(
        PathBuf::from(answered(&mut editor)),
        Path::new("/home/me/new.md")
    );
}

/// An editor with a prompt for a path, or a directory with `directory`, open at `/r/`, which
/// holds `entries`.
fn prompt_in_r(entries: &[(&str, NameKind)], directory: bool) -> Editor {
    let mut editor = Editor::default();
    let base = PathBuf::from("/");
    if directory {
        editor.open_directory_prompt("Dired:", "file", "/r/", base)
    } else {
        editor.open_file_prompt("Find file:", "file", "/r/", base)
    }
    .unwrap();
    editor.take_file_requests();
    editor.file_listed(PathBuf::from("/r"), names(entries), false);
    editor
}

#[test]
fn a_directory_named_whole_is_given_at_once_and_a_prefix_still_goes_into_it() {
    // As Emacs's `read-file-name` gives what is typed (ADR 0252): `C-x C-f` lists it.
    use NameKind::{Directory as D, File as F};
    let entries = [("sub", D), ("subway.md", F)];
    for directory in [false, true] {
        let mut editor = prompt_in_r(&entries, directory);
        typing(&mut editor, "sub");
        editor.submit_prompt().unwrap();
        let text = answered(&mut editor);
        assert_eq!(
            Path::new(&text),
            Path::new("/r/sub"),
            "directory prompt: {directory}"
        );
        assert!(text.ends_with('/'), "{text}");
    }
    // A prefix of its name selects it, and `RET` goes into it, as before.
    let mut editor = prompt_in_r(&entries, false);
    typing(&mut editor, "su");
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    assert_eq!(
        candidates.selected_candidate().map(|c| c.text()),
        Some("sub/")
    );
    editor.submit_prompt().unwrap();
    assert!(editor.prompt().is_some());
    assert_eq!(answer(&editor), "/r/sub/");
}

#[test]
fn a_row_moved_to_is_gone_into_though_the_name_is_typed_whole() {
    use NameKind::{Directory as D, File as F};
    let mut editor = prompt_in_r(&[("sub", D), ("subway.md", F)], false);
    typing(&mut editor, "sub");
    editor.move_completion(1).unwrap();
    editor.move_completion(-1).unwrap();
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    assert_eq!(
        candidates.selected_candidate().map(|c| c.text()),
        Some("sub/")
    );
    editor.submit_prompt().unwrap();
    assert!(editor.prompt().is_some(), "gone into");
    assert_eq!(answer(&editor), "/r/sub/");
}

#[test]
fn a_name_typed_whole_names_its_row_byte_for_byte() {
    use NameKind::{Directory as D, File as F};
    // The directory beside a file of its name and more is given, not the file.
    let mut editor = prompt_in_r(&[("notes.md", F), ("notes", D)], false);
    typing(&mut editor, "notes");
    editor.submit_prompt().unwrap();
    let text = answered(&mut editor);
    assert_eq!(Path::new(&text), Path::new("/r/notes"));
    assert!(text.ends_with('/'), "{text}");
    // The typed case decides: on a file system that ignores case, `Sub` still names no row
    // `sub/`, and is given as typed, which the file system finds.
    let mut editor = prompt_in_r(&[("sub", D)], false);
    typing(&mut editor, "Sub");
    editor.submit_prompt().unwrap();
    let text = answered(&mut editor);
    assert_eq!(Path::new(&text), Path::new("/r/Sub"));
    assert!(!text.ends_with('/'), "{text}");
}

#[test]
fn dot_and_dot_dot_give_the_directory_and_the_one_above() {
    use NameKind::{Directory as D, File as F};
    let entries = [(".git", D), (".env.example", F), ("a.md", F)];
    for (typed, given) in [(".", "/r"), ("..", "/")] {
        let mut editor = prompt_in_r(&entries, false);
        typing(&mut editor, typed);
        editor.submit_prompt().unwrap();
        let text = answered(&mut editor);
        assert_eq!(Path::new(&text), Path::new(given), "{typed}");
        assert!(text.ends_with('/'), "{typed}: {text}");
    }
    // A prompt for a directory gives it unexpanded, which the host cleans, as before.
    let mut editor = prompt_in_r(&entries, true);
    typing(&mut editor, ".");
    editor.submit_prompt().unwrap();
    let text = answered(&mut editor);
    assert!(text.ends_with('/'), "{text}");
    assert_eq!(Path::new(&text), Path::new("/r"));
}
