//! Where a Markdown buffer's level-1 headings are, for the lines drawn at a scale (ADR 0246,
//! PR 7), as the author's Emacs draws `markdown-header-face-1` at 1.2: markdown-mode's ATX
//! and setext headings outside fenced code, kept in step with each edit as it is made.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state.
//!
//! - A [`MarkdownHeadings`] is a [`SumTree`] of runs over the buffer's bytes: a level-1
//!   heading's line, a fence's line, and the lines between them as one gap ([`read`]).
//! - Its summary sums how a run of lines moves a fence's state, inside a block of which mark
//!   and length or out of any, as a map over the few states, so the state at any line is a seek,
//!   O(log n). A block that never closes holds no code, as markdown-mode has it: the summary
//!   keeps where the block open at the end opened.
//! - An edit reads again the lines it touched and the line before, whose underline it may be.
//!   Where it changed a fence, the lines whose scale changed elsewhere are found and given to
//!   the windows in the same edit ([`MarkdownHeadings::sync`]).
//!
//! No `Debug` here prints an offset, as where headings are tells how a buffer is laid out.

use std::fmt;
use std::ops::Range;

use crate::rope::{Rope, RopeEdit};
use crate::sum_tree::{Bias, Dimension, Item, SumTree, Summary};

mod read;
mod rescale;

/// The longest fence told apart: a longer one counts as this long, so that a block opened by
/// one closes at as long a line.
const LONGEST: usize = 6;

/// A fence's states: out of any block, or inside one of each mark and length from 3 to
/// [`LONGEST`].
const STATES: usize = 1 + 2 * (LONGEST - 2);

/// The state out of any block.
const OUT: u8 = 0;

/// No offset, in a summary's `opened`.
const NONE: usize = usize::MAX;

/// The level-1 headings and fences of a Markdown buffer while its headings are drawn at the
/// scale, kept in step with its edits.
#[derive(Clone, Default)]
pub(crate) struct MarkdownHeadings {
    /// The runs, while it is on: one pointer, as a display map is kept small.
    tree: Option<SumTree<Line>>,
}

impl fmt::Debug for MarkdownHeadings {
    /// Leaves out the runs (see the module docs).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MarkdownHeadings")
            .field("on", &self.tree.is_some())
            .finish_non_exhaustive()
    }
}

/// A run of a buffer's lines, each with its break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Gap(usize),
    /// A level-1 heading's line, unless it is inside fenced code.
    One(usize),
    Fence {
        bytes: usize,
        fence: Fence,
    },
}

impl Line {
    fn bytes(self) -> usize {
        match self {
            Self::Gap(bytes) | Self::One(bytes) | Self::Fence { bytes, .. } => bytes,
        }
    }
}

/// A fence's line: its mark, how many (at most [`LONGEST`]), whether it opens a block and
/// whether it closes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fence {
    tilde: bool,
    len: u8,
    opens: bool,
    closes: bool,
}

impl Fence {
    /// The state after this line in state `state`.
    fn step(self, state: u8) -> u8 {
        let len = usize::from(self.len);
        if state == OUT {
            return match self.opens {
                true => 1 + u8::from(self.tilde) * (STATES as u8 / 2) + (len as u8 - 3),
                false => OUT,
            };
        }
        let tilde = state > STATES as u8 / 2;
        let least = usize::from((state - 1) % (STATES as u8 / 2)) + 3;
        match self.closes && tilde == self.tilde && len >= least {
            true => OUT,
            false => state,
        }
    }
}

/// Whether the lines read so far, in order from a buffer's start, leave a fenced code block
/// open, as the index reads fences: for a reader that goes line by line instead, as Markdown's
/// heading motion does (ADR 0286).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FenceState(u8);

impl FenceState {
    /// The most bytes past a line's leading blanks [`FenceState::after`] reads.
    pub(crate) const HEAD: usize = read::HEAD;

    /// The state after a line whose bytes past its leading blanks (spaces and tabs) start with
    /// `head`, at most [`FenceState::HEAD`] of them with its break and a `\r` before it left
    /// out, `more` if more follow.
    pub(crate) fn after(self, head: &[u8], more: bool) -> Self {
        match read::fence(head, more) {
            Some(fence) => Self(fence.step(self.0)),
            None => self,
        }
    }

