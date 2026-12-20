//! Blocks (ADR 0250): rows below a buffer line that hold no text, each as tall as its own
//! pixels (ADR 0246), which a window shows after the line's last row and the cursor never
//! enters, as a picture's room.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state. It reads the
//! [`TabMap`] for lines; it changes no column and no row of the layers below.
//!
//! - The [`BlockMap`] is a [`SumTree`] of the blocks in order, each with the bytes from the
//!   anchor before it to its own, so that an offset finds its block in O(log b), b the blocks.
//! - A block's anchor is the end of its line: the offset of the line break that ends it, or the
//!   buffer's end on the last line. At most one block sits below a line.
//! - Blocks follow each edit: text inserted at an anchor goes before it, so the block stays
//!   below its line, and an edit that deletes or replaces the line break drops the block. A
//!   mode sets a stretch's blocks anew, as it does its conceals (ADR 0244).
//! - Which blocks show, and their rows, the windows' rows say (`wrap_map`): a block whose line
//!   break a fold hides shows nowhere.
//!
//! No `Debug` here prints an offset or a line, as where blocks are tells what the text holds.

use std::fmt;
use std::ops::Range;

use super::tab_map::{TabMap, TabPoint};
use super::{DisplayMap, DisplayPoint, DisplaySnapshot};
use crate::sum_tree::{Bias, Dimension, Item, SumTree, Summary};

/// The tallest a block is, in physical pixels; a taller one is taken as this tall.
pub const MAX_BLOCK_HEIGHT: u32 = u16::MAX as u32;

/// A block a mode puts below buffer line `line`: one row `height` physical pixels tall, at
/// most [`MAX_BLOCK_HEIGHT`] (ADR 0246), and its `key`, by which the mode knows what to draw
/// over it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Block {
    pub line: usize,
    pub height: u32,
    pub key: u64,
}

impl fmt::Debug for Block {
    /// Leaves out the line (see the module docs).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Block")
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// How a view goes past a block that fits its window (ADR 0246, "A picture that fits, as
/// amended").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum PastBlocks {
    /// All of it at once, as an Emacs image line goes (ADR 0250).
    #[default]
    Whole,
    /// By rows, as past one taller than the window: a native session's transcript's.
    ByRows,
}

/// A block in the tree: the bytes from the anchor before it, or from the buffer's start, to its
/// own anchor, its height and its key.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Entry {
    gap: usize,
    height: u16,
    key: u64,
}

/// What an entry, or a subtree, holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct BlockSummary {
    /// From the start to the last anchor.
    bytes: usize,
    blocks: usize,
}

impl Summary for BlockSummary {
    fn add_summary(&mut self, other: &Self) {
        self.bytes += other.bytes;
        self.blocks += other.blocks;
    }
}

impl Item for Entry {
    type Summary = BlockSummary;

    fn summary(&self) -> BlockSummary {
        BlockSummary {
            bytes: self.gap,
            blocks: 1,
        }
    }
}

/// A position in bytes: an entry ends at its anchor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Bytes(usize);

impl Dimension<BlockSummary> for Bytes {
    fn add_summary(&mut self, summary: &BlockSummary) {
        self.0 += summary.bytes;
    }
}

/// A count of blocks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Count(usize);

impl Dimension<BlockSummary> for Count {
    fn add_summary(&mut self, summary: &BlockSummary) {
        self.0 += summary.blocks;
    }
}

/// One block as a reader sees it: where its anchor is, its height in physical pixels and its
/// key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placed {
    pub(crate) anchor: usize,
    pub(crate) height: u16,
    pub(crate) key: u64,
}

/// The tree taken apart around a range: the blocks before it, those in it, the first after it
/// and the rest.
struct Stretch {
    left: SumTree<Entry>,
    taken: Vec<Placed>,
    first: Option<Placed>,
    tail: SumTree<Entry>,
}

/// The blocks of one buffer. O(1) to clone.
#[derive(Clone, Default)]
pub(crate) struct BlockMap {
    tree: SumTree<Entry>,
}

impl fmt::Debug for BlockMap {
    /// Leaves out the blocks (see the module docs).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlockMap")
            .field("blocks", &self.count())
            .finish_non_exhaustive()
    }
}

impl BlockMap {
    /// How many blocks there are. O(1).
    pub(crate) fn count(&self) -> usize {
        self.tree.summary().blocks
    }

    /// The block whose anchor is `anchor`, if one is. O(log b).
    pub(crate) fn at(&self, anchor: usize) -> Option<Placed> {
        self.from(anchor)
            .next()
            .filter(|block| block.anchor == anchor)
    }

