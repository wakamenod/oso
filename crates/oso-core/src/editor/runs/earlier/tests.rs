//! Tests of the commands that ran for a root before (ADR 0361).
//!
//! Must not depend on: files or processes.

use std::path::{Path, PathBuf};

use super::{MAX_BYTES, MAX_COMMANDS};
use crate::buffer::Buffer;
use crate::editor::Editor;
use crate::editor::runs::MAX_RUNS;

fn run(editor: &mut Editor, root: &str, command: &str) {
    editor.begin_run(Path::new(root), Path::new(root), command, false);
}

#[test]
fn a_root_s_commands_are_kept_once_each_the_newest_first() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    let shop = Path::new("/w/shop");
    assert!(editor.run_commands(shop).is_empty());
    for command in ["just ci", "just test", "just ci"] {
        run(&mut editor, "/w/shop", command);
    }
    run(&mut editor, "/w/other", "make");
    assert_eq!(editor.run_commands(shop), ["just ci", "just test"]);
    assert_eq!(editor.run_commands(Path::new("/w/other")), ["make"]);
}

#[test]
fn a_secret_one_and_one_a_row_cannot_show_are_not_kept() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    let root = Path::new("/w");
    run(&mut editor, "/w", "make");
    editor.begin_run(root, root, "TOKEN=hunter2 make", true);
    run(&mut editor, "/w", "make a\nmake b");
    run(&mut editor, "/w", &"x".repeat(MAX_BYTES + 1));
    assert_eq!(editor.run_commands(root), ["make"]);
}

#[test]
fn the_oldest_commands_and_roots_go_first() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    for n in 0..=MAX_COMMANDS {
        run(&mut editor, "/w", &format!("make {n}"));
    }
    let kept = editor.run_commands(Path::new("/w"));
    assert_eq!(kept.len(), MAX_COMMANDS);
    assert_eq!(kept.first().unwrap(), &format!("make {MAX_COMMANDS}"));
    assert_eq!(kept.last().unwrap(), "make 1");
    for n in 1..MAX_RUNS {
        run(&mut editor, &format!("/r{n}"), "make");
    }
    // One more root than are kept, `/w` having run again since the others began.
    run(&mut editor, "/w", "make again");
    run(&mut editor, "/more", "make");
    let kept = |root: String| !editor.run_commands(&PathBuf::from(root)).is_empty();
    assert!(kept("/w".into()) && kept("/more".into()) && kept("/r2".into()));
    assert!(!kept("/r1".into()));
}
