//! The text a program was built from, and its lines in the text now and back (ADR 0371).
//!
//! Must not depend on: `buffer`, `editor` or `window`; it sees only texts and splices.
//!
//! - No line is guessed: [`Unplaced`] says why one has no place in the text built from.

use super::{LineAt, Through, Trail, grown};
use crate::rope::Rope;
use crate::syntax::Splice;

#[cfg(test)]
mod tests;

/// Why a line has no place in the text a program was built from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unplaced {
    /// No text was kept: no program was built, or the file was not open then.
    NoText,
    /// The buffer had unsaved edits, or was loading, so the build read another text.
    Unsaved,
    /// The text is larger than one that is kept.
    TooLarge,
    /// The texts kept of the other files leave no room for it.
    NoRoom,
    /// Nobody said yet whether the file on disk was this text all through the build.
    Unchecked,
    /// The file on disk was another as the build began, or changed while it ran.
    OnDisk,
    /// The file could not be read, is no regular file or is not in the project.
    NotRead,
    /// It may hold secrets.
    Secret,
    /// The file was loaded anew since.
    Loaded,
    /// There were more edits since than are kept.
    TooManyEdits,
    /// The line itself is new or was replaced since, could be one of several, or was past the limit of what is
    /// read to find lines.
    Changed,
    /// The line is not the one the breakpoint was set on, which was not found as the file was read.
    Lost,
}

impl Unplaced {
    /// The words that say why.
    pub const fn words(self) -> &'static str {
        match self {
            Self::NoText => "the file was not open when the program was built",
            Self::Unsaved => "the file had unsaved edits when the program was built",
            Self::TooLarge => "the file is too large",
            Self::NoRoom => "too many files are open",
            Self::Unchecked => "the file on disk was not looked at yet",
            Self::OnDisk => "the file on disk was changed before or during the build",
            Self::NotRead => "the file could not be read before the build",
            Self::Secret => "the file may hold secrets",
            Self::Loaded => "the file was loaded again since the program was built",
            Self::TooManyEdits => "too many edits since the program was built",
            Self::Lost => "the line is not the one it was set on",
            Self::Changed => "the line is not in the program that was built",
        }
    }
}

/// The text a program was built from, and what the edits since did to it: at most
/// [`MAX_SPLICES`] splices, which hold no text.
#[derive(Clone)]
pub(crate) struct Built {
    text: Rope,
    trail: Trail,
}

impl Built {
    pub(crate) fn new(text: Rope) -> Self {
        let trail = Trail::new(text.len());
        Self { text, trail }
    }

    /// How many bytes the text has.
    pub(crate) fn len(&self) -> usize {
        self.text.len()
    }

    /// Takes in the edits of `trail`. Returns whether lines can still be told apart: false once
    /// there were more edits than are kept.
    #[must_use]
    pub(crate) fn push(&mut self, trail: &Trail) -> bool {
        self.trail.push(&trail.splices);
        self.trail.exact &= trail.exact;
        self.trail.exact
    }

    /// Where the lines `rows` of the text it was built from are in the text `now`.
    pub(crate) fn lines_now(&self, rows: &[usize], now: &Rope) -> Vec<LineAt> {
        let back = self.trail.back();
        both_ways(
            rows,
            Through::new(&self.trail.splices, &self.text, now),
            Through::new(&back, now, &self.text),
        )
    }

    /// Where the lines `rows` of the text `now` were in the text it was built from.
    pub(crate) fn lines_then(&self, rows: &[usize], now: &Rope) -> Vec<LineAt> {
        let back = self.trail.back();
        both_ways(
            rows,
            Through::new(&back, now, &self.text),
            Through::new(&self.trail.splices, &self.text, now),
        )
    }
}

/// Where `way` takes the lines `rows`: known to be there only if `back` takes one to where it was,
/// as two lines that came to one cannot both be it. All share the limits of the two.
fn both_ways(rows: &[usize], mut way: Through<'_>, mut back: Through<'_>) -> Vec<LineAt> {
    (rows.iter())
        .map(|row| {
            let at = way.line(*row);
            let there = LineAt {
                row: *row,
                there: true,
            };
            LineAt {
                there: at.there && back.line(at.row) == there,
                ..at
            }
        })
        .collect()
}

impl Trail {
    /// The way back: what makes the text before of the text after.
    fn back(&self) -> Vec<Splice> {
        let mut shift = 0isize;
        (self.splices.iter())
            .map(|splice| {
                let start = splice.start.saturating_add_signed(shift);
                shift += grown(splice);
                Splice {
                    start,
                    old_len: splice.new_len,
                    new_len: splice.old_len,
                }
            })
            .collect()
    }
}
