//! `q` after a display (ADR 0245): a window made for a buffer is deleted, a reused one shows
//! its buffer before again, and the window selected then is selected again; what a person
//! does in between, and the windows `q` never deletes.
//!
//! Must not depend on: the host's window.

use crate::buffer::{Buffer, BufferId};
use crate::editor::Editor;
use crate::frame::{FrameSize, Way};
use crate::window::{RowMap, Window, WindowId};

/// An editor in a frame of 24 by 80 on `*scratch*`, with the buffers `a`, `b`, `c` and `d`,
/// the first shown.
fn editor() -> (Editor, [BufferId; 4]) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    let ids = ["a", "b", "c", "d"].map(|name| editor.add_buffer(Buffer::from_text(name, "x\n")));
    editor.show(ids[0]);
    (editor, ids)
}

/// Takes any window the tree holds.
fn undocked(_: &Editor, window: &Window) -> bool {
    window.docked().is_none()
}

/// Shows `buffer` in the window beside the selected one, or one split below, selected, as
/// dired's `o` does; and ends the command, as a person's next key begins another.
fn display(editor: &mut Editor, buffer: BufferId) -> WindowId {
    let window = editor.other_or_split_below(undocked, true).unwrap();
    editor.show(buffer);
    editor.begin_command();
    window
}

