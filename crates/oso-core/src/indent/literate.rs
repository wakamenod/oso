//! Haskell's rules in a literate file (ADR 0375, step 7): they read a copy of the code alone, where a line starts
//! behind its `>` and a line of prose is empty, so that a column is one of the code's.
//!
//! Must not depend on: `buffer` or `editor`; it copies a part of a rope.
//!
//! - What is copied starts [`LINE_LOOKBACK`] before the first line asked about: the rules look no further back. Lines
//!   far apart have a copy each.
//! - Whether that start is in a `\begin{code}` block is told by the next mark after it. With none, it is taken for
//!   prose: in the middle of a block longer than that, a line keeps its indentation.
//! - A line of prose keeps its indentation, and a new one goes on with the line before's, as in Fundamental mode.

use std::ops::Range;

use super::places::Places;
use super::{Answer, Budget, LINE_LOOKBACK, Line, Settings};
use crate::literate;
use crate::rope::Rope;

/// The code of some rows of a literate file.
struct Copy {
    code: Rope,
    /// The first row copied.
    first: usize,
    /// For each row, where its code starts in the line, and none for prose.
    starts: Vec<Option<usize>>,
}

impl Copy {
    /// Where the code of `row` starts in its line, if it is code.
    fn start_of(&self, row: usize) -> Option<usize> {
        *self.starts.get(row.checked_sub(self.first)?)?
    }

    /// `line` as it is in the copy: none for one in prose.
    fn line(&self, rope: &Rope, line: Line) -> Option<Line> {
        let row = row_of(rope, line);
        let start = self.start_of(row)?;
        let copied = row - self.first;
        let at = |at: usize| {
            let column = (at - rope.line_start(row)).saturating_sub(start);
            self.code.line_start(copied) + column
        };
        Some(match line {
            Line::Row(_) => Line::Row(copied),
            Line::New(offset) => Line::New(at(offset)),
            Line::Empty(offset) => Line::Empty(at(offset)),
        })
    }
}

fn row_of(rope: &Rope, line: Line) -> usize {
    match line {
        Line::Row(row) => row,
        Line::New(at) | Line::Empty(at) => rope.offset_to_point(at).row,
    }
}

/// The code of `text`, and where it starts in each line; `None` if `in_block` is no and a block ends in it that did
/// not start in it.
fn code_of(text: &str, mut in_block: bool) -> Option<(String, Vec<Option<usize>>)> {
    let mut code = String::with_capacity(text.len());
    let mut starts = Vec::new();
    for whole in text.split_inclusive('\n') {
        let start = match literate::line(whole, in_block) {
            literate::Line::Marked(from) => Some(from.min(whole.len())),
            literate::Line::Block => Some(0),
            literate::Line::Prose if whole.starts_with(literate::END) => return None,
            literate::Line::Prose => None,
            mark => {
                in_block = mark == literate::Line::Begin;
                None
            }
        };
        code.push_str(match start {
            Some(from) => &whole[from..],
            None if whole.ends_with('\n') => "\n",
            None => "",
        });
        starts.push(start);
    }
    // The empty line after a last line break.
    if text.is_empty() || text.ends_with('\n') {
        starts.push(in_block.then_some(0));
    }
    Some((code, starts))
}

/// The copy that `rows` are read in, both ends in it, or none past the budget.
fn copy(rope: &Rope, rows: Range<usize>, budget: &mut Budget) -> Option<Copy> {
    let far = rope.line_start(rows.start).saturating_sub(LINE_LOOKBACK);
    let first = rope
        .offset_to_point(rope.clip_offset(far, crate::sum_tree::Bias::Left))
        .row;
    let range = rope.line_start(first)..rope.line_end(rows.end);
    // A copy costs less than the rules' reading does.
    if !budget.spend(range.len().div_ceil(4)) {
        return None;
    }
    let text: String = rope.chunks_in_range(range).collect();
    let (code, starts) = code_of(&text, false).or_else(|| code_of(&text, true))?;
    Some(Copy {
        code: Rope::from(code.as_str()),
        first,
        starts,
    })
}

/// What `read` says of each of `rows`, ascending, a run of them near each other at a time, with the indexes of the
/// run: `none` for all of a run past the budget.
fn in_copies<T: Clone>(
    rope: &Rope,
    rows: &[usize],
    budget: &mut Budget,
    none: &T,
    mut read: impl FnMut(&Copy, Range<usize>, &mut Budget) -> Vec<T>,
) -> Vec<T> {
    let mut all = Vec::with_capacity(rows.len());
    let near = |a: &usize, b: &usize| rope.line_start(*b) - rope.line_start(*a) <= LINE_LOOKBACK;
    for run in rows.chunk_by(near) {
        let indexes = all.len()..all.len() + run.len();
        let end = indexes.end;
        if let Some(copy) = copy(rope, run[0]..run[run.len() - 1], budget) {
            all.extend(read(&copy, indexes, budget));
        }
        all.resize(end, none.clone());
    }
    all
}

pub(super) fn answers(
    rope: &Rope,
    settings: Settings,
    lines: &[Line],
    budget: &mut Budget,
) -> Vec<Answer> {
    let rows: Vec<usize> = lines.iter().map(|&line| row_of(rope, line)).collect();
    in_copies(rope, &rows, budget, &Answer::Keep, |copy, run, budget| {
        let asked: Vec<Option<Line>> = (lines[run.clone()].iter())
            .map(|&line| copy.line(rope, line))
            .collect();
        let code: Vec<Line> = asked.iter().copied().flatten().collect();
        let mut answers = super::haskell(&copy.code, settings, &code, budget).into_iter();
        (asked.iter().zip(&lines[run]))
            .map(|(asked, &line)| match (asked, line) {
                (Some(_), _) => answers.next().unwrap_or(Answer::Keep),
                (None, Line::Row(_)) => Answer::Keep,
                (None, line) => (super::fundamental(rope, settings, &[line], budget).pop())
                    .unwrap_or(Answer::Keep),
            })
            .collect()
    })
}

/// The columns each of `rows`, ascending, could take, counted from where its code starts: none for prose.
pub(super) fn places(
    rope: &Rope,
    settings: Settings,
    rows: &[usize],
    budget: &mut Budget,
) -> Vec<Option<Places>> {
    in_copies(rope, rows, budget, &None, |copy, run, budget| {
        let rows = &rows[run];
        let is_code = |row: &usize| copy.start_of(*row).is_some();
        let code: Vec<usize> = (rows.iter().filter(|row| is_code(row)))
            .map(|row| row - copy.first)
            .collect();
        let mut places = super::haskell_places(&copy.code, settings, &code, budget).into_iter();
        (rows.iter())
            .map(|row| is_code(row).then(|| places.next()).flatten().flatten())
            .collect()
    })
}

/// Whether each of `rows`, ascending, is code: not known past the budget, and so no.
pub(super) fn is_code(rope: &Rope, rows: &[usize], budget: &mut Budget) -> Vec<bool> {
    in_copies(rope, rows, budget, &false, |copy, run, _| {
        (rows[run].iter())
            .map(|&row| copy.start_of(row).is_some())
            .collect()
    })
}

#[cfg(test)]
mod tests;
