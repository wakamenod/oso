//! Where a buffer's headings and blocks are, for the prefixes its lines are drawn after
//! (ADR 0237), Org's virtual indentation as `org-indent-mode` draws it, and for the glyphs its
//! stars and bullets are drawn as (ADR 0240), as org-modern draws them.
//!
//! Must not depend on: `selection`, `buffer`, `window`, `org` or other editor state.
//!
//! - A [`LinePrefixes`] is a [`SumTree`] of runs over the buffer's bytes: a heading's line, with
//!   its level, and the lines between two headings as one gap. Its summary holds the last
//!   heading's level, so the level in force at any line is found in O(log n).
//! - A heading is a line of stars and a space, as `org-indent-mode` reads one, inside a block
//!   too. A line's prefixes need nothing else of Org: the latest heading's level and the line's
//!   own start ([`super::DisplaySnapshot::line_prefix`]).
//! - An edit reads again the lines it touched, and the gaps on either side keep their lengths:
//!   O(lines touched + log n).
//!
//! No `Debug` here prints an offset, as where headings are tells how a buffer is laid out.

use std::fmt;
use std::ops::Range;

use super::DisplayCluster;
use super::blocks::PastBlocks;
use crate::rope::{Rope, RopeEdit};
use crate::sum_tree::{Bias, Dimension, Item, SumTree, Summary};

/// The cells a heading level indents the lines under it by, as Org's
/// `org-indent-indentation-per-level` (ADR 0237: fixed, the author's and Org's default).
pub(crate) const PER_LEVEL: usize = 2;

/// The last column of a line read for where its text starts: a wrap holds no wider prefix than
/// half a row, so a longer run of blanks or digits costs no more.
pub(super) const MOST_READ: usize = 1024;

/// Which lines of a buffer are drawn after prefixes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PrefixRule {
    /// None are.
    #[default]
    None,
    /// Each, as Org's `org-indent-mode` indents it.
    Org,
}

/// The headings and blocks of a buffer while its lines have prefixes or glyphs, kept in step
/// with its edits.
#[derive(Clone, Default)]
pub(crate) struct LinePrefixes {
    rule: PrefixRule,
    /// Whether its stars and bullets are drawn as glyphs (ADR 0240).
    glyphs: bool,
    /// Whether a mode conceals its lines' markup, which reads the blocks (ADR 0244).
    watched: bool,
    /// Whether its level-1 headings are drawn at a scale (ADR 0246, `scaled.rs`).
    scaled: bool,
    /// How a view goes past its blocks: here it takes no room, as a display map is kept small.
    pub(super) past_blocks: PastBlocks,
    tree: SumTree<Run>,
}

impl fmt::Debug for LinePrefixes {
    /// Leaves out the runs (see the module docs).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinePrefixes")
            .field("rule", &self.rule)
            .field("glyphs", &self.glyphs)
            .field("watched", &self.watched)
            .finish_non_exhaustive()
    }
}

/// A run of a buffer's bytes: a heading's line with its break, the opening or closing line of a
/// block, a line of stars and other whitespace than a space, which ends a block as Org
/// fontifies it but is no heading ([`blocks`]), or the other lines between those.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Gap(usize),
    Stop(usize),
    Heading {
        bytes: usize,
        level: usize,
    },
    Block {
        bytes: usize,
        mark: Option<Mark>,
        font: Option<blocks::Font>,
    },
}

impl Run {
    fn bytes(self) -> usize {
        match self {
            Self::Gap(bytes)
            | Self::Stop(bytes)
            | Self::Heading { bytes, .. }
            | Self::Block { bytes, .. } => bytes,
        }
    }
}

/// The names of the blocks whose lines are their text, Org's lesser blocks, in which a line
/// that starts with a bullet is no item.
const LESSER: [&str; 5] = ["comment", "example", "export", "src", "verse"];

/// The most runs [`LinePrefixes::in_lesser_block`] reads: past them, a line is taken as not in
/// a block. A section of more blocks than this is crafted.
const MOST_RUNS: usize = 4096;

/// A `#+begin_NAME` or `#+end_NAME` line of a block in [`LESSER`], by its index there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mark {
    name: u8,
    end: bool,
}

