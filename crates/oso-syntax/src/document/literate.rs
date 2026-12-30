//! A literate Haskell file's one tree (ADR 0375, step 7): the code that [`oso_core::literate`] finds, all of it one text
//! for Haskell's grammar (`parts`), with no main tree. The marks that tell it from prose are painted here, and prose is plain.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - A function's equations may have prose between them, so an entry of the outline goes from its first piece to its last.

use std::ops::Range;
use std::time::Instant;

use oso_core::literate;
use oso_core::syntax::Highlight;

use super::highlight::Piece;
use super::parts::{Trees, clip, filled, meeting};
use super::{Document, Parsed, Spent, Stopwatch};
use crate::language::Language;
use crate::pending::Pending;
use crate::queries::Queries;

impl Document {
    /// Finds the code of a literate file and parses it until `deadline`, timed by `watch`, started now, and marks
    /// what changed as to highlight again. `None` once the tree is current, as for a parse.
    pub(super) fn read_literate(&mut self, deadline: Instant, watch: Stopwatch) -> Option<Parsed> {
        if self.parts.is_none() {
            self.pending.all(self.highlights.len());
        }
        let trees = self.parts.get_or_insert_with(Trees::new);
        let spent = match self.running.take() {
            Some((_, spent)) => spent,
            None => {
                let whole: String = self.text.chunks().collect();
                let read = literate::read(&whole);
                let mut marks = Pending::apart();
                marks.add(read.marks);
                let code = (!read.code.is_empty()).then_some((Language::Haskell, read.code));
                trees.set(&self.text, code.into_iter().collect(), marks);
                trees.joined = true;
                Spent::default()
            }
        };
        self.read_parts(spent, deadline, watch)
    }

    /// Highlights `piece` of a literate file from its tree, and finds its defuns.
    pub(super) fn highlight_literate(
        &mut self,
        queries: &mut Queries,
        piece: Range<usize>,
        deadline: Instant,
    ) -> (Range<usize>, Piece) {
        let Some(mut trees) = self.parts.take() else {
            return (piece, Piece::Limit);
        };
        let outcome = match self.paint_parts(queries, &mut trees, &piece, deadline) {
            Ok((mut painted, mut defuns)) => {
                for mark in meeting(trees.tags.ranges(), &piece) {
                    // The line's own mark, or that of a block.
                    let class = if mark.len() == 1 {
                        Highlight::Comment
                    } else {
                        Highlight::Keyword
                    };
                    let run = vec![(mark.len(), Some(class))];
                    clip(run, mark.start, std::slice::from_ref(&piece), &mut painted);
                }
                defuns.sort_by(|a, b| {
                    (a.range.start, b.range.end).cmp(&(b.range.start, a.range.end))
                });
                Piece::Done(filled(&piece, painted), Vec::new(), Some(defuns))
            }
            Err(outcome) => outcome,
        };
        self.parts = Some(trees);
        (piece, outcome)
    }
}
