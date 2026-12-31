//! Breakpoints with a condition for an adapter that may not stop by one (ADR 0371): they are not asked for then,
//! and told as not placed.
//!
//! Must not depend on: threads, pipes or processes, or how a course goes.

use serde_json::Value;

use crate::answer::{self, Able, NoList, Placed};
use crate::ask::FileBreakpoints;

/// Said of a breakpoint with a condition that an adapter would stop at each time.
pub(super) const NO_CONDITION: &str = "this debugger cannot stop by a condition";

/// A file's breakpoints that were asked for.
pub(super) struct Placing {
    pub(super) file: FileBreakpoints,
    /// Whether those with a condition were left out.
    without: bool,
}

impl Placing {
    /// The breakpoints of `file`, as an adapter that is `able` can be asked for them, and those to ask for.
    pub(super) fn new(file: FileBreakpoints, able: Able) -> (Self, FileBreakpoints) {
        let without = !able.conditions;
        let mut sent = file.clone();
        if without {
            sent = sent.unconditional();
        }
        (Self { file, without }, sent)
    }

    /// What became of each of the file's, by the answer `body`.
    ///
    /// # Errors
    ///
    /// [`NoList`].
    pub(super) fn placed(&self, body: &Value) -> Result<Vec<Placed>, NoList> {
        let points = self.file.points();
        let asked = |conditional: bool| !(self.without && conditional);
        let count = (points.iter())
            .filter(|point| asked(point.condition.is_some()))
            .count();
        let mut told = answer::placed(body, count)?.into_iter();
        let left_out = || Placed {
            words: Some(NO_CONDITION.into()),
            ..Placed::default()
        };
        Ok((points.iter())
            .map(|point| {
                if asked(point.condition.is_some()) {
                    told.next().unwrap_or_default()
                } else {
                    left_out()
                }
            })
            .collect())
    }
}
