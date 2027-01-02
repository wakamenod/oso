//! Inlay hints (ADR 0369): text shown inside a line that is not in the buffer, as a type a
//! language server infers. A hint hides no bytes and shows some cells at its anchor, a buffer
//! offset; the fold layer reads it as a run with an empty range (`folded.rs`).
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state. It reads the
//! [`TabMap`](super::TabMap) for lines and clusters, and changes no column of the layers below.
//!
//! - Only [`DisplayMap::drawn`] has hints. [`DisplayMap::snapshot`] has none, so that motion,
//!   search, copying and all else that reads text never meets one.
//! - The [`HintMap`] is a [`SumTree`] of hints in order, one an anchor, each with the bytes from
//!   the anchor before it, so that an offset finds its hint in O(log h), h the hints.
//! - Hints follow each edit: one in the text an edit replaced goes, one at that text's start
//!   too, and those after move. Text inserted at an anchor goes before the hint.
//! - A line may keep its hints and not show them, as one that holds a cursor does.
//! - One at a buffer line's start is kept and does not show, so that column 0 is always where a
//!   line starts, which wrapping and motion read.
//! - Padding (ADR 0384) is kept with them: blank cells that line up the fields of a table, on a line
//!   that holds a cursor too, and at a line's start, as such a buffer's lines do not wrap. What sets, keeps
//!   or hides hints leaves it alone. One kind of it hides text: the rest of a field that is cut, for which
//!   it shows [`CUT`]. An edit that touches what it hides drops it.
//!
//! No `Debug` here prints a hint's text or where it is: a server may quote any file in one.

use std::collections::BTreeSet;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

pub(crate) use self::arrow::Arrow;
use super::cell::{Clusters, is_invisible};
use super::{DisplayMap, DisplaySnapshot, TabPoint};
use crate::sum_tree::{Bias, Dimension, Item, SumTree, Summary};

/// The most bytes the hints at one anchor hold together. What sets them cuts them first. A view
/// row that starts on a hint counts its cells in a byte, with a fold's placeholder's before it.
pub const MAX_HINT_BYTES: usize = 240;

/// The most anchors with hints a line is given.
pub const MAX_LINE_HINTS: usize = 64;

/// The blanks padding is cut from, [`MAX_HINT_BYTES`] of them.
const BLANKS: &str = match std::str::from_utf8(&[b' '; MAX_HINT_BYTES]) {
    Ok(blanks) => blanks,
    Err(_) => "",
};

/// What shows for the rest of a field that is cut, in one cell.
const CUT: &str = "…";

/// Blank cells to show at a buffer offset, to line up the fields of a table (ADR 0384).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pad {
    /// Where they show: before the text at this offset.
    pub(crate) offset: usize,
    /// At most [`MAX_HINT_BYTES`]; there may be none at a separator.
    pub(crate) cells: usize,
    /// Whether the text there is a separator, which is drawn as a line between two columns. A cursor
    /// there is at the end of the field before it, so it shows before the blanks.
    pub(crate) separator: bool,
    /// How many bytes from there are hidden, all on one line, behind a `…` and no blanks; 0 if none.
    pub(crate) hides: usize,
    /// What the blanks start with, in two of their cells: the way a table is sorted by the column.
    pub(crate) arrow: Option<Arrow>,
}

impl Pad {
    /// A `…` at `offset` for the `hides` bytes from there.
    pub(crate) fn cut(offset: usize, hides: usize) -> Self {
        Self {
            offset,
            cells: 1,
            separator: false,
            hides,
            arrow: None,
        }
    }
}

/// What shows at an anchor.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Shown {
    Hint(Arc<str>),
    Pad {
        separator: bool,
        arrow: Option<Arrow>,
    },
    /// The `…` of a table's field that is cut, and the bytes it hides from its anchor on.
    Cut {
        hides: usize,
    },
    /// The blank after a field that is shown by itself, for what follows it on its line.
    End {
        hides: usize,
    },
}

