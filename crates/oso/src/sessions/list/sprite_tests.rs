//! `*Spaces*`' marks as the renderer draws them (ADR 0231): each row mark and spinner frame has
//! an image, and a session's row has its mark first past its indent and guides.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data.

use std::time::Instant;

use oso_render::Sprite;

use super::tests::{ASK, entry};
use super::{List, MARKS, SPINNER};
use crate::sessions::state::State;

/// Every mark `*Spaces*` puts first on a row, and each of the spinner's frames, has a mark the
/// renderer draws as an image, the frame its own (ADR 0231).
#[test]
fn every_row_mark_and_spinner_frame_is_drawn_as_an_image() {
    for c in MARKS.chars() {
        assert!(Sprite::of(c).is_some(), "{c:?}");
    }
    for (frame, &c) in SPINNER.iter().enumerate() {
        assert_eq!(
            Sprite::of(c),
            Some(Sprite::Spinner(frame.try_into().unwrap()))
        );
    }
}

/// A session's row has its mark first past its indent and guides, which the renderer looks
/// for there and nowhere else (ADR 0231).
#[test]
fn a_sessions_mark_comes_first_past_its_indent() {
    let t = Instant::now();
    let sessions = [
        entry(1, "first", State::Idle, t),
        entry(2, "second", ASK, t),
        entry(3, "third", State::Working, t),
    ];
    let rendered = List::by_state().render(&sessions, 40, t);
    let lead = " │├└";
    for name in ["first", "second", "third"] {
        let row = (rendered.text.lines())
            .find(|row| row.contains(name))
            .unwrap();
        let first = row.chars().find(|c| !lead.contains(*c)).unwrap();
        assert!(MARKS.contains(first), "{row:?}");
    }
}
