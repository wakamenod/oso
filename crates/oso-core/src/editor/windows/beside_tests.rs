//! The window beside the selected one, or one split below it: which one is taken, in what
//! order, and whether the selection moves.
//!
//! Must not depend on: the host's window.

use crate::buffer::{Buffer, Mode};
use crate::editor::Editor;
use crate::frame::{FrameSize, TooSmall, Way};
use crate::window::{DockSlot, Window, WindowId};

/// An editor on a buffer of 100 lines in a frame of `rows` by `columns`.
fn editor((rows, columns): (usize, usize)) -> Editor {
    let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
    let mut editor = Editor::with_buffer(Buffer::from_text("t", &text));
    editor.set_frame_size(FrameSize { rows, columns });
    editor
}

/// Takes any window.
fn any(_: &Editor, _: &Window) -> bool {
    true
}

/// Takes the windows the split tree holds, not a docked one (ADR 0170).
fn undocked(_: &Editor, window: &Window) -> bool {
    window.docked().is_none()
}

fn selected(editor: &Editor) -> WindowId {
    editor.window().id()
}

#[test]
fn another_window_there_is_taken_selected_or_not_as_asked() {
    let mut editor = editor((24, 80));
    let first = selected(&editor);
    let second = editor.split_window(Way::Down, false).unwrap();
    assert_eq!(editor.other_or_split_below(any, false), Ok(second));
    assert_eq!(selected(&editor), first, "the selection stays");
    assert_eq!(editor.frame().windows().len(), 2, "nothing split");
    assert_eq!(editor.other_or_split_below(any, true), Ok(second));
    assert_eq!(selected(&editor), second, "selected");
    assert_eq!(editor.other_or_split_below(any, true), Ok(first));
    assert_eq!(editor.frame().windows().len(), 2);
}

#[test]
fn a_lone_window_is_split_in_two_below_selected_or_not_as_asked() {
    let mut editor = editor((24, 80));
    let first = selected(&editor);
    let below = editor.other_or_split_below(any, false).unwrap();
    assert_ne!(below, first);
    assert_eq!(selected(&editor), first, "the selection stays");
    let (top, bottom) = (
        *editor.regions(first).unwrap(),
        *editor.regions(below).unwrap(),
    );
    assert_eq!(
        bottom.outer().row,
        top.outer().row + top.outer().rows,
        "below"
    );
    assert_eq!(top.outer().columns, bottom.outer().columns, "as wide");
    // 23 rows above the echo area: 12 and 11, as `C-x 2` splits them.
    assert_eq!((top.outer().rows, bottom.outer().rows), (12, 11));

    let mut editor = self::editor((24, 80));
    let below = editor.other_or_split_below(any, true).unwrap();
    assert_eq!(selected(&editor), below, "selected");
}

#[test]
fn the_selected_window_is_never_taken_even_where_it_would_be() {
    let mut editor = editor((24, 80));
    let first = selected(&editor);
    let below = editor.other_or_split_below(|_, _| true, false).unwrap();
    assert_ne!(
        below, first,
        "split, as the only window is the selected one"
    );
}

#[test]
fn several_windows_are_looked_at_in_c_x_o_s_order_wrapping_around_past_those_not_taken() {
    let mut editor = editor((40, 160));
    let a = selected(&editor);
    let b = editor.split_window(Way::Across, false).unwrap();
    let c = editor.split_window(Way::Down, false).unwrap();
    // A at the left, C below it, B at the right: C-x o goes a, c, b.
    let order: Vec<WindowId> = (editor.frame().windows().iter())
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(order, [a, c, b]);
    assert_eq!(editor.other_or_split_below(any, false), Ok(c));
    let not_c = |_: &Editor, window: &Window| window.id() != c;
    assert_eq!(editor.other_or_split_below(not_c, false), Ok(b));
    editor.select_window(b);
    assert_eq!(
        editor.other_or_split_below(any, false),
        Ok(a),
        "wraps around"
    );
    let none = |_: &Editor, _: &Window| false;
    let windows = editor.frame().windows().len();
    let below = editor.other_or_split_below(none, true).unwrap();
    assert_eq!(editor.frame().windows().len(), windows + 1, "one split off");
    assert_eq!(selected(&editor), below);
    let (above, under) = (editor.regions(b).unwrap(), editor.regions(below).unwrap());
    assert_eq!(under.outer().row, above.outer().row + above.outer().rows);
}

