//! A unified diff's highlighting (ADR 0334): no tree-sitter grammar, but `oso_core::diff`'s line
//! reader, read once a revision into a table of the lines that are not plain text, and each
//! piece's lines painted from it, a whole line in one face.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - A pass reads the whole text with one `diff::lines` walk, which is linear in the number of
//!   lines, as Org's is (ADR 0228): a hunk's header's counts say where it ends, so a line's kind
//!   may hang on a header far above it.
//! - After a pass, only the lines whose kind changed since the last one are highlighted again,
//!   with the lines the edits touched, as Org's are.
//! - The table holds one entry for each line that is not context or plain text, so it costs at
//!   most a few times the text, as a tree does.

use std::ops::Range;

use oso_core::diff::{self, Kind};
use oso_core::rope::Rope;
use oso_core::syntax::{Highlight, Splice};

use super::highlight::{Piece, lines};
use super::{Document, Failure, Parsed, Spent, Stopwatch};
use crate::paint::{Capture, paint};
use crate::pending::Mapper;

/// A diff's lines as `oso_core::diff` reads them, for one revision of its text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Table {
    /// The lines that have a face, ascending: each line without its line break, and its face.
    marks: Vec<(Range<usize>, Highlight)>,
}

impl Table {
    /// Reads all of `text`.
    pub(super) fn read(text: &Rope) -> Self {
        let marks = diff::lines(text)
            .filter_map(|(range, kind)| Some((range, face(kind)?)))
            .collect();
        Self { marks }
    }

    /// Follows one batch of edits, until the next pass reads the text again.
    pub(super) fn map(&mut self, splices: &[Splice]) {
        if splices.is_empty() {
            return;
        }
        let (mut starts, mut ends) = (Mapper::new(splices), Mapper::new(splices));
        for (range, _) in &mut self.marks {
            *range = starts.start(range.start)..ends.end(range.end).max(range.start);
        }
        // An entry a splice took in whole may now sit out of order; the walk that compares
        // tables needs them ascending.
        self.marks.sort_by_key(|(range, _)| range.start);
    }

    /// The lines whose face differs between `self` and `old`, ascending, each at least a byte
    /// long, so that an empty line still counts.
    pub(super) fn changed(&self, old: &Self) -> Vec<Range<usize>> {
        let mut changed = Vec::new();
        let (mut new, mut was) = (self.marks.iter().peekable(), old.marks.iter().peekable());
        loop {
            match (new.peek(), was.peek()) {
                (Some(a), Some(b)) if a == b => {
                    new.next();
                    was.next();
                }
                (Some(a), Some(b)) if a.0.start <= b.0.start => {
                    changed.push(a.0.clone());
                    new.next();
                }
                (Some(_) | None, Some(b)) => {
                    changed.push(b.0.clone());
                    was.next();
                }
                (Some(a), None) => {
                    changed.push(a.0.clone());
                    new.next();
                }
                (None, None) => break,
            }
        }
        for range in &mut changed {
            range.end = range.end.max(range.start + 1);
        }
        changed.sort_by_key(|range| range.start);
        changed
    }

    /// The captures of the lines that meet `piece`.
    fn captures(&self, piece: &Range<usize>) -> Vec<Capture> {
        let first = self
            .marks
            .partition_point(|(range, _)| range.end < piece.start);
        self.marks[first..]
            .iter()
            .take_while(|(range, _)| range.start < piece.end.max(piece.start + 1))
            .map(|(range, class)| Capture {
                range: range.clone(),
                layer: 0,
                pattern: 0,
                class: Some(*class),
            })
            .collect()
    }
}

/// The face a line of `kind` is drawn in, the whole line: a file's header and a hunk's in their
/// own, as a review's, added and removed lines in theirs, and `\ No newline at end of file` as
/// a comment. Context and plain text keep the text's.
fn face(kind: Kind) -> Option<Highlight> {
    match kind {
        Kind::FileHeader => Some(Highlight::DiffFileHeader),
        Kind::HunkHeader => Some(Highlight::DiffHunkHeader),
        Kind::Added => Some(Highlight::DiffAdded),
        Kind::Removed => Some(Highlight::DiffRemoved),
        Kind::NoNewline => Some(Highlight::Comment),
        Kind::Context | Kind::Plain => None,
    }
}

impl Document {
    /// Reads a diff in one pass, as [`Self::read_org`] reads Org.
    pub(super) fn read_diff(&mut self, watch: &Stopwatch) -> Option<Parsed> {
        let limit = match self.diff {
            None => self.limits.0,
            Some(_) => self.limits.1,
        };
        let table = Table::read(&self.text);
        let mut spent = Spent::default();
        spent.add(watch);
        if spent.total() >= limit {
            return Some(self.fail(Failure::TooSlow));
        }
        match &self.diff {
            Some(old) => {
                let changed = table
                    .changed(old)
                    .into_iter()
                    .map(|range| lines(&self.text, range, self.max_piece));
                self.pending.add(changed.collect::<Vec<_>>());
            }
            None => self.pending.all(self.highlights.len()),
        }
        self.diff = Some(table);
        self.current = true;
        None
    }

    /// Paints `piece` of a diff from its table.
    pub(super) fn highlight_diff(&self, piece: Range<usize>) -> (Range<usize>, Piece) {
        // Never: it is called only for a diff's table.
        let Some(table) = &self.diff else {
            return (piece, Piece::Limit);
        };
        let runs = paint(&self.text, piece.clone(), table.captures(&piece));
        (piece, Piece::Done(runs, Vec::new(), None))
    }
}

#[cfg(test)]
mod tests;