    /// Whether a fenced code block is open.
    pub(crate) fn is_open(self) -> bool {
        self.0 != OUT
    }
}

#[derive(Clone, Debug)]
struct LineSummary {
    bytes: usize,
    /// The level-1 headings' lines, inside fenced code or not.
    ones: usize,
    /// The state after the runs, from each state before them.
    to: [u8; STATES],
    /// From each state before them, where in the runs the block open after them opened, if it
    /// opened in them; else [`NONE`].
    opened: [usize; STATES],
}

impl Default for LineSummary {
    /// No runs: every state stays.
    fn default() -> Self {
        let mut to = [OUT; STATES];
        for (state, to) in to.iter_mut().enumerate() {
            *to = state as u8;
        }
        Self {
            bytes: 0,
            ones: 0,
            to,
            opened: [NONE; STATES],
        }
    }
}

impl Summary for LineSummary {
    fn add_summary(&mut self, other: &Self) {
        for state in 0..STATES {
            let mid = usize::from(self.to[state]);
            let to = other.to[mid];
            self.opened[state] = match other.opened[mid] {
                NONE if usize::from(to) == mid => self.opened[state],
                NONE => NONE,
                at => self.bytes + at,
            };
            self.to[state] = to;
        }
        self.bytes += other.bytes;
        self.ones += other.ones;
    }
}

impl Item for Line {
    type Summary = LineSummary;

    fn summary(&self) -> LineSummary {
        let mut summary = LineSummary {
            bytes: self.bytes(),
            ones: usize::from(matches!(self, Self::One(_))),
            ..LineSummary::default()
        };
        if let Self::Fence { fence, .. } = *self {
            for state in 0..STATES {
                let to = fence.step(state as u8);
                summary.to[state] = to;
                if state == usize::from(OUT) && to != OUT {
                    summary.opened[state] = 0;
                }
            }
        }
        summary
    }
}

/// A position in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Bytes(usize);

impl Dimension<LineSummary> for Bytes {
    fn add_summary(&mut self, summary: &LineSummary) {
        self.0 += summary.bytes;
    }
}

/// A count of level-1 headings' lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Ones(usize);

impl Dimension<LineSummary> for Ones {
    fn add_summary(&mut self, summary: &LineSummary) {
        self.0 += summary.ones;
    }
}

/// The fence's state before a position, and where the block it is in opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Fenced {
    bytes: usize,
    state: u8,
    opener: usize,
}

impl Dimension<LineSummary> for Fenced {
    fn add_summary(&mut self, summary: &LineSummary) {
        let state = usize::from(self.state);
        if summary.opened[state] != NONE {
            self.opener = self.bytes + summary.opened[state];
        }
        self.state = summary.to[state];
        self.bytes += summary.bytes;
    }
}

impl MarkdownHeadings {
    /// Holds `rope`'s level-1 headings and fences, or no longer. O(n) where it starts, which
    /// reads every line's first bytes; else O(1). Whether it changed.
    pub(crate) fn set(&mut self, rope: &Rope, on: bool) -> bool {
        if on == self.tree.is_some() {
            return false;
        }
        self.tree = on.then(|| read::lines(rope, 0, rope.len()).into_iter().collect());
        true
    }

    /// Whether any line may be drawn at the scale: a level-1 heading's, which fenced code may
    /// hold. O(1).
    pub(crate) fn any(&self) -> bool {
        self.tree
            .as_ref()
            .is_some_and(|tree| tree.summary().ones > 0)
    }

    /// The runs while it holds any level-1 heading.
    fn with_ones(&self) -> Option<&SumTree<Line>> {
        self.tree.as_ref().filter(|tree| tree.summary().ones > 0)
    }

    /// The length of the text it follows, 0 while off. O(1).
    fn len(&self) -> usize {
        self.tree
            .as_ref()
            .map_or(0, |tree| tree.extent::<Bytes>().0)
    }

