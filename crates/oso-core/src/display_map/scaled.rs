//! Lines drawn at a scale (ADR 0246): a display line whose first buffer line is a level-1
//! heading, while a mode scales them, as Org and Markdown do their level 1 at 1.2, or a title
//! that whoever wrote the text says is one, as a git status's are (ADR 0354). Org's are
//! read from the heading index, Markdown's from its own ([`super::markdown_headings`]), and
//! titles are kept as given; a buffer has one of the three at a time. A scaled line's rows are
//! taller and its cells wider; which scale, and how many pixels, the frame's grid says.
//!
//! Must not depend on: the WrapMap, windows or the renderer, which read which lines are scaled.
//!
//! - A scale is per display line, read from its start, so that a folded heading keeps its
//!   scale on the display line the fold joins it into.
//! - It follows each edit as the heading index does: typing a heading's stars scales its line in
//!   the same edit.
//! - A title is where its line starts, kept as a block's place is ([`BlockMap`]): it moves with
//!   the text, goes when the text it starts with is replaced, and scales nothing while other
//!   text is before it on its line. So a title's line has text, as a heading's does, which
//!   provisional rows count on for the empty line after a last line break.

use std::ops::Range;

use super::blocks::{BlockMap, Placed};
use super::{DisplayMap, DisplayPoint, DisplaySnapshot};
use crate::rope::Rope;
use crate::sum_tree::Bias;

/// The titles of a buffer that whoever wrote its text named (ADR 0354): where their lines start.
/// O(1) to clone.
#[derive(Clone, Debug, Default)]
pub(crate) struct Titles(BlockMap);

impl Titles {
    /// Holds the lines that start at `starts` of a text `len` bytes long, instead of those it
    /// held. Whether they changed.
    fn set(&mut self, len: usize, starts: impl Iterator<Item = usize>) -> bool {
        self.set_in(0..len + 1, starts)
    }

    /// Holds the lines that start at `starts`, in `range`, instead of those it held there. Whether
    /// they changed.
    fn set_in(&mut self, range: Range<usize>, starts: impl Iterator<Item = usize>) -> bool {
        let placed: Vec<Placed> = starts
            .map(|anchor| Placed {
                anchor,
                height: 1,
                key: 0,
            })
            .collect();
        self.0.set(range, &placed)
    }

    /// Follows an edit that replaced `replaced` with `inserted` bytes. O(1) with none.
    pub(super) fn edit(&mut self, replaced: Range<usize>, inserted: usize) {
        self.0.edit(replaced, inserted);
    }

    /// Whether there is any. O(1).
    fn any(&self) -> bool {
        self.0.count() > 0
    }

    /// Whether the line that starts at `start` is one. O(1) with none, else O(log t).
    fn at(&self, start: usize) -> bool {
        self.any() && self.0.at(start).is_some()
    }

    /// The starts at `at` or after it, in order.
    fn from(&self, at: usize) -> impl Iterator<Item = usize> + '_ {
        self.0.from(at).map(|title| title.anchor)
    }
}

/// Whose level-1 headings a buffer draws at the scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Headings {
    /// Org's: stars and a space.
    Org,
    /// Markdown's, as markdown-mode reads them: `#` and a blank, or a line over `=`, outside
    /// fenced code.
    Markdown,
}

impl DisplayMap {
    /// Draws `buffer`'s level-1 headings, as `headings` reads them, at the scale, or none. O(n)
    /// where an index starts to be held, else O(1). Whether it changed, which the windows wrap
    /// again.
    pub(crate) fn set_scaled(&mut self, buffer: &Rope, headings: Option<Headings>) -> bool {
        let org = self
            .prefixes
            .set_scaled(buffer, headings == Some(Headings::Org));
        let markdown = self
            .markdown
            .set(buffer, headings == Some(Headings::Markdown));
        org | markdown
    }

    /// Draws buffer lines `lines` of `buffer` at the scale as its titles (ADR 0354), instead of
    /// those it had; an empty line and one past the last are left out. O(log n) each. Whether they
    /// changed, which the windows wrap again.
    pub(crate) fn set_titles(&mut self, buffer: &Rope, lines: impl Iterator<Item = usize>) -> bool {
        let last = buffer.max_point().row;
        let starts = lines
            .filter(|line| *line <= last && buffer.line_len(*line) > 0)
            .map(|line| buffer.line_start(line));
        self.titles.set(buffer.len(), starts)
    }

    /// As [`DisplayMap::set_titles`], among buffer lines `lines` alone, for a text written a part at
    /// a time. The offsets of those lines if their titles changed, which the windows wrap again.
    /// O(1) with none before or after, else O(log n) each.
    pub(crate) fn set_titles_in(
        &mut self,
        buffer: &Rope,
        lines: Range<usize>,
        titles: &[usize],
    ) -> Option<Range<usize>> {
        if lines.is_empty() || (titles.is_empty() && !self.titles.any()) {
            return None;
        }
        // Past the last line, one past the end, as an empty last line starts at the end.
        let at = |line: usize| match line > buffer.max_point().row {
            true => buffer.len() + 1,
            false => buffer.line_start(line),
        };
        let range = at(lines.start)..at(lines.end);
        let starts = (titles.iter().copied())
            .filter(|line| lines.contains(line) && at(*line) < buffer.len())
            .filter(|line| buffer.line_len(*line) > 0)
            .map(at);
        let changed = self.titles.set_in(range.clone(), starts);
        changed.then(|| range.start.min(buffer.len())..range.end.min(buffer.len()))
    }
}

impl DisplaySnapshot {
    /// Whether any line is drawn at a scale (ADR 0246), or, in Markdown, may be: a level-1
    /// heading in fenced code counts. O(1).
    pub fn has_scaled_lines(&self) -> bool {
        self.prefixes.scaled_count() > 0 || self.markdown.any() || self.titles.any()
    }

    /// Whether display line `line` is drawn at the scale: its first buffer line is a level-1
    /// heading the mode scales, or a title. O(1) with none, else O(log n).
    pub fn line_scaled(&self, line: usize) -> bool {
        if !self.has_scaled_lines() || line >= self.row_count() {
            return false;
        }
        let start = self.display_point_to_offset(DisplayPoint::new(line, 0), Bias::Left);
        self.line_scaled_at(start)
    }

    /// [`DisplaySnapshot::line_scaled`] of the display line that starts at `start`.
    pub(crate) fn line_scaled_at(&self, start: usize) -> bool {
        self.prefixes.scaled_at(start) || self.markdown.scaled_at(start) || self.titles.at(start)
    }

    /// The display lines drawn at the scale whose starts are at `at` or after it, in order.
    /// O(log n) each, a level-1 heading a fold hides among them.
    pub(crate) fn scaled_lines_from(&self, at: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        let starts = self.prefixes.scaled_from(at);
        // A buffer has one of the three at a time, so two are empty.
        starts
            .chain(self.markdown.scaled_from(at))
            .chain(self.titles.from(at))
            .filter_map(|start| {
                let point = self.offset_to_display_point(start);
                let shown = self.display_point_to_offset(point, Bias::Left) == start;
                (point.column == 0 && shown).then_some((point.row, start))
            })
    }
}
