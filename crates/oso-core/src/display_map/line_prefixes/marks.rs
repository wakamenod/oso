//! What a run of lines holds that says which lines are in a block (ADR 0244): its headings,
//! its blocks' lines and its stops, for an edit to tell whether it changed them, and the
//! section around lines, from the heading before them to the one after.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state.

use std::ops::Range;

use super::{Bytes, LinePrefixes, MOST_RUNS, Run};
use crate::sum_tree::Bias;

/// The runs of `items` that are no gap, their lengths left out.
pub(super) fn marks(items: &[Run]) -> Vec<Run> {
    items.iter().filter_map(|&run| mark(run)).collect()
}

fn mark(run: Run) -> Option<Run> {
    match run {
        Run::Gap(_) => None,
        Run::Stop(_) => Some(Run::Stop(0)),
        Run::Heading { level, .. } => Some(Run::Heading { bytes: 0, level }),
        Run::Block { mark, font, .. } => Some(Run::Block {
            bytes: 0,
            mark,
            font,
        }),
    }
}

impl LinePrefixes {
    /// The marks of the runs from `start`, a run's start, to `end`. O(log n) plus the runs.
    pub(super) fn marks_in(&self, range: Range<usize>) -> Vec<Run> {
        let mut cursor = self.tree.cursor::<Bytes>();
        cursor.seek(&Bytes(range.start), Bias::Right);
        let mut found = Vec::new();
        while let Some(&run) = cursor.item() {
            if cursor.start().0 >= range.end {
                break;
            }
            found.extend(mark(run));
            cursor.next();
        }
        found
    }

    /// From the start of the last heading's line before `range`, or the text's start, to the
    /// start of the first heading's line after it, or the text's end: the lines whose blocks
    /// the lines of `range` may open or close. O(log n) plus the runs read, at most
    /// [`MOST_RUNS`] on either side, past which the text's start or end is taken.
    pub(crate) fn section(&self, range: Range<usize>) -> Range<usize> {
        let len = self.tree.extent::<Bytes>().0;
        let mut back = self.tree.cursor::<Bytes>();
        back.seek(&Bytes(range.start), Bias::Right);
        let mut start = 0;
        for _ in 0..MOST_RUNS {
            if !back.prev() {
                break;
            }
            if matches!(back.item(), Some(Run::Heading { .. })) {
                start = back.start().0;
                break;
            }
        }
        let mut ahead = self.tree.cursor::<Bytes>();
        ahead.seek(&Bytes(range.end), Bias::Right);
        let mut end = len;
        for _ in 0..MOST_RUNS {
            match ahead.item() {
                None => break,
                Some(Run::Heading { .. }) if ahead.start().0 >= range.end => {
                    end = ahead.start().0;
                    break;
                }
                Some(_) => ahead.next(),
            }
        }
        start.min(range.start)..end.max(range.end).min(len.max(range.end))
    }
}
