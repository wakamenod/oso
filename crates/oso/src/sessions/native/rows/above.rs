//! Rows kept free above a session's live ones, for the earlier turns that come after them (ADR 0341, step 7.4).
//!
//! Must not depend on: threads, files or the UI; methods of [`Rows`] over its own state.
//!
//! - Many places know a row by its number, and so does work under way on other threads. So no live row's number
//!   changes: the earlier turns take numbers that were kept free as the process was taken over.
//! - A free row is a hidden note with no text: it takes no bytes, is no part of the conversation, and no result can
//!   land on it.
//! - The earlier turns fill the last of them. Those with no room are left out, the oldest first, up to a message of
//!   the person's.
//! - What the live rows know of a call wins over what the earlier turns say of one with its id.

use std::ops::Range;

use super::{Kind, Row, Rows};

/// Earlier turns put in the free rows.
#[derive(Debug, PartialEq, Eq)]
pub struct Filled {
    /// Their rows, none of them drawn.
    pub rows: Range<usize>,
    /// How many messages of the person's had no room.
    pub prompts_left_out: usize,
}

impl Rows {
    /// Rows of the same session with nothing in them, for its earlier turns to be folded in by themselves.
    pub fn beside(&self) -> Rows {
        Rows {
            width: self.width,
            started_by: self.started_by.clone(),
            ..Rows::new(self.directory.clone())
        }
    }

    /// Keeps `count` rows free after the rows there are, before anything live is added: which.
    pub fn keep_free(&mut self, count: usize) -> Range<usize> {
        let from = self.rows.len();
        let free = Row {
            kind: Kind::Note(String::new()),
            depth: 0,
            folded: false,
            gap: false,
            hidden: true,
            worked: None,
            unread: None,
        };
        self.rows.resize(from + count, free);
        // No turn starts at one.
        self.turn_from = self.rows.len();
        from..self.rows.len()
    }

    /// Has row `at`, one kept free, be a note that says `text`.
    pub fn fill_note(&mut self, at: usize, text: &str) {
        if let Some(row) = self.rows.get_mut(at) {
            row.kind = Kind::Note(text.to_owned());
            row.hidden = false;
        }
    }

    /// Puts `earlier`, the rows of turns before the live ones, in the last of the rows `free`, which
    /// [`Rows::keep_free`] gave and nothing filled since.
    pub fn fill_free(&mut self, free: Range<usize>, mut earlier: Rows) -> Filled {
        let over = earlier.rows.len().saturating_sub(free.len());
        let prompt = |row: &Row| matches!(row.kind, Kind::Prompt(_) | Kind::Brief { .. });
        // Whole turns: with no room for the newest one, none.
        let skip = match over {
            0 => 0,
            _ => (earlier.rows[over..].iter())
                .position(prompt)
                .map_or(earlier.rows.len(), |at| over + at),
        };
        let left_out = earlier.rows.drain(..skip);
        let prompts_left_out = left_out.filter(prompt).count();
        let start = free.end - earlier.rows.len();
        // Where row `row` of the earlier ones is now, if it is not left out.
        let now = |row: usize| Some(row.checked_sub(skip)? + start);
        for (at, mut row) in (start..).zip(earlier.rows) {
            if let Some(worked) = &mut row.worked {
                worked.moved(&now);
            }
            self.rows[at] = row;
        }
        for (id, (row, slot)) in earlier.calls {
            if let Some(row) = now(row) {
                self.calls.entry(id).or_insert((row, slot));
            }
        }
        let before = self.anchors.partition_point(|anchor| *anchor < start);
        let anchors = earlier.anchors.into_iter().filter_map(now);
        self.anchors.splice(before..before, anchors);
        Filled {
            rows: start..free.end,
            prompts_left_out,
        }
    }
}

#[cfg(test)]
mod tests;
