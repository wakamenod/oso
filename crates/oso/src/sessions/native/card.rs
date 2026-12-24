//! A native session's card (ADR 0165, step 2e-2, the author's (a) on Q1 to Q4; ADR 0170's `Card`
//! dock): what an `ExitPlanMode` that waits for the person shows, as text and faces. `call` makes
//! the card from what the request says. A call and questions are blocks in the conversation (ADR
//! 0182).
//!
//! Must not depend on: threads, the stream or the UI; the caller gives what the call says, the
//! card's width and the keys' meaning, and docks the text.
//!
//! - oso's words are the card's first row, its title, and its last, the keys, the top and the
//!   bottom of its frame; what Claude
//!   wrote (a question, its options, a plan) is fenced between
//!   them, each row of it after the frame's left side, `│ `, in a face of its own, so that none
//!   of it can stand as a key row or pass for oso's own words (ADR 0170). The frame and the
//!   title are in [`Face::CardTitle`] and the keys' chips in [`Face::CardKey`], which oso's own
//!   spans alone take, and what is drawn behind a chip comes from that face, never from what a
//!   text holds (ADR 0180). Each of Claude's line breaks starts a row of
//!   its own, and a row longer than the card is broken into rows at its width, measured as
//!   the display draws it, the rows it goes on to fenced `┊ `: no text of Claude's runs past
//!   the card's edge or wraps unfenced, and a row is one row on screen. A mark that would
//!   start a row goes on `◌`, as it would join the fence.
//! - A card grows to what it says, up to the rows the caller has, and pages past that (`body`,
//!   ADR 0180). `RET` shows a whole plan in it, at most [`MAX_WHOLE`] rows, with the keys on its
//!   title row.
//! - Under a plan are the other fields its request gives, as a call's block has them, after a row of
//!   oso's: an approval gives them back too, so they are read as the plan is, and where they are not all
//!   shown, neither is it.
//! - What of a plan was read is kept in its own bytes, by a call's rule (`request::reading`, ADR 0182),
//!   whichever rows a width or `RET` breaks it into.

mod body;
pub mod call;
mod frame;
mod rows;

use std::ops::Range;

use self::body::{Body, Keys, Page};
pub use self::call::question;
pub use self::frame::Shown;
use self::frame::{Key, MIN_WIDTH, Pieces, chips};
use super::request::body::{self as block, Hidden};
use super::request::reading::{Left, Reading};
use crate::sessions::driver::event::ask::Part;

/// The rows a card is drawn in while no window shows it.
pub const UNSHOWN_ROWS: usize = 12;
/// The most rows `RET`'s whole view fences.
pub const MAX_WHOLE: usize = 2000;
/// The narrowest window a card is read in, in cells: a narrower one cuts each of its rows.
pub const NARROWEST: usize = MIN_WIDTH;

/// What a card asks the person: whether it shows that whole now, as `RET` asks, where its page is, and
/// what of it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub card: Card,
    pub whole: bool,
    /// Whether the card says the chords that answer it from its session's composer, as point is there,
    /// and not its own keys (ADR 0308).
    pub chords: bool,
    /// What was read of a plan's bytes, and past its end of its other fields'.
    pub reading: Reading,
    /// The plan's other fields, if its request gives any.
    others: Option<Box<Others>>,
    page: Box<Page>,
}

/// The fields a plan's request gives beside it, as its card shows them, and whether that is not all.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Others {
    text: String,
    cut: bool,
}

impl Question {
    /// What `card` asks, shown from its start.
    pub fn new(card: Card) -> Self {
        let Card::Plan { plan, .. } = &card;
        Self {
            reading: Reading::plan(plan),
            others: None,
            card,
            whole: false,
            chords: false,
            page: Box::default(),
        }
    }

    /// As [`Self::new`], with the `others` fields that a plan's request gives.
    pub fn with_others(card: Card, others: &[Part]) -> Self {
        let mut question = Self::new(card);
        if others.is_empty() {
            return question;
        }
        let (mut text, hidden) = block::others(others);
        // Its last line's break would be a row of nothing.
        text.pop();
        let Card::Plan { plan, .. } = &question.card;
        question.reading = Reading::plan(&format!("{plan}\n{text}"));
        let cut = hidden != Hidden::Nothing;
        question.others = Some(Box::new(Others { text, cut }));
        question
    }

    /// Whether the card grows to what it says, and pages past that: not while it shows all of a
    /// plan.
    pub fn grows(&self) -> bool {
        !self.whole
    }

