//! [`Editor::display_buffer`] as the author's Emacs shows a help buffer (ADR 0247): where it
//! goes in each layout, whether it is selected, and what `q` does after it (ADR 0245).
//!
//! Must not depend on: the host's window.

use crate::buffer::{Buffer, BufferId};
use crate::editor::Editor;
use crate::frame::{FrameSize, Way};
use crate::window::{Window, WindowId};

/// An editor in a frame `columns` wide and 40 rows tall on `a`, with the buffers `b`, `c` and
/// `help` too.
fn editor(columns: usize) -> (Editor, [BufferId; 4]) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows: 40, columns });
    let ids = ["a", "b", "c", "help"].map(|name| editor.add_buffer(Buffer::from_text(name, "x\n")));
    editor.show(ids[0]);
    (editor, ids)
}

/// Reuses no window for its buffer.
fn none(_: &Editor, _: &Window) -> bool {
    false
}

fn selected(editor: &Editor) -> WindowId {
    editor.window().id()
}

fn windows(editor: &Editor) -> usize {
    editor.frame().windows().len()
}

fn shows(editor: &Editor, window: WindowId) -> BufferId {
    editor.window_by_id(window).unwrap().buffer()
}

fn column(editor: &Editor, window: WindowId) -> usize {
    editor.frame().regions(window).unwrap().outer().column
}

fn row(editor: &Editor, window: WindowId) -> usize {
    editor.frame().regions(window).unwrap().outer().row
}

#[test]
fn a_lone_narrow_window_is_split_below_and_the_selection_stays() {
    let (mut editor, [a, .., help]) = editor(80);
    let first = selected(&editor);
    let shown = editor.display_buffer(help, none, false).unwrap();
    assert_ne!(shown, first);
    assert_eq!(windows(&editor), 2);
    assert_eq!(selected(&editor), first, "not selected");
    assert_eq!((shows(&editor, first), shows(&editor, shown)), (a, help));
    assert_eq!(column(&editor, shown), column(&editor, first), "below");
    assert!(row(&editor, shown) > row(&editor, first), "below");
    editor.begin_command();
    editor.select_window(shown);
    assert_eq!(editor.quit_window(), Some(help));
    assert_eq!(windows(&editor), 1, "q deletes the window it split off");
    assert_eq!(selected(&editor), first);
}

#[test]
fn a_window_160_columns_wide_is_split_at_its_right_and_selected_if_asked() {
    let (mut editor, [a, .., help]) = editor(200);
    let first = selected(&editor);
    let shown = editor.display_buffer(help, none, true).unwrap();
    assert_eq!((windows(&editor), selected(&editor)), (2, shown));
    assert!(
        column(&editor, shown) > column(&editor, first),
        "at its right"
    );
    assert_eq!(row(&editor, shown), row(&editor, first));
    editor.begin_command();
    assert_eq!(editor.quit_window(), Some(help));
    assert_eq!(windows(&editor), 1);
    assert_eq!((selected(&editor), shows(&editor, first)), (first, a));
}

#[test]
fn a_buffer_shown_again_stays_in_its_window() {
    let (mut editor, [.., help]) = editor(80);
    let shown = editor.display_buffer(help, none, false).unwrap();
    editor.begin_command();
    assert_eq!(editor.display_buffer(help, none, true), Ok(shown));
    assert_eq!((windows(&editor), selected(&editor)), (2, shown));
    editor.begin_command();
    assert_eq!(editor.quit_window(), Some(help));
    assert_eq!(windows(&editor), 1, "still the window made for it");
}

#[test]
fn of_two_narrow_windows_the_other_is_reused_and_q_puts_its_buffer_back() {
    let (mut editor, [a, b, _, help]) = editor(80);
    let first = selected(&editor);
    let other = editor.split_window(Way::Down, false).unwrap();
    editor.show_in(other, b);
    editor.begin_command();
    let shown = editor.display_buffer(help, none, false).unwrap();
    assert_eq!((shown, windows(&editor)), (other, 2), "no split");
    assert_eq!((selected(&editor), shows(&editor, first)), (first, a));
    editor.begin_command();
    editor.select_window(other);
    assert_eq!(editor.quit_window(), Some(help));
    assert_eq!(windows(&editor), 2, "kept");
    assert_eq!(shows(&editor, other), b, "its buffer before");
    assert_eq!(selected(&editor), first);
}

