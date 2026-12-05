//! A question's pop-up window (ADR 0228, step 6): split below the selected window as tall as
//! what it lists, with Emacs's `dired-mark-pop-up`'s bounds, and the frame as it was once it
//! goes.
//!
//! Must not depend on: the host's window.

use super::tests::{editor, ids, lines, selected};
use crate::buffer::{BufferId, Mode};
use crate::editor::Editor;
use crate::frame::Way;
use crate::selection::SelectionSet;
use crate::window::Scroll;
use crate::window::WindowId;

/// A buffer of `rows` lines to list.
fn listed(editor: &mut Editor, rows: usize) -> BufferId {
    let buffer = editor.add_internal_buffer("*listed*", Mode::Fundamental);
    editor.set_internal_text(buffer, &lines(rows));
    buffer
}

/// Each window's whole rows, a modeline included, in the tree's order.
fn heights(editor: &Editor) -> Vec<(WindowId, usize)> {
    (ids(editor).into_iter())
        .map(|id| (id, editor.regions(id).unwrap().outer().rows))
        .collect()
}

#[test]
fn it_fits_what_it_lists_below_the_selected_window_which_stays_selected() {
    let mut editor = editor(&lines(200), (24, 80));
    let first = selected(&editor);
    let buffer = listed(&mut editor, 5);
    let pop_up = editor.pop_up_below(buffer, 5).unwrap();
    let [(above, top), (below, bottom)] = heights(&editor)[..] else {
        panic!("{:?}", heights(&editor));
    };
    assert_eq!((above, selected(&editor)), (first, first));
    // Its 5 rows and its modeline; the 23 rows above the echo area are shared.
    assert_eq!((top, bottom), (17, 6));
    assert_eq!(editor.window_by_id(below).unwrap().buffer(), buffer);
    assert_eq!(editor.regions(below).unwrap().text.rows, 5);
    editor.close_pop_up(pop_up);
    assert_eq!(ids(&editor), [first]);
    assert_eq!(editor.regions(first).unwrap().outer().rows, 23);
}

#[test]
fn it_is_never_smaller_than_a_split_nor_leaves_the_window_above_less() {
    let mut editor = editor(&lines(10), (24, 80));
    let buffer = listed(&mut editor, 100);
    let one = editor.pop_up_below(buffer, 1).unwrap();
    // 2 rows of text and a modeline at least, as a split leaves.
    assert_eq!(heights(&editor)[1].1, 3);
    editor.close_pop_up(one);
    let many = editor.pop_up_below(buffer, 100).unwrap();
    // The window above keeps its smallest, as Emacs's caps it.
    assert_eq!(heights(&editor)[0].1, 3);
    assert_eq!(heights(&editor)[1].1, 20);
    editor.close_pop_up(many);
    // With no room to split, the list goes elsewhere: see the tests below.
}

#[test]
fn only_the_selected_window_gives_rows_and_the_tree_comes_back_as_it_was() {
    let mut editor = editor(&lines(200), (40, 80));
    let first = selected(&editor);
    let second = editor.split_window(Way::Down, true).unwrap();
    let third = editor.split_window(Way::Across, false).unwrap();
    editor.select_window(first);
    editor.resize_window(Way::Down, -5).unwrap();
    // Scrolled where a split would move it: the cursor far below the top.
    editor.restore_positions(
        crate::selection::SelectionSet::new(1_000),
        crate::window::Scroll {
            start: 900,
            left: 0,
        },
    );
    let tiling = editor.tiling();
    let before = heights(&editor);
    let scroll = editor.window_by_id(first).unwrap().scroll();
    let buffer = listed(&mut editor, 4);
    let pop_up = editor.pop_up_below(buffer, 4).unwrap();
    let during = heights(&editor);
    // The window below the first keeps its rows, and the pop-up stands between them.
    assert_eq!(during.len(), 4);
    assert_eq!(during[0], (first, before[0].1 - 5));
    assert_eq!(during[1].1, 5);
    assert_eq!(&during[2..], &before[1..]);
    assert_eq!(selected(&editor), first);
    editor.close_pop_up(pop_up);
    assert_eq!(ids(&editor), [first, second, third]);
    assert_eq!(heights(&editor), before);
    assert_eq!(editor.tiling(), tiling, "the weights as they were");
    assert_eq!(editor.window_by_id(first).unwrap().scroll(), scroll);
    assert_eq!(selected(&editor), first);
}

