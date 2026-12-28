//! Which lines a list in a float shows (ADR 0253, as amended on 2026-12-28): its rows from the
//! first shown, a heading before the first row of each group, and where rows are hidden above or
//! below, a first or a last line that says how many. `*Pages*`, `*Bookmarks*` and `*Downloads*`
//! share it.
//!
//! Must not depend on: the editor, the pages or CEF; counts in, lines out.
//!
//! - A heading and a "more" line are no rows: nothing chooses them, and the chosen row always has
//!   a line of its own, never one of theirs.
//! - It costs what the float's lines do, never what the list does.

use std::ops::Range;

/// The fewest lines that hold both "more" lines, a heading and a row. A float with fewer shows
/// rows alone.
const LEAST: usize = 4;

/// One line of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app::browser) enum Line {
    /// How many rows are hidden above.
    Above(usize),
    /// The heading of the group of the row given, on the line after it.
    Heading(usize),
    /// A row.
    Row(usize),
    /// How many rows are hidden below.
    Below(usize),
}

impl Line {
    /// The row it is, if it is one.
    pub(in crate::app::browser) fn row(self) -> Option<usize> {
        match self {
            Self::Row(at) => Some(at),
            _ => None,
        }
    }

    /// What a "more" line says.
    pub(in crate::app::browser) fn more(self) -> Option<String> {
        let (arrow, count) = match self {
            Self::Above(count) => ('↑', count),
            Self::Below(count) => ('↓', count),
            _ => return None,
        };
        let rows = if count == 1 { "row" } else { "rows" };
        Some(format!("{arrow} {count} more {rows}"))
    }
}

/// A list and the float it is in.
#[derive(Clone, Copy)]
pub(in crate::app::browser) struct Screen<'a> {
    count: usize,
    height: usize,
    /// Whether a row starts a group, for a list in groups.
    starts: Option<&'a dyn Fn(usize) -> bool>,
}

impl<'a> Screen<'a> {
    /// A list of `count` rows in a float of `height` lines.
    pub(in crate::app::browser) fn new(count: usize, height: usize) -> Self {
        Self {
            count,
            height: height.max(1),
            starts: None,
        }
    }

    /// The same list in groups: `starts` says whether a row, not the first, is of another group
    /// than the row before it.
    pub(in crate::app::browser) fn grouped(self, starts: &'a dyn Fn(usize) -> bool) -> Self {
        Self {
            starts: Some(starts),
            ..self
        }
    }

    /// The lines shown with row `top` the first of them.
    pub(in crate::app::browser) fn lines(&self, top: usize) -> Vec<Line> {
        let mut lines = Vec::with_capacity(self.height);
        let rows = self.fill(top, Some(&mut lines));
        debug_assert!(lines.len() <= self.height && rows.end <= self.count);
        lines
    }

    /// The first row to show so that `chosen` has a line: `top` if it has one from there, else
    /// the nearest. A list that ends in view starts as early as it can, so that no line is left
    /// empty while a row is hidden.
    pub(in crate::app::browser) fn settled(&self, top: usize, chosen: usize) -> usize {
        let mut top = top.min(self.count.saturating_sub(1)).min(chosen);
        if self.end(top) <= chosen {
            top = self.last_from(chosen);
        }
        let end = self.end(top);
        while top > 0 && self.end(top - 1) == end && (end == self.count || top == 1) {
            top -= 1;
        }
        top
    }

    /// The first row shown and the chosen one after a turn of a screen from `top`: the rows after
    /// those shown if `forward`, else those before; at an end, the last or the first row.
    pub(in crate::app::browser) fn turned(&self, top: usize, forward: bool) -> (usize, usize) {
        let to = if forward {
            let end = self.end(top);
            if end >= self.count {
                return (top, self.count.saturating_sub(1));
            }
            end
        } else {
            match top.checked_sub(1) {
                Some(last) => self.last_from(last),
                None => 0,
            }
        };
        (self.settled(to, to), to)
    }

    /// The earliest row from which `chosen` is the last row shown, or one of the last.
    fn last_from(&self, chosen: usize) -> usize {
        let mut top = chosen;
        while top > 0 && self.end(top - 1) > chosen {
            top -= 1;
        }
        top
    }

    /// The row after the last one shown from `top`.
    fn end(&self, top: usize) -> usize {
        self.fill(top, None).end
    }

    /// The rows shown from `top`, their lines into `lines` if given.
    fn fill(&self, top: usize, mut lines: Option<&mut Vec<Line>>) -> Range<usize> {
        let mut used = 0;
        let mut push = |line: Line| {
            used += 1;
            if let Some(lines) = &mut lines {
                lines.push(line);
            }
            used
        };
        let whole = self.height >= LEAST;
        let mut left = self.height;
        if whole && top > 0 && self.count > 0 {
            left = self.height - push(Line::Above(top));
        }
        let mut end = top;
        while end < self.count {
            let heading = whole && self.starts.is_some_and(|starts| end == top || starts(end));
            // A row that is not the last keeps a line for how many come after it.
            let after = usize::from(whole && end + 1 < self.count);
            if 1 + usize::from(heading) + after > left {
                break;
            }
            if heading {
                push(Line::Heading(end));
            }
            left = self.height - push(Line::Row(end));
            end += 1;
        }
        if whole && end < self.count {
            push(Line::Below(self.count - end));
        }
        top..end
    }
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