#[test]
fn two_windows_side_by_side_under_160_columns_are_not_split() {
    let (mut editor, [_, b, _, help]) = editor(200);
    let first = selected(&editor);
    let other = editor.split_window(Way::Across, false).unwrap();
    editor.show_in(other, b);
    assert_eq!(editor.display_buffer(help, none, false), Ok(other));
    assert_eq!((windows(&editor), selected(&editor)), (2, first));
}

#[test]
fn a_window_whose_buffer_is_reused_takes_it_the_selected_one_too() {
    let (mut editor, [a, b, c, help]) = editor(80);
    let first = selected(&editor);
    let reuse = move |_: &Editor, window: &Window| window.buffer() == a;
    assert_eq!(editor.display_buffer(help, reuse, true), Ok(first));
    assert_eq!(windows(&editor), 1, "in place, no split");
    editor.begin_command();
    assert_eq!(editor.quit_window(), Some(help));
    assert_eq!(shows(&editor, first), a, "q puts it back");

    // Another window whose buffer is reused comes before a split, or the window beside.
    let other = editor.split_window(Way::Down, false).unwrap();
    editor.show_in(other, c);
    editor.select_window(other);
    editor.show(b);
    editor.select_window(first);
    let reuse = move |_: &Editor, window: &Window| window.buffer() == b;
    assert_eq!(editor.display_buffer(help, reuse, false), Ok(other));
    assert_eq!(shows(&editor, first), a);
}

#[test]
fn a_window_that_showed_the_buffer_before_comes_before_a_split() {
    // The window at the right is 200 columns wide, and would be split.
    let (mut editor, [a, b, c, help]) = editor(400);
    let first = selected(&editor);
    let wide = editor.split_window(Way::Across, false).unwrap();
    let below = editor.split_window(Way::Down, false).unwrap();
    editor.show_in(wide, b);
    editor.show_in(below, help);
    editor.show_in(below, c);
    assert_eq!(editor.display_buffer(help, none, false), Ok(below));
    assert_eq!(windows(&editor), 3, "no split");
    assert_eq!((shows(&editor, first), shows(&editor, wide)), (a, b));
}

#[test]
fn of_windows_160_columns_wide_the_largest_is_split() {
    let (mut editor, [_, b, _, help]) = editor(400);
    let first = selected(&editor);
    let wide = editor.split_window(Way::Across, false).unwrap();
    let below = editor.split_window(Way::Down, false).unwrap();
    editor.show_in(wide, b);
    let shown = editor.display_buffer(help, none, false).unwrap();
    assert!(![first, wide, below].contains(&shown));
    assert_eq!((windows(&editor), selected(&editor)), (4, first));
    assert!(
        column(&editor, shown) > column(&editor, wide),
        "at the right of the largest"
    );
}

/// What comes by itself is no reason to take away what the person types in (ADR 0343, step 8).
#[test]
fn beside_never_takes_the_selected_window_which_showed_the_buffer_before_or_would_be_reused() {
    let (mut editor, [a, b, _, help]) = editor(80);
    let first = selected(&editor);
    editor.show(help);
    editor.show(a);
    let reused = move |_: &Editor, window: &Window| window.buffer() == a;
    // `display_buffer` takes it here, for each of the two reasons.
    let shown = editor.display_buffer_beside(help, reused).unwrap();
    assert_ne!(shown, first);
    assert_eq!((windows(&editor), selected(&editor)), (2, first));
    assert_eq!((shows(&editor, first), shows(&editor, shown)), (a, help));

    // The other window, once it shows something else, and the selected one only where it shows the buffer already.
    editor.show_in(shown, b);
    assert_eq!(editor.display_buffer_beside(help, reused), Ok(shown));
    editor.show_in(shown, b);
    editor.show(help);
    assert_eq!(editor.display_buffer_beside(help, none), Ok(first));
    assert_eq!((shows(&editor, first), shows(&editor, shown)), (help, b));
}

#[test]
fn beside_shows_nothing_where_only_the_selected_window_could() {
    let (mut editor, [a, .., help]) = editor(80);
    editor.show(help);
    editor.show(a);
    // Too low for two.
    editor.set_frame_size(FrameSize {
        rows: 3,
        columns: 80,
    });
    assert!(editor.display_buffer_beside(help, none).is_err());
    assert_eq!(
        (windows(&editor), shows(&editor, selected(&editor))),
        (1, a)
    );
}

#[test]
fn nothing_changes_for_a_buffer_that_is_gone() {
    let (mut editor, [a, .., help]) = editor(80);
    editor.kill_buffer(help);
    assert!(editor.display_buffer(help, none, true).is_err());
    assert_eq!(
        (windows(&editor), shows(&editor, selected(&editor))),
        (1, a)
    );
}
