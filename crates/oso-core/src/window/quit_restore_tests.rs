//! A window's display records (ADR 0245): named by the first show, forgotten by any other,
//! a second kept beside the first, and settled as a command begins.
//!
//! Must not depend on: `editor`.

use super::{Came, QuitRestore};
use crate::buffer::BufferId;
use crate::window::{Window, WindowId};

const ME: WindowId = WindowId::new(1);
const BEFORE: WindowId = WindowId::new(0);

fn window() -> Window {
    Window::new(ME, BufferId(1))
}

fn record(came: Came, shown: u64) -> Option<QuitRestore> {
    Some(QuitRestore {
        came,
        selected: BEFORE,
        shown: BufferId(shown),
    })
}

#[test]
fn the_first_show_names_the_record_and_the_next_forgets_it() {
    let mut window = window();
    window.note_display(true, BEFORE);
    window.show(BufferId(2));
    assert_eq!(window.quit_restore(), (record(Came::Made, 2), None));
    window.show(BufferId(3));
    assert_eq!(window.quit_restore(), (None, None));
}

#[test]
fn showing_the_buffer_shown_changes_nothing() {
    let mut window = window();
    window.note_display(true, BEFORE);
    window.show(BufferId(2));
    window.show(BufferId(2));
    assert_eq!(window.quit_restore(), (record(Came::Made, 2), None));
}

#[test]
fn a_reuse_while_a_record_holds_is_kept_beside_it() {
    let mut window = window();
    window.note_display(true, BEFORE);
    window.show(BufferId(2));
    window.note_display(false, BEFORE);
    window.show(BufferId(3));
    let reused = Came::Reused {
        before: BufferId(2),
    };
    assert_eq!(
        window.quit_restore(),
        (record(Came::Made, 2), record(reused, 3))
    );
    // A third reuse takes the second's place.
    window.note_display(false, BEFORE);
    window.show(BufferId(4));
    let reused = Came::Reused {
        before: BufferId(3),
    };
    assert_eq!(
        window.quit_restore(),
        (record(Came::Made, 2), record(reused, 4))
    );
}

#[test]
fn a_record_waiting_as_a_command_begins_is_settled() {
    let mut window = window();
    window.note_display(true, BEFORE);
    assert!(window.settle_display());
    assert_eq!(window.quit_restore(), (record(Came::Made, 1), None));
    assert!(!window.settle_display(), "nothing waits now");

    // A reuse that showed nothing new updates the window selected of a record of its buffer.
    let other = WindowId::new(7);
    window.note_display(false, other);
    assert!(window.settle_display());
    let (first, prev) = window.quit_restore();
    assert_eq!(first.map(|record| record.selected), Some(other));
    assert_eq!(prev, None);

    // With no record, it leaves none.
    let mut window = self::window();
    window.note_display(false, BEFORE);
    window.settle_display();
    assert_eq!(window.quit_restore(), (None, None));
}

#[test]
fn a_split_starts_with_no_record() {
    let mut window = window();
    window.note_display(true, BEFORE);
    window.show(BufferId(2));
    let copy = window.split_off(WindowId::new(9));
    assert_eq!(copy.quit_restore(), (None, None));
}