/// As [`display`], with the selection staying, as dired's `C-o`.
fn display_beside(editor: &mut Editor, buffer: BufferId) -> WindowId {
    let window = editor.other_or_split_below(undocked, false).unwrap();
    editor.show_in(window, buffer);
    editor.begin_command();
    window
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

#[test]
fn a_window_made_for_a_buffer_goes_and_the_window_selected_before_is_selected() {
    let (mut editor, [a, b, ..]) = editor();
    let first = selected(&editor);
    let made = display(&mut editor, b);
    assert_eq!((windows(&editor), selected(&editor)), (2, made));
    assert_eq!(editor.quit_window(), Some(b));
    assert_eq!(windows(&editor), 1, "deleted");
    assert_eq!(selected(&editor), first);
    assert_eq!(shows(&editor, first), a);
    let order = editor.buffers_by_recency();
    assert_eq!(order.first(), Some(&a), "the window selected again rises");
    assert_eq!(order.last(), Some(&b), "the buffer left is buried");
}

#[test]
fn a_window_made_beside_goes_after_c_x_o_and_a_resize_too() {
    let (mut editor, [_, b, ..]) = editor();
    let first = selected(&editor);
    let made = display_beside(&mut editor, b);
    assert_eq!(selected(&editor), first, "the selection stays");
    editor.other_window(1);
    editor.resize_window(Way::Down, 2).unwrap();
    assert_eq!(selected(&editor), made);
    editor.quit_window();
    assert_eq!((windows(&editor), selected(&editor)), (1, first));
}

#[test]
fn after_c_x_o_q_still_selects_the_window_selected_at_the_display() {
    let (mut editor, [_, b, c, _]) = editor();
    let first = selected(&editor);
    let third = editor.split_window(Way::Across, false).unwrap();
    editor.show_in(third, c);
    let made = editor
        .other_or_split_below(|_, w| w.buffer() == b, true)
        .unwrap();
    editor.show(b);
    editor.begin_command();
    // The person goes to the third window and back.
    editor.select_window(third);
    editor.select_window(made);
    editor.quit_window();
    assert!(editor.window_by_id(made).is_none(), "deleted");
    assert_eq!(selected(&editor), first, "not the window selected last");
}

#[test]
fn a_window_that_showed_another_buffer_since_is_not_deleted() {
    let (mut editor, [a, b, c, _]) = editor();
    let made = display(&mut editor, b);
    editor.show(c);
    editor.begin_command();
    editor.quit_window();
    assert_eq!(windows(&editor), 2, "kept, as after C-x b in Emacs");
    assert_eq!(shows(&editor, made), b, "the buffer before");
    // Back on the buffer shown for it, the window is still kept.
    editor.show(c);
    editor.show(b);
    editor.quit_window();
    assert_eq!(windows(&editor), 2);
    let _ = a;
}

#[test]
fn the_only_window_is_not_deleted_and_goes_back_to_the_buffer_it_was_split_from() {
    let (mut editor, [a, b, ..]) = editor();
    let made = display(&mut editor, b);
    assert!(editor.delete_other_windows());
    assert_eq!(selected(&editor), made);
    editor.quit_window();
    assert_eq!(windows(&editor), 1);
    assert_eq!(shows(&editor, made), a, "its places came with the split");
}

#[test]
fn a_reused_window_shows_its_buffer_before_where_it_was_and_selects_back() {
    let (mut editor, [a, b, c, _]) = editor();
    let first = selected(&editor);
    let other = editor.split_window(Way::Down, false).unwrap();
    editor.show_in(other, c);
    let at = editor
        .window_by_id(other)
        .unwrap()
        .selections
        .primary()
        .cursor;
    let reused = display(&mut editor, b);
    assert_eq!(reused, other);
    assert_eq!(editor.quit_window(), Some(b));
    assert_eq!(windows(&editor), 2, "a reused window stays");
    assert_eq!(shows(&editor, other), c);
    assert_eq!(
        editor
            .window_by_id(other)
            .unwrap()
            .selections
            .primary()
            .cursor,
        at
    );
    assert_eq!(selected(&editor), first);
    assert_eq!(shows(&editor, first), a);
}

#[test]
fn a_second_display_in_a_made_window_comes_off_first_then_the_window_goes() {
    let (mut editor, [_, b, c, _]) = editor();
    let first = selected(&editor);
    let made = display_beside(&mut editor, b);
    let again = display_beside(&mut editor, c);
    assert_eq!(again, made, "the other window is reused");
    editor.select_window(made);
    editor.quit_window();
    assert_eq!(shows(&editor, made), b, "the first display's buffer");
    assert_eq!(selected(&editor), first);
    editor.select_window(made);
    editor.quit_window();
    assert!(editor.window_by_id(made).is_none(), "then the window goes");
    assert_eq!(selected(&editor), first);
}

#[test]
fn a_display_of_the_buffer_a_window_shows_records_no_reuse() {
    let (mut editor, [a, b, c, _]) = editor();
    let other = editor.split_window(Way::Down, false).unwrap();
    editor.show_in(other, b);
    editor.other_or_split_below(undocked, true).unwrap();
    // It shows b already, as Emacs's `same`: no record.
    editor.begin_command();
    editor.show(c);
    editor.show(b);
    editor.quit_window();
    assert_eq!(shows(&editor, other), c, "as without a display");
    assert_eq!(windows(&editor), 2);
    let _ = a;
}

#[test]
fn a_killed_buffer_before_or_a_deleted_window_selected_falls_back() {
    let (mut editor, [a, b, c, d]) = editor();
    let other = editor.split_window(Way::Down, false).unwrap();
    editor.show_in(other, c);
    display(&mut editor, b);
    editor.kill_buffer(c);
    editor.quit_window();
    assert_eq!(windows(&editor), 2);
    assert_ne!(shows(&editor, other), b, "the buffer left");
    assert_eq!(selected(&editor), other, "the selection stays");

    let (mut editor, [_, b, ..]) = self::editor();
    let first = selected(&editor);
    let made = display_beside(&mut editor, b);
    let third = editor.split_window(Way::Across, true).unwrap();
    editor.select_window(first);
    assert!(editor.delete_window().is_ok());
    assert!(editor.window_by_id(first).is_none());
    editor.select_window(made);
    editor.quit_window();
    assert!(editor.window_by_id(made).is_none(), "deleted all the same");
    assert_eq!(selected(&editor), third);
    let _ = (a, d);
}

#[test]
fn a_window_of_a_pair_is_not_deleted() {
    let (mut editor, [a, b, ..]) = editor();
    let made = display(&mut editor, b);
    editor.pair_window(Way::Across, a, RowMap::same()).unwrap();
    assert_eq!(selected(&editor), made);
    editor.quit_window();
    assert!(editor.window_by_id(made).is_some(), "kept");
}

#[test]
fn a_split_of_a_made_window_copies_no_record() {
    let (mut editor, [a, b, ..]) = editor();
    let made = display(&mut editor, b);
    let copy = editor.split_window(Way::Down, true).unwrap();
    editor.quit_window();
    assert!(editor.window_by_id(copy).is_some(), "the copy stays");
    assert_eq!(shows(&editor, copy), a);
    editor.select_window(made);
    editor.quit_window();
    assert!(
        editor.window_by_id(made).is_none(),
        "the made window still goes"
    );
}

#[test]
fn a_record_still_waiting_as_a_command_begins_is_settled() {
    // A made window that showed nothing else names the buffer it shows.
    let (mut editor, [a, ..]) = editor();
    let first = selected(&editor);
    let made = editor.other_or_split_below(undocked, true).unwrap();
    editor.begin_command();
    assert_eq!(shows(&editor, made), a);
    editor.quit_window();
    assert_eq!((windows(&editor), selected(&editor)), (1, first));

    // A reused one's is dropped: a later show records nothing.
    let (mut editor, [_, b, c, _]) = self::editor();
    let other = editor.split_window(Way::Down, false).unwrap();
    editor.show_in(other, c);
    editor.other_or_split_below(undocked, true).unwrap();
    editor.begin_command();
    editor.show(b);
    editor.quit_window();
    assert_eq!(shows(&editor, other), c);
    assert_eq!(selected(&editor), other, "no window to select again");
}

#[test]
fn a_kill_of_the_buffer_shown_keeps_the_window_and_forgets_the_record() {
    let (mut editor, [_, b, c, _]) = editor();
    let made = display(&mut editor, b);
    editor.kill_buffer(b);
    assert!(
        editor.window_by_id(made).is_some(),
        "a kill deletes no window"
    );
    editor.show(c);
    editor.quit_window();
    assert!(
        editor.window_by_id(made).is_some(),
        "the record went with b"
    );
}

#[test]
fn q_with_no_record_shows_the_buffer_before_as_before() {
    let (mut editor, [a, b, ..]) = editor();
    let other = editor.split_window(Way::Down, true).unwrap();
    editor.show(b);
    editor.quit_window();
    assert_eq!((windows(&editor), shows(&editor, other)), (2, a));
    assert_eq!(selected(&editor), other);
}

/// Whether the window `window` keeps a place in `buffer`.
fn keeps_place(editor: &Editor, window: WindowId, buffer: BufferId) -> bool {
    let window = editor.window_by_id(window).unwrap();
    window.places().any(|(id, _)| id == buffer)
}

#[test]
fn a_second_q_goes_past_the_buffer_the_first_left() {
    // a, then b shown over it, as a status over a file, then c over b, as the status's log.
    let (mut editor, [a, b, c, _]) = editor();
    let window = selected(&editor);
    editor.show(b);
    editor.show(c);
    assert_eq!(editor.quit_window(), Some(c));
    assert_eq!(shows(&editor, window), b);
    assert!(
        !keeps_place(&editor, window, c),
        "forgotten, as Emacs unrecords it"
    );
    // The second `q` leaves b for a, not for c again.
    assert_eq!(editor.quit_window(), Some(b));
    assert_eq!(shows(&editor, window), a);
    assert!(!keeps_place(&editor, window, b));
}

#[test]
fn a_reused_window_forgets_the_buffer_it_showed_for_the_display() {
    let (mut editor, [_, b, c, _]) = editor();
    let other = editor.split_window(Way::Down, false).unwrap();
    editor.show_in(other, c);
    let reused = display(&mut editor, b);
    assert_eq!(reused, other);
    editor.quit_window();
    assert_eq!(shows(&editor, other), c);
    assert!(!keeps_place(&editor, other, b));
}
