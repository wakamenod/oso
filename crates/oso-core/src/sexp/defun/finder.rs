//! Which way a buffer's defuns are found (ADR 0190, step 7): by the worker's ranges where the
//! buffer has them, and by their lines elsewhere.
//!
//! Must not depend on: `window` or `word`; it chooses, and reads nothing itself.

use std::ops::Range;

use super::ranges::ByRanges;
use super::{ByLines, Find};
use crate::motion::WalkBudget;
use crate::sexp::{ScanError, Syntax};

/// What finds defuns in `syntax`'s text: the worker's ranges where it has them (step 7), and
/// the lines elsewhere.
pub(super) fn finder<'a>(syntax: &Syntax<'a>) -> Finder<'a> {
    match syntax.defuns {
        Some(defuns) => Finder::Ranges(ByRanges::new(syntax, defuns)),
        None => Finder::Lines(ByLines::new(syntax)),
    }
}

/// One of the two ways defuns are found.
pub(super) enum Finder<'a> {
    Lines(ByLines<'a>),
    Ranges(ByRanges<'a>),
}

impl Finder<'_> {
    fn find(&mut self) -> &mut dyn Find {
        match self {
            Self::Lines(lines) => lines,
            Self::Ranges(ranges) => ranges,
        }
    }
}

impl Find for Finder<'_> {
    fn start_before(
        &mut self,
        offset: usize,
        budget: &mut WalkBudget,
    ) -> Result<Option<usize>, ScanError> {
        self.find().start_before(offset, budget)
    }

    fn start_after(
        &mut self,
        offset: usize,
        budget: &mut WalkBudget,
    ) -> Result<Option<usize>, ScanError> {
        self.find().start_after(offset, budget)
    }

    fn end_after(
        &mut self,
        offset: usize,
        budget: &mut WalkBudget,
    ) -> Result<Option<usize>, ScanError> {
        self.find().end_after(offset, budget)
    }

    fn end_before(
        &mut self,
        offset: usize,
        budget: &mut WalkBudget,
    ) -> Result<Option<usize>, ScanError> {
        self.find().end_before(offset, budget)
    }

    fn bounds(
        &mut self,
        offset: usize,
        budget: &mut WalkBudget,
    ) -> Result<Option<Range<usize>>, ScanError> {
        self.find().bounds(offset, budget)
    }
}
