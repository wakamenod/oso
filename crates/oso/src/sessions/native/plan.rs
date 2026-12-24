//! A plan that waits for the person, as its block shows it (ADR 0353, "A plan"): its text drawn whole
//! for a width, and what of it was read, kept in the plan's own bytes. Nothing draws it yet: step 6 does.
//!
//! Must not depend on: the app, the editor or the clock; the caller gives the plan, the width, what its
//! window shows and the times.
//!
//! - A [`Plan`]'s text never changes: another text, an edit's or a new request's, is another [`Plan`],
//!   nothing of it read. So what was read can never stand for words that were not there.
//! - [`Reading`] alone judges what was read, by the rows as drawn, as it does for a call (ADR 0182).
//! - At another width, or as written and back, what was read goes through the plan's bytes to the new
//!   rows (`drawn`). What is not sure to have been shown is not read.

mod drawn;
#[cfg(test)]
mod fuzz_tests;
#[cfg(test)]
mod tests;

use std::time::Instant;

use self::drawn::Drawn;
use super::render::Rendered;
use super::request::body::Hidden;
use super::request::reading::{Reading, View};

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

    /// Draws it in `look`: what was read of it stays so. Whether anything changed.
    pub fn draw(&mut self, look: Look) -> bool {
        if self.look == look {
            return false;
        }
        self.look = look;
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

    /// What of its text as drawn was read.
    pub fn reading(&self) -> &Reading {
        &self.reading
    }

    /// As [`Reading::look`], at its text as drawn.
    pub fn look(&mut self, view: &View, presented: bool, now: Instant) -> bool {
        self.reading.look(view, presented, now)
    }
}
