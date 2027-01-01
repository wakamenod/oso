//! The parts of a document that a reader of oso's own reads line by line, as a Vue component's style in SCSS (ADR 0386).
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - Each part is a text of its own, with its reader's table over a rope of its own: what one leaves open changes nothing
//!   in the next. An edit in it is the table's to follow, and one that reaches past its ends has it read anew.
//! - It paints what it holds, but lists no definitions, as a style in CSS has none.

use std::ops::Range;
use std::time::Instant;

use oso_core::rope::Rope;
use oso_core::syntax::Splice;

use super::super::highlight::Piece;
use super::super::line_reader::{Kept, Lines};
use super::{Painted, Part, clip};
use crate::pending::Pending;

/// A part that is read line by line: where it is, and what its reader left along it.
pub(super) struct Read {
    pub(super) range: Range<usize>,
    kept: Box<dyn Kept>,
    /// Its own text, as of its newest pass.
    text: Rope,
    edited: bool,
}

impl Read {
    fn new(text: &Rope, range: Range<usize>, reader: &Lines) -> Self {
        Self {
            text: text.slice(range.clone()),
            kept: (reader.table)(range.len()),
            range,
            edited: true,
        }
    }

    /// Follows a batch of edits; false if one reaches past the part's ends, so that it is to be read anew.
    pub(super) fn map(&mut self, splices: &[Splice]) -> bool {
        let (mut before, mut grown) = (0_isize, 0_isize);
        let mut inner = Vec::new();
        for splice in splices {
            let end = splice.start + splice.old_len;
            let by = splice.new_len.cast_signed() - splice.old_len.cast_signed();
            if splice.start > self.range.end {
                break;
            } else if end < self.range.start {
                before += by;
            } else if splice.start >= self.range.start && end <= self.range.end {
                grown += by;
                let start = splice.start - self.range.start;
                inner.push(Splice { start, ..*splice });
            } else {
                return false;
            }
        }
        let start = self.range.start.saturating_add_signed(before);
        self.range = start..self.range.end.saturating_add_signed(before + grown);
        if !inner.is_empty() {
            self.kept.map(&inner);
            self.edited = true;
        }
        true
    }
}

impl Part {
    /// Keeps what was read of each text that is still one of `ranges`, and gives those to be read anew.
    pub(super) fn split_texts(
        &mut self,
        text: &Rope,
        ranges: &[Range<usize>],
    ) -> Vec<Range<usize>> {
        let Some(reader) = self.reader.as_ref().filter(|_| !self.too_slow) else {
            return Vec::new();
        };
        let mut before = std::mem::take(&mut self.texts).into_iter().peekable();
        let mut anew = Vec::new();
        for range in ranges {
            while before
                .next_if(|read| read.range.start < range.start)
                .is_some()
            {}
            let same = before.next_if(|read| read.range == *range);
            self.texts.push(same.unwrap_or_else(|| {
                anew.push(range.clone());
                Read::new(text, range.clone(), reader)
            }));
        }
        anew
    }

    /// Reads what was edited of each text until `deadline`, adding the lines to paint again to `changed`; false if the
    /// deadline came first.
    pub(super) fn read(&mut self, text: &Rope, deadline: Instant, changed: &mut Pending) -> bool {
        for read in self.texts.iter_mut().filter(|read| read.edited) {
            read.text = text.slice(read.range.clone());
            let Some(lines) = read.kept.read(&read.text, deadline) else {
                return false;
            };
            read.edited = false;
            let start = read.range.start;
            changed.add(
                lines
                    .into_iter()
                    .map(|line| start + line.start..start + line.end),
            );
        }
        true
    }

    /// What the texts that `piece` meets paint of it.
    pub(super) fn paint_texts(&self, piece: &Range<usize>, painted: &mut Painted) {
        let first = self
            .texts
            .partition_point(|read| read.range.end <= piece.start);
        for read in &self.texts[first..] {
            let start = read.range.start;
            let met = piece.start.max(start)..piece.end.min(read.range.end);
            if met.is_empty() {
                break;
            }
            let (whole, found) = (read.kept).paint(&read.text, met.start - start..met.end - start);
            if let Piece::Done(runs, ..) = found {
                clip(
                    runs,
                    start + whole.start,
                    std::slice::from_ref(&met),
                    painted,
                );
            }
        }
    }
}
