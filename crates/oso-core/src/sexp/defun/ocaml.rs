//! OCaml's defuns by their lines (ADR 0378): an item of a structure or a signature, told from a `let` in
//! an expression by what holds its line.
//!
//! Must not depend on: `window` or `word`; it reads text over a display snapshot.
//!
//! - A line at the line's start is an item's. One further in is, if the nearest line above that is not
//!   as far in, or that holds the first line as far in, ends in `struct` or `sig`.
//! - What was found for a line holds for all lines as far in between it and what holds it, and is kept,
//!   so that a long body is read once.
//! - An item lasts to the next, past a `;;`, or before a line that is not as far in as it.

use std::ops::Range;

use super::lines::{LineAt, LinesAhead, LinesBehind};
use super::{ByLines, Found, indent};
use crate::motion::{SEEK_COST, WalkBudget};
use crate::sexp::heads::ocaml;
use crate::sexp::lex::ocaml::open_after;
use crate::sexp::{ScanError, charge};

/// What holds some lines, once found.
#[derive(Clone, Debug)]
pub(super) struct Nest {
    /// From the line below what holds them to the furthest line asked about.
    lines: Range<usize>,
    /// How far in the line asked about is: the answer is for lines as far in.
    indent: usize,
    /// Whether they are a structure's or a signature's.
    items: bool,
}

impl ByLines<'_> {
    /// Whether `line`, `depth` blanks in, is where an item of a structure or a signature may start.
    pub(super) fn among_items(
        &mut self,
        line: LineAt,
        depth: usize,
        budget: &mut WalkBudget,
    ) -> Result<bool, ScanError> {
        if depth == 0 {
            return Ok(true);
        }
        let at = self.nests.iter().position(|nest| nest.indent == depth);
        let known = at.map(|at| self.nests[at].clone());
        if let Some(nest) = &known
            && nest.lines.contains(&line.start)
        {
            return Ok(nest.items);
        }
        charge(budget, SEEK_COST)?;
        let mut above = LinesBehind::new(self.syntax.display, line.start);
        // How far in the nearest line of code below is.
        let mut below = Some(depth);
        let mut nest = Nest {
            lines: line.start..line.end,
            indent: depth,
            items: false,
        };
        while let Some(line) = above.next(budget)? {
            if let Some(known) = &known
                && known.lines.contains(&line.start)
            {
                nest.lines.start = known.lines.start;
                nest.items = known.items;
                break;
            }
            if !line.blank && !self.is_above(line, above.text(), budget)? {
                let blanks = indent(above.text());
                let holds = blanks < depth || below == Some(depth);
                if holds && ocaml::holds_items(above.text()) {
                    nest.items = true;
                    break;
                }
                if blanks < depth {
                    break;
                }
                // An empty structure's `end` is not in it.
                below = (!ocaml::is_end(&above.text()[blanks..])).then_some(blanks);
            }
            nest.lines.start = line.start;
        }
        let items = nest.items;
        match at {
            Some(at) => self.nests[at] = nest,
            None => self.nests.push(nest),
        }
        Ok(items)
    }

    /// The end of an item: past its last line of code, with the comment just below it if a blank line
    /// or nothing follows that, as the documentation of a `val` may stand there.
    pub(super) fn end_of_item(
        &mut self,
        found: &Found,
        budget: &mut WalkBudget,
    ) -> Result<usize, ScanError> {
        let mut lines = LinesAhead::new(self.syntax.display, found.line);
        // The end of what is the item's, and of the comment just below that.
        let (mut kept, mut comment) = (found.line, None);
        // How many comments are open, by the lines alone.
        let mut open = 0;
        while let Some(line) = lines.next(budget)? {
            let text = lines.text();
            let whole = line.end - line.start <= text.len() + 2;
            let was_open = open > 0;
            open = if whole { open_after(text, open) } else { 0 };
            if line.blank && !was_open {
                kept = comment.take().unwrap_or(kept);
                continue;
            }
            let blanks = indent(text);
            if was_open || self.is_above(line, text, budget)? {
                if line.start == comment.unwrap_or(kept) {
                    comment = Some(line.end);
                }
                continue;
            }
            if line.start > found.line {
                let code = &text[blanks..];
                if blanks < found.head.indent
                    || (blanks == found.head.indent
                        && (ocaml::stands_alone(code)
                            || self.head_of(line, text, budget)?.is_some()))
                {
                    return Ok(kept);
                }
            }
            (kept, comment) = (line.end, None);
            if ocaml::code(text).ends_with(b";;") {
                return Ok(kept);
            }
        }
        Ok(comment.unwrap_or(kept))
    }
}
