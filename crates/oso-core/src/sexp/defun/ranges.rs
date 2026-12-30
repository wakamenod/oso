//! Defuns as the worker's definitions query found them (ADR 0190, step 7), answered as
//! [`ByLines`] answers, so that the motions do not change with what finds the defuns.
//!
//! Must not depend on: `window` or `word`; it reads a buffer's defuns and lines.
//!
//! - A defun starts at its range's start, and ends at the start of the line after its last
//!   byte, as a defun found by its line does.
//! - Its bounds are whole lines from the comment above it, as [`ByLines`] finds them.
//! - An OCaml item ends past the comment just below it, as by its lines (ADR 0378): the tree does not
//!   say whose a comment is.
//! - Each answer reads the defuns before or around its offset once, at [`PER_DEFUN`] bytes of
//!   the budget each.

use std::ops::Range;

use super::lines::LinesAhead;
use super::{ByLines, Find, line_after, line_of};
use crate::motion::{SEEK_COST, WalkBudget};
use crate::sexp::{ScanError, Syntax, Table, charge};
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

    /// `end`, where a defun ends, or past the comment just below that if a blank line or nothing follows
    /// it, in OCaml.
    fn with_comment(&mut self, end: usize, budget: &mut WalkBudget) -> Result<usize, ScanError> {
        if self.syntax().table != Table::Ocaml {
            return Ok(end);
        }
        let mut lines = LinesAhead::new(self.syntax().display, end);
        let mut past = end;
        while let Some(line) = lines.next(budget)? {
            if line.blank {
                break;
            }
            if !self.lines.is_above(line, lines.text(), budget)? {
                return Ok(end);
            }
            past = line.end;
        }
        Ok(past)
    }

    /// The defun that starts before `limit` and ends last before `offset`, or at it, with its end; of
    /// some that end together, the outermost.
    fn above(
        &self,
        limit: usize,
        offset: usize,
        budget: &mut WalkBudget,
    ) -> Result<Option<(&'a Defun, usize)>, ScanError> {
        Ok(self
            .back_from(limit, budget)?
            .map(|d| (d, self.end(d)))
            .filter(|(_, end)| *end <= offset)
            .max_by_key(|(_, end)| *end))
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
        &mut self,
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
                return Ok(Some((nearest, self.with_comment(end, budget)?)));
            }
        }
        if self.syntax().table == Table::Ocaml
            && let Some((defun, end)) = self.above(next_line, offset, budget)?
        {
            let end = self.with_comment(end, budget)?;
            if end > offset {
                return Ok(Some((defun, end)));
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
            return Ok(Some((next, self.with_comment(self.end(next), budget)?)));
        }
        let Some((defun, end)) =
            container.or_else(|| nearest.filter(|_| last).map(|d| (d, self.end(d))))
        else {
            return Ok(None);
        };
        Ok(Some((defun, self.with_comment(end, budget)?)))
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
        let mut before = offset;
        // Of the last, the comment below may go past `offset`; the one before it ends above that.
        while let Some(last) = before.checked_sub(1) {
            let Some((_, end)) = self.above(offset, last, budget)? else {
                break;
            };
            let past = self.with_comment(end, budget)?;
            if past < offset {
                return Ok(Some(past));
            }
            before = end;
        }
        Ok(None)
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
                    .filter(|d| d.range.start < line.end);
                if let Some(defun) = starts {
                    let start = self.lines.above_line(line.start, 0, budget)?;
                    let end = self.with_comment(self.end(defun), budget)?;
                    return Ok(Some(start..end));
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
