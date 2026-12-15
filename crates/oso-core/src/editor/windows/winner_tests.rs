//! Layout undo (ADR 0280): what is recorded, undo and redo, windows that come back under their
//! names, killed buffers, a history for each tree, and how deep it goes.
//!
//! Must not depend on: the host's window.

use super::{DEPTH, NoLayout};
use crate::buffer::{Buffer, BufferId};
use crate::editor::Editor;
use crate::editor::pairs::tests::{lines, pair};
use crate::frame::{CellRect, FrameSize, Way, WindowLine};
use crate::minibuffer::Kind;
use crate::selection::SelectionSet;
use crate::window::{RowMap, Window, WindowId};

/// An editor in a frame of 24 by 120 on `a` of 200 lines, with `b` and `c` too, and the first
/// command ended, as a person's first key ends one.
fn editor() -> (Editor, [BufferId; 3]) {
    let mut editor = Editor::with_buffer(Buffer::from_text("a", &lines(200)));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 120,
    });
    let a = editor.window().buffer();
    let b = editor.add_buffer(Buffer::from_text("b", &lines(50)));
    let c = editor.add_buffer(Buffer::from_text("c", "x\n"));
    run(&mut editor, |_| {});
    (editor, [a, b, c])
}

/// Runs `command` as one command, between its beginning and its end.
fn run<T>(editor: &mut Editor, command: impl FnOnce(&mut Editor) -> T) -> T {
    editor.begin_command();
    let out = command(editor);
    editor.end_command();
    out
}

fn undo(editor: &mut Editor) -> Result<(usize, usize), NoLayout> {
    run(editor, Editor::winner_undo)
}

fn redo(editor: &mut Editor) -> Result<(), NoLayout> {
    run(editor, Editor::winner_redo)
}

fn tree(editor: &Editor) -> Vec<WindowId> {
    editor.splits.iter().collect()
}

fn selected(editor: &Editor) -> WindowId {
    editor.window().id()
}

fn shows(editor: &Editor, id: WindowId) -> BufferId {
    editor.window_by_id(id).unwrap().buffer()
}

fn entries(editor: &Editor) -> usize {
    editor.layouts.entries.len()
}

fn undocked(_: &Editor, window: &Window) -> bool {
    window.docked().is_none()
}

#[test]
fn c_x_1_comes_back_with_the_same_windows_cursors_and_selection() {
    let (mut editor, _) = editor();
    let first = selected(&editor);
    let right = run(&mut editor, |e| e.split_window(Way::Across, false).unwrap());
    let below = run(&mut editor, |e| e.split_window(Way::Down, true).unwrap());
    run(&mut editor, |e| {
        e.current_mut().0.selections = SelectionSet::new(900);
        e.follow_cursor();
    });
    let top = editor.window().scroll();
    let three = tree(&editor);
    run(&mut editor, |e| e.select_window(right));
    run(&mut editor, Editor::delete_other_windows);
    assert_eq!(tree(&editor), [right]);
    assert_eq!(undo(&mut editor), Ok((1, 3)));
    assert_eq!(tree(&editor), three, "under their old names");
    assert_eq!(selected(&editor), right, "the window selected before C-x 1");
    let back = editor.window_by_id(below).unwrap();
    assert_eq!(back.selections.primary().cursor, 900);
    assert_eq!(back.scroll(), top);
    assert!(editor.frame().regions(first).is_some_and(|r| r.has_cells()));
}

#[test]
fn undos_step_back_and_redo_goes_back_to_before_them() {
    let (mut editor, _) = editor();
    let first = selected(&editor);
    let second = run(&mut editor, |e| e.split_window(Way::Across, false).unwrap());
    let third = run(&mut editor, |e| e.split_window(Way::Down, false).unwrap());
    assert_eq!(undo(&mut editor), Ok((1, 2)));
    assert_eq!(tree(&editor), [first, second]);
    assert_eq!(undo(&mut editor), Ok((2, 2)));
    assert_eq!(tree(&editor), [first]);
    assert_eq!(undo(&mut editor), Err(NoLayout::NoFurther));
    assert_eq!(tree(&editor), [first], "nothing changes at the oldest");
    assert_eq!(redo(&mut editor), Ok(()));
    assert_eq!(tree(&editor), [first, third, second]);
    assert_eq!(redo(&mut editor), Err(NoLayout::NotAfterUndo));
}

