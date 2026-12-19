//! `*Spaces*`' marks as the renderer draws them (ADR 0231): each row mark and spinner frame has
//! an image, and the list names the bytes of the marks it placed, not those in a name.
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

/// The list names the bytes of the marks it placed, drawn as images (ADR 0231): a session's
/// mark and a group's fold, never the same character in a name.
#[test]
fn the_list_names_its_own_marks_and_not_one_in_a_name() {
    let t = Instant::now();
    let sessions = [
        entry(1, "first", State::Idle, t),
        entry(2, "ask ◆ me", ASK, t),
        entry(3, "third", State::Working, t),
    ];
    let rendered = List::by_state().render(&sessions, 40, t);
    let text = &rendered.text;
    let marks = &rendered.bands.marks;
    assert!(marks.windows(2).all(|pair| pair[0] < pair[1]), "{marks:?}");
    for &at in marks {
        let c = text[at..].chars().next().unwrap();
        assert!(MARKS.contains(c), "{c:?} at {at}: {text}");
    }
    let mut start = 0;
    for row in text.lines().filter(|row| !row.is_empty()) {
        start = text[start..].find(row).unwrap() + start;
        let first = row.find(|c| c != ' ').unwrap();
        let first_char = row[first..].chars().next().unwrap();
        if MARKS.contains(first_char) {
            assert!(marks.contains(&(start + first)), "{row:?}");
        }
        start += row.len() + 1;
    }
    let named = text.find("ask ◆ me").unwrap() + "ask ".len();
    assert!(!marks.contains(&named), "{text}");
}
