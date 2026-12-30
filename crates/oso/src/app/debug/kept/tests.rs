//! Tests of the thread that keeps the breakpoints (ADR 0371).
//!
//! Must not depend on: the app or the window.

use oso_core::buffer::{Baseline, Buffer, BufferId, FileStamp};
use oso_core::display_map::TabWidth;
use oso_core::editor::Editor;
use oso_core::load::decode_all;

use super::file::tests::Scratch;
use super::*;

/// The thread on `scratch`, and what it read.
struct Runs {
    jobs: Sender<Job>,
    read: Option<Vec<Entry>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Runs {
    fn on(scratch: &Scratch) -> Self {
        let (found, read) = mpsc::channel();
        let (jobs, waiting) = mpsc::channel();
        let directory = scratch.0.clone();
        let thread = thread::spawn(move || run(&directory, &found, &waiting));
        Self {
            jobs,
            read: read.recv().unwrap(),
            thread: Some(thread),
        }
    }

    fn changed(&self, at: u64, editor: &mut Editor) {
        let changed = editor.take_changed_breakpoints();
        self.jobs.send(Job::Changed(at, changed)).unwrap();
    }

    fn flush(&self) {
        let (done, answer) = mpsc::sync_channel(1);
        self.jobs.send(Job::Flush(done)).unwrap();
        answer.recv().unwrap();
    }

    fn end(mut self) {
        drop(self.jobs);
        self.thread.take().unwrap().join().unwrap();
    }
}

/// An editor on `/w/a.rs`.
fn on_a() -> (Editor, BufferId) {
    let mut buffer = Buffer::visiting("/w/a.rs".into());
    buffer.apply_load(decode_all(b"one\ntwo\n", TabWidth::default()));
    buffer.judge_secret(Some(&["/w/a.rs".into()]));
    buffer.set_baseline(Baseline {
        location: "/w/a.rs".into(),
        file: Some(FileStamp {
            modified: UNIX_EPOCH,
            len: 8,
            mode: 0o644,
            identity: None,
        }),
    });
    let mut editor = Editor::default();
    let id = editor.add_buffer(buffer);
    (editor, id)
}

#[test]
fn a_change_is_written_at_the_end_and_read_by_the_next() {
    let scratch = Scratch::new();
    let (mut editor, id) = on_a();
    let first = Runs::on(&scratch);
    assert_eq!(first.read, Some(Vec::new()));
    editor.buffer_mut(id).unwrap().toggle_breakpoint(1);
    // Newer than an empty entry's time, so that the next start does not take it for old.
    let at = now();
    first.changed(at, &mut editor);
    first.end();
    let second = Runs::on(&scratch);
    let read = second.read.as_ref().unwrap();
    assert_eq!((read.len(), read[0].at, read[0].lines[0].row), (1, at, 1));

    editor.buffer_mut(id).unwrap().toggle_breakpoint(1);
    second.changed(at + 1, &mut editor);
    second.flush();
    assert!(
        scratch.entries()[0].lines.is_empty(),
        "an empty entry stays"
    );
}

#[test]
fn nothing_is_written_for_a_change_that_changes_nothing() {
    let scratch = Scratch::new();
    let (mut editor, id) = on_a();
    let runs = Runs::on(&scratch);
    for _ in 0..2 {
        editor.buffer_mut(id).unwrap().toggle_breakpoint(0);
    }
    runs.changed(5, &mut editor);
    runs.flush();
    assert!(
        !scratch.0.join("breakpoints").exists(),
        "set and taken away"
    );
    editor.buffer_mut(id).unwrap().toggle_breakpoint(0);
    runs.changed(now(), &mut editor);
    runs.flush();
    let text = scratch.text();
    for _ in 0..2 {
        editor.buffer_mut(id).unwrap().toggle_breakpoint(1);
    }
    runs.changed(now() + 9, &mut editor);
    runs.flush();
    assert_eq!(scratch.text(), text);
}

#[test]
fn a_newer_oso_s_file_is_told_of_and_left_as_it_is() {
    let scratch = Scratch::new();
    scratch.put("{\"form\":2}\n");
    let (mut editor, id) = on_a();
    let runs = Runs::on(&scratch);
    assert_eq!(runs.read, None);
    editor.buffer_mut(id).unwrap().toggle_breakpoint(0);
    runs.changed(now(), &mut editor);
    runs.end();
    assert_eq!(scratch.text(), "{\"form\":2}\n");
}