#[test]
fn a_tree_changed_meanwhile_loses_only_the_pop_up() {
    let mut editor = editor(&lines(200), (40, 80));
    let first = selected(&editor);
    let buffer = listed(&mut editor, 4);
    let pop_up = editor.pop_up_below(buffer, 4).unwrap();
    let other = editor.split_window(Way::Across, false).unwrap();
    editor.close_pop_up(pop_up);
    assert_eq!(ids(&editor), [first, other]);
    assert_eq!(selected(&editor), first);
    // Gone already, there is nothing to take away.
    let again = editor.pop_up_below(buffer, 4).unwrap();
    let shown = (editor.windows().find(|window| window.buffer() == buffer))
        .unwrap()
        .id();
    editor.select_window(shown);
    editor.delete_window().unwrap();
    let before = heights(&editor);
    editor.close_pop_up(again);
    assert_eq!(heights(&editor), before);
}

/// The buffer each window shows, in the tree's order.
fn shown(editor: &Editor) -> Vec<BufferId> {
    (ids(editor).into_iter())
        .map(|id| editor.window_by_id(id).unwrap().buffer())
        .collect()
}

#[test]
fn with_no_room_alone_the_selected_window_shows_it_and_its_view_comes_back() {
    // Emacs's own, in a frame of 6 lines: the list in the only window, the buffer after.
    let mut editor = editor(&lines(200), (6, 80));
    let first = selected(&editor);
    let text = editor.window().buffer();
    editor.restore_positions(
        SelectionSet::new(1_000),
        Scroll {
            start: 990,
            left: 0,
        },
    );
    let (selections, scroll) = (editor.window().selections.clone(), editor.window().scroll());
    let buffer = listed(&mut editor, 3);
    let before = heights(&editor);
    let pop_up = editor.pop_up_below(buffer, 3).unwrap();
    assert_eq!(heights(&editor), before);
    assert_eq!(shown(&editor), [buffer]);
    editor.close_pop_up(pop_up);
    assert_eq!(shown(&editor), [text]);
    assert_eq!(selected(&editor), first);
    assert_eq!(editor.window().selections, selections);
    assert_eq!(editor.window().scroll(), scroll);
}

#[test]
fn with_no_room_the_window_below_or_else_the_one_used_least_recently_shows_it() {
    // Two windows of 5 and 4 rows, neither of which can split, as Emacs's in 10 lines.
    let mut editor = editor(&lines(200), (10, 80));
    let first = selected(&editor);
    let second = editor.split_window(Way::Down, false).unwrap();
    let text = editor.window().buffer();
    let buffer = listed(&mut editor, 3);
    let before = heights(&editor);
    let pop_up = editor.pop_up_below(buffer, 3).unwrap();
    assert_eq!(heights(&editor), before, "{:?}", heights(&editor));
    assert_eq!(shown(&editor), [text, buffer], "the window below");
    assert_eq!(selected(&editor), first);
    editor.close_pop_up(pop_up);
    assert_eq!(shown(&editor), [text, text]);
    // From the lower one, with none below, the one above, used least recently.
    editor.select_window(second);
    let pop_up = editor.pop_up_below(buffer, 3).unwrap();
    assert_eq!(shown(&editor), [buffer, text]);
    assert_eq!(selected(&editor), second);
    editor.close_pop_up(pop_up);
    assert_eq!(shown(&editor), [text, text]);
    // Side by side in 6 lines, the other one.
    let mut editor = super::tests::editor(&lines(200), (6, 80));
    editor.split_window(Way::Across, false).unwrap();
    let buffer = listed(&mut editor, 3);
    let pop_up = editor.pop_up_below(buffer, 3).unwrap();
    assert_eq!(shown(&editor)[1], buffer);
    editor.close_pop_up(pop_up);
    assert_ne!(shown(&editor)[1], buffer);
}
