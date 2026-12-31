//! Blocks of code too slow for a slice: which of a document's fences, elements and src blocks
//! stay plain so that the rest keeps its colours (ADR 0111).
//!
//! Must not depend on: buffers, windows or faces; it sees offsets and splices, and runs only on
//! the worker.
//!
//! - A block is known by where it starts, mapped through edits: one whose opening line goes, or
//!   that no longer holds code, is forgotten.
//! - A listed block is not parsed. The first edit inside it has it tried once more, as a block
//!   may have been slow only because the system held the thread back; one that is slow again
//!   stays plain through every later edit, until it was coloured.
//! - A piece that fails with no such block to blame fails its document, as before, and so does
//!   the total limit.

use std::ops::Range;
use std::time::{Duration, Instant};

use oso_core::syntax::Splice;

use super::{Document, Failure, Highlighted};
use crate::language::Language;
use crate::pending::Pending;

/// A document's slow blocks.
pub(super) struct Slow {
    blocks: Pending,
    /// Blocks an edit had tried again, not coloured since.
    retried: Pending,
    /// The listed blocks the newest piece met.
    pub(super) met: Vec<Range<usize>>,
    /// The block of the newest piece that took longest, on the wall clock.
    longest: Option<(Duration, Range<usize>)>,
}

impl Default for Slow {
    fn default() -> Self {
        Self {
            blocks: Pending::apart(),
            retried: Pending::apart(),
            met: Vec::new(),
            longest: None,
        }
    }
}

impl Slow {
    /// Whether the block that starts at `start` stays plain.
    pub(super) fn holds(&self, start: usize) -> bool {
        starts(&self.blocks, start)
    }

    /// A new piece starts.
    pub(super) fn begin(&mut self) {
        self.met.clear();
        self.longest = None;
    }

    /// The piece's code of `block` ran since `started`.
    pub(super) fn ran(&mut self, block: &Range<usize>, started: Instant) {
        let took = started.elapsed();
        if self.longest.as_ref().is_none_or(|(most, _)| took > *most) {
            self.longest = Some((took, block.clone()));
        }
    }

    /// The newest piece, `piece`, was painted: of the blocks listed there, those it met stay.
    pub(super) fn painted(&mut self, piece: &Range<usize>) {
        if self.blocks.ranges().is_empty() && self.retried.ranges().is_empty() {
            return;
        }
        // A block it met may run past its ends.
        let (first, last) = (self.met.first(), self.met.last());
        let start = first.map_or(piece.start, |met| met.start.min(piece.start));
        let end = last.map_or(piece.end, |met| met.end.max(piece.end));
        let was = self.retried.clone();
        self.blocks.swap(start..end, &self.met);
        self.met.retain(|met| starts(&was, met.start));
        self.retried.swap(start..end, &self.met);
    }

    /// Follows a batch of edits, and lets a block tried only once be tried again if one is
    /// inside it.
    pub(super) fn edit(&mut self, splices: &[Splice]) {
        let inside = |block: &Range<usize>| {
            let at = splices.partition_point(|splice| splice.start + splice.old_len <= block.start);
            splices
                .get(at)
                .is_some_and(|splice| splice.start < block.end)
        };
        let again: Vec<_> = (self.blocks.ranges().iter())
            .filter(|block| inside(block) && !starts(&self.retried, block.start))
            .cloned()
            .collect();
        for block in &again {
            self.blocks.remove(block.clone());
        }
        self.retried.add(again);
        self.blocks.map(splices);
        self.retried.map(splices);
    }

    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Whether one of `blocks` starts at `start`.
fn starts(blocks: &Pending, start: usize) -> bool {
    let ranges = blocks.ranges();
    ranges
        .binary_search_by_key(&start, |block| block.start)
        .is_ok()
}

impl Document {
    /// A piece that ran `took` of the worker's time was too slow: lists the block that ran most
    /// of it, so that the piece is done again without it. `None` then, or the document's failure
    /// if no block did, or in a language whose nested code is not in blocks of its own.
    ///
    /// The block's wall time is never less than the thread's in it, so a thread held back
    /// elsewhere in the piece does not hide the block.
    pub(super) fn too_slow(&mut self, took: Duration) -> Option<Highlighted> {
        let apart = matches!(
            self.language,
            Language::Markdown
                | Language::Html
                | Language::Org
                | Language::Ocamllex
                | Language::Menhir
        );
        match self.slow.longest.take() {
            Some((ran, block)) if apart && ran >= took / 2 => {
                self.slow.blocks.add([block]);
                None
            }
            _ if self.leave_part_plain(took) => None,
            _ => {
                self.fail(Failure::TooSlow);
                Some(Highlighted::Failed(Failure::TooSlow))
            }
        }
    }
}

#[cfg(test)]
mod tests;
