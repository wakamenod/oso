//! Tests of the commands that ran for a root before (ADR 0361).
//!
//! Must not depend on: files or processes.

use std::path::{Path, PathBuf};

use super::{CommandsRun, MAX_BYTES, MAX_COMMANDS};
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

#[test]
fn a_restart_hands_over_the_commands_and_the_last_one() {
    let mut old = Editor::with_buffer(Buffer::from_text("t", "t"));
    let (shop, other) = (Path::new("/w/shop"), Path::new("/w/other"));
    run(&mut old, "/w/shop", "make");
    old.begin_run(shop, &shop.join("a"), "just ci", false);
    run(&mut old, "/w/other", "make");
    // The last of this root is not kept, so no other is said to be the last.
    old.begin_run(other, other, "TOKEN=hunter2 make", true);
    let handed = old.runs_to_carry();
    assert!(!format!("{handed:?}").contains("hunter2"));

    let mut new = Editor::with_buffer(Buffer::from_text("t", "t"));
    new.carry_runs(handed.clone());
    assert_eq!(new.run_commands(shop), ["just ci", "make"]);
    let last = new.run_command(shop);
    assert_eq!(last, Some((shop.join("a").as_path(), "just ci", false)));
    assert_eq!(new.run_commands(other), ["make"]);
    assert_eq!(new.run_command(other), None);
    // Nothing ran here: there is no buffer, and a second restart hands the same over.
    assert_eq!(new.run_buffer(shop), None);
    assert_eq!(new.runs_to_carry(), handed);

    // Once something runs here the one handed over is the last no more, also after one not kept.
    new.begin_run(shop, shop, "TOKEN=hunter2 make", true);
    assert_eq!(
        new.run_command(shop).map(|(_, _, secret)| secret),
        Some(true)
    );
    assert_eq!(new.carried_command(shop), None);
}

#[test]
fn what_is_handed_over_has_the_same_bounds() {
    let of = |root: &str, commands: &[&str]| CommandsRun {
        root: root.into(),
        directory: Some(root.into()),
        commands: commands
            .iter()
            .map(|command| (*command).to_owned())
            .collect(),
    };
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    run(&mut editor, "/w", "make");
    let many: Vec<String> = (0..MAX_COMMANDS + 2).map(|n| format!("make {n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let long = "x".repeat(MAX_BYTES + 1);
    let mut runs = vec![
        of("/w", &["other"]),
        of("/a", &["make a\nmake b", "make", "make", &long]),
        of("/b", &many),
        of("/c", &[]),
    ];
    runs.extend((0..MAX_RUNS).map(|n| of(&format!("/r{n}"), &["make"])));
    editor.carry_runs(runs);
    let kept = |root: &str| editor.run_commands(Path::new(root)).to_vec();
    assert_eq!(kept("/w"), ["make"], "its own");
    // The first of its commands was not taken, so none is the last.
    assert_eq!(kept("/a"), ["make"]);
    assert_eq!(editor.run_command(Path::new("/a")), None);
    assert_eq!(kept("/b").len(), MAX_COMMANDS);
    assert_eq!(editor.runs.earlier.len(), MAX_RUNS);
    assert!(!kept("/r0").is_empty() && kept(&format!("/r{}", MAX_RUNS - 1)).is_empty());
}
