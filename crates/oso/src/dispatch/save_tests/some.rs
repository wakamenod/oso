//! Scenario tests of `C-x s`, with its keys: what it asks about each file, and what it says at
//! the end.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::path::PathBuf;

use oso_core::buffer::BufferId;

use super::*;
use crate::saver::tests::visited;

/// Files `a.txt`, `b.txt` and so on for `texts`, each open with an `x` typed at its start.
fn edited(scratch: &Scratch, texts: &[&str]) -> (Dispatcher, Editor, Vec<(BufferId, PathBuf)>) {
    let mut editor = Editor::default();
    let files = (('a'..).zip(texts))
        .map(|(name, text)| {
            let path = scratch.file(&format!("{name}.txt"), text.as_bytes());
            let id = open(&mut editor, &path);
            (id, path)
        })
        .collect();
    (Dispatcher::new(), editor, files)
}

/// Opens `path` in `editor`, and types an `x`.
fn open(editor: &mut Editor, path: &Path) -> BufferId {
    let id = editor.add_buffer(visited(path));
    let one = oso_core::buffer::Replacement {
        range: 0..0,
        text: "x",
    };
    editor.apply_edits(id, &[one]).unwrap();
    id
}

fn read(files: &[(BufferId, PathBuf)]) -> Vec<String> {
    (files.iter())
        .map(|(_, path)| fs::read_to_string(path).unwrap())
        .collect()
}

#[test]
fn each_file_is_asked_about_and_the_end_says_how_many() {
    let scratch = Scratch::new("some-each");
    let (mut dispatcher, mut editor, files) = edited(&scratch, &["a\n", "b\n", "c\n"]);
    send(&mut dispatcher, &mut editor, "C-x s");
    let asked = question(&editor).unwrap().to_owned();
    assert!(asked.starts_with("Save "), "{asked}");
    assert!(
        asked.ends_with("a.txt? (1 of 3) (y, n, !, . or q)"),
        "{asked}"
    );
    // No key is a default, and one it does not have says which it has.
    for key in ["SPC", "RET", "DEL", "w", "C-x"] {
        send(&mut dispatcher, &mut editor, key);
        assert_eq!(question(&editor), Some(&*asked), "{key}");
        let said = editor.prompt().unwrap().message();
        assert_eq!(said, Some("Answer y, n, !, . or q"), "{key}");
    }
    send(&mut dispatcher, &mut editor, "y n");
    assert!(question(&editor).unwrap().contains("c.txt? (3 of 3)"));
    // The first has ended before the last is answered, and nothing is summed up yet.
    finish_saves(&mut editor);
    assert!(last_message(&editor).starts_with("Wrote "));
    send(&mut dispatcher, &mut editor, "y");
    assert!(editor.prompt().is_none());
    finish_saves(&mut editor);
    assert_eq!(read(&files), ["xa\n", "b\n", "xc\n"]);
    assert_eq!(last_message(&editor), "Saved 2 files, 1 left unsaved");
}

#[test]
fn all_left_are_saved_but_one_changed_on_disk_which_is_asked_about() {
    let scratch = Scratch::new("some-rest");
    for keys in ["C-x s !", "C-u C-x s"] {
        let (mut dispatcher, mut editor, files) = edited(&scratch, &["a\n", "b\n", "c\n"]);
        // A save finds `b.txt` changed.
        fs::write(&files[1].1, "another program's\n").unwrap();
        editor.start_save_of(files[1].0).unwrap();
        finish_saves(&mut editor);
        send(&mut dispatcher, &mut editor, keys);
        let asked = question(&editor).unwrap();
        assert!(asked.starts_with("Save over "), "{asked}");
        assert!(
            asked.contains("b.txt? It changed on disk since it was read. (2 of 3)"),
            "{asked}"
        );
        finish_saves(&mut editor);
        // `!` again goes over nothing either.
        send(&mut dispatcher, &mut editor, "!");
        finish_saves(&mut editor);
        assert_eq!(read(&files), ["xa\n", "another program's\n", "xc\n"]);
        send(&mut dispatcher, &mut editor, "y");
        finish_saves(&mut editor);
        assert_eq!(read(&files), ["xa\n", "xb\n", "xc\n"]);
        assert_eq!(last_message(&editor), "Saved 3 files");
    }
}

#[test]
fn a_save_that_fails_in_the_middle_is_counted_as_left() {
    let scratch = Scratch::new("some-fails");
    let (mut dispatcher, mut editor, files) = edited(&scratch, &["a\n", "b\n", "c\n"]);
    // No save knows of this yet, so it is asked about as any other, and is not gone over.
    fs::write(&files[1].1, "another program's\n").unwrap();
    send(&mut dispatcher, &mut editor, "C-x s !");
    assert!(editor.prompt().is_none());
    finish_saves(&mut editor);
    assert_eq!(read(&files), ["xa\n", "another program's\n", "xc\n"]);
    assert_eq!(
        last_message(&editor),
        "Saved 2 files, 1 left unsaved; *Messages* says more"
    );
    let kept = kept_messages(&editor);
    assert!(
        kept.iter()
            .any(|said| said.starts_with("Not saved: the file changed on disk"))
    );
    // Now one does.
    send(&mut dispatcher, &mut editor, "C-x s");
    assert!(question(&editor).unwrap().starts_with("Save over "));
}

