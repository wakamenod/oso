//! A plan that waits for the person, as its block shows it (ADR 0353, "A plan"): its text drawn whole
//! for a width, and what of it was read, kept in the plan's own bytes. `approving` is one that waits, with its title.
//!
//! Must not depend on: the app, the editor or the clock; the caller gives the plan, the width, what its
//! window shows and the times.
//!
//! - A [`Plan`]'s text never changes: another text, an edit's or a new request's, is another [`Plan`],
//!   nothing of it read. So what was read can never stand for words that were not there.
//! - [`Reading`] alone judges what was read, by the rows as drawn, as it does for a call (ADR 0182).
//! - Only a table's lines are another at another width: without one, a plan stays as it was drawn.
//! - At another width, or as written and back, what was read goes through the plan's bytes to the new
//!   rows (`drawn`). What is not sure to have been shown is not read.

mod approving;
mod drawn;
#[cfg(test)]
mod fuzz_tests;
#[cfg(test)]
pub(crate) mod measure_tests;
#[cfg(test)]
mod others_tests;
#[cfg(test)]
mod tests;

use std::time::Instant;

pub use self::approving::Approving;
use self::drawn::Drawn;
use super::render::Rendered;
use super::request::body::Hidden;
use super::request::reading::{Left, Reading, View};

/// How a plan is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// The cells of its window's text area.
    pub width: usize,
    /// As its text is written, as `RET` asks, and as it is where nothing is highlighted: bold and code
    /// could not be told apart.
    pub written: bool,
}

/// What a plan's request says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// The plan.
    pub plan: String,
    /// Its request cut it.
    pub cut: bool,
    /// The other fields its request gives, as a call's block has them, and what of them is left out.
    pub others: Option<(Rendered, Hidden)>,
}

/// A plan, its text as drawn, and what of it was read.
#[derive(Clone, Debug)]
pub struct Plan {
    asked: Asked,
    look: Look,
    drawn: Drawn,
    reading: Reading,
}

impl Plan {
    /// What `asked` says, in `look`, nothing of it read.
    pub fn new(asked: Asked, look: Look) -> Self {
        let drawn = Drawn::new(&asked, look);
        // A plan not all shown is never all read.
        let hidden = match &asked.others {
            Some((_, hidden)) if *hidden != Hidden::Nothing => *hidden,
            _ if asked.cut => Hidden::Lines(0),
            _ => Hidden::Nothing,
        };
        let reading = Reading::begun(&drawn.out.text, hidden, drawn.rows_of(&[]), false);
        Self {
            asked,
            look,
            drawn,
            reading,
        }
    }

    /// Draws it in `look`: what was read of it stays so. Whether it was drawn anew, which one with no
    /// table is not for another width.
    pub fn draw(&mut self, look: Look) -> bool {
        let before = std::mem::replace(&mut self.look, look);
        if before.written == look.written && !self.drawn.differs(before.width, look.width) {
            return false;
        }
        let read = self.drawn.bytes_of(self.reading.ranges());
        self.drawn = Drawn::new(&self.asked, look);
        let (rows, reading) = (self.drawn.rows_of(&read), &self.reading);
        let (hidden, seen) = (reading.hidden(), reading.may_ask());
        self.reading = Reading::begun(&self.drawn.out.text, hidden, rows, seen);
        true
    }

    /// Its text as drawn, with no line break after its last row unless that is empty.
    pub fn text(&self) -> &Rendered {
        &self.drawn.out
    }

    /// The plan as its request gives it.
    pub fn source(&self) -> &str {
        &self.asked.plan
    }

    /// Whether its request cut it.
    pub fn cut(&self) -> bool {
        self.asked.cut
    }

    /// The byte of the plan that byte `at` of its text as drawn shows, or the next one shown.
    pub fn byte_at(&self, at: usize) -> usize {
        self.drawn.byte_at(at)
    }

    /// Where the line of its text as drawn starts that shows byte `byte` of the plan.
    pub fn line_of(&self, byte: usize) -> usize {
        self.drawn.line_of(byte)
    }

    /// What is left before an approval takes it, as [`Reading::left`]; what was not read is from its row's
    /// start, where only oso's own is before it.
    pub fn left(&self) -> Option<Left> {
        self.reading.left().map(|left| match left {
            Left::Unread(at) => Left::Unread(self.drawn.row_or(at)),
            left => left,
        })
    }

    /// What of its text as drawn was read.
    pub fn reading(&self) -> &Reading {
        &self.reading
    }

    /// As [`Reading::look`], at its text as drawn.
    pub fn look(&mut self, view: &View, presented: bool, now: Instant) -> bool {
        self.reading.look(view, presented, now)
    }
}
