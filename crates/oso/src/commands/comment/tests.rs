//! Tests of the comment commands through the registry: `M-;` adds a comment and `C-u M-;` kills
//! it, `comment-line` moves on, the region commands, and the message of a mode with no comment
//! syntax (ADR 0224).
//!
//! Must not depend on: winit, the GPU or `bindings`.

use oso_core::buffer::Mode;
use oso_core::command::{Args, Prefix};
use oso_core::editor::Editor;
use oso_core::selection::{MarkActive, Selection, SelectionSet};

use crate::commands::tests::{cursor, editor, run};

/// An editor on `text` in `mode`, its cursor at `at`.
fn in_mode(mode: Mode, text: &str, at: usize) -> Editor {
    let mut editor = editor(text);
    let id = editor.window().buffer();
    assert!(editor.buffer_mut(id).unwrap().set_mode(mode));
    editor.current_mut().0.selections =
        SelectionSet::from_parts(vec![Selection::at(at)], 0).unwrap();
    editor
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

#[test]
fn comment_dwim_adds_a_comment_and_with_c_u_kills_it() {
    let mut editor = in_mode(Mode::Rust, "a();\nb();\n", 0);
    let (result, effects) = run(&mut editor, "comment-dwim", Args::NONE);
    assert_eq!(result, Ok(()));
    assert!(effects.redraw);
    assert_eq!(text(&editor), "a(); // \nb();\n");
    assert_eq!(cursor(&editor), 8);
    let universal = Args::with_prefix(Some(Prefix::Universal(4)));
    let (result, _) = run(&mut editor, "comment-dwim", universal);
    assert_eq!(result, Ok(()));
    assert_eq!(text(&editor), "a();\nb();\n");
    let killed = editor.kill_ring().get(0).map(|entry| entry.joined());
    assert_eq!(killed.as_deref(), Some(" // "));
}

#[test]
fn a_number_before_comment_dwim_kills_that_many_lines_comments() {
    let mut editor = in_mode(Mode::Ruby, "a # x\nb # y\nc # z\n", 0);
    let (result, _) = run(&mut editor, "comment-dwim", Args::numeric(2));
    assert_eq!(result, Ok(()));
    assert_eq!(text(&editor), "a\nb\nc # z\n");
}

#[test]
fn comment_line_toggles_and_moves_to_the_next_line() {
    let mut editor = in_mode(Mode::Go, "a\n\tb\n", 0);
    let (result, _) = run(&mut editor, "comment-line", Args::NONE);
    assert_eq!(result, Ok(()));
    assert_eq!(text(&editor), "// a\n\tb\n");
    assert_eq!(cursor(&editor), 6);
}

#[test]
fn the_region_commands_comment_and_uncomment() {
    let mut editor = in_mode(Mode::Css, "a { }\nb { }\n", 0);
    let region = Selection {
        mark: Some(0),
        ..Selection::at(12)
    };
    let mut set = SelectionSet::from_parts(vec![region], 0).unwrap();
    set.set_mark_active(MarkActive::Active);
    editor.current_mut().0.selections = set;
    let (result, _) = run(&mut editor, "comment-region", Args::NONE);
    assert_eq!(result, Ok(()));
    assert_eq!(text(&editor), "/* a { } */\n/* b { } */\n");
    let (result, _) = run(&mut editor, "uncomment-region", Args::NONE);
    assert_eq!(result, Ok(()));
    assert_eq!(text(&editor), "a { }\nb { }\n");
}

#[test]
fn json_has_no_comment_syntax() {
    let mut editor = in_mode(Mode::Json, "{}\n", 0);
    let (result, effects) = run(&mut editor, "comment-dwim", Args::NONE);
    assert_eq!(
        result,
        Err("No comment syntax is defined in this mode".to_owned())
    );
    assert!(!effects.redraw);
    assert_eq!(text(&editor), "{}\n");
}