    /// The blocks whose anchors are at `at` or after it, in order. O(log b) for the first.
    pub(crate) fn from(&self, at: usize) -> impl Iterator<Item = Placed> + '_ {
        let mut cursor = self.tree.cursor::<Bytes>();
        if self.count() > 0 {
            cursor.seek(&Bytes(at), Bias::Left);
        }
        std::iter::from_fn(move || {
            let entry = *cursor.item()?;
            let anchor = cursor.start().0 + entry.gap;
            cursor.next();
            Some(Placed {
                anchor,
                height: entry.height,
                key: entry.key,
            })
        })
    }

    /// Puts `blocks`, by anchor, in place of those whose anchors are in `range`: each in it,
    /// one an anchor, the last of several with the same. Whether the blocks changed. O(log b)
    /// plus the blocks `range` had and `blocks`.
    pub(super) fn set(&mut self, range: Range<usize>, blocks: &[Placed]) -> bool {
        let mut new: Vec<Placed> = blocks
            .iter()
            .copied()
            .filter(|block| range.contains(&block.anchor) && block.height > 0)
            .collect();
        // The last of those with one anchor wins: a stable sort keeps their order, and the
        // first of each run is kept after reversing.
        new.reverse();
        new.sort_by_key(|block| block.anchor);
        new.dedup_by_key(|block| block.anchor);
        if new.is_empty() && self.count() == 0 {
            return false;
        }
        let stretch = self.take(range);
        let changed = stretch.taken != new;
        self.put(stretch, &new, 0);
        changed
    }

    /// Follows an edit that replaced `replaced` with `inserted` bytes: a block whose anchor it
    /// replaced goes, as its line break did, and those at its end or after move with the text,
    /// those at an insertion's offset too. O(log b) plus the blocks it drops; O(1) with none.
    pub(crate) fn edit(&mut self, replaced: Range<usize>, inserted: usize) {
        if self.count() == 0 {
            return;
        }
        let delta = inserted as isize - replaced.len() as isize;
        let stretch = self.take(replaced);
        self.put(stretch, &[], delta);
    }

    /// Takes the tree apart around the blocks whose anchors are in `range`.
    fn take(&self, range: Range<usize>) -> Stretch {
        let (left, rest) = self.tree.split(&Bytes(range.start), Bias::Left);
        let base = left.summary().bytes;
        let end = range.end.max(base) - base;
        let (middle, right) = rest.split(&Bytes(end), Bias::Left);
        let mut at = base;
        let taken = middle
            .iter()
            .map(|entry| {
                at += entry.gap;
                Placed {
                    anchor: at,
                    height: entry.height,
                    key: entry.key,
                }
            })
            .collect();
        let (first, tail) = right.split(&Count(1), Bias::Right);
        let first = first.iter().next().map(|entry| Placed {
            anchor: at + entry.gap,
            height: entry.height,
            key: entry.key,
        });
        Stretch {
            left,
            taken,
            first,
            tail,
        }
    }

    /// Puts `stretch` back with `middle` in place of the blocks it took, and those after
    /// moved by `delta`, as one tree. Past the first block after, every gap stays.
    fn put(&mut self, stretch: Stretch, middle: &[Placed], delta: isize) {
        let Stretch {
            mut left,
            first,
            tail,
            ..
        } = stretch;
        let mut at = left.summary().bytes;
        let moved = first.map(|block| Placed {
            anchor: block.anchor.checked_add_signed(delta).unwrap_or(0),
            ..block
        });
        let entries: SumTree<Entry> = middle
            .iter()
            .copied()
            .chain(moved)
            .map(|block| {
                let entry = Entry {
                    gap: block.anchor.saturating_sub(at),
                    height: block.height,
                    key: block.key,
                };
                at = block.anchor.max(at);
                entry
            })
            .collect();
        left.append(entries);
        left.append(tail);
        self.tree = left;
    }
}

/// The length of the line break that ends at `end` in text whose last bytes before `end`
/// `before` gives, the nearest first: 2 for `\r\n`, else 1.
fn break_len<'a>(before: impl Iterator<Item = &'a str>) -> usize {
    let mut bytes = before.flat_map(|piece| piece.bytes().rev()).take(2);
    match (bytes.next(), bytes.next()) {
        (Some(b'\n'), Some(b'\r')) => 2,
        _ => 1,
    }
}

/// Where buffer line `line` of `tab` ends: its line break's offset, or the buffer's end on the
/// last line or past it.
fn buffer_line_anchor(tab: &TabMap, line: usize) -> usize {
    if line >= tab.summary().lines {
        return tab.summary().bytes;
    }
    let next = tab.to_offset(TabPoint::new(line + 1, 0), Bias::Left);
    next - break_len(tab.text_before(next))
}

