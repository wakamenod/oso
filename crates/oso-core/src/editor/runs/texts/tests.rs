//! Tests of the texts kept with a run (ADR 0361, step 2b).
//!
//! Must not depend on: the host's threads or files; stamps are made up.

use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::buffer::{Baseline, FileStamp};
use crate::display_map::TabWidth;
use crate::editor::edit_tests::edit;
use crate::editor::{RunPlace, RunSeverity, RunText};
use crate::load::decode_all;

fn at(second: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(second)
}

/// Opens the file at `path`, modified at `second`, holding `text`.
fn open(editor: &mut Editor, path: &str, text: &str, second: u64) -> BufferId {
    let mut buffer = Buffer::visiting(PathBuf::from(path));
    buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
    buffer.judge_secret(Some(&[PathBuf::from(path)]));
    let id = editor.add_buffer(buffer);
    stamp(editor, id, path, second);
    id
}

fn stamp(editor: &mut Editor, id: BufferId, path: &str, second: u64) {
    let file = Some(FileStamp {
        modified: at(second),
        len: 1,
        mode: 0,
        identity: None,
    });
    let location = PathBuf::from(path);
    let buffer = editor.buffer_mut(id).unwrap();
    buffer.set_baseline(Baseline { location, file });
}

fn begin(editor: &mut Editor) -> BufferId {
    editor.begin_run(Path::new("/w"), Path::new("/w"), "make", false)
}

/// The run names `path`, which the host reads at `second`.
fn tell(editor: &mut Editor, run: BufferId, path: &str, second: u64) {
    let place = RunPlace {
        range: None,
        severity: RunSeverity::Error,
        path: path.into(),
        directory: None,
        trace: None,
        line: 1,
        column: None,
    };
    let text = RunText {
        text: format!("{path}:1\n"),
        places: vec![place],
        words: Vec::new(),
    };
    editor.append_run_text(run, text);
    editor.run_told(run, at(second));
}

/// Each open file's name, and its text as the run read it.
fn kept(editor: &mut Editor, run: BufferId) -> Vec<(String, Option<String>)> {
    (editor.run_open_files(run).into_iter())
        .map(|open| {
            let name = open.location.file_name().unwrap();
            let then = open.then.map(|text| text.to_string());
            (name.to_str().unwrap().to_owned(), then)
        })
        .collect()
}

fn a(text: &str) -> (String, Option<String>) {
    ("a.c".to_owned(), Some(text.to_owned()))
}

fn insert(editor: &mut Editor, id: BufferId, text: &str) {
    editor.apply_edits(id, &[edit(0..0, text)]).unwrap();
}

#[test]
fn a_run_keeps_what_its_files_held_as_it_began_through_edits() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    let file = open(&mut editor, "/w/a.c", "old\n", 1);
    open(&mut editor, "/other/b.c", "b\n", 1);
    let unsaved = open(&mut editor, "/w/c.c", "c\n", 1);
    insert(&mut editor, unsaved, "x");
    let run = begin(&mut editor);
    insert(&mut editor, file, "new ");
    let files = editor.run_open_files(run);
    assert_eq!(files[0].now.to_string(), "new old\n");
    let none = ("c.c".to_owned(), None);
    assert_eq!(kept(&mut editor, run), [a("old\n"), none]);
}

#[test]
fn a_file_read_later_counts_unless_it_changed_after_the_run_named_it() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    let run = begin(&mut editor);
    tell(&mut editor, run, "a.c", 10);
    editor.end_run(run, true);
    let late = open(&mut editor, "/w/a.c", "late\n", 11);
    editor.keep_run_text(late);
    assert_eq!(kept(&mut editor, run), []);
    stamp(&mut editor, late, "/w/a.c", 10);
    editor.keep_run_text(late);
    assert_eq!(kept(&mut editor, run), [a("late\n")]);
    let unnamed = open(&mut editor, "/w/u.c", "u\n", 1);
    editor.keep_run_text(unnamed);
    assert_eq!(kept(&mut editor, run).len(), 1, "one it did not name");
}

#[test]
fn a_file_that_the_run_itself_wrote_before_it_named_it_is_kept_as_it_wrote_it() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    open(&mut editor, "/w/a.c", "old\n", 1);
    let run = begin(&mut editor);
    // As a reload leaves it: another text, unmodified, with the file's new stamp.
    let again = open(&mut editor, "/w/f.c", "formatted\n", 5);
    editor.keep_run_text(again);
    tell(&mut editor, run, "f.c", 6);
    stamp(&mut editor, again, "/w/f.c", 7);
    editor.keep_run_text(again);
    let formatted = ("f.c".to_owned(), Some("formatted\n".to_owned()));
    assert_eq!(kept(&mut editor, run), [a("old\n"), formatted]);
}

/// How many texts the last run holds, with no look at them, which would drop some itself.
fn held(editor: &Editor) -> usize {
    editor.runs.kept.last().unwrap().texts.len()
}

/// `a.c` open and kept with a run, and a buffer beside it that may hold secrets.
fn kept_beside_a_secret() -> (Editor, BufferId, BufferId) {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    let secret = open(&mut editor, "/w/.env", "TOKEN=x\n", 1);
    let file = open(&mut editor, "/w/a.c", "old\n", 1);
    assert!(editor.buffer(secret).unwrap().is_secret());
    begin(&mut editor);
    assert_eq!(held(&editor), 1, "never the secret one");
    (editor, file, secret)
}

