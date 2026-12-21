//! Motion by a unified diff's hunks and files (ADR 0334), as Emacs's diff-mode moves: `n` and `p`
//! to a hunk's header, `N` and `P` to a file's first header line.
//!
//! Must not depend on: `buffer`, `window` or `editor`; it reads a rope's lines.
//!
//! - Lines are read from the cursor outwards, each up to [`MOVE_HEAD`] bytes, at the cost of
//!   those bytes and a seek, from the command's budget. A step that runs out of it leaves the
//!   cursor where the step before left it.
//! - A hunk's header is a line `@@ -a,b +c,d @@`, which no line inside a hunk starts with. A file
//!   starts at the first line of a run of header lines ([`diff::is_header_line`]).
//! - Back, a cursor inside a hunk or a file's header goes to its own first line first.

use super::{SEEK_COST, WalkBudget};
use crate::diff::{self, hunk_header, is_header_line};
use crate::rope::Rope;
use crate::selection::Selection;

/// The bytes of a line a move reads: a hunk's header's numbers fit.
const MOVE_HEAD: usize = 96;

/// What a diff motion goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffMotion {
    Hunk,
    File,
}

/// A diff motion had nowhere to go, after the steps before moved the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffEdge {
    Next(DiffMotion),
    Previous(DiffMotion),
}

impl DiffEdge {
    /// What the echo area says.
    pub fn message(self) -> &'static str {
        match self {
            Self::Next(DiffMotion::Hunk) => "No next hunk",
            Self::Previous(DiffMotion::Hunk) => "No previous hunk",
            Self::Next(DiffMotion::File) => "No next file",
            Self::Previous(DiffMotion::File) => "No previous file",
        }
    }
}

/// Lines of a rope read by row, the last few kept, paid for from a budget.
struct Heads<'a> {
    text: &'a Rope,
    last: usize,
    kept: Vec<(usize, String)>,
    budget: &'a mut WalkBudget,
}

impl Heads<'_> {
    /// Line `row`'s head, `""` past either end; `None` once the budget ran out.
    fn at(&mut self, row: Option<usize>) -> Option<String> {
        let Some(row) = row.filter(|row| *row <= self.last) else {
            return Some(String::new());
        };
        if let Some((_, head)) = self.kept.iter().find(|(at, _)| *at == row) {
            return Some(head.clone());
        }
        let mut head = String::new();
        diff::head_of(self.text, row, MOVE_HEAD, &mut head);
        if !self.budget.spend(head.len() + SEEK_COST) {
            return None;
        }
        if self.kept.len() == 4 {
            self.kept.remove(0);
        }
        self.kept.push((row, head.clone()));
        Some(head)
    }

    fn header(&mut self, row: usize) -> Option<bool> {
        let before = self.at(row.checked_sub(1))?;
        let line = self.at(Some(row))?;
        let after = self.at(Some(row + 1))?;
        Some(is_header_line(&before, &line, &after))
    }

    /// Whether line `row` is where a step of `motion` stops.
    fn stops(&mut self, motion: DiffMotion, row: usize) -> Option<bool> {
        match motion {
            DiffMotion::Hunk => Some(hunk_header(&self.at(Some(row))?).is_some()),
            DiffMotion::File => Some(self.header(row)? && (row == 0 || !self.header(row - 1)?)),
        }
    }
}

/// Moves `selection` by `n` hunks or files, back if `n` is negative, to a line's start. A step
/// with nowhere to go fails after the steps before it moved the cursor.
pub fn move_by_diff(
    text: &Rope,
    selection: &mut Selection,
    motion: DiffMotion,
    n: isize,
    budget: &mut WalkBudget,
) -> Result<(), DiffEdge> {
    let last = text.max_point().row;
    let mut heads = Heads {
        text,
        last,
        kept: Vec::new(),
        budget,
    };
    let point = text.offset_to_point(selection.cursor);
    let mut row = point.row;
    // Back from inside a line, its own start counts.
    let mut inside = point.column > 0;
    let mut moved = false;
    let mut result = Ok(());
    for _ in 0..n.unsigned_abs() {
        let found = if n > 0 {
            (row + 1..=last).find_map(|at| match heads.stops(motion, at) {
                Some(true) => Some(Some(at)),
                Some(false) => None,
                None => Some(None),
            })
        } else {
            let from = if inside {
                Some(row)
            } else {
                row.checked_sub(1)
            };
            from.and_then(|from| {
                (0..=from)
                    .rev()
                    .find_map(|at| match heads.stops(motion, at) {
                        Some(true) => Some(Some(at)),
                        Some(false) => None,
                        None => Some(None),
                    })
            })
        };
        match found {
            Some(Some(at)) => {
                row = at;
                inside = false;
                moved = true;
            }
            // The budget ran out: the steps so far stand.
            Some(None) => break,
            None => {
                result = Err(if n > 0 {
                    DiffEdge::Next(motion)
                } else {
                    DiffEdge::Previous(motion)
                });
                break;
            }
        }
    }
    if moved {
        selection.move_to(text.line_start(row));
    }
    result
}

#[cfg(test)]
mod tests;
