//! What a native session does now in one of oso's own words, for its row of `*Spaces*` (ADR 0306,
//! "At the right edge, as amended"), and how long a word stays.
//!
//! Must not depend on: threads, the UI or the clock; the caller gives each instant.
//!
//! - The words are [`word`]'s and a few fixed ones, none longer than [`CELLS`]: the row keeps a
//!   place that wide, too narrow for the names the row above the composer says.
//! - What runs is read from the turn's rows, as that row reads it, and only once an event came that
//!   may change it.
//! - What is said stays for [`HOLD`] at least, then the newest takes its place, or nothing. A
//!   word after nothing is said at once, and the turn's end says nothing at once.

use std::fmt;
use std::time::{Duration, Instant};

use super::{Runs, runs};
use crate::sessions::driver::claude::wire::Event;
use crate::sessions::driver::event::Part;
use crate::sessions::driver::event::call::Kind;
use crate::sessions::native::rows::{Row, Rows, Tool};

/// The most cells it takes: `compacting`, `Agent ×99+`.
pub const CELLS: usize = 10;

/// How long what is said stays, so that quick tools do not flicker.
pub const HOLD: Duration = Duration::from_secs(1);

/// What is said of a session at work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Said {
    #[default]
    Nothing,
    /// One word, and how many calls run under it: `Edit`, `Read ×3`. `thinking`, `writing` and
    /// `compacting` are one.
    Word(&'static str, usize),
    /// How many calls run, under several words.
    Tools(usize),
}

impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Said::Nothing => Ok(()),
            Said::Word(word, 0 | 1) => f.write_str(word),
            Said::Word(word, n @ 2..=99) => write!(f, "{word} ×{n}"),
            Said::Word(word, _) => write!(f, "{word} ×99+"),
            Said::Tools(n @ 0..=99) => write!(f, "{n} tools"),
            Said::Tools(_) => f.write_str("99+ tools"),
        }
    }
}

/// oso's word for `tool`: its kind's, but where tools of one kind have words of their own.
fn word(tool: &Tool) -> &'static str {
    match (tool.kind, tool.name.as_str()) {
        (Kind::Run, _) => "Bash",
        (Kind::Read, _) => "Read",
        (Kind::Edit, "Write") => "Write",
        (Kind::Edit, _) => "Edit",
        (Kind::Search, "Grep") => "Grep",
        (Kind::Search, "Glob") => "Glob",
        (Kind::Search, _) => "Search",
        (Kind::Fetch, _) => "Web",
        (Kind::Agent, _) => "Agent",
        (Kind::Other, "Skill") => "Skill",
        (Kind::Question | Kind::Plan | Kind::Todo | Kind::Channel | Kind::Other, _) => "tool",
    }
}

/// What the session does whose turn's rows are `turn`, `compacting` its conversation or not: its
/// calls first.
fn does(turn: &[Row], compacting: bool) -> Said {
    match runs(turn, word) {
        Runs::Tools(word, n) => Said::Word(word, n),
        Runs::Several(n) => Said::Tools(n),
        _ if compacting => Said::Word("compacting", 1),
        Runs::Streams(word) => Said::Word(word, 1),
        Runs::Nothing => Said::Nothing,
    }
}

/// The word said of a session, and whether another may be due.
#[derive(Debug, Default)]
pub struct Word {
    said: Said,
    /// When `said` was first said.
    since: Option<Instant>,
    /// An event came since the turn's rows were last read.
    unread: bool,
}

impl Word {
    /// `event` came: the rows are to be read again. The turn's end ends what is said.
    pub fn event(&mut self, event: &Event) {
        match event {
            Event::TurnEnded { .. } => *self = Self::default(),
            // More of a block that streams already.
            Event::Partial(partial) if matches!(partial.part, Part::Delta { .. }) => {}
            _ => self.unread = true,
        }
    }

    /// Says what the session of `rows` does at `now`, once what is said has stayed its time.
    /// Whether that changed what is said.
    pub fn settle(&mut self, now: Instant, rows: &Rows, compacting: bool) -> bool {
        if !self.unread || self.held_until().is_some_and(|until| now < until) {
            return false;
        }
        self.unread = false;
        let does = does(rows.under_way(), compacting);
        if does == self.said {
            return false;
        }
        self.said = does;
        self.since = Some(now);
        true
    }

    /// When what is said may change, if it waits for that.
    pub fn due(&self) -> Option<Instant> {
        self.held_until().filter(|_| self.unread)
    }

    /// Until when what is said stays: nothing said holds nothing.
    fn held_until(&self) -> Option<Instant> {
        self.since
            .filter(|_| self.said != Said::Nothing)
            .map(|since| since + HOLD)
    }

    /// What is said of it.
    pub fn said(&self) -> Said {
        self.said
    }
}

#[cfg(test)]
mod tests;