    /// Whether the line that starts at `start` is drawn at the scale: a level-1 heading's out
    /// of fenced code. O(1) with none, else O(log n).
    pub(crate) fn scaled_at(&self, start: usize) -> bool {
        let Some(tree) = self.with_ones() else {
            return false;
        };
        let mut cursor = tree.cursor::<(Bytes, Fenced)>();
        cursor.seek(&Bytes(start), Bias::Right);
        cursor.start().0.0 == start
            && matches!(cursor.item(), Some(Line::One(_)))
            && !self.in_code(cursor.start().1)
    }

    /// The fence's state before `start`. O(log n).
    fn fenced_at(&self, start: usize) -> Fenced {
        let Some(tree) = &self.tree else {
            return Fenced::default();
        };
        let mut cursor = tree.cursor::<(Bytes, Fenced)>();
        cursor.seek(&Bytes(start), Bias::Right);
        cursor.start().1
    }

    /// Whether the line that starts at `start` is fenced code: inside a block that closes, its
    /// closing fence too; false while off. O(log n).
    pub(crate) fn in_code_at(&self, start: usize) -> bool {
        self.in_code(self.fenced_at(start))
    }

    /// Whether a line in fence state `fenced` is code: inside a block that closes.
    fn in_code(&self, fenced: Fenced) -> bool {
        let Some(tree) = self.tree.as_ref().filter(|_| fenced.state != OUT) else {
            return false;
        };
        let whole = tree.summary();
        let open_at_end = whole.to[usize::from(OUT)] != OUT;
        !(open_at_end && whole.opened[usize::from(OUT)] == fenced.opener)
    }

    /// The fenced code blocks that meet `range`, in order, each from its opening fence's line to
    /// its closing one's, or to past `range`'s end if it goes on there. A block that never closes
    /// is none. O(log n), and a step for each fence and level-1 heading in `range`.
    pub(crate) fn blocks_in(&self, range: Range<usize>) -> Vec<Range<usize>> {
        let mut blocks = Vec::new();
        let Some(tree) = &self.tree else {
            return blocks;
        };
        let mut cursor = tree.cursor::<(Bytes, Fenced)>();
        cursor.seek(&Bytes(range.start), Bias::Right);
        while cursor.item().is_some() && cursor.start().1.bytes < range.end {
            let (before, after) = (cursor.start().1, cursor.end().1);
            // The line that closes a block is its last; what is open at `range`'s end goes on.
            let ends = after.state == OUT || after.bytes >= range.end;
            let fenced = if before.state == OUT { after } else { before };
            if ends && self.in_code(fenced) {
                blocks.push(fenced.opener..after.bytes);
            }
            cursor.next();
        }
        blocks
    }