    /// The card as text `width` cells wide and, if it [grows](Self::grows), at most `room` rows
    /// tall.
    pub fn shown(&mut self, width: usize, room: usize) -> Shown {
        let unshown = self.cut();
        let Card::Plan { plan, cut } = &self.card;
        let others = self.others.as_ref().map(|others| others.text.as_str());
        let body = || Body::plan(plan, *cut, others, width);
        if self.whole {
            let read = !unshown && self.reading.all_read();
            let keys = key_rows("All of it:", (self.chords, true), width);
            return (self.page).whole(width, if read { &keys.read } else { &keys.unread }, body);
        }
        let mut keys = key_rows("", (self.chords, false), width);
        if unshown {
            keys.read.clone_from(&keys.unread);
        }
        (self.page).shown((width, room), (&keys, &self.reading), body)
    }

    /// What is left before an approval takes it, if anything is: as of a call, and all of a plan that
    /// is not all shown is never read (ADR 0182, "Reading").
    pub fn left(&self) -> Option<Left> {
        match self.reading.left() {
            None | Some(Left::End) if self.cut() => Some(Left::Hidden),
            left => left,
        }
    }

    /// The card's line `line`, as drawn last: the bytes of the plan it holds, and the cells up to their
    /// end.
    pub fn line(&self, line: usize) -> Option<(Range<usize>, usize)> {
        self.page.line(line)
    }

    /// The card drawn next shows the plan from byte `at` on, on its page. Whether it has a row of it.
    pub fn go(&mut self, at: usize) -> bool {
        let there = self.page.go(at);
        self.whole &= !there;
        there
    }

    /// As [`Self::go`], to its end.
    pub fn go_to_end(&mut self) -> bool {
        self.whole = false;
        self.page.go_to_end()
    }

    /// Whether the plan, or its other fields, are longer than oso keeps and shows.
    pub fn cut(&self) -> bool {
        let Card::Plan { cut, .. } = self.card;
        cut || self.others.as_ref().is_some_and(|others| others.cut)
    }

    /// Turns `pages` pages on, back if negative. Whether the page changed.
    pub fn turn(&mut self, pages: isize) -> bool {
        self.grows() && self.page.turn(pages)
    }
}

/// What a card asks: a plan, until ADR 0182's R3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Card {
    /// A plan to approve, and whether the request cut it.
    Plan { plan: String, cut: bool },
}

/// The keys of a plan's card that answer it. `a` and `A` approve too, with that mode after it (part 3d).
const ANSWERS: [Key; 6] = [
    ("y", "approve", "approve"),
    ("a", "accept edits", "edits"),
    ("A", "auto", "auto"),
    ("e", "edit", "edit"),
    ("n", "no", "no"),
    ("N", "note", "note"),
];

/// Those while more is left to read than its page shows: `y` turns to it, and `C-u y` asks (ADR 0182).
const UNREAD: [Key; 5] = [
    ("y", "read on", "read on"),
    ("e", "edit", "edit"),
    ("n", "no", "no"),
    ("N", "note", "note"),
    ("C-u y", "unread", "unread"),
];

/// The chords that answer it from its session's composer, and the key that goes to the others.
const CHORDS: [Key; 4] = [
    ("C-c y", "approve", "approve"),
    ("C-c d", "no", "no"),
    ("C-c D", "note", "note"),
    ("C-c C-j", "more", "more"),
];

/// The rows of a card's keys, `width` cells wide, after `said`, with all read that it does not show, and
/// before: the composer's `chords`, or its own, with `RET`, which goes back from the `whole` view. As
/// many rows whichever it says, so that neither a move of point nor a page moves a row.
fn key_rows(said: &str, (chords, whole): (bool, bool), width: usize) -> Keys {
    let ret = if whole { "back" } else { "all" };
    // The whole view is scrolled, and not drawn again as it was read.
    let once = |key| match whole {
        true => (key, "approve once read", "once read"),
        false => (key, "read on", "read on"),
    };
    let rows = |keys: &[Key], own: bool, first: Option<Key>| {
        let mut keys = keys.to_vec();
        keys.extend(own.then_some(("RET", ret, ret)));
        if let (Some(key), Some(at)) = (first, keys.first_mut()) {
            *at = key;
        }
        chips(said, &keys, width)
    };
    let own = [
        rows(&ANSWERS, true, None),
        rows(&UNREAD, true, Some(once("y"))),
    ];
    let there = [
        rows(&CHORDS, false, None),
        rows(&CHORDS, false, Some(once("C-c y"))),
    ];
    let most = own.iter().chain(&there).map(Vec::len).max().unwrap_or(0);
    let [read, unread] = if chords { there } else { own }.map(|mut rows| {
        rows.resize_with(most, Pieces::new);
        rows
    });
    Keys { read, unread }
}

#[cfg(test)]
mod grow_tests;
#[cfg(test)]
mod others_tests;
#[cfg(test)]
mod read_tests;
#[cfg(test)]
mod tests;