#[derive(Clone, Debug, Default)]
struct RunSummary {
    bytes: usize,
    /// The level of the last heading in the runs, if one is.
    last: Option<usize>,
    /// The level-1 headings in the runs (ADR 0246).
    ones: usize,
}

impl Summary for RunSummary {
    fn add_summary(&mut self, other: &Self) {
        self.bytes += other.bytes;
        self.last = other.last.or(self.last);
        self.ones += other.ones;
    }
}

impl Item for Run {
    type Summary = RunSummary;

    fn summary(&self) -> RunSummary {
        RunSummary {
            bytes: self.bytes(),
            last: match *self {
                Self::Gap(_) | Self::Stop(_) | Self::Block { .. } => None,
                Self::Heading { level, .. } => Some(level),
            },
            ones: usize::from(matches!(*self, Self::Heading { level: 1, .. })),
        }
    }
}

/// A position in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Bytes(usize);

impl Dimension<RunSummary> for Bytes {
    fn add_summary(&mut self, summary: &RunSummary) {
        self.0 += summary.bytes;
    }
}

/// The level of the last heading before a position.
#[derive(Clone, Copy, Debug, Default)]
struct Last(Option<usize>);

impl Dimension<RunSummary> for Last {
    fn add_summary(&mut self, summary: &RunSummary) {
        self.0 = summary.last.or(self.0);
    }
}

impl LinePrefixes {
    /// The headings of `rope` under `rule`, with no glyphs: none but under
    /// [`PrefixRule::Org`]. O(n) for Org, which reads every line's first bytes.
    #[cfg(test)]
    pub(crate) fn new(rope: &Rope, rule: PrefixRule) -> Self {
        let mut prefixes = Self::default();
        prefixes.set(rope, rule, false);
        prefixes
    }

    pub(crate) fn rule(&self) -> PrefixRule {
        self.rule
    }

    /// Whether the stars and bullets are drawn as glyphs (ADR 0240).
    pub(crate) fn glyphs(&self) -> bool {
        self.glyphs
    }

    /// Whether it holds the headings and blocks: while its lines have prefixes or glyphs, or a
    /// mode conceals markup.
    fn indexed(&self) -> bool {
        self.rule == PrefixRule::Org || self.glyphs || self.watched || self.scaled
    }

    /// Gives `rope`'s lines prefixes as `rule` says, and glyphs if `glyphs`. O(n) where it
    /// starts to hold the headings and blocks, which reads every line's first bytes; else O(1).
    pub(crate) fn set(&mut self, rope: &Rope, rule: PrefixRule, glyphs: bool) {
        let was = self.indexed();
        (self.rule, self.glyphs) = (rule, glyphs);
        match (was, self.indexed()) {
            (false, true) => self.tree = runs(rope, 0, rope.len()).into_iter().collect(),
            (true, false) => self.tree = SumTree::new(),
            _ => {}
        }
    }

    /// Holds the headings and blocks for a mode that conceals markup (ADR 0244), or no longer.
    /// O(n) where it starts to hold them; else O(1).
    pub(crate) fn watch(&mut self, rope: &Rope, on: bool) {
        let was = self.indexed();
        self.watched = on;
        match (was, self.indexed()) {
            (false, true) => self.tree = runs(rope, 0, rope.len()).into_iter().collect(),
            (true, false) => self.tree = SumTree::new(),
            _ => {}
        }
    }