    /// The starts of the lines drawn at the scale that start at `at` or after it, in order.
    /// O(log n) each, and each level-1 heading in fenced code passed over.
    pub(crate) fn scaled_from(&self, at: usize) -> impl Iterator<Item = usize> + '_ {
        self.ones_from(at)
            .filter(|one| !self.in_code(one.fenced))
            .map(|one| one.fenced.bytes)
    }

    /// The level-1 headings' lines at `at` or after it, in order. O(log n) each.
    fn ones_from(&self, at: usize) -> impl Iterator<Item = One> + '_ {
        let tree = self.with_ones();
        let mut next = tree.map(|tree| {
            let mut cursor = tree.cursor::<(Bytes, Ones)>();
            cursor.seek(&Bytes(at), Bias::Left);
            // A heading that starts before `at` is not among them.
            cursor.start().1.0
                + usize::from(
                    cursor.start().0.0 < at && matches!(cursor.item(), Some(Line::One(_))),
                )
        });
        std::iter::from_fn(move || {
            let (count, tree) = (next?, tree?);
            let mut cursor = tree.cursor::<(Ones, Fenced)>();
            cursor.seek(&Ones(count + 1), Bias::Left);
            let Some(line) = cursor.item() else {
                next = None;
                return None;
            };
            next = Some(count + 1);
            Some(One {
                fenced: cursor.start().1,
                bytes: line.bytes(),
            })
        })
    }

    /// Follows one edit of the buffer; `rope` is the text right after it. It reads again the
    /// lines the edit's new text is on and the line before them. Returns the lines, in the
    /// text after the edit, whose scale changed past those that hold its new text: the line
    /// before them, or the headings a fence the edit made or took away moved into or out of
    /// code ([`rescale`]).
    pub(crate) fn sync(&mut self, rope: &Rope, edit: &RopeEdit) -> Vec<Range<usize>> {
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let row = rope.offset_to_point(edit.new.start).row;
        let first = rope.line_start(row.saturating_sub(1));
        let row = rope.offset_to_point(edit.new.end).row;
        let last = if row + 1 < rope.line_count() {
            rope.line_start(row + 1)
        } else {
            rope.len()
        };
        let old_last = last + edit.old.len() - edit.new.len();
        let old_len = self.len();
        if tree.is_empty() || old_len != rope.len() + edit.old.len() - edit.new.len() {
            self.tree = Some(read::lines(rope, 0, rope.len()).into_iter().collect());
            // Every line may have changed.
            return std::iter::once(0..rope.len()).collect();
        }
        // The runs the old lines meet, widened to whole runs, and to the gaps beside them so
        // that two gaps never follow each other.
        let mut cursor = tree.cursor::<Bytes>();
        cursor.seek(&Bytes(first), Bias::Right);
        let mut start = cursor.start().0;
        if cursor.item().is_none() {
            start = old_len;
        }
        if start == first && cursor.prev() && matches!(cursor.item(), Some(Line::Gap(_))) {
            start = cursor.start().0;
        }
        let mut end = old_last;
        if old_last > 0 {
            cursor.seek(&Bytes(old_last - 1), Bias::Right);
            end = cursor.end().0.max(old_last);
            cursor.next();
            if let Some(Line::Gap(bytes)) = cursor.item() {
                end += bytes;
            }
        }
        let end = end.min(old_len).max(start);
        let mut items = Vec::new();
        push(&mut items, Line::Gap(first - start.min(first)));
        for run in read::lines(rope, first, last) {
            push(&mut items, run);
        }
        push(&mut items, Line::Gap(end.saturating_sub(old_last)));
        let fences = |line: &Line| matches!(line, Line::Fence { .. });
        let mut old_runs = tree.cursor::<Bytes>();
        old_runs.seek(&Bytes(start), Bias::Right);
        let mut fenced = items.iter().any(fences);
        while !fenced && old_runs.item().is_some() && old_runs.start().0 < end {
            fenced = old_runs.item().is_some_and(fences);
            old_runs.next();
        }
        let old = self.clone();
        if let Some(tree) = &mut self.tree {
            tree.replace_items(Bytes(start)..Bytes(end), items);
        }
        let lines = rescale::Lines {
            read: first..last,
            covered: covered(rope, &edit.new),
            new_end: edit.new.end,
            old: edit.old.clone(),
        };
        rescale::changed(&old, self, &lines, fenced)
    }

    /// The runs, in order, for the tests.
    #[cfg(test)]
    fn runs(&self) -> Vec<Line> {
        self.tree
            .iter()
            .flat_map(|tree| tree.iter().copied())
            .collect()
    }
}

/// The lines of `rope` that hold a byte of `new`, or that a deletion at `new` joined: those
/// whose rows the windows wrap again with the edit.
fn covered(rope: &Rope, new: &Range<usize>) -> Range<usize> {
    let line_end = |at: usize| {
        let row = rope.offset_to_point(at).row;
        match row + 1 < rope.line_count() {
            true => rope.line_start(row + 1),
            false => rope.len(),
        }
    };
    let start = rope.line_start(rope.offset_to_point(new.start).row);
    match new.is_empty() {
        true if start == new.start => new.clone(),
        true => start..line_end(new.start),
        false => start..line_end(new.end - 1),
    }
}

/// A level-1 heading's line: the fence's state before it, which says where it starts, and its
/// length with its break.
#[derive(Clone, Copy, Debug)]
struct One {
    fenced: Fenced,
    bytes: usize,
}

/// Adds `run` to `items`, joined to a gap before it.
fn push(items: &mut Vec<Line>, run: Line) {
    match (items.last_mut(), run) {
        (_, Line::Gap(0)) => {}
        (Some(Line::Gap(before)), Line::Gap(bytes)) => *before += bytes,
        _ => items.push(run),
    }
}

#[cfg(test)]
mod tests;