impl DisplayMap {
    /// Lets a view start inside any block, not only in one taller than its window: a native
    /// session's transcript's scroll so (ADR 0246, "A picture that fits, as amended").
    pub(crate) fn scroll_into_blocks(&mut self) {
        self.prefixes.past_blocks = PastBlocks::ByRows;
    }

    /// Puts `blocks` below buffer lines `lines` in place of the blocks they had: each on a line
    /// among them, one a line, the last of several on one line, its height taken to
    /// [`MAX_BLOCK_HEIGHT`] and left out with none. Returns the offsets from the first line's start
    /// to the last's end if the blocks changed, which the windows wrap again, and counts it in
    /// [`DisplaySnapshot::block_revision`]. O(log b + log n) a block, plus those the lines had.
    pub(crate) fn set_blocks(
        &mut self,
        lines: Range<usize>,
        blocks: &[Block],
    ) -> Option<Range<usize>> {
        let tab = &self.tab_map;
        let last = tab.summary().lines;
        // A line's start, and past the last line one past the buffer's end, so that the last
        // line's anchor, the buffer's end, is among its lines' and no later line's.
        let at = |line: usize| match line > last {
            true => tab.summary().bytes + 1,
            false => tab.to_offset(TabPoint::new(line, 0), Bias::Left),
        };
        let (start, end) = (at(lines.start), at(lines.end));
        let placed: Vec<Placed> = blocks
            .iter()
            .filter(|block| lines.contains(&block.line) && block.line <= last)
            .map(|block| Placed {
                anchor: buffer_line_anchor(tab, block.line),
                height: u16::try_from(block.height.min(MAX_BLOCK_HEIGHT)).unwrap_or(u16::MAX),
                key: block.key,
            })
            .collect();
        if lines.is_empty() || !self.blocks.set(start..end, &placed) {
            return None;
        }
        self.block_revision += 1;
        let len = self.tab_map.summary().bytes;
        Some(start.min(len)..end.min(len))
    }
}

impl DisplaySnapshot {
    /// Whether a view may start inside a block that fits its window too (ADR 0246, "A picture
    /// that fits, as amended").
    pub(crate) fn blocks_scrolled_into(&self) -> bool {
        self.prefixes.past_blocks == PastBlocks::ByRows
    }

    /// Whether the buffer has blocks, shown or not (ADR 0250). O(1).
    pub fn has_blocks(&self) -> bool {
        self.blocks.count() > 0
    }

    /// A number that changes whenever the blocks are set anew (ADR 0250), which the buffer's
    /// revision does not count: rows came or went with no byte changed. Edits that move or
    /// drop blocks change the buffer's revision instead.
    pub fn block_revision(&self) -> u64 {
        self.block_revision
    }

    /// The height in physical pixels of the block below display line `line`, 0 if none shows
    /// there (ADR 0250, ADR 0246), for what reads a buffer's rows by its lines. O(1) with no
    /// blocks; else O(log b + log n).
    pub fn block_height_below(&self, line: usize) -> u32 {
        (self.placed_below(line)).map_or(0, |block| u32::from(block.height))
    }

    /// The key of the block below display line `line`, if one shows there, at the same cost.
    pub(crate) fn block_key_below(&self, line: usize) -> Option<u64> {
        self.placed_below(line).map(|block| block.key)
    }

    /// The block that shows below display line `line`.
    fn placed_below(&self, line: usize) -> Option<Placed> {
        if !self.has_blocks() || line >= self.row_count() {
            return None;
        }
        let end = match line + 1 < self.row_count() {
            true => self.display_point_to_offset(DisplayPoint::new(line + 1, 0), Bias::Left),
            false => self.len(),
        };
        self.block_below(line, end)
    }

    /// The block below display line `line`, which ends at `end`, past its line break: the one
    /// at the end of its last buffer line, which no fold hides. O(1) with no blocks; else
    /// O(log b + log n).
    pub(crate) fn block_below(&self, line: usize, end: usize) -> Option<Placed> {
        if !self.has_blocks() {
            return None;
        }
        let anchor = if line + 1 >= self.row_count() {
            self.len()
        } else {
            end - break_len(self.text_before(end))
        };
        self.blocks.at(anchor)
    }

    /// The blocks whose anchors are at `at` or after it, shown or not, in order.
    pub(crate) fn blocks_from(&self, at: usize) -> impl Iterator<Item = Placed> + '_ {
        self.blocks.from(at)
    }
}

#[cfg(test)]
mod tests;