    /// Follows one edit of the buffer; `rope` is the text right after it. It reads again the
    /// lines the edit's new text is on. While it is watched, returns the sections around those
    /// lines if a heading, a block's line or a stop came or went there, so that what is in a
    /// block may have changed: from the heading before them to the one after.
    pub(crate) fn sync(&mut self, rope: &Rope, edit: &RopeEdit) -> Option<Range<usize>> {
        if !self.indexed() {
            return None;
        }
        // The lines the new text is on, in the new text; the same lines end, in the old,
        // `grown` bytes earlier.
        let first = rope.line_start(rope.offset_to_point(edit.new.start).row);
        let row = rope.offset_to_point(edit.new.end).row;
        let last = if row + 1 < rope.line_count() {
            rope.line_start(row + 1)
        } else {
            rope.len()
        };
        let old_last = last + edit.old.len() - edit.new.len();
        let old_len = self.tree.extent::<Bytes>().0;
        if self.tree.is_empty() || old_len != rope.len() + edit.old.len() - edit.new.len() {
            let (rule, glyphs, watched) = (self.rule, self.glyphs, self.watched);
            let scaled = self.scaled;
            *self = Self::default();
            self.set(rope, rule, glyphs);
            self.watch(rope, watched);
            self.set_scaled(rope, scaled);
            return watched.then_some(0..rope.len());
        }
        // The runs the old lines meet, widened to whole runs, and to the gaps beside them so
        // that two gaps never follow each other.
        let mut cursor = self.tree.cursor::<Bytes>();
        cursor.seek(&Bytes(first), Bias::Right);
        let mut start = cursor.start().0;
        if cursor.item().is_none() {
            start = old_len;
        }
        if start == first && cursor.prev() && matches!(cursor.item(), Some(Run::Gap(_))) {
            start = cursor.start().0;
        }
        let mut end = old_last;
        if old_last > 0 {
            cursor.seek(&Bytes(old_last - 1), Bias::Right);
            end = cursor.end().0.max(old_last);
            cursor.next();
            if let Some(Run::Gap(bytes)) = cursor.item() {
                end += bytes;
            }
        }
        let end = end.min(old_len).max(start);
        let mut items = Vec::new();
        push(&mut items, Run::Gap(first - start.min(first)));
        for run in runs(rope, first, last) {
            push(&mut items, run);
        }
        push(&mut items, Run::Gap(end.saturating_sub(old_last)));
        let old = self.watched.then(|| self.marks_in(start..end));
        let new = old.is_some().then(|| marks(&items));
        self.tree.replace_items(Bytes(start)..Bytes(end), items);
        (old != new).then(|| self.section(first..last))
    }

    /// The level of the heading in force at the line that starts at `start`, and whether that
    /// line is the heading's: 0 before the first heading. O(log n).
    pub(crate) fn level_at(&self, start: usize) -> (usize, bool) {
        if self.rule == PrefixRule::None {
            return (0, false);
        }
        let mut cursor = self.tree.cursor::<(Bytes, Last)>();
        cursor.seek(&Bytes(start), Bias::Right);
        match cursor.item() {
            Some(Run::Heading { level, .. }) if cursor.start().0.0 == start => (*level, true),
            Some(Run::Heading { level, .. }) => (*level, false),
            _ => (cursor.start().1.0.unwrap_or(0), false),
        }
    }

    /// Whether the line that starts at `start` is inside a block whose lines are its text, as
    /// Org reads its section: a `#+begin_NAME` of [`LESSER`] opens one if its `#+end_NAME`
    /// comes before the next heading, and the first such closes it. O(log n) plus the blocks'
    /// lines of the section, at most [`MOST_RUNS`] runs.
    pub(crate) fn in_lesser_block(&self, start: usize) -> bool {
        // The marks before the line in its section, nearest first.
        let mut before = Vec::new();
        let mut back = self.tree.cursor::<Bytes>();
        back.seek(&Bytes(start), Bias::Right);
        for _ in 0..MOST_RUNS {
            if !back.prev() {
                break;
            }
            match back.item() {
                Some(Run::Heading { .. }) | None => break,
                Some(&Run::Block { mark, .. }) => before.extend(mark),
                Some(Run::Gap(_) | Run::Stop(_)) => {}
            }
        }
        before.reverse();
        let mut index = 0;
        while index < before.len() {
            let mark = before[index];
            index += 1;
            if mark.end {
                continue;
            }
            let closes = |other: &Mark| other.end && other.name == mark.name;
            match before[index..].iter().position(closes) {
                Some(at) => index += at + 1,
                None if self.closes_after(start, mark.name) => return true,
                None => {}
            }
        }
        false
    }

    /// Whether a `#+end_NAME` of block `name` comes from the line at `start` to the next
    /// heading.
    fn closes_after(&self, start: usize, name: u8) -> bool {
        let mut ahead = self.tree.cursor::<Bytes>();
        ahead.seek(&Bytes(start), Bias::Right);
        for _ in 0..MOST_RUNS {
            match ahead.item() {
                Some(Run::Heading { .. }) | None => return false,
                Some(Run::Block {
                    mark: Some(mark), ..
                }) if mark.end && mark.name == name => return true,
                _ => ahead.next(),
            }
        }
        false
    }

