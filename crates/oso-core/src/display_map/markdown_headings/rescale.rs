//! The lines whose scale an edit of a Markdown buffer changed past the lines that hold its new
//! text, which the windows wrap again with it (ADR 0246, PR 7): the line before them, which
//! they may underline, and, where a fence came or went, the level-1 headings it moved into or
//! out of code.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state.
//!
//! - Past the edit, the fence's states before and after it meet again at the first heading
//!   where they agree, if the block left open at the end is the same: no heading past that
//!   changed. Before the edit, only a block that now closes, or no longer does, changes any,
//!   from where it opened.
//! - Past [`MOST`] headings, the rest is given as one range, which the windows wrap again
//!   whole: a buffer of more headings than that that a fence changed is crafted.

use std::ops::Range;

use super::{MarkdownHeadings, OUT, One};

/// The most headings read for whether their scale changed.
const MOST: usize = 4096;

/// The lines an edit read again, `read`, and those that hold its new text, `covered`, in the
/// text after it; where its new text ends, and what it replaced in the text before it.
pub(super) struct Lines {
    pub(super) read: Range<usize>,
    pub(super) covered: Range<usize>,
    pub(super) new_end: usize,
    pub(super) old: Range<usize>,
}

impl Lines {
    /// Where offset `at`, past or before the edit's new text, is in the text before it.
    fn to_old(&self, at: usize) -> usize {
        match at >= self.new_end {
            true => at - self.new_end + self.old.end,
            false => at,
        }
    }

    /// Where offset `at` of the text before the edit is after it, unless the edit replaced it.
    fn to_new(&self, at: usize) -> Option<usize> {
        match at {
            at if at < self.old.start => Some(at),
            at if at >= self.old.end => Some(at - self.old.end + self.new_end),
            _ => None,
        }
    }
}

/// The lines, in the text after the edit, whose scale changed between `old` and `new` past the
/// lines that hold its new text; `fenced` if a fence's line was among the runs the edit
/// replaced, before or after it. In order.
pub(super) fn changed(
    old: &MarkdownHeadings,
    new: &MarkdownHeadings,
    lines: &Lines,
    fenced: bool,
) -> Vec<Range<usize>> {
    let mut changed = Vec::new();
    // The lines read again that the edit's text is not on: the one before, and the one its end
    // starts, if it ends at a line's start.
    for range in [
        lines.read.start..lines.covered.start,
        lines.covered.end..lines.read.end,
    ] {
        changed.extend(read_again(old, new, lines, range));
    }
    if fenced {
        let (old_end, new_end) = (old.open_at_end(), new.open_at_end());
        let same_end = match (old_end, new_end) {
            (None, None) => true,
            (Some(old), Some(new)) => lines.to_new(old) == Some(new),
            _ => false,
        };
        if !same_end {
            // A block that opened before the edit may now close, or no longer.
            let opened = [
                old_end.map(|at| lines.to_new(at).unwrap_or(lines.read.start)),
                new_end,
            ];
            if let Some(from) = opened.into_iter().flatten().min() {
                let before = new
                    .ones_from(from)
                    .take_while(|one| one.fenced.bytes < lines.read.start);
                changed.extend(differ(old, new, lines, before, lines.read.start, false));
            }
        }
        let after = new.ones_from(lines.read.end);
        changed.extend(differ(old, new, lines, after, new.len(), same_end));
    }
    changed.sort_by_key(|range| range.start);
    changed.dedup();
    changed
}

/// The lines of `range`, read again, whose scale changed: the level-1 headings before the edit
/// or after it there.
fn read_again(
    old: &MarkdownHeadings,
    new: &MarkdownHeadings,
    lines: &Lines,
    range: Range<usize>,
) -> Vec<Range<usize>> {
    if range.is_empty() {
        return Vec::new();
    }
    let was = lines.to_old(range.start)..lines.to_old(range.end);
    let olds = old
        .ones_from(was.start)
        .take_while(|one| one.fenced.bytes < was.end);
    let mut starts: Vec<(usize, usize)> = olds
        .filter_map(|one| Some((lines.to_new(one.fenced.bytes)?, one.bytes)))
        .collect();
    let news = new
        .ones_from(range.start)
        .take_while(|one| one.fenced.bytes < range.end);
    starts.extend(news.map(|one| (one.fenced.bytes, one.bytes)));
    starts
        .into_iter()
        .filter(|&(at, _)| old.scaled_at(lines.to_old(at)) != new.scaled_at(at))
        .map(|(at, bytes)| at..at + bytes)
        .collect()
}

/// The lines of the headings `ones`, which the edit did not touch, whose scale changed, up to
/// [`MOST`] and then all to `end`; past where the fence's states meet again if `meet`.
fn differ(
    old: &MarkdownHeadings,
    new: &MarkdownHeadings,
    lines: &Lines,
    ones: impl Iterator<Item = One>,
    end: usize,
    meet: bool,
) -> Vec<Range<usize>> {
    let mut changed = Vec::new();
    for (index, one) in ones.enumerate() {
        let at = one.fenced.bytes;
        if index == MOST {
            changed.push(at..end);
            break;
        }
        let was = lines.to_old(at);
        if meet && old.fenced_at(was).state == one.fenced.state {
            break;
        }
        let now = !new.in_code(one.fenced);
        if old.scaled_at(was) != now {
            changed.push(at..at + one.bytes);
        }
    }
    changed
}

impl MarkdownHeadings {
    /// Where the block open at the end of the text opened, if one is.
    fn open_at_end(&self) -> Option<usize> {
        let whole = self.tree.as_ref()?.summary();
        (whole.to[usize::from(OUT)] != OUT).then_some(whole.opened[usize::from(OUT)])
    }
}