/// Makes a buffer one that may hold secrets, given where such a file is.
type MakeSecret = fn(&mut Editor, BufferId, &Path);

#[test]
fn a_buffer_judged_secret_loses_what_was_kept_at_once() {
    let env = PathBuf::from("/w/.env");
    let ways: [(&str, MakeSecret); 4] = [
        ("read again", |editor, id, env| {
            editor.judge_reload(id, Ok(&[env.to_path_buf()]));
        }),
        ("yanked into", |editor, id, _| {
            editor.show(id);
            editor.kill_new("KEY", true);
            editor.yank(0, false).unwrap();
        }),
        ("moved", |editor, _, env| {
            editor.file_moved(Path::new("/w/a.c"), env);
        }),
        ("written elsewhere", |editor, id, env| {
            let content = editor.buffer(id).unwrap().content_id();
            let stamp = FileStamp {
                modified: at(9),
                len: 1,
                mode: 0,
                identity: None,
            };
            let to = env.to_path_buf();
            editor.written_elsewhere(id, to.clone(), content, to.clone(), stamp, |buffer| {
                buffer.judge_secret(Some(&[to]));
            });
        }),
    ];
    for (way, make_secret) in ways {
        let (mut editor, file, _) = kept_beside_a_secret();
        make_secret(&mut editor, file, &env);
        assert!(editor.buffer(file).unwrap().is_secret(), "{way}");
        assert_eq!(held(&editor), 0, "{way}");
    }
}

#[test]
fn a_recovery_or_its_redo_that_brings_a_secret_drops_what_was_kept_at_once() {
    let (mut editor, file, secret) = kept_beside_a_secret();
    editor.show(file);
    editor.begin_undo_group();
    editor.replace_text_from(file, secret).unwrap();
    editor.end_undo_group();
    assert!(editor.buffer(file).unwrap().is_secret());
    assert_eq!(held(&editor), 0, "by the recovery");
    editor.undo().unwrap();
    assert!(!editor.buffer(file).unwrap().is_secret());
    begin(&mut editor);
    assert_eq!(held(&editor), 1);
    editor.redo().unwrap();
    assert!(editor.buffer(file).unwrap().is_secret());
    assert_eq!(held(&editor), 0, "by the redo");
}

#[test]
fn a_secret_written_back_from_a_code_block_drops_what_was_kept_at_once() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    let file = open(&mut editor, "/w/a.md", "```\na\n```\n", 1);
    editor.show(file);
    editor.windows[0].selections = crate::selection::SelectionSet::new(4);
    begin(&mut editor);
    editor.markdown_edit_code_block().unwrap();
    let block = editor.window().buffer();
    assert!(editor.buffer_mut(block).unwrap().treat_as_secret());
    assert_eq!(held(&editor), 1);
    editor.write_back_code_block(false).unwrap();
    assert!(editor.buffer(file).unwrap().is_secret());
    assert_eq!(held(&editor), 0);
}

#[test]
fn a_killed_buffer_and_a_killed_runs_own_lose_what_was_kept_at_once() {
    let (mut editor, file, _) = kept_beside_a_secret();
    editor.kill_buffer(file);
    assert_eq!(held(&editor), 0);
    open(&mut editor, "/w/a.c", "old\n", 1);
    let run = begin(&mut editor);
    assert_eq!(held(&editor), 1);
    editor.kill_buffer(run);
    assert_eq!(held(&editor), 0, "nobody can go to its places any more");
}

#[test]
fn once_it_ended_the_files_it_named_first_stay() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    for n in 0..MAX_TEXTS + 5 {
        open(&mut editor, &format!("/w/f{n}.c"), "x\n", 1);
    }
    let run = begin(&mut editor);
    assert_eq!(kept(&mut editor, run).len(), MAX_TEXTS + 5);
    // Named from the last to the first, but for the last one opened.
    for n in (0..MAX_TEXTS + 4).rev() {
        tell(&mut editor, run, &format!("src/f{n}.c"), 2);
    }
    editor.end_run(run, true);
    let names: Vec<String> = kept(&mut editor, run).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names.len(), MAX_TEXTS);
    assert_eq!(names[0], format!("f{}.c", MAX_TEXTS + 3));
    assert_eq!(names[MAX_TEXTS - 1], "f4.c");
}

#[test]
fn all_runs_together_keep_a_bounded_amount_the_one_started_last_first() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    let text = "x".repeat(MAX_TEXT);
    let many = MAX_ALL / MAX_TEXT;
    for n in 0..many {
        open(&mut editor, &format!("/v/f{n}.c"), &text, 1);
    }
    let before = editor.begin_run(Path::new("/v"), Path::new("/v"), "make", false);
    assert_eq!(kept(&mut editor, before).len(), many);
    open(&mut editor, "/w/a.c", &text, 1);
    open(&mut editor, "/w/over.c", &format!("{text}x"), 1);
    let run = begin(&mut editor);
    let names = |of: Vec<(String, Option<String>)>| -> Vec<(String, bool)> {
        of.into_iter()
            .map(|(name, text)| (name, text.is_some()))
            .collect()
    };
    let a = ("a.c".to_owned(), true);
    let over = ("over.c".to_owned(), false);
    assert_eq!(
        names(kept(&mut editor, run)),
        [a, over],
        "too large by itself"
    );
    assert_eq!(kept(&mut editor, before).len(), many - 1);
}
