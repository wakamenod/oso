//! Defuns as the worker's definitions query found them (ADR 0190, step 7), answered as
//! [`ByLines`] answers, so that the motions do not change with what finds the defuns.
//!
//! Must not depend on: `window` or `word`; it reads a buffer's defuns and lines.
//!
//! - A defun starts at its range's start, and ends at the start of the line after its last
//!   byte, as a defun found by its line does.
//! - Its bounds are whole lines from the comment above it, as [`ByLines`] finds them.
//! - Each answer reads the defuns before or around its offset once, at [`PER_DEFUN`] bytes of
//!   the budget each.

use std::ops::Range;

use super::lines::LinesAhead;
use super::{ByLines, Find, line_after, line_of};
use crate::motion::{SEEK_COST, WalkBudget};
use crate::sexp::{ScanError, Syntax, charge};
use crate::syntax::{Defun, Defuns};

/// What reading one defun costs, in bytes of the budget.
const PER_DEFUN: usize = 16;

/// Defuns the worker found.
pub(super) struct ByRanges<'a> {
    defuns: &'a Defuns,
    lines: ByLines<'a>,
}

impl<'a> ByRanges<'a> {
    pub(super) fn new(syntax: &Syntax<'a>, defuns: &'a Defuns) -> Self {
        Self {
            defuns,
            lines: ByLines::new(syntax),
        }
    }

    fn syntax(&self) -> &Syntax<'a> {
        &self.lines.syntax
    }

    /// Where `defun` ends: the start of the line after its last byte.
    fn end(&self, defun: &Defun) -> usize {
        let last = defun.range.end.saturating_sub(1).max(defun.range.start);
        line_after(self.syntax().display, last)
    }

    /// The defuns that start before `limit`, read from the nearest back, charged.
    fn back_from(
        &self,
        limit: usize,
        budget: &mut WalkBudget,
    ) -> Result<impl Iterator<Item = &'a Defun> + 'a, ScanError> {
        charge(budget, SEEK_COST)?;
        let defuns = self.defuns.as_slice();
        let before = defuns.partition_point(|d| d.range.start < limit);
        charge(budget, before.saturating_mul(PER_DEFUN))?;
        Ok(defuns[..before].iter().rev())
    }

    /// The defun that holds `offset` or follows it in what holds it, as `end-of-defun` finds
    /// it, with its end; or past the last, the last if `last` says so. As
    /// `ByLines::at_or_after`, a defun counts from the line its start is on.
    fn at_or_after(
        &self,
        offset: usize,
        last: bool,
        budget: &mut WalkBudget,
    ) -> Result<Option<(&'a Defun, usize)>, ScanError> {
        let display = self.syntax().display;
        let next_line = line_after(display, offset);
        let mut before = self.back_from(next_line, budget)?;
        let nearest = before.next();
        if let Some(nearest) = nearest {
            let end = self.end(nearest);
            if end > offset {
                return Ok(Some((nearest, end)));
            }
        }
        // The innermost that holds `offset`, and the first defun after it inside that.
        let container = before
            .map(|d| (d, self.end(d)))
            .find(|(_, end)| *end > offset);
        let limit = container.map_or(display.len(), |(_, end)| end);
        // Sorted by start: the first from the next line on decides.
        let defuns = self.defuns.as_slice();
        let after = defuns.get(defuns.partition_point(|d| d.range.start < next_line));
        charge(budget, SEEK_COST)?;
        if let Some(next) = after.filter(|d| d.range.start < limit) {
            return Ok(Some((next, self.end(next))));
        }
        if container.is_some() {
            return Ok(container);
        }
        Ok(nearest.filter(|_| last).map(|d| (d, self.end(d))))
    }
}

impl Find for ByRanges<'_> {
    fn start_before(
        &mut self,
        offset: usize,
        budget: &mut WalkBudget,
    ) -> Result<Option<usize>, ScanError> {
        charge(budget, SEEK_COST)?;
        Ok(self.defuns.before(offset).map(|d| d.range.start))
    }

    fn start_after(
        &mut self,
        offset: usize,
        budget: &mut WalkBudget,
    ) -> Result<Option<usize>, ScanError> {
        charge(budget, SEEK_COST)?;
        Ok(self.defuns.after(offset).map(|d| d.range.start))
    }

    fn end_after(
        &mut self,
        offset: usize,
        budget: &mut WalkBudget,
    ) -> Result<Option<usize>, ScanError> {
        Ok(self.at_or_after(offset, false, budget)?.map(|(_, end)| end))
    }

    fn end_before(
        &mut self,
        offset: usize,
        budget: &mut WalkBudget,
    ) -> Result<Option<usize>, ScanError> {
        let ends = self
            .back_from(offset, budget)?
            .map(|d| self.end(d))
            .filter(|&end| end < offset)
            .max();
        Ok(ends)
    }

    fn bounds(
        &mut self,
        offset: usize,
        budget: &mut WalkBudget,
    ) -> Result<Option<Range<usize>>, ScanError> {
        let display = self.syntax().display;
        // In the comment above a defun: that defun's.
        charge(budget, SEEK_COST)?;
        let mut lines = LinesAhead::new(display, line_of(display, offset));
        let mut first = true;
        while let Some(line) = lines.next(budget)? {
            if !first {
                let starts = self
                    .defuns
                    .after(line.start.saturating_sub(1))
                    .filter(|d| d.range.start <= line.end);
                if let Some(defun) = starts {
                    let start = self.lines.above_line(line.start, 0, budget)?;
                    return Ok(Some(start..self.end(defun)));
                }
            }
            if !self.lines.is_above(line, lines.text(), budget)? {
                break;
            }
            first = false;
        }
        let Some((defun, end)) = self.at_or_after(offset, true, budget)? else {
            return Ok(None);
        };
        let start = self
            .lines
            .above_line(line_of(display, defun.range.start), 0, budget)?;
        Ok(Some(start..end))
    }
}

#[cfg(test)]
mod tests;