#[test]
fn redo_after_another_command_is_refused_and_undo_returns_past_the_run() {
    let (mut editor, _) = editor();
    let first = selected(&editor);
    let second = run(&mut editor, |e| e.split_window(Way::Across, false).unwrap());
    assert_eq!(redo(&mut editor), Err(NoLayout::NotAfterUndo));
    assert!(undo(&mut editor).is_ok());
    assert_eq!(tree(&editor), [first]);
    run(&mut editor, |e| e.other_window(1));
    assert_eq!(redo(&mut editor), Err(NoLayout::NotAfterUndo));
    assert_eq!(tree(&editor), [first], "the run ended");
    assert!(undo(&mut editor).is_ok());
    assert_eq!(tree(&editor), [first, second], "the layout before the run");
}

#[test]
fn a_change_of_buffer_is_a_change_and_c_x_o_is_not() {
    let (mut editor, [a, b, _]) = editor();
    let first = selected(&editor);
    let second = run(&mut editor, |e| e.split_window(Way::Across, false).unwrap());
    let before = entries(&editor);
    run(&mut editor, |e| e.other_window(1));
    run(&mut editor, |e| e.other_window(1));
    assert_eq!(entries(&editor), before, "a selection is no change");
    run(&mut editor, |e| e.show(b));
    assert_eq!(shows(&editor, first), b);
    assert_eq!(undo(&mut editor), Ok((1, 2)));
    assert_eq!(tree(&editor), [first, second]);
    assert_eq!(shows(&editor, first), a);
}

#[test]
fn a_command_that_changes_no_layout_adds_none() {
    let (mut editor, _) = editor();
    run(&mut editor, |e| e.split_window(Way::Across, false).unwrap());
    let before = entries(&editor);
    for _ in 0..5 {
        run(&mut editor, |e| {
            e.current_mut().0.selections = SelectionSet::new(10)
        });
    }
    assert_eq!(entries(&editor), before);
}

#[test]
fn a_change_between_commands_is_a_layout_of_its_own() {
    let (mut editor, [a, b, c]) = editor();
    let first = selected(&editor);
    let second = run(&mut editor, |e| e.split_window(Way::Across, false).unwrap());
    // As a session shows a buffer between commands.
    editor.show_in(second, b);
    run(&mut editor, |e| e.show(c));
    assert_eq!(undo(&mut editor), Ok((1, 3)));
    assert_eq!((shows(&editor, first), shows(&editor, second)), (a, b));
}

#[test]
fn a_window_whose_buffer_was_killed_stays_out_and_a_layout_of_none_is_skipped() {
    let (mut editor, [a, b, _]) = editor();
    let first = selected(&editor);
    let second = run(&mut editor, |e| e.split_window(Way::Across, false).unwrap());
    run(&mut editor, |e| {
        e.select_window(second);
        e.show(b);
    });
    run(&mut editor, |e| {
        e.select_window(first);
        e.delete_other_windows()
    });
    run(&mut editor, |e| e.kill_buffer(b));
    // Back past the layout with `b`, which would leave `first` alone as now.
    assert_eq!(undo(&mut editor), Ok((2, 3)));
    assert_eq!(tree(&editor), [first, second]);
    assert_eq!((shows(&editor, first), shows(&editor, second)), (a, a));
}

#[test]
fn a_window_that_comes_back_keeps_its_quit_restore_record() {
    let (mut editor, [_, b, _]) = editor();
    let first = selected(&editor);
    let made = run(&mut editor, |e| {
        let made = e.other_or_split_below(undocked, true).unwrap();
        e.show(b);
        made
    });
    run(&mut editor, |e| {
        e.select_window(first);
        e.delete_other_windows()
    });
    assert!(undo(&mut editor).is_ok());
    assert_eq!(tree(&editor), [first, made]);
    run(&mut editor, |e| e.select_window(made));
    assert_eq!(run(&mut editor, Editor::quit_window), Some(b));
    assert_eq!(tree(&editor), [first], "q deletes the window made for b");
}

#[test]
fn each_tree_has_its_own_layouts() {
    let (mut editor, [_, _, c]) = editor();
    let first = selected(&editor);
    let second = run(&mut editor, |e| e.split_window(Way::Across, false).unwrap());
    let fresh = editor.window_tree_showing(&[c]);
    let saved = run(&mut editor, |e| e.swap_window_tree(fresh).unwrap());
    let other = selected(&editor);
    assert_eq!(
        undo(&mut editor),
        Err(NoLayout::NoFurther),
        "a new tree has one layout"
    );
    run(&mut editor, |e| e.split_window(Way::Down, false).unwrap());
    let other_tree = run(&mut editor, |e| e.swap_window_tree(saved).unwrap());
    assert_eq!(tree(&editor), [first, second]);
    assert!(undo(&mut editor).is_ok());
    assert_eq!(
        tree(&editor),
        [first],
        "this tree's layout before, not the other's"
    );
    run(&mut editor, |e| e.swap_window_tree(other_tree).unwrap());
    assert!(undo(&mut editor).is_ok());
    assert_eq!(tree(&editor), [other]);
}

