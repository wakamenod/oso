//! Tests of a run over the modified buffers.
//!
//! Must not depend on: `command` or `keymap`; the saves end where a test says.

use std::path::PathBuf;

use super::SaveSomeAnswer;
use crate::buffer::{Buffer, BufferId, FileStamp, Replacement};
use crate::editor::trim::TRIM_ON_THE_UI_THREAD;
use crate::editor::{Editor, TrimOnSave};

use SaveSomeAnswer::{Last, Rest, Save, Skip, Stop};

/// An editor whose own buffer visits no file, with `names` open and edited.
fn editor(names: &[&str]) -> (Editor, Vec<BufferId>) {
    let mut editor = Editor::default();
    let ids = (names.iter())
        .map(|name| {
            let mut buffer = Buffer::visiting(PathBuf::from("/tmp").join(name));
            buffer.finish_empty();
            let id = editor.add_buffer(buffer);
            edit(&mut editor, id);
            id
        })
        .collect();
    (editor, ids)
}

fn edit(editor: &mut Editor, id: BufferId) {
    let one = Replacement {
        range: 0..0,
        text: "x",
    };
    editor.apply_edits(id, &[one]).unwrap();
}

/// The buffers whose saves were queued.
fn queued(editor: &Editor) -> Vec<BufferId> {
    editor.queued_saves().map(|job| job.buffer).collect()
}

fn next(editor: &mut Editor) -> Option<(BufferId, bool, usize, usize)> {
    let ask = editor.save_some_next()?;
    Some((ask.buffer, ask.over, ask.at, ask.of))
}

/// Has a save of `id` find its file changed.
fn changed_on_disk(editor: &mut Editor, id: BufferId, len: u64) {
    editor.save_failed(id);
    editor.file_changed_on_disk(id);
    editor.may_save_over(id, stamp(len));
}

fn stamp(len: u64) -> FileStamp {
    FileStamp {
        modified: std::time::SystemTime::UNIX_EPOCH,
        len,
        mode: 0,
        identity: None,
    }
}

#[test]
fn it_asks_about_each_modified_file_and_saves_those_it_is_told_to() {
    let (mut editor, ids) = editor(&["a", "b", "c"]);
    let scratch = editor.window().buffer();
    edit(&mut editor, scratch);
    assert_eq!(
        editor.save_some_begin(),
        3,
        "a buffer with no file has none"
    );
    assert_eq!(next(&mut editor), Some((ids[0], false, 1, 3)));
    editor.save_some_answer(Save);
    assert_eq!(next(&mut editor), Some((ids[1], false, 2, 3)));
    editor.save_some_answer(Skip);
    assert_eq!(next(&mut editor), Some((ids[2], false, 3, 3)));
    editor.save_some_answer(Save);
    assert_eq!(next(&mut editor), None);
    assert_eq!(queued(&editor), [ids[0], ids[2]]);
}

#[test]
fn the_last_saves_one_and_a_stop_saves_none() {
    for (answer, saved) in [(Last, 1), (Stop, 0)] {
        let (mut editor, ids) = editor(&["a", "b", "c"]);
        editor.save_some_begin();
        next(&mut editor);
        editor.save_some_answer(answer);
        assert_eq!(next(&mut editor), None);
        assert_eq!(queued(&editor), ids[..saved]);
    }
}

#[test]
fn the_rest_never_go_over_a_file_changed_on_disk() {
    let (mut editor, ids) = editor(&["a", "b", "c"]);
    changed_on_disk(&mut editor, ids[1], 1);
    editor.save_some_begin();
    next(&mut editor);
    editor.save_some_answer(Rest);
    assert_eq!(queued(&editor), [ids[0], ids[2]]);
    for _ in 0..2 {
        assert_eq!(next(&mut editor), Some((ids[1], true, 2, 3)));
        editor.save_some_answer(Rest);
        assert_eq!(queued(&editor).len(), 2);
    }
    next(&mut editor);
    editor.save_some_answer(Save);
    assert_eq!(queued(&editor), [ids[0], ids[2], ids[1]]);
    assert_eq!(next(&mut editor), None);
}

#[test]
fn an_answer_goes_over_no_file_but_the_one_asked_about() {
    let (mut editor, ids) = editor(&["a"]);
    editor.save_some_begin();
    assert_eq!(next(&mut editor), Some((ids[0], false, 1, 1)));
    // Another save found it changed while the question stood, and then changed again.
    for len in [1, 2] {
        changed_on_disk(&mut editor, ids[0], len);
        editor.save_some_answer(Last);
        assert!(queued(&editor).is_empty());
        assert_eq!(next(&mut editor), Some((ids[0], true, 1, 1)));
    }
    editor.save_some_answer(Last);
    assert_eq!(queued(&editor), ids);
}

#[test]
fn a_buffer_killed_or_saved_meanwhile_is_passed_over() {
    let (mut editor, ids) = editor(&["a", "b", "c", "d"]);
    editor.save_some_begin();
    next(&mut editor);
    // `a` is killed while its question stands, `b` saved, and `c` under way.
    editor.kill_buffer(ids[0]);
    let saved = editor.buffer(ids[1]).unwrap().content_id();
    editor.save_finished(ids[1], saved, stamp(1));
    editor.start_save_of(ids[2]).unwrap();
    editor.save_some_answer(Save);
    assert_eq!(next(&mut editor), Some((ids[3], false, 4, 4)));
    assert_eq!(queued(&editor), [ids[2]]);
}

/// The last of `*Messages*`.
fn said(editor: &Editor) -> String {
    let text = editor.buffer(editor.messages_buffer).unwrap().text();
    text.to_string().lines().last().unwrap_or("").to_owned()
}

#[test]
fn a_save_whose_cleanup_is_dropped_ends_the_run() {
    // Its buffer goes, or its scan cannot start.
    for killed in [true, false] {
        let (mut editor, ids) = editor(&["a"]);
        editor.set_trim_whitespace(TrimOnSave::All);
        let long = "x\n".repeat(TRIM_ON_THE_UI_THREAD);
        let one = Replacement {
            range: 0..0,
            text: &long,
        };
        editor.apply_edits(ids[0], &[one]).unwrap();
        editor.save_some_begin();
        next(&mut editor);
        editor.save_some_answer(Save);
        assert_eq!(next(&mut editor), None);
        let job = editor.take_trim_jobs().pop().expect("the cleanup waits");
        if killed {
            editor.kill_buffer(ids[0]);
            editor.trim_reported(job.run());
        } else {
            editor.trim_failed(job.id());
        }
        assert!(editor.saving_some.is_none());
        assert!(said(&editor).starts_with("Saved no files"));
    }
}
