//! A plan's card growing to what it says, and paging past the rows there are (ADR 0180).
//!
//! Must not depend on: the app; the tests give what the call asks.

use super::{Card, Key, Question, key_rows};
use crate::sessions::native::render::Face;

#[test]
fn a_plan_grows_and_pages() {
    let plan = Card::Plan {
        plan: (0..30).map(|n| format!("step {n}\n")).collect(),
        cut: true,
    };
    let mut plan = Question::new(plan);
    assert_eq!(
        plan.shown(80, 40).rows,
        34,
        "31 rows, the cut, the title and the keys"
    );
    assert_eq!(plan.shown(80, 20).rows, 20);
    assert!(plan.turn(1));
}

/// The chords a row of `width` cells says, in the composer or not.
fn says(chords: bool, width: usize) -> Vec<String> {
    let ret: Key = ("RET", "all", "all");
    (key_rows("", chords, ret, width).iter().flatten())
        .filter(|(_, face)| *face == Face::CardKey)
        .map(|(key, _)| key.trim().to_owned())
        .collect()
}

/// With point in the composer the card says its chords, and no letter, which is text there; and it has
/// as many rows as with point elsewhere, shown whole too, so that a move of point moves none (ADR 0308).
#[test]
fn a_card_says_the_composers_chords_in_as_many_rows() {
    let plan = Card::Plan {
        plan: (0..30).map(|n| format!("step {n}\n")).collect(),
        cut: false,
    };
    for width in super::NARROWEST..=130 {
        assert_eq!(says(true, width), ["C-c y", "C-c d", "C-c D", "C-c C-j"]);
        assert_eq!(says(false, width), ["y", "a", "A", "e", "n", "N", "RET"]);
        for whole in [false, true] {
            let mut question = Question::new(plan.clone());
            question.details = Some("a\nb".to_owned());
            question.whole = whole;
            let own = question.shown(width, 20);
            question.chords = true;
            let chords = question.shown(width, 20);
            assert_eq!(own.rows, chords.rows, "{width}, whole: {whole}");
            assert!(chords.text.contains("C-c y") && !own.text.contains("C-c y"));
        }
    }
}
