//! A row that `y` brings out from under a hidden draft's pill is read as any other: not by the key.
//!
//! Must not depend on: the app; the tests draw an editor's windows.

use std::time::Duration;

use oso_core::window::DockSlot;

use super::over::floats;
use super::{KEY, Setup, head};
use crate::app::draw::Cells;
use crate::sessions::native::request::reading::READ_AFTER;
use crate::sessions::native::tail::Part;

/// `y` that brings the last row out from under the pill reads nothing of it: that row is read, and the
/// call allowed, once a frame of it was presented and half a second went by.
#[test]
fn a_row_brought_above_the_pill_is_read_after_its_half_second_alone() {
    let lines: Vec<String> = (0..12).map(|n| format!("{n} {}", "x".repeat(70))).collect();
    let mut setup = Setup::new((6, 80), &lines.join("\n"));
    let composer = setup.natives.map[&KEY].composing.buffer.unwrap();
    (setup.editor).set_internal_text(composer, "a draft of some words");
    (setup.editor).set_dock_hidden(setup.transcript, DockSlot::Composer, true);
    let window = setup.carrier().unwrap();
    let body = setup.natives.map[&KEY].part_place(Part::Body).start;
    let mut cells = Cells::default();
    // Each at the window's top, until the last alone is left, under the pill.
    let starts = setup.line_starts();
    let last = starts[11];
    for row in starts {
        if setup.reading.unread() == Some(last) {
            break;
        }
        head::show_at(&mut setup.editor, window, body + row);
        floats(&mut setup, &mut cells);
        setup.seen();
    }
    let under = setup
        .view(true)
        .rows
        .iter()
        .any(|row| row.start == last && row.under.is_some());
    assert!(under, "the last row is under the pill");
    assert_eq!(
        (setup.reading.unread(), setup.reading.lines()),
        (Some(last), (11, 12))
    );
    head::show_at(&mut setup.editor, window, body + last);
    floats(&mut setup, &mut cells);
    let view = setup.view(true);
    let shown = view.rows.iter().find(|row| row.start == last);
    assert!(shown.is_some_and(|row| row.under.is_none()), "{view:?}");
    let now = setup.now;
    let short = READ_AFTER.checked_sub(Duration::from_millis(1)).unwrap();
    // Not by the key, nor before a frame of it was presented, however long that takes.
    for (presented, at) in [(false, now), (false, now + READ_AFTER * 2)] {
        setup.reading.look(&view, presented, at);
        assert!(!setup.reading.allows() && setup.reading.lines().0 == 11);
    }
    let now = now + READ_AFTER * 2;
    for (presented, after) in [(true, Duration::ZERO), (false, short)] {
        setup.reading.look(&view, presented, now + after);
        assert!(!setup.reading.allows() && setup.reading.lines().0 == 11);
    }
    setup.reading.look(&view, false, now + READ_AFTER);
    assert!(setup.reading.allows());
}
