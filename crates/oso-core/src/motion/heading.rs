//! Motion by Org's headings (ADR 0228, step 10d): `org-next-visible-heading` and
//! `org-previous-visible-heading`, `org-forward-heading-same-level` and
//! `org-backward-heading-same-level`, and `org-up-heading`, as Org 9.8.10 moves point.
//!
//! Must not depend on: `buffer`, `window` or `editor`; it reads a display snapshot only.
//!
//! - A heading is a line of stars then a space, wherever it is, as Emacs's outline searches
//!   find one; its level is how many stars it has.
//! - What shows is what the snapshot's folds leave: a fold hides its text as Org's invisible
//!   text does. Each motion reads the text that shows as Org's own reads it, so where a step
//!   lands, and the cases it skips, are Org's, checked against Emacs case by case.
//! - Then point leaves hidden text as Emacs's point adjustment takes it.
//! - Lines are read in order, at the cost of their bytes, from the command's budget. A count
//!   step that runs out leaves the cursor where the step before it left it (ADR 0190).

use std::ops::Range;

use super::{WalkBudget, buffer_line_end, buffer_line_start, hidden, text};
use crate::display_map::DisplaySnapshot;
use crate::selection::Selection;

/// Which of Org's heading motions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadingMotion {
    /// `org-next-visible-heading`, `C-c C-n`; `org-previous-visible-heading`, `C-c C-p`, with
    /// the count negated.
    NextVisible,
    /// `org-forward-heading-same-level`, `C-c C-f`; `org-backward-heading-same-level`,
    /// `C-c C-b`, with the count negated.
    SameLevel,
    /// `org-up-heading`, `C-c C-u`.
    Up,
}

/// What a heading motion signals, after it has moved point as Org's does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadingError {
    /// No heading is at or before point: point went to its line's start.
    BeforeFirst,
    /// `org-up-heading` on a heading of level 1: point went to its start.
    TopLevel,
}

impl HeadingError {
    /// What Emacs says.
    pub fn message(self) -> &'static str {
        match self {
            Self::BeforeFirst => "Before first heading",
            Self::TopLevel => "Already at top level of the outline",
        }
    }
}

/// Moves `selection` by `n` of `motion`, as Org moves point, back for a negative `n` of
/// [`HeadingMotion::NextVisible`] and [`HeadingMotion::SameLevel`].
///
/// # Errors
///
/// What `org-up-heading` signals before the first heading and at the top level, once it has
/// moved the cursor as Org does.
pub fn move_by_headings(
    display: &DisplaySnapshot,
    selection: &mut Selection,
    motion: HeadingMotion,
    n: isize,
    budget: &mut WalkBudget,
) -> Result<(), HeadingError> {
    let from = selection.cursor;
    let mut walk = Walk {
        display,
        budget,
        done: None,
    };
    let (to, result) = match motion {
        HeadingMotion::NextVisible => (walk.next_visible(from, n), Ok(())),
        HeadingMotion::SameLevel => (walk.same_level(from, n), Ok(())),
        HeadingMotion::Up => match walk.up(from, n) {
            Some(Ok(to)) => (Some(to), Ok(())),
            Some(Err((to, error))) => (Some(to), Err(error)),
            None => (None, Ok(())),
        },
    };
    // Past the budget, where the last whole step left it.
    let to = to.unwrap_or_else(|| walk.done.map_or(from, |at| buffer_line_start(display, at)));
    selection.move_to(hidden::out_of_folds(display, from, to));
    result
}

/// A heading motion's reads: each gives `None` once the budget runs out.
struct Walk<'a> {
    display: &'a DisplaySnapshot,
    budget: &'a mut WalkBudget,
    /// Where the last whole count step left point, if one was made.
    done: Option<usize>,
}

/// How a line read back from its end, or from a place in it, starts, as far as it was read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lead {
    /// Stars, then a space: a heading of that level.
    Heading(usize),
    /// A space.
    Space,
    Other,
}

impl Lead {
    /// The line read so far, with `c` before it.
    fn after(self, c: char) -> Self {
        match (c, self) {
            ('*', Self::Space) => Self::Heading(1),
            ('*', Self::Heading(level)) => Self::Heading(level + 1),
            (' ', _) => Self::Space,
            _ => Self::Other,
        }
    }
}

