//! The open mark of the session the tree's window shows in `*Spaces*` (ADR 0254): in its row's
//! first cell, in the front's colour, read past as a blank.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data.

use std::time::Instant;

use oso_core::syntax::Highlight;

use super::tests::entry;
use super::{Key, List, unmarked};
use crate::sessions::state::State;

/// By state too, the session the tree's window shows has the open mark in its first cell, in
/// the front's colour, and the other rows keep their blank (ADR 0254).
#[test]
fn the_session_shown_has_the_open_mark_in_the_fronts_colour() {
    let t = Instant::now();
    let entries = [
        entry(1, "first", State::Idle, t),
        entry(2, "second", State::Working, t),
    ];
    let mut list = List::by_state();
    list.set_shown(Some(Key::Hosted(1)), &entries);
    let shown = list.render(&entries, 32, t);
    let text: Vec<&str> = shown.text.lines().collect();
    let open: Vec<&&str> = text.iter().filter(|row| row.starts_with('→')).collect();
    assert_eq!(open.len(), 1, "{text:?}");
    assert!(open[0].starts_with("→○ first"), "{text:?}");
    let at = shown.text.find('→').unwrap();
    assert!(
        shown
            .highlights
            .contains(&(at..at + '→'.len_utf8(), Highlight::SessionFront)),
        "{:?}",
        shown.highlights
    );
    assert!(
        text.iter().any(|row| row.starts_with(" ▶ second")),
        "{text:?}"
    );
    // A reason that begins with it reads as no row.
    assert_eq!(unmarked("→ ⚠ x"), "x");
}