    /// The runs, in order, for the tests.
    #[cfg(test)]
    fn runs(&self) -> Vec<Run> {
        self.tree.iter().copied().collect()
    }
}

/// The column a line's text starts at, as a row it goes on in lines up under it: past its
/// leading blanks, and on an item's first line a cell past its bullet, as `org-indent-mode` has
/// it whatever blanks follow. Reads the line's clusters from its start.
pub(super) fn text_start<'a>(clusters: impl Iterator<Item = DisplayCluster<'a>>) -> TextStart {
    let mut clusters = clusters.peekable();
    let blank = |cluster: &DisplayCluster<'_>| matches!(cluster.text, " " | "\t");
    let mut column = 0;
    while let Some(cluster) = clusters.next_if(blank) {
        column = cluster.column + cluster.cells;
    }
    let indented = column > 0;
    // A bullet: `-`, `+`, `*` past blanks, or digits and `.` or `)`.
    let mut digits = 0;
    while clusters
        .next_if(|c| c.text.len() == 1 && c.text.as_bytes()[0].is_ascii_digit())
        .is_some()
    {
        digits += 1;
    }
    let bullet = match (digits, clusters.peek().map(|c| c.text)) {
        (0, Some("-" | "+")) => true,
        (0, Some("*")) => indented,
        (1.., Some("." | ")")) => true,
        _ => false,
    };
    let text = TextStart { column, body: None };
    if !bullet {
        return text;
    }
    let Some(mark) = clusters.next() else {
        return text;
    };
    match clusters.peek() {
        // The body starts a cell past the bullet, whatever blanks follow it.
        Some(next) if !blank(next) => text,
        _ => TextStart {
            column,
            body: Some(mark.column + mark.cells + 1),
        },
    }
}

/// Where a line's text starts, and if it starts with a bullet, where an item's body would.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TextStart {
    pub(super) column: usize,
    pub(super) body: Option<usize>,
}

/// Adds `run` to `items`, joined to a gap before it.
fn push(items: &mut Vec<Run>, run: Run) {
    match (items.last_mut(), run) {
        (_, Run::Gap(0)) => {}
        (Some(Run::Gap(before)), Run::Gap(bytes)) => *before += bytes,
        _ => items.push(run),
    }
}

/// The runs of the lines of `rope` from `from`, a line's start, to `to`, a line's start or the
/// text's end.
fn runs(rope: &Rope, from: usize, to: usize) -> Vec<Run> {
    let mut lines = Lines::default();
    let mut at = from;
    for chunk in rope.chunks_in_range(from..to) {
        let bytes = chunk.as_bytes();
        let mut index = 0;
        while index < bytes.len() {
            if lines.settled() {
                // Nothing more of the line counts: on to its break, found a word at a time.
                // A byte that does not start a character is no line break.
                while !chunk.is_char_boundary(index) {
                    index += 1;
                }
                match chunk[index..].find('\n') {
                    Some(found) => index += found,
                    None => break,
                }
            }
            lines.read(bytes[index], at + index);
            index += 1;
        }
        at += bytes.len();
    }
    lines.finish(at)
}

/// The lines read so far, byte by byte, as runs.
#[derive(Default)]
struct Lines {
    items: Vec<Run>,
    /// The gap's bytes before the line being read.
    gap: usize,
    /// Where the line being read starts, once a byte of it is read.
    start: Option<usize>,
    /// The stars it starts with, while it starts with nothing else.
    stars: Option<usize>,
    /// Its level, once its stars and a space are read.
    level: Option<usize>,
    /// Whether its stars are followed by other whitespace than a space, once read.
    stop: bool,
    /// Whether its stars are followed by the first byte of a U+00A0.
    no_break: bool,
    /// Its first bytes past its leading blanks, as many as a block's line needs.
    head: Vec<u8>,
    /// Whether text follows `head` past what it holds, blanks aside.
    more: bool,
}