impl Shown {
    fn is_pad(&self) -> bool {
        matches!(self, Self::Pad { .. } | Self::Cut { .. } | Self::End { .. })
    }
}

/// Text to show at a buffer offset (ADR 0369), its blank cells included.
#[derive(Clone, PartialEq, Eq)]
pub struct Hint {
    /// Where it shows: before the text at this offset.
    pub offset: usize,
    /// What it shows, with no control, bidirectional control or invisible character.
    pub text: String,
}

impl fmt::Debug for Hint {
    /// Leaves out the text and the offset (see the module docs).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hint").finish_non_exhaustive()
    }
}

/// The cells `text` takes.
fn cells_of(text: &str) -> usize {
    Clusters::new(text).map(|(_, _, _, cells)| cells).sum()
}

/// A hint at its anchor.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Placed {
    pub(super) anchor: usize,
    pub(super) what: Shown,
    pub(super) cells: usize,
    /// Whether it shows; its line may be one that holds a cursor.
    pub(super) shown: bool,
}

/// A hint in the tree: the bytes from the anchor before it, or from the buffer's start, to its
/// own, and what it shows.
#[derive(Clone)]
pub(super) struct Entry {
    gap: usize,
    what: Shown,
    pub(super) cells: usize,
    pub(super) shown: bool,
}

impl Entry {
    pub(super) fn is_pad(&self) -> bool {
        self.what.is_pad()
    }

    /// The bytes it hides from its anchor on.
    pub(super) fn hides(&self) -> usize {
        match self.what {
            Shown::Cut { hides } | Shown::End { hides } => hides,
            _ => 0,
        }
    }

    /// What its cells show.
    pub(super) fn text(&self) -> &str {
        match &self.what {
            Shown::Hint(text) => text,
            Shown::Pad {
                arrow: Some(arrow), ..
            } => arrow.and_blanks(self.cells),
            Shown::Pad { .. } => &BLANKS[..self.cells.min(BLANKS.len())],
            Shown::Cut { .. } => CUT,
            Shown::End { .. } => " ",
        }
    }
}

/// What an entry, or a subtree, holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct HintSummary {
    /// From the start to the last anchor.
    bytes: usize,
    hints: usize,
    /// How many are kept and do not show.
    kept: usize,
    /// How many are padding.
    pads: usize,
}

impl Summary for HintSummary {
    fn add_summary(&mut self, other: &Self) {
        self.bytes += other.bytes;
        self.hints += other.hints;
        self.kept += other.kept;
        self.pads += other.pads;
    }
}

impl Item for Entry {
    type Summary = HintSummary;

    fn summary(&self) -> HintSummary {
        HintSummary {
            bytes: self.gap,
            hints: 1,
            kept: usize::from(!self.shown),
            pads: usize::from(self.is_pad()),
        }
    }
}

/// A position in bytes: an entry ends at its anchor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Bytes(usize);

impl Dimension<HintSummary> for Bytes {
    fn add_summary(&mut self, summary: &HintSummary) {
        self.0 += summary.bytes;
    }
}

/// A count of hints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Count(usize);

impl Dimension<HintSummary> for Count {
    fn add_summary(&mut self, summary: &HintSummary) {
        self.0 += summary.hints;
    }
}

/// A count of hints that are kept and do not show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Kept(usize);

impl Dimension<HintSummary> for Kept {
    fn add_summary(&mut self, summary: &HintSummary) {
        self.0 += summary.kept;
    }
}

/// The hints of one buffer. O(1) to clone.
#[derive(Clone, Default)]
pub(super) struct HintMap {
    tree: SumTree<Entry>,
}

impl HintMap {
    /// How many anchors have hints, shown or not. O(1).
    pub(super) fn count(&self) -> usize {
        self.tree.summary().hints
    }

    /// How many of them are padding. O(1).
    pub(super) fn pads(&self) -> usize {
        self.tree.summary().pads
    }

