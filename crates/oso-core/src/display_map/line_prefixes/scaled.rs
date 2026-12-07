//! Which lines a buffer draws at a scale (ADR 0246): its level-1 headings, while a mode scales
//! them, read from the heading index, which follows each edit as it is made.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state.
//!
//! - The index's summary counts its level-1 headings, so whether any line is scaled is O(1),
//!   and the next scaled line from an offset is a seek, O(log n).

use super::{Bytes, LinePrefixes, Run, RunSummary};
use crate::rope::Rope;
use crate::sum_tree::{Bias, Dimension};

/// A count of level-1 headings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Ones(usize);

impl Dimension<RunSummary> for Ones {
    fn add_summary(&mut self, summary: &RunSummary) {
        self.0 += summary.ones;
    }
}

impl LinePrefixes {
    /// Draws the level-1 headings of `rope` at the scale, or no longer. O(n) where it starts to
    /// hold the headings, which reads every line's first bytes; else O(1). Whether it changed.
    pub(crate) fn set_scaled(&mut self, rope: &Rope, on: bool) -> bool {
        if on == self.scaled {
            return false;
        }
        let was = self.indexed();
        self.scaled = on;
        match (was, self.indexed()) {
            (false, true) => self.tree = super::runs(rope, 0, rope.len()).into_iter().collect(),
            (true, false) => self.tree = crate::sum_tree::SumTree::new(),
            _ => {}
        }
        true
    }

    /// How many lines are drawn at the scale. O(1).
    pub(crate) fn scaled_count(&self) -> usize {
        match self.scaled {
            true => self.tree.summary().ones,
            false => 0,
        }
    }

    /// Whether the line that starts at `start` is drawn at the scale. O(1) with none, else
    /// O(log n).
    pub(crate) fn scaled_at(&self, start: usize) -> bool {
        if self.scaled_count() == 0 {
            return false;
        }
        let mut cursor = self.tree.cursor::<Bytes>();
        cursor.seek(&Bytes(start), Bias::Right);
        cursor.start().0 == start && matches!(cursor.item(), Some(Run::Heading { level: 1, .. }))
    }

    /// The starts of the lines drawn at the scale that start at `at` or after it, in order.
    /// O(log n) each.
    pub(crate) fn scaled_from(&self, at: usize) -> impl Iterator<Item = usize> + '_ {
        let mut next = match self.scaled_count() {
            0 => None,
            _ => {
                let mut cursor = self.tree.cursor::<(Bytes, Ones)>();
                cursor.seek(&Bytes(at), Bias::Left);
                // A heading that starts before `at` is not among them.
                let before = cursor.start().1.0
                    + usize::from(
                        cursor.start().0.0 < at
                            && matches!(cursor.item(), Some(Run::Heading { level: 1, .. })),
                    );
                Some(before)
            }
        };
        std::iter::from_fn(move || {
            let count = next?;
            let mut cursor = self.tree.cursor::<(Ones, Bytes)>();
            cursor.seek(&Ones(count + 1), Bias::Left);
            let start = match cursor.item() {
                Some(_) => cursor.start().1.0,
                None => {
                    next = None;
                    return None;
                }
            };
            next = Some(count + 1);
            Some(start)
        })
    }
}
