//! How a native session's turns ended, in its rows (ADR 0327): each end's row, and which of its
//! line, its row and the row above the composer says how long it took and when it ended.
//!
//! Must not depend on: threads, files, the clock or the UI; methods of [`Rows`] over its own state.
//!
//! - One place says the time. A turn that folded to one line has it there. Of any other its row
//!   says it, once a message follows: until then the row above the composer does.

use super::{Ended, Kind, RowChange, Rows, TurnEnded};
use crate::sessions::native::status::Clock;
use crate::sessions::native::when::Days;

/// When a session's turns ended.
#[derive(Debug, Default)]
pub(super) struct Ends {
    pub(super) days: Days,
    /// The row of the newest end, where that is to say its time once a message follows.
    waits: Option<usize>,
}

impl Rows {
    /// It is `clock` now, if the time zone is known: the turns that end from now on say when.
    pub fn set_clock(&mut self, clock: Option<Clock>) {
        self.ends.days.set(clock);
    }

    /// Folds the turn that `result` ends, now, and adds its end's row: `command` if it was one's
    /// that the CLI ran itself. The rows that changed.
    pub(super) fn end_turn(&mut self, result: TurnEnded, command: bool) -> Vec<RowChange> {
        let to = self.rows.len();
        let from = std::mem::replace(&mut self.turn_from, to + 1);
        let now = self.ends.days.now();
        let (mut changes, said) = self.fold_split_turn(from, to, (result.millis, now));
        // A command the CLI ran itself, such as `/model`, is no turn whose time matters.
        let waits = !said && !command;
        let ended = Ended {
            when: now
                .filter(|_| waits)
                .and_then(|at| self.ends.days.show(Some(at))),
            cost_usd: self.spent.turn(&result),
            result,
            command,
            says_time: false,
        };
        let added = self.push(Kind::Result(Box::new(ended)), 0, false);
        self.ends.waits = waits.then_some(to);
        changes.push(added);
        changes
    }

    /// The row of the newest end that came, unless a message came after it.
    fn newest_end_row(&self) -> Option<usize> {
        let at = (self.rows.iter()).rposition(|row| {
            !matches!(
                row.kind,
                Kind::Note(_) | Kind::Shelled(_) | Kind::Compacted { .. }
            )
        })?;
        matches!(self.rows[at].kind, Kind::Result(_)).then_some(at)
    }

    /// How the newest turn ended, unless a message came after it: none of a command the CLI ran
    /// itself, such as `/model`.
    pub fn newest_end(&self) -> Option<&Ended> {
        match &self.rows[self.newest_end_row()?].kind {
            Kind::Result(ended) if !ended.command => Some(&**ended),
            _ => None,
        }
    }

    /// The end whose time waits for the next message says it, if one came: its row changed.
    pub(super) fn time_of_end(&mut self) -> Option<RowChange> {
        let at = self.ends.waits?;
        if self.newest_end_row() == Some(at) {
            return None;
        }
        self.ends.waits = None;
        let Kind::Result(ended) = &mut self.rows.get_mut(at)?.kind else {
            return None;
        };
        ended.says_time = true;
        Some(RowChange::Changed(at))
    }
}

#[cfg(test)]
mod tests;