    /// The hints and padding whose anchors are at `at` or after it, in order, each with its anchor, shown
    /// or not. O(log h) for the first.
    pub(super) fn from(&self, at: usize) -> impl Iterator<Item = (usize, &Entry)> {
        let mut cursor = self.tree.cursor::<Bytes>();
        if self.count() > 0 {
            cursor.seek(&Bytes(at), Bias::Left);
        }
        std::iter::from_fn(move || {
            let entry = cursor.item()?;
            let anchor = cursor.start().0 + entry.gap;
            cursor.next();
            Some((anchor, entry))
        })
    }

    /// The anchors of the hints kept from showing, in order. O(log h) each.
    fn kept(&self) -> impl Iterator<Item = usize> {
        (0..self.tree.summary().kept).filter_map(|before| {
            let mut cursor = self.tree.cursor::<(Kept, Bytes)>();
            cursor.seek(&Kept(before), Bias::Right);
            Some(cursor.start().1.0 + cursor.item()?.gap)
        })
    }

    /// Follows an edit that replaced `replaced` with `inserted` bytes. O(log h) plus the hints it
    /// drops; O(1) with none.
    pub(super) fn edit(&mut self, replaced: Range<usize>, inserted: usize) {
        if self.count() > 0 {
            let delta = inserted as isize - replaced.len() as isize;
            if let Some(cut) = self.cut_over(replaced.start) {
                self.rewrite(cut..cut + 1, 0, |_| Vec::new());
            }
            self.rewrite(replaced, delta, |_| Vec::new());
        }
    }

    /// The anchor of the run before `at` if it hides what is there, or up to there.
    fn cut_over(&self, at: usize) -> Option<usize> {
        let mut cursor = self.tree.cursor::<Bytes>();
        cursor.seek(&Bytes(at), Bias::Left);
        let entry = cursor.prev().then(|| cursor.item()).flatten()?;
        let anchor = cursor.start().0 + entry.gap;
        (entry.hides() > 0 && anchor + entry.hides() >= at).then_some(anchor)
    }

    /// Puts what `with` makes of the hints whose anchors are in `range`, in order and each in it,
    /// in their place, and moves those after by `delta`. Whether the hints there changed.
    /// O(log h) plus the hints it reads and puts.
    fn rewrite(
        &mut self,
        range: Range<usize>,
        delta: isize,
        with: impl FnOnce(&[Placed]) -> Vec<Placed>,
    ) -> bool {
        let (mut left, rest) = self.tree.split(&Bytes(range.start), Bias::Left);
        let base = left.summary().bytes;
        let end = range.end.max(base) - base;
        let (middle, right) = rest.split(&Bytes(end), Bias::Left);
        let mut at = base;
        let mut placed = |entry: &Entry| {
            at += entry.gap;
            Placed {
                anchor: at,
                what: entry.what.clone(),
                cells: entry.cells,
                shown: entry.shown,
            }
        };
        let taken: Vec<Placed> = middle.iter().map(&mut placed).collect();
        // Past the first hint after, every gap stays.
        let (first, tail) = right.split(&Count(1), Bias::Right);
        let moved = first.iter().next().map(&mut placed).map(|hint| Placed {
            anchor: hint.anchor.saturating_add_signed(delta),
            ..hint
        });
        let new = with(&taken);
        let changed = new != taken;
        let mut at = base;
        let entries: SumTree<Entry> = new
            .into_iter()
            .chain(moved)
            .map(|hint| {
                let gap = hint.anchor.saturating_sub(at);
                at = hint.anchor.max(at);
                Entry {
                    gap,
                    what: hint.what,
                    cells: hint.cells,
                    shown: hint.shown,
                }
            })
            .collect();
        left.append(entries);
        left.append(tail);
        self.tree = left;
        changed
    }
}

impl DisplayMap {
    /// A snapshot with the hints, for what draws, wraps, scrolls or takes a click (ADR 0369).
    /// [`DisplayMap::snapshot`] has none. A line has the same number in both, and only its columns
    /// differ. O(1).
    pub fn drawn(&self) -> DisplaySnapshot {
        DisplaySnapshot {
            hints: self.hints.clone(),
            hint_revision: self.hint_revision,
            drawn: true,
            ..self.snapshot()
        }
    }