/// The most bytes of a line [`Lines`] keeps: `#+begin_example` and a blank, and a block's name
/// of up to 32 letters as Org's fontification reads it ([`blocks::Font`]).
const HEAD: usize = 40;

impl Lines {
    fn read(&mut self, byte: u8, at: usize) {
        if self.start.is_none() {
            self.start = Some(at);
            self.stars = Some(0);
            self.head.clear();
            self.more = false;
        }
        let blank = matches!(byte, b' ' | b'\t' | b'\r' | b'\n');
        if !(self.head.is_empty() && blank) {
            if self.head.len() < HEAD {
                self.head.push(byte);
            } else if !blank {
                self.more = true;
            }
        }
        if std::mem::take(&mut self.no_break) {
            self.stop = byte == 0xa0;
        }
        self.stars = match (self.stars, byte) {
            (Some(count), b'*') => Some(count + 1),
            (Some(count), b' ') if count > 0 => {
                self.level = Some(count);
                None
            }
            // Whitespace to Org's fontification, which ends a block there (ADR 0240).
            (Some(count), b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) if count > 0 => {
                self.stop = true;
                None
            }
            (Some(count), 0xc2) if count > 0 => {
                self.no_break = true;
                None
            }
            _ => None,
        };
        if byte == b'\n' {
            self.end_line(at + 1);
        }
    }

    /// Whether what is left of the line being read changes nothing: past its stars, it is a
    /// heading, or it starts with text that no block's line starts with.
    fn settled(&self) -> bool {
        self.start.is_some()
            && self.stars.is_none()
            && !self.no_break
            && (self.level.is_some()
                || self.head.first().is_some_and(|&byte| byte != b'#')
                || self.head.get(1).is_some_and(|&byte| byte != b'+'))
    }

    /// Ends the line being read at `end`.
    fn end_line(&mut self, end: usize) {
        let Some(start) = self.start.take() else {
            return;
        };
        if std::mem::take(&mut self.stop) {
            push(&mut self.items, Run::Gap(self.gap));
            self.gap = 0;
            push(&mut self.items, Run::Stop(end - start));
            return;
        }
        match self.level.take() {
            Some(level) => {
                push(&mut self.items, Run::Gap(self.gap));
                self.gap = 0;
                push(
                    &mut self.items,
                    Run::Heading {
                        bytes: end - start,
                        level,
                    },
                );
            }
            None => match (self.mark(), blocks::Font::read(&self.head)) {
                (None, None) => self.gap += end - start,
                (mark, font) => {
                    push(&mut self.items, Run::Gap(self.gap));
                    self.gap = 0;
                    let bytes = end - start;
                    push(&mut self.items, Run::Block { bytes, mark, font });
                }
            },
        }
    }

    /// The block line the line read is, if it is one: `#+begin_NAME` then a blank or its end,
    /// or `#+end_NAME` and blanks only, any case, after leading blanks.
    fn mark(&self) -> Option<Mark> {
        let rest = self.head.strip_prefix(b"#+")?;
        let blank = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\r' | b'\n');
        // `rest` past `word`, any case.
        let after = |text: &'_ [u8], word: &str| -> Option<usize> {
            let len = word.len();
            (text.len() >= len && text[..len].eq_ignore_ascii_case(word.as_bytes())).then_some(len)
        };
        let (end, rest) = match (after(rest, "begin_"), after(rest, "end_")) {
            (Some(len), _) => (false, &rest[len..]),
            (_, Some(len)) => (true, &rest[len..]),
            _ => return None,
        };
        for (index, name) in LESSER.iter().enumerate() {
            let Some(len) = after(rest, name) else {
                continue;
            };
            let tail = &rest[len..];
            let fits = if end {
                !self.more && tail.iter().all(blank)
            } else {
                tail.first().is_none_or(blank)
            };
            if fits {
                let name = u8::try_from(index).unwrap_or(u8::MAX);
                return Some(Mark { name, end });
            }
        }
        None
    }

    /// The runs, the last line ending at `end`.
    fn finish(mut self, end: usize) -> Vec<Run> {
        self.end_line(end);
        push(&mut self.items, Run::Gap(self.gap));
        self.items
    }
}

mod blocks;
mod marks;
mod scaled;

use marks::marks;
#[cfg(test)]
mod tests;
