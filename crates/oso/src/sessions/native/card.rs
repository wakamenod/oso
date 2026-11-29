//! A native session's card (ADR 0165, step 2e-2, the author's (a) on Q1 to Q4; ADR 0170's `Card`
//! dock): what an `AskUserQuestion` or an `ExitPlanMode` that waits for the person shows, as text
//! and faces; the answers of the questions are `request::questions`' (ADR 0182, R2a). `call` makes
//! the card from what the request says. Another call is a block in the conversation (ADR 0182).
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
//! - A card grows to what it says, up to the rows the caller has, and pages past that (`body`): an
//!   option may be chosen only once it has been on screen (ADR 0180). `RET` shows a whole plan in
//!   it, at most [`MAX_WHOLE`] rows, with the keys on its title row.

mod body;
pub mod call;
mod frame;
mod rows;

use self::body::{Body, Page};
pub use self::call::question;
pub use self::frame::Shown;
use self::frame::{BOTTOM, Key, MIN_WIDTH, chips, room_in};
use self::rows::{Break, Row, rows_of};
use super::render::Face;
pub use super::request::questions::{Questions, Step};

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
    page: Box<Page>,
}

impl Question {
    /// What `card` asks, shown from its start.
    pub fn new(card: Card) -> Self {
        Self {
            card,
            details: None,
            whole: false,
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
            return whole(&self.card, details, width);
        }
        let keys = self.card.keys();
        match &self.card {
            Card::Questions(questions) => {
                (self.page).shown((width, room), keys, || Body::question(questions, width))
            }
            Card::Plan { plan, cut } => {
                (self.page).shown((width, room), keys, || Body::plan(plan, *cut, width))
            }
        }
    }

    /// Turns `pages` pages on, back if negative. Whether the page changed.
    pub fn turn(&mut self, pages: isize) -> bool {
        self.grows() && self.page.turn(pages)
    }

    /// The card as drawn last is on screen.
    pub fn on_screen(&mut self) {
        self.page.on_screen();
    }

    /// Whether option `number` of the question, from 1, has been on screen: only then may the
    /// person choose it.
    pub fn has_shown(&self, number: usize) -> bool {
        self.page.has_shown(number)
    }

    /// Whether the question offers option `number`, from 1.
    pub fn offers(&self, number: usize) -> bool {
        match &self.card {
            Card::Questions(questions) => (questions.current())
                .is_some_and(|asked| (1..=asked.options.len()).contains(&number)),
            Card::Plan { .. } => false,
        }
    }

    /// Turns to option `number`, from 1.
    pub fn go_to(&mut self, number: usize) {
        self.page.go_to(number);
    }

    /// The question went through `step`: the next one starts at its first page.
    pub fn stepped(&mut self, step: Step) {
        match step {
            Step::Next | Step::Done => *self.page = Page::default(),
            Step::Toggled => {
                if let Card::Questions(questions) = &self.card {
                    self.page.remark(questions);
                }
            }
            Step::Nothing | Step::Unmarked | Step::Blank => {}
        }
    }
}

/// What a card asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Card {
    /// Questions to answer.
    Questions(Questions),
    /// A plan to approve, and whether the request cut it.
    Plan { plan: String, cut: bool },
}

impl Card {
    /// Its keys, the card's last row.
    fn keys(&self) -> &'static [Key] {
        match self {
            Self::Questions(questions) if questions.current().is_some_and(|asked| asked.multi) => {
                &[
                    ("1-9", "choose or unchoose", "choose"),
                    ("RET", "done", "done"),
                    ("o", "in your words", "own"),
                    ("n", "decline", "decline"),
                ]
            }
            Self::Questions(_) => &[
                ("1-9", "choose", "choose"),
                ("o", "in your words", "own"),
                ("n", "decline", "decline"),
            ],
            // `a` and `A` approve too, with that mode after it (part 3d).
            Self::Plan { .. } => &[
                ("y", "approve", "approve"),
                ("a", "accept edits", "edits"),
                ("A", "auto", "auto"),
                ("e", "edit", "edit"),
                ("n", "no", "no"),
                ("N", "note", "note"),
                ("RET", "all", "all"),
            ],
        }
    }
}

/// `card` shown whole, `details`, as `RET` asks, `width` cells wide: its keys on the title row,
/// as the rows below may be many, then every row of it fenced, at most [`MAX_WHOLE`], scrolled
/// as any buffer is, and the frame's bottom; `RET` goes back to the card.
fn whole(card: &Card, details: &str, width: usize) -> Shown {
    let mut shown = Shown::default();
    let before_ret = (card.keys().iter().copied()).take_while(|(key, ..)| *key != "RET");
    let keys: Vec<Key> = before_ret.chain([("RET", "back", "back")]).collect();
    shown.top(&chips("All of it:", &keys, width), width);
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