    /// Shows `hints` on buffer lines `lines` instead of the hints they had (ADR 0369). Each goes to
    /// the start of the display cluster it is in; several at one place show as one, in their order.
    /// Left out are one on no line of `lines`, one that shows nothing or holds a control or an
    /// invisible character, what goes past [`MAX_HINT_BYTES`] at one place, and those past the
    /// first [`MAX_LINE_HINTS`] places of a line. Whether the hints changed, which
    /// [`DisplaySnapshot::hint_revision`] counts. O(log h + log n) a hint.
    pub fn set_hints(&mut self, lines: Range<usize>, hints: &[Hint]) -> bool {
        self.set_hints_but(lines, hints, &BTreeSet::new())
    }

    /// As [`DisplayMap::set_hints`], with those on the buffer lines `held` kept and not shown.
    pub(crate) fn set_hints_but(
        &mut self,
        lines: Range<usize>,
        hints: &[Hint],
        held: &BTreeSet<usize>,
    ) -> bool {
        let range = self.anchors_of(&lines);
        let mut new: Vec<(usize, &str)> = hints
            .iter()
            .filter(|hint| hint.offset <= self.tab_map.summary().bytes)
            .map(|hint| {
                let anchor = self.tab_map.cluster_at(hint.offset).0;
                (anchor, hint.text.as_str())
            })
            .filter(|(anchor, text)| range.contains(anchor) && hint_allowed(text))
            .collect();
        // Stable, so that hints at one place keep their order.
        new.sort_by_key(|(anchor, _)| *anchor);
        let mut placed: Vec<Placed> = Vec::new();
        let (mut line, mut on_line) = (usize::MAX, 0);
        for hints in new.chunk_by(|(one, _), (other, _)| one == other) {
            let anchor = hints[0].0;
            let row = self.tab_map.to_tab_point(anchor).row;
            if row != line {
                (line, on_line) = (row, 0);
            }
            on_line += 1;
            if on_line > MAX_LINE_HINTS {
                continue;
            }
            let mut text = String::new();
            for (_, more) in hints {
                if text.len() + more.len() > MAX_HINT_BYTES {
                    break;
                }
                text.push_str(more);
            }
            placed.push(Placed {
                anchor,
                cells: cells_of(&text),
                what: Shown::Hint(text.into()),
                shown: !held.contains(&row),
            });
        }
        self.rewrite_hints(range, |_| placed)
    }

    /// Shows the hints that buffer lines `lines` have, or keeps them and shows none, as on a line
    /// that holds a cursor (ADR 0369). Whether that changed anything, which
    /// [`DisplaySnapshot::hint_revision`] counts. O(log h + log n) plus the lines' hints.
    pub fn show_hints(&mut self, lines: Range<usize>, shown: bool) -> bool {
        let range = self.anchors_of(&lines);
        self.rewrite_hints(range, |hints| {
            let hints = hints.iter().cloned();
            let pad = |hint: &Placed| hint.what.is_pad();
            hints
                .map(|hint| Placed {
                    shown: shown || pad(&hint),
                    ..hint
                })
                .collect()
        })
    }

    /// The buffer lines whose hints are kept from showing, in order. O(log h + log n) a hint.
    pub(crate) fn lines_keeping_hints(&self) -> Vec<usize> {
        let row = |anchor| self.tab_map.to_tab_point(anchor).row;
        let mut lines: Vec<usize> = self.hints.kept().map(row).collect();
        lines.dedup();
        lines
    }

