//! Haskell's defuns by their lines (ADR 0375): a declaration lasts while what follows is indented,
//! and a function's signature and all its equations are one.
//!
//! Must not depend on: `window` or `word`; it reads text over a display snapshot.
//!
//! - Every declaration starts at the line's start, so brackets need not be counted: a line there
//!   starts the next one, whatever is open.
//! - Blank lines, comments, pragmas and the C preprocessor's lines may stand between equations, and
//!   belong to what they stand in, or to nothing after the last.

use super::lines::{LineAt, LinesAhead, LinesBehind};
use super::{ByLines, Found, indent};
use crate::motion::{SEEK_COST, WalkBudget};
use crate::sexp::heads::haskell;
use crate::sexp::{ScanError, charge};

impl ByLines<'_> {
    /// Whether `line`, which may declare something, starts a defun: not if the declaration before
    /// it has its name, nor if the line does not say that it is one and nothing is indented below.
    pub(super) fn starts_declaration(
        &self,
        line: LineAt,
        text: &[u8],
        budget: &mut WalkBudget,
    ) -> Result<bool, ScanError> {
        let Some(declared) = haskell::declared(text) else {
            return Ok(false);
        };
        if !declared.sure {
            charge(budget, SEEK_COST)?;
            let mut below = LinesAhead::new(self.syntax.display, line.end);
            let goes_on =
                (below.next(budget)?).is_some_and(|line| !line.blank && indent(below.text()) > 0);
            if !goes_on {
                return Ok(false);
            }
        }
        let Some(name) = declared.name else {
            return Ok(true);
        };
        charge(budget, SEEK_COST)?;
        let mut above = LinesBehind::new(self.syntax.display, line.start);
        while let Some(line) = above.next(budget)? {
            if !self.is_between(line, above.text(), budget)? {
                let before = haskell::declared(above.text()).and_then(|before| before.name);
                return Ok(before != Some(name));
            }
        }
        Ok(true)
    }

    /// Whether `line` neither starts nor ends a declaration: it is blank or indented, a comment, or
    /// the C preprocessor's.
    fn is_between(
        &self,
        line: LineAt,
        text: &[u8],
        budget: &mut WalkBudget,
    ) -> Result<bool, ScanError> {
        Ok(line.blank
            || indent(text) > 0
            || text.starts_with(b"#")
            || self.is_above(line, text, budget)?)
    }

    /// The end of a declaration: past its last line that is indented or is one more equation of its
    /// function.
    pub(super) fn end_of_declaration(
        &mut self,
        found: &Found,
        budget: &mut WalkBudget,
    ) -> Result<usize, ScanError> {
        let mut lines = LinesAhead::new(self.syntax.display, found.line);
        let Some(first) = lines.next(budget)? else {
            return Ok(found.line);
        };
        let name = (haskell::declared(lines.text()))
            .and_then(|declared| declared.name)
            .map(<[u8]>::to_vec);
        let mut kept = first.end;
        while let Some(line) = lines.next(budget)? {
            if self.is_between(line, lines.text(), budget)? {
                if !line.blank && indent(lines.text()) > 0 {
                    kept = line.end;
                }
                continue;
            }
            let next = haskell::declared(lines.text()).and_then(|declared| declared.name);
            if name.is_none() || next != name.as_deref() {
                break;
            }
            kept = line.end;
        }
        Ok(kept)
    }
}