#[test]
fn stopping_keeps_what_was_saved_and_saves_no_more() {
    let scratch = Scratch::new("some-stops");
    for (keys, said) in [
        ("C-x s .", "Saved 1 file, 2 left unsaved"),
        ("C-x s y q", "Saved 1 file, 2 left unsaved"),
        ("C-x s y C-g", "Saved 1 file, 2 left unsaved"),
        ("C-x s q", "Saved no files, 3 left unsaved"),
    ] {
        let (mut dispatcher, mut editor, files) = edited(&scratch, &["a\n", "b\n", "c\n"]);
        send(&mut dispatcher, &mut editor, keys);
        assert!(editor.prompt().is_none(), "{keys}");
        finish_saves(&mut editor);
        let first = if said.contains("no files") {
            "a\n"
        } else {
            "xa\n"
        };
        assert_eq!(read(&files), [first, "b\n", "c\n"], "{keys}");
        assert_eq!(last_message(&editor), said, "{keys}");
    }
}

#[test]
fn a_buffer_killed_or_saved_while_the_question_stands_is_passed_over() {
    let scratch = Scratch::new("some-gone");
    let (mut dispatcher, mut editor, files) = edited(&scratch, &["a\n", "b\n", "c\n"]);
    send(&mut dispatcher, &mut editor, "C-x s");
    editor.kill_buffer(files[0].0);
    editor.start_save_of(files[1].0).unwrap();
    finish_saves(&mut editor);
    send(&mut dispatcher, &mut editor, "y");
    assert!(question(&editor).unwrap().contains("c.txt? (3 of 3)"));
    send(&mut dispatcher, &mut editor, "y");
    finish_saves(&mut editor);
    assert_eq!(read(&files), ["a\n", "xb\n", "xc\n"]);
    assert_eq!(last_message(&editor), "Saved 1 file");
}

#[test]
fn with_nothing_to_save_it_says_so_and_asks_nothing() {
    let (mut dispatcher, mut editor) = (Dispatcher::new(), Editor::default());
    // A buffer with no file has nothing to save to.
    send(&mut dispatcher, &mut editor, "x C-x s");
    assert!(editor.prompt().is_none());
    assert_eq!(last_message(&editor), "(No files need saving)");
}

/// What the echo area shows, which `Quit` replaces without a line in `*Messages*`.
fn echo(editor: &Editor) -> String {
    let mut status = oso_core::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

/// Saves a buffer the run did not ask about, whose own message has to be the last.
fn an_unrelated_save_says_its_own(dispatcher: &mut Dispatcher, editor: &mut Editor, at: &Path) {
    let id = open(editor, at);
    editor.start_save_of(id).unwrap();
    finish_saves(editor);
    let said = last_message(editor);
    assert!(said.starts_with("Wrote "), "{said}");
    send(dispatcher, editor, "C-g");
    let said = last_message(editor);
    assert!(said.starts_with("Wrote "), "{said}");
}

/// `keys`, whose saves have `finished` or still run, then `C-g`: the run says `said` once its
/// saves have ended, and nothing after that.
fn ends_with_c_g(name: &str, keys: &str, finished: bool, said: &str) {
    let scratch = Scratch::new(name);
    let (mut dispatcher, mut editor, _) = edited(&scratch, &["a\n", "b\n", "c\n"]);
    send(&mut dispatcher, &mut editor, keys);
    if finished {
        finish_saves(&mut editor);
    }
    send(&mut dispatcher, &mut editor, "C-g");
    assert!(editor.prompt().is_none());
    if finished {
        // At once, and "Quit" does not take its place.
        assert_eq!(echo(&editor), said);
    } else {
        assert_eq!(echo(&editor), "Quit");
        finish_saves(&mut editor);
    }
    assert_eq!(last_message(&editor), said);
    let other = scratch.file("other.txt", b"other\n");
    an_unrelated_save_says_its_own(&mut dispatcher, &mut editor, &other);
}

#[test]
fn c_g_at_the_first_question_ends_the_run() {
    ends_with_c_g("some-g", "C-x s", true, "Saved no files, 3 left unsaved");
}

#[test]
fn c_g_after_a_skip_ends_the_run() {
    ends_with_c_g(
        "some-n-g",
        "C-x s n",
        true,
        "Saved no files, 3 left unsaved",
    );
}

#[test]
fn c_g_after_a_save_that_ended_says_it_at_once() {
    ends_with_c_g("some-y-g", "C-x s y", true, "Saved 1 file, 2 left unsaved");
}

#[test]
fn c_g_while_a_save_runs_leaves_it_to_that_save_to_say() {
    ends_with_c_g("some-g-y", "C-x s y", false, "Saved 1 file, 2 left unsaved");
}

/// As above, but the later save comes first: the run must not speak over it.
#[test]
fn a_save_after_c_g_has_the_last_word() {
    for keys in ["C-x s C-g", "C-x s n C-g"] {
        let scratch = Scratch::new("some-later");
        let (mut dispatcher, mut editor, _) = edited(&scratch, &["a\n", "b\n", "c\n"]);
        send(&mut dispatcher, &mut editor, keys);
        let other = scratch.file("other.txt", b"other\n");
        an_unrelated_save_says_its_own(&mut dispatcher, &mut editor, &other);
    }
}