    /// From the first to the last of buffer lines `lines` with hints, shown or not. O(log h) plus
    /// the hints there.
    pub(crate) fn lines_with_hints(&self, lines: Range<usize>) -> Option<Range<usize>> {
        let range = self.anchors_of(&lines);
        if !self.has_hints() {
            return None;
        }
        let mut there = (self.hints.from(range.start))
            .take_while(|(anchor, _)| range.contains(anchor))
            .filter(|(_, entry)| !entry.is_pad())
            .map(|(anchor, _)| anchor);
        let first = there.next()?;
        let last = there.last().unwrap_or(first);
        let row = |anchor| self.tab_map.to_tab_point(anchor).row;
        Some(row(first)..row(last) + 1)
    }

    /// Whether any line has hints, shown or not; padding is none. O(1).
    pub(crate) fn has_hints(&self) -> bool {
        self.hints.count() > self.hints.pads()
    }

    /// Whether any line has padding (ADR 0384). O(1).
    pub(crate) fn has_padding(&self) -> bool {
        self.hints.pads() > 0
    }

    /// Shows `pads`, which are ascending, one an offset and on buffer lines `lines`, instead of what those
    /// lines had. Whether that changed anything, which [`DisplaySnapshot::hint_revision`] counts.
    /// O(log h + log n) a pad.
    pub(crate) fn set_padding(&mut self, lines: Range<usize>, pads: &[Pad]) -> bool {
        let range = self.anchors_of(&lines);
        let mut placed: Vec<Placed> = Vec::with_capacity(pads.len());
        for pad in pads {
            let anchor = self.tab_map.cluster_at(pad.offset).0;
            let after = placed.last().is_none_or(|last| last.anchor < anchor);
            if after && range.contains(&anchor) {
                placed.push(Placed {
                    anchor,
                    what: match pad.hides {
                        0 => Shown::Pad {
                            separator: pad.separator,
                            arrow: pad.arrow,
                        },
                        hides => Shown::Cut { hides },
                    },
                    cells: pad.cells.min(MAX_HINT_BYTES),
                    shown: true,
                });
            }
        }
        self.rewrite_hints(range, |_| placed)
    }

    fn rewrite_hints(
        &mut self,
        range: Range<usize>,
        with: impl FnOnce(&[Placed]) -> Vec<Placed>,
    ) -> bool {
        let changed = !range.is_empty() && self.hints.rewrite(range, 0, with);
        self.hint_revision += u64::from(changed);
        changed
    }

    /// The offsets an anchor on buffer lines `lines` may have: the last line's take in the
    /// buffer's end.
    fn anchors_of(&self, lines: &Range<usize>) -> Range<usize> {
        let summary = self.tab_map.summary();
        let at = |line: usize| match line > summary.lines {
            true => summary.bytes + 1,
            false => self.tab_map.to_offset(TabPoint::new(line, 0), Bias::Left),
        };
        at(lines.start)..at(lines.end)
    }
}

/// Whether `text` may show as a hint: it takes cells, and has no control, bidirectional control
/// or invisible character, which would draw as an escape, reorder the row or show nothing.
fn hint_allowed(text: &str) -> bool {
    text.len() <= MAX_HINT_BYTES
        && cells_of(text) > 0
        && !text.chars().any(|c| c.is_control() || is_invisible(c))
}

impl DisplaySnapshot {
    /// Whether `range` has an anchor whose hint shows. O(log h) plus the hints there that do not.
    pub(super) fn hints_meet(&self, range: Range<usize>) -> bool {
        self.hints.count() > 0
            && (self.hints.from(range.start))
                .take_while(|(anchor, _)| *anchor < range.end)
                .any(|(_, entry)| entry.shown && entry.cells > 0)
    }

    /// Whether it came from [`DisplayMap::drawn`], as what a window's rows are read with must.
    pub(crate) fn is_drawn(&self) -> bool {
        self.drawn
    }

    /// A number that changes whenever hints are set, shown or kept from showing (ADR 0369), which
    /// the buffer's revision does not count; 0 in a snapshot without hints. Edits that move or
    /// drop hints change the buffer's revision instead.
    pub fn hint_revision(&self) -> u64 {
        self.hint_revision
    }
}

mod arrow;
mod padding;
#[cfg(test)]
pub(crate) mod tests;