impl Walk<'_> {
    fn len(&self) -> usize {
        self.display.len()
    }

    /// The run of hidden text that holds the character at `at`.
    fn run(&self, at: usize) -> Option<Range<usize>> {
        self.display
            .hidden_run(at, false)
            .filter(|run| run.start <= at && at < run.end)
    }

    /// Whether the character at `at` is hidden, as Org's `org-invisible-p` reads it.
    fn invisible(&self, at: usize) -> bool {
        self.run(at).is_some()
    }

    fn line_start(&mut self, at: usize) -> Option<usize> {
        text::seek(self.budget).then(|| buffer_line_start(self.display, at))
    }

    fn line_end(&mut self, at: usize) -> Option<usize> {
        text::seek(self.budget).then(|| buffer_line_end(self.display, at))
    }

    /// The level of the heading that starts at `at`, if a heading does: `looking-at` Org's
    /// outline regexp, `^` included.
    fn heading_at(&mut self, at: usize) -> Option<Option<usize>> {
        if self.line_start(at)? != at {
            return Some(None);
        }
        let mut stars = 0;
        for (_, c) in text::after(self.display, at, self.budget) {
            match c {
                '*' => stars += 1,
                ' ' if stars > 0 => return Some(Some(stars)),
                _ => return Some(None),
            }
        }
        (!self.budget.is_spent()).then_some(None)
    }

    /// The first heading whose line starts at or after `at`, with its level, as
    /// `re-search-forward` finds it from `at`; `None` inside if there is none.
    fn heading_after(&mut self, at: usize) -> Option<Option<(usize, usize)>> {
        let mut start = (self.line_start(at)? == at).then_some(at);
        let mut stars = 0;
        for (offset, c) in text::after(self.display, at, self.budget) {
            match (start, c) {
                (_, '\n') => {
                    start = Some(offset + 1);
                    stars = 0;
                }
                (Some(_), '*') => stars += 1,
                (Some(line), ' ') if stars > 0 => return Some(Some((line, stars))),
                (Some(_), _) => start = None,
                (None, _) => {}
            }
        }
        (!self.budget.is_spent()).then_some(None)
    }

    /// The nearest heading before `at` whose stars and space end at or before it, with its
    /// level, as `re-search-backward` finds it from `at`; `None` inside if there is none.
    fn heading_before(&mut self, at: usize) -> Option<Option<(usize, usize)>> {
        let mut lead = Lead::Other;
        for (offset, c) in text::before(self.display, at, self.budget) {
            if c == '\n' {
                if let Lead::Heading(level) = lead {
                    return Some(Some((offset + 1, level)));
                }
                lead = Lead::Other;
            } else {
                lead = lead.after(c);
            }
        }
        if self.budget.is_spent() {
            return None;
        }
        Some(match lead {
            Lead::Heading(level) => Some((0, level)),
            _ => None,
        })
    }

    /// The level `org-outline-level` gives at `at`: the heading's on its line or the last
    /// before it, or 0 before the first.
    fn level_at(&mut self, at: usize) -> Option<usize> {
        let end = self.line_end(at)?;
        Some(self.heading_before(end)?.map_or(0, |(_, level)| level))
    }

    /// Past spaces, tabs and line breaks from `at`.
    fn skip_blank(&mut self, at: usize) -> Option<usize> {
        let len = self.len();
        for (offset, c) in text::after(self.display, at, self.budget) {
            if !matches!(c, ' ' | '\t' | '\n') {
                return Some(offset);
            }
        }
        (!self.budget.is_spent()).then_some(len)
    }

    /// Whether the line that starts at `start` is hidden but for its first character, as
    /// Org's `org--line-fully-invisible-p` reads it.
    fn line_hidden(&mut self, start: usize) -> Option<bool> {
        let end = self.line_end(start)?;
        // Its characters from the second to the last, none for a line of one or none.
        if end <= start + 1 {
            return Some(true);
        }
        Some(self.run(end - 1).is_some_and(|run| run.start <= start + 1))
    }

    /// `org-next-visible-heading` with `n`.
    fn next_visible(&mut self, from: usize, n: isize) -> Option<usize> {
        let len = self.len();
        let mut count = n;
        let mut at = if count < 0 {
            self.line_start(from)?
        } else {
            self.line_end(from)?
        };
        while count < 0 {
            let Some((heading, _)) = self.heading_before(at)? else {
                at = 0;
                break;
            };
            at = heading;
            if at > 0
                && let Some(run) = self.run(at)
            {
                // A hidden heading: from where the hidden text starts, the heading there or
                // the one before it.
                at = run.start;
                if self.heading_at(at)?.is_none() {
                    at = self.heading_before(at)?.map_or(0, |(heading, _)| heading);
                }
            }
            count += 1;
            self.done = Some(at);
        }
        while count > 0 {
            let Some((heading, level)) = self.heading_after(at)? else {
                at = len;
                break;
            };
            at = heading + level + 1;
            if let Some(run) = self.run(at) {
                // A hidden heading counts, and the search goes on past the hidden text.
                at = self.skip_blank(run.end)?;
                at = self.line_end(at)?;
            }
            count -= 1;
            self.done = Some(at);
        }
        if count > 0 {
            Some(len)
        } else {
            self.line_start(at)
        }
    }

    /// `org-forward-heading-same-level` with `n`.
    fn same_level(&mut self, from: usize, n: isize) -> Option<usize> {
        let back = n < 0;
        let end = self.line_end(from)?;
        if self.heading_before(end)?.is_none() {
            // Before the first heading: the start, or the first heading.
            if back {
                return Some(0);
            }
            let start = self.line_start(from)?;
            let past = if start == from && from < self.len() {
                from + 1
            } else {
                from
            };
            return Some(self.heading_after(past)?.map_or(self.len(), |(at, _)| at));
        }
        let heading = self.back_to_heading(from)?;
        let level = self.level_at(heading)?;
        let mut at = if back {
            heading
        } else {
            self.line_end(heading)?
        };
        let mut result = at;
        let mut count = n.unsigned_abs();
        while count > 0 {
            let found = if back {
                self.heading_before(at)?
            } else {
                self.heading_after(at)?
            };
            let Some((start, found_level)) = found else {
                break;
            };
            at = if back { start } else { start + found_level + 1 };
            if found_level < level {
                break;
            }
            if found_level == level && !self.line_hidden(start)? {
                count -= 1;
                result = at;
                self.done = Some(start);
            }
        }
        self.line_start(result)
    }

    /// `org-back-to-heading`: the start of the heading `from` is on, if it shows, or of the
    /// nearest of the headings around it that shows, as Org goes up its elements; the
    /// outermost if none shows.
    fn back_to_heading(&mut self, from: usize) -> Option<usize> {
        let start = self.line_start(from)?;
        if self.heading_at(start)?.is_some() && !self.invisible(start) {
            return Some(start);
        }
        let end = self.line_end(from)?;
        let Some((mut heading, mut level)) = self.heading_before(end)? else {
            return Some(start);
        };
        // The heading `from` is under, then each one it is under.
        loop {
            if !self.invisible(heading) {
                return Some(heading);
            }
            let mut at = heading;
            loop {
                match self.heading_before(at)? {
                    Some((above, above_level)) if above_level < level => {
                        heading = above;
                        level = above_level;
                        break;
                    }
                    Some((above, _)) => at = above,
                    None => return Some(heading),
                }
            }
        }
    }

    /// The nearest heading before `at` that shows, as outline's searches back skip hidden
    /// ones.
    fn shown_heading_before(&mut self, mut at: usize) -> Option<Option<usize>> {
        loop {
            match self.heading_before(at)? {
                Some((heading, _)) if heading > 0 && self.invisible(heading) => at = heading,
                found => return Some(found.map(|(heading, _)| heading)),
            }
        }
    }

    /// `org-up-heading`, which is `outline-up-heading`, with `n`: the heading's start, or
    /// where point went before an error and the error. Its searches skip hidden headings.
    fn up(&mut self, from: usize, n: isize) -> Option<Result<usize, (usize, HeadingError)>> {
        let start = self.line_start(from)?;
        let heading = if self.heading_at(start)?.is_some() && !self.invisible(start) {
            start
        } else {
            match self.shown_heading_before(start)? {
                Some(heading) if !self.invisible(heading) => heading,
                _ => return Some(Err((start, HeadingError::BeforeFirst))),
            }
        };
        let mut start_level = self.level_at(heading)?;
        if start_level <= 1 {
            return Some(Err((heading, HeadingError::TopLevel)));
        }
        let mut at = heading;
        self.done = Some(at);
        let mut count = n;
        while start_level > 1 && count > 0 && at > 0 {
            let mut level = start_level;
            while level >= start_level && at > 0 {
                at = self.shown_heading_before(at)?.unwrap_or(0);
                level = self.level_at(at)?;
            }
            start_level = level;
            count -= 1;
            self.done = Some(at);
        }
        Some(Ok(at))
    }
}

#[cfg(test)]
mod tests;
