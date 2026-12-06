//! What a display's lines are drawn after (ADR 0237): the rule its [`LinePrefixes`] follows,
//! and each display line's first and rest prefixes, read from the index and the line's start.
//!
//! Must not depend on: the WrapMap, windows or the renderer, which read the prefixes.

use super::line_prefixes::{self, PrefixRule};
use super::{DisplayMap, DisplayPoint, DisplaySnapshot};
use crate::rope::Rope;
use crate::sum_tree::Bias;

/// The cells a line's rows are drawn after (ADR 0237).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LinePrefix {
    /// Before its first row.
    pub(crate) first: usize,
    /// Before each row it goes on in.
    pub(crate) rest: usize,
}

impl DisplayMap {
    /// Which lines are drawn after prefixes (ADR 0237).
    pub(crate) fn prefix_rule(&self) -> PrefixRule {
        self.prefixes.rule()
    }

    /// Draws the lines of `buffer` after prefixes as `rule` says, or after none. O(n) for
    /// Org, which reads every line's start: tens of milliseconds for 100 MB, once a toggle or
    /// an open (ADR 0237, "As built").
    pub(crate) fn set_prefix_rule(&mut self, buffer: &Rope, rule: PrefixRule) {
        if rule != self.prefixes.rule() {
            let glyphs = self.prefixes.glyphs();
            self.prefixes.set(buffer, rule, glyphs);
            // Leading stars are blank only without prefixes (ADR 0240).
            self.fold_revision += u64::from(glyphs);
        }
    }
}

impl DisplaySnapshot {
    /// The cells display line `line`'s first row is drawn after, as
    /// [`DisplaySnapshot::line_prefix`] has them, without reading the line. O(log n).
    pub(crate) fn first_line_prefix(&self, line: usize) -> usize {
        match self.prefix_level(line) {
            None => 0,
            Some((_, level, true)) => level - 1,
            Some((_, level, false)) => line_prefixes::PER_LEVEL * level,
        }
    }

    /// Where display line `line` starts, the level of the heading it is or is under, and
    /// whether it is a heading; `None` where it has no prefix.
    fn prefix_level(&self, line: usize) -> Option<(usize, usize, bool)> {
        if self.prefixes.rule() == PrefixRule::None {
            return None;
        }
        let start = self.display_point_to_offset(DisplayPoint::new(line, 0), Bias::Left);
        // An empty last line has no character to draw a prefix before, as in Emacs.
        if start == self.len() && line > 0 {
            return None;
        }
        let (level, heading) = self.prefixes.level_at(start);
        Some((start, level, heading))
    }

    /// Which lines are drawn after prefixes (ADR 0237).
    pub(crate) fn prefix_rule(&self) -> PrefixRule {
        self.prefixes.rule()
    }

    /// The cells display line `line`'s first row is drawn after, and those of each row it goes
    /// on in, as Org's `org-indent-mode` draws them (ADR 0237); none without a rule. O(log n),
    /// plus the clusters its leading blanks and bullet take.
    pub(crate) fn line_prefix(&self, line: usize) -> LinePrefix {
        let Some((start, level, heading)) = self.prefix_level(line) else {
            return LinePrefix::default();
        };
        if heading {
            let first = level - 1;
            return LinePrefix {
                first,
                rest: first + level + 1,
            };
        }
        let first = line_prefixes::PER_LEVEL * level;
        let clusters = self.clusters(DisplayPoint::new(line, 0));
        let read = clusters.take_while(|cluster| cluster.column <= line_prefixes::MOST_READ);
        let text = line_prefixes::text_start(read);
        // A bullet in a block whose lines are its text starts no item.
        let column = match text.body {
            Some(body) if !self.prefixes.in_lesser_block(start) => body,
            _ => text.column,
        };
        LinePrefix {
            first,
            rest: first + column,
        }
    }
}
