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

mod body;
pub mod call;
mod frame;
mod rows;

use self::body::{Body, Page};
pub use self::call::question;
pub use self::frame::Shown;
use self::frame::{BOTTOM, Key, MIN_WIDTH, Pieces, chips, room_in};
use self::rows::{Break, Row, rows_of};
use super::render::Face;

/// The rows a card is drawn in while no window shows it.
pub const UNSHOWN_ROWS: usize = 12;
/// The most rows `RET`'s whole view fences.
pub const MAX_WHOLE: usize = 2000;
/// The narrowest window a card is read in, in cells: a narrower one cuts each of its rows.
pub const NARROWEST: usize = MIN_WIDTH;

/// What a card asks the person: what `RET` shows of it whole, once
/// asked, whether the card shows that now, and where its page is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub card: Card,
    pub details: Option<String>,
    pub whole: bool,
    /// Whether the card says the chords that answer it from its session's composer, as point is there,
    /// and not its own keys (ADR 0308).
    pub chords: bool,
    page: Box<Page>,
}

impl Question {
    /// What `card` asks, shown from its start.
    pub fn new(card: Card) -> Self {
        Self {
            card,
            details: None,
            whole: false,
            chords: false,
            page: Box::default(),
        }
    }

    /// Whether the card grows to what it says, and pages past that: not while it shows all of a
    /// plan.
    pub fn grows(&self) -> bool {
        !self.whole
    }

    /// The card as text `width` cells wide and, if it [grows](Self::grows), at most `room` rows
    /// tall.
    pub fn shown(&mut self, width: usize, room: usize) -> Shown {
        if let (true, Some(details)) = (self.whole, &self.details) {
            return whole(self.chords, details, width);
        }
        let keys = key_rows("", self.chords, ("RET", "all", "all"), width);
        let Card::Plan { plan, cut } = &self.card;
        (self.page).shown((width, room), &keys, || Body::plan(plan, *cut, width))
    }

    /// Turns `pages` pages on, back if negative. Whether the page changed.
    pub fn turn(&mut self, pages: isize) -> bool {
        self.grows() && self.page.turn(pages)
    }

    /// The card as drawn last is on screen.
    pub fn on_screen(&mut self) {
        self.page.on_screen();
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

/// The chords that answer it from its session's composer, and the key that goes to the others.
const CHORDS: [Key; 4] = [
    ("C-c y", "approve", "approve"),
    ("C-c d", "no", "no"),
    ("C-c D", "note", "note"),
    ("C-c C-j", "more", "more"),
];

/// The rows of a card's keys, `width` cells wide, after `said`: the composer's `chords`, or its own with
/// `ret`, what `RET` does. As many rows whichever it says, so that a move of point moves no row.
fn key_rows(said: &str, chords: bool, ret: Key, width: usize) -> Vec<Pieces> {
    let own: Vec<Key> = ANSWERS.into_iter().chain([ret]).collect();
    let own = chips(said, &own, width);
    let there = chips(said, &CHORDS, width);
    let rows = own.len().max(there.len());
    let mut says = if chords { there } else { own };
    says.resize_with(rows, Pieces::new);
    says
}

/// A card shown whole, `details`, as `RET` asks, `width` cells wide: its keys, or the composer's
/// `chords`, on the title row, as the rows below may be many, then every row of it fenced, at most
/// [`MAX_WHOLE`], scrolled as any buffer is, and the frame's bottom; `RET` goes back to the card.
fn whole(chords: bool, details: &str, width: usize) -> Shown {
    let mut shown = Shown::default();
    let keys = key_rows("All of it:", chords, ("RET", "back", "back"), width);
    shown.top(&keys, width);
    let (rows, more) = rows_of(details, room_in(width), Break::Exact, MAX_WHOLE);
    for row in &rows {
        shown.fenced_row(row, Face::Target, width);
    }
    if more {
        let said = Row::said("… the rest is not shown here", room_in(width));
        shown.fenced_row(&said, Face::Dim, width);
    }
    shown.edge(BOTTOM, &[], width);
    shown
}

#[cfg(test)]
mod grow_tests;
#[cfg(test)]
mod tests;