#[test]
fn the_take_reads_the_editor_and_the_window_s_buffer() {
    let mut editor = editor((40, 80));
    let shown = editor.window().buffer();
    editor.split_window(Way::Down, false).unwrap();
    let third = editor.split_window(Way::Down, false).unwrap();
    let notes = editor.add_buffer(Buffer::from_text("notes", "n\n"));
    editor.show_in(third, notes);
    let elsewhere = |editor: &Editor, window: &Window| {
        editor.buffer(window.buffer()).is_some() && window.buffer() != shown
    };
    // The second window shows the same buffer as the first, so it is passed over.
    assert_eq!(editor.other_or_split_below(elsewhere, true), Ok(third));
    assert_eq!(selected(&editor), third);
}

#[test]
fn a_docked_window_is_taken_as_c_x_o_goes_to_it_unless_the_take_leaves_it_out() {
    let mut editor = editor((40, 80));
    let host = editor.window().buffer();
    let carrier = selected(&editor);
    let input = editor.add_buffer(Buffer::from_text("*compose: s*", ""));
    editor.set_dock(host, DockSlot::Composer, Some(input));
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    assert_eq!(editor.other_or_split_below(any, false), Ok(composer));
    assert_eq!(editor.next_window(), Some(composer), "as next_window gives");
    // Left out, the lone tree window splits below its host.
    let below = editor.other_or_split_below(undocked, false).unwrap();
    assert!(editor.splits.contains(below));
    assert_eq!(selected(&editor), carrier);
    assert_eq!(editor.other_or_split_below(undocked, false), Ok(below));
}

#[test]
fn from_the_side_window_the_tree_s_window_selected_last_comes_first() {
    let mut editor = editor((40, 160));
    let a = selected(&editor);
    let b = editor.split_window(Way::Across, true).unwrap();
    let list = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
    let side = editor.show_side_window(list, 32);
    editor.select_window(side);
    assert_eq!(selected(&editor), side);
    assert_eq!(editor.other_or_split_below(any, false), Ok(b));
    assert_eq!(editor.next_window(), Some(b), "as next_window gives");
    assert_eq!(selected(&editor), side, "the selection stays");
    let not_b = |_: &Editor, window: &Window| window.id() != b;
    assert_eq!(editor.other_or_split_below(not_b, false), Ok(a), "then on");
    assert_eq!(editor.other_or_split_below(not_b, true), Ok(a));
    assert_eq!(selected(&editor), a);
}

#[test]
fn a_frame_with_no_room_below_says_so_and_changes_nothing() {
    let mut editor = editor((4, 80));
    let first = selected(&editor);
    let before = editor.frame().clone();
    assert_eq!(editor.other_or_split_below(any, true), Err(TooSmall));
    assert_eq!(editor.frame(), &before);
    assert_eq!(selected(&editor), first);
}

#[test]
fn from_a_docked_window_its_host_stands_for_it_and_is_never_taken() {
    let mut editor = editor((40, 80));
    let host = editor.window().buffer();
    let carrier = selected(&editor);
    let input = editor.add_buffer(Buffer::from_text("*compose: s*", ""));
    editor.set_dock(host, DockSlot::Composer, Some(input));
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    editor.select_window(composer);
    // The host alone: split below it, the composer staying selected.
    let below = editor.other_or_split_below(undocked, false).unwrap();
    assert_ne!(below, carrier);
    assert!(editor.splits.contains(below));
    assert_eq!(selected(&editor), composer, "the selection stays");
    let (above, under) = (
        editor.regions(carrier).unwrap(),
        editor.regions(below).unwrap(),
    );
    assert_eq!(
        under.outer().row,
        above.outer().row + above.outer().rows,
        "below the host"
    );
    // Another window there is taken, and selected as asked.
    assert_eq!(editor.other_or_split_below(undocked, false), Ok(below));
    assert_eq!(selected(&editor), composer);
    assert_eq!(editor.other_or_split_below(undocked, true), Ok(below));
    assert_eq!(selected(&editor), below);
}

#[test]
fn a_split_from_the_side_window_leaves_it_selected_unless_asked() {
    let mut editor = editor((40, 160));
    let list = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
    let side = editor.show_side_window(list, 32);
    editor.select_window(side);
    let tree = editor.tree_window();
    let not_tree = |_: &Editor, window: &Window| window.id() != tree;
    let below = editor.other_or_split_below(not_tree, false).unwrap();
    assert!(below != tree && below != side);
    assert_eq!(selected(&editor), side, "the selection stays");
}