#[test]
fn a_zoom_has_its_own_layouts_and_its_tree_back_keeps_its_own() {
    let (mut editor, _) = editor();
    let first = selected(&editor);
    let second = run(&mut editor, |e| e.split_window(Way::Across, false).unwrap());
    let lone = editor.lone_window_tree();
    let before = run(&mut editor, |e| e.swap_window_tree(lone).unwrap());
    run(&mut editor, |e| e.split_window(Way::Down, false).unwrap());
    assert!(undo(&mut editor).is_ok());
    assert_eq!(tree(&editor).len(), 1);
    assert_eq!(undo(&mut editor), Err(NoLayout::NoFurther));
    run(&mut editor, |e| e.swap_window_tree(before).unwrap());
    assert_eq!(tree(&editor), [first, second]);
    assert!(undo(&mut editor).is_ok());
    assert_eq!(tree(&editor), [first]);
}

#[test]
fn nothing_is_recorded_or_undone_under_a_prompt() {
    let (mut editor, _) = editor();
    run(&mut editor, |e| e.split_window(Way::Across, false).unwrap());
    let before = entries(&editor);
    editor
        .open_prompt("Name: ", Kind::Text { history: None })
        .unwrap();
    assert_eq!(undo(&mut editor), Err(NoLayout::Prompt));
    assert_eq!(redo(&mut editor), Err(NoLayout::Prompt));
    assert_eq!(tree(&editor).len(), 2);
    assert_eq!(entries(&editor), before);
}

#[test]
fn a_pair_gone_comes_back_as_two_windows_of_their_own() {
    let (mut editor, first, second) = pair(&lines(200), RowMap::same());
    run(&mut editor, |_| {});
    run(&mut editor, |e| e.unpair(first));
    assert_eq!(tree(&editor), [first]);
    assert!(undo(&mut editor).is_ok());
    assert_eq!(tree(&editor), [first, second]);
    assert_eq!(editor.pair_of(first), None);
    assert!(editor.splits.pairs().is_empty());
}

#[test]
fn the_oldest_layouts_go_past_the_depth_with_the_windows_only_they_named() {
    let (mut editor, _) = editor();
    let first = selected(&editor);
    let gone = run(&mut editor, |e| e.split_window(Way::Across, false).unwrap());
    run(&mut editor, |e| e.delete_other_windows());
    assert_eq!(editor.layouts.kept.len(), 1);
    for _ in 0..DEPTH {
        run(&mut editor, |e| e.split_window(Way::Across, false).unwrap());
        run(&mut editor, |e| e.delete_other_windows());
    }
    assert_eq!(entries(&editor), DEPTH);
    assert!(
        !editor.layouts.kept.iter().any(|kept| kept.id() == gone),
        "no layout names it"
    );
    assert!(editor.layouts.kept.len() <= DEPTH);
    assert_eq!(tree(&editor), [first]);
}

/// Each window's rects when a layout comes back without a window whose buffer was killed,
/// under `line`.
fn restored_without_one(line: WindowLine) -> Vec<CellRect> {
    let (mut editor, [_, b, _]) = editor();
    editor.set_window_line(line);
    let first = selected(&editor);
    let second = run(&mut editor, |e| e.split_window(Way::Down, false).unwrap());
    let third = run(&mut editor, |e| {
        e.select_window(second);
        e.split_window(Way::Down, false).unwrap()
    });
    run(&mut editor, |e| {
        e.select_window(third);
        e.show(b);
    });
    run(&mut editor, |e| {
        e.select_window(first);
        e.delete_other_windows()
    });
    run(&mut editor, |e| e.kill_buffer(b));
    assert!(undo(&mut editor).is_ok());
    assert_eq!(tree(&editor), [first, second]);
    tree(&editor)
        .into_iter()
        .map(|id| editor.frame().regions(id).unwrap().outer())
        .collect()
}

/// The weights a layout comes back with are its windows' cells, which a status row at their
/// top or bottom does not change (ADR 0300).
#[test]
fn a_layout_comes_back_the_same_with_headers_or_modelines() {
    let header = restored_without_one(WindowLine::Header);
    assert_eq!(header, restored_without_one(WindowLine::Modeline));
    assert_eq!(header.iter().map(|rect| rect.rows).sum::<usize>(), 23);
}
