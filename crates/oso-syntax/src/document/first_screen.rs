//! Colour for the first screen of a large text before its whole first parse is done (ADR
//! 0278): the range a window shows, with some text above and below, is parsed alone, and the
//! shown lines are highlighted from that small tree. The whole parse goes on as before, and
//! paints those lines again when it lands, as everything is still to highlight after a parse
//! from nothing.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and the ranges windows show,
//! and runs only on the worker.
//!
//! - It runs only while there is no tree, only after the whole parse had its part of a slice and
//!   did not finish, and only in what is left of that slice: its parse has at most [`BUDGET`].
//!   A parse it stops is dropped, not resumed. Each shown range is tried once, and a document
//!   tries at most [`MOST_TRIES`] times.
//! - The range starts at a line that starts a block: at most [`ABOVE`] above the shown text, at
//!   a line with no indent after a blank one; and ends at the end of a line [`BELOW`] past it.
//! - Where it may be wrong, it gives no colour, never a wrong one: when the small tree holds an
//!   error or a missing node in the shown text, the range starts four times as far above, once,
//!   and then it gives up; in Markdown, which never errs, a range never starts inside fenced
//!   code: it starts at the fence, or gives up if that is too far above.
//! - An error that runs to the range's end is the cut's: constructs open there, such as the
//!   object a JSON file is, are cut short. It does not count, but what sits right in it is not
//!   coloured, as what a node is often depends on its parent ([`dropped`]).
//! - Text that parses cleanly but means something else in the whole text, such as code in a
//!   block comment opened above the range, is coloured wrongly until the whole parse lands.
//! - Its tree is dropped once the shown lines are painted. Its parser is the one nested text of
//!   the same grammar uses ([`super::nested`]).

use std::ops::Range;
use std::time::{Duration, Instant};

use oso_core::rope::Rope;
use tree_sitter::Tree;

use super::highlight::{Piece, cut, lines};
use super::{Clock, Document, Stopwatch};
use crate::edit::point;
use crate::language::Language;
use crate::queries::Queries;

/// How long the small parse may take, out of the slice it runs in.
pub(super) const BUDGET: Duration = Duration::from_millis(10);

/// How far above the shown text the range may start, at first.
const ABOVE: usize = 16 << 10;

/// How many times as far above it starts when the first tree held an error in the shown text.
const WIDER: usize = 4;

/// How far below the shown text the range ends, at least.
const BELOW: usize = 4 << 10;

/// The most of one shown range it paints.
const MAX_SHOWN: usize = 64 << 10;

/// How many shown ranges one document tries at most, so that scrolling during a first parse
/// does not add much to it.
pub(super) const MOST_TRIES: usize = 8;

/// What a document tried.
pub(super) struct Tried {
    /// The shown ranges painted, or given up on for a reason other than time.
    ranges: Vec<Range<usize>>,
    /// How many times it tried, at most [`MOST_TRIES`]: a try that ran out of time is tried
    /// again in a later slice.
    pub(super) tries: usize,
    /// Whether colour from a small tree stands.
    pub(super) painted: bool,
    /// Whether the queries run over a small tree now, whose captures [`dropped`] filters.
    pub(super) painting: bool,
    /// [`BUDGET`], other in tests.
    pub(super) budget: Duration,
}

impl Default for Tried {
    fn default() -> Self {
        Self {
            ranges: Vec::new(),
            tries: 0,
            painted: false,
            painting: false,
            budget: BUDGET,
        }
    }
}

impl Document {
    /// Whether a small parse may be tried for some of `first` once the whole parse has had its
    /// part of the slice.
    pub(super) fn first_screen_due(&self, first: &[Range<usize>]) -> bool {
        self.tree.is_none()
            && self.org.is_none()
            && self.failed.is_none()
            && self.first_screen.tries < MOST_TRIES
            && self.language.grammar().is_some()
            && first
                .iter()
                .any(|range| !self.first_screen.ranges.contains(range))
    }

    /// Whether highlights from a small tree stand, before the whole parse lands, so that the
    /// worker reports them.
    pub(crate) fn shows_first_screen(&self) -> bool {
        self.tree.is_none() && self.first_screen.painted
    }

    /// Paints each range of `first` not tried yet from a small parse of it, until `deadline`.
    /// Only while the whole parse from nothing is stopped part way, with no edit waiting, so
    /// that the text the parse reads is the newest.
    pub(super) fn paint_first_screen(
        &mut self,
        queries: &mut Queries,
        first: &[Range<usize>],
        deadline: Instant,
        clock: Clock,
    ) {
        if self.tree.is_some() || self.running.is_none() || self.waiting.is_some() {
            return;
        }
        let watch = Stopwatch::start(clock);
        for shown in first {
            if self.first_screen.tries >= MOST_TRIES || Instant::now() >= deadline {
                break;
            }
            if self.first_screen.ranges.contains(shown) {
                continue;
            }
            self.first_screen.tries += 1;
            let range = shown.start..shown.end.min(shown.start.saturating_add(MAX_SHOWN));
            let range = lines(&self.text, range, self.max_piece);
            let settled = match self.small_tree(range.clone(), deadline) {
                Small::Tree(tree) => self.paint_from(queries, &tree, range, deadline),
                Small::None => true,
                Small::Late => false,
            };
            if settled {
                self.first_screen.ranges.push(shown.clone());
            }
        }
        self.spent.add(&watch);
    }

    /// A tree of the range around `shown` with no error in `shown`, if one is parsed in time.
    fn small_tree(&mut self, shown: Range<usize>, deadline: Instant) -> Small {
        if shown.is_empty() {
            return Small::None;
        }
        let end = line_end_from(&self.text, shown.end.saturating_add(BELOW));
        for above in [ABOVE, ABOVE * WIDER] {
            let Some(start) = self.range_start(shown.start, above) else {
                continue;
            };
            let range = tree_sitter::Range {
                start_byte: start,
                end_byte: end,
                start_point: point(self.text.offset_to_point(start)),
                end_point: point(self.text.offset_to_point(end)),
            };
            let until = deadline.min(Instant::now() + self.first_screen.budget);
            let Some(tree) = self.parse_nested(self.language, &[range], until) else {
                return if Instant::now() >= until {
                    Small::Late
                } else {
                    Small::None
                };
            };
            let last_row = self.text.offset_to_point(end.saturating_sub(1)).row;
            if sound(&tree, shown.clone(), last_row) {
                return Small::Tree(tree);
            }
            // Free the tree before the next try's parse.
            drop(tree);
            if start == 0 {
                return Small::None;
            }
        }
        Small::None
    }

    /// Where a range for text shown from `shown_start` starts: the first line at most `above`
    /// before it that starts a block; in Markdown, never inside fenced code. `None` when no
    /// start fits.
    fn range_start(&self, shown_start: usize, above: usize) -> Option<usize> {
        let text = &self.text;
        let row = text.offset_to_point(shown_start).row;
        let from = text.offset_to_point(shown_start.saturating_sub(above)).row;
        let start = (from..=row)
            .find(|&row| starts_block(text, row))
            .map_or_else(|| text.line_start(row), |row| text.line_start(row));
        if self.language != Language::Markdown {
            return Some(start);
        }
        match open_fence(text, start) {
            None => Some(start),
            Some(fence) if shown_start - fence <= above => Some(fence),
            Some(_) => None,
        }
    }

    /// Highlights `shown` from `tree` until `deadline`, piece by piece; a piece the queries did
    /// not finish stays as it was. What it paints stays to highlight from the whole tree. Says
    /// whether it painted any, or found nothing to paint, rather than running out of time first.
    fn paint_from(
        &mut self,
        queries: &mut Queries,
        tree: &Tree,
        shown: Range<usize>,
        deadline: Instant,
    ) -> bool {
        let mut settled = false;
        self.first_screen.painting = true;
        let mut at = shown.start;
        while at < shown.end && Instant::now() < deadline {
            let piece = cut(&self.text, at..shown.end, self.max_piece);
            let (done, outcome) = self.highlight_piece_in(queries, tree, piece.clone(), deadline);
            match outcome {
                Piece::Done(runs, ..) => {
                    self.highlights.replace(done.clone(), runs);
                    self.changes += 1;
                    self.first_screen.painted = true;
                    settled = true;
                    // Past what it painted: a piece ends before a large block it meets.
                    at = done.end;
                }
                // A query compiled for code in it: the piece again.
                Piece::Compiled => {}
                Piece::Limit => {
                    settled = true;
                    at = piece.end;
                }
                Piece::Stopped => break,
            }
        }
        self.first_screen.painting = false;
        settled
    }
}

/// What a small parse came to.
enum Small {
    Tree(Tree),
    /// No range fits, or the tree it gave holds an error in the shown text.
    None,
    /// It ran out of time: tried again in a later slice.
    Late,
}

/// Whether line `row` starts a block: it has no indent and is not blank, and is the text's
/// first or follows a blank line.
fn starts_block(text: &Rope, row: usize) -> bool {
    let start = text.line_start(row);
    let first = text
        .chunks_in_range(start..text.line_end(row))
        .next()
        .and_then(|chunk| chunk.bytes().next());
    if first.is_none_or(|byte| byte.is_ascii_whitespace()) {
        return false;
    }
    row == 0 || blank(text, row - 1)
}

/// Whether line `row` holds only whitespace.
fn blank(text: &Rope, row: usize) -> bool {
    text.chunks_in_range(text.line_start(row)..text.line_end(row))
        .all(|chunk| chunk.bytes().all(|byte| byte.is_ascii_whitespace()))
}

/// The end of the line that holds `at`, past its line break, or the text's end.
fn line_end_from(text: &Rope, at: usize) -> usize {
    let len = text.len();
    if at >= len {
        return len;
    }
    let row = text.offset_to_point(at).row;
    if row + 1 < text.line_count() {
        text.line_start(row + 1)
    } else {
        len
    }
}

/// Whether `tree` holds no error and no missing node that meets `shown`, but for errors that
/// run to the range's cut, on row `last_row`: constructs open there are cut short, which the
/// parser wraps in an error. Walks with a cursor, and goes down only into nodes that hold one.
pub(super) fn sound(tree: &Tree, shown: Range<usize>, last_row: usize) -> bool {
    let root = tree.root_node();
    if !root.has_error() {
        return true;
    }
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        let meets = node.start_byte() < shown.end && node.end_byte() > shown.start;
        let cut = node.is_error() && node.end_position().row >= last_row;
        if meets && (node.is_missing() || (node.is_error() && !cut)) {
            return false;
        }
        if meets && node.has_error() && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return true;
            }
        }
    }
}

/// Whether a capture of `node` from a small tree is dropped: one whose parent is an error that
/// the cut made. What a node is often depends on its parent, a key on its pair, and the cut
/// broke that parent; nodes further down have whole parents.
///
/// An empty node is dropped unasked: it colours nothing, and tree-sitter finds the parent of one
/// by recursion, a stack frame for each level above it, in time that grows with their square.
pub(super) fn dropped(node: tree_sitter::Node) -> bool {
    node.byte_range().is_empty() || node.parent().is_some_and(|parent| parent.is_error())
}

/// Where the Markdown fence open at `at`, a line's start, began: fenced code opened above and
/// not closed before it. A fence is three or more backticks or tildes after at most three
/// spaces; it closes at a line of the same mark, at least as long, and nothing after it but
/// whitespace. One pass over the text before `at`.
pub(super) fn open_fence(text: &Rope, at: usize) -> Option<usize> {
    let mut open: Option<Fence> = None;
    let mut line = Line::new(0);
    let mut offset = 0;
    for chunk in text.chunks_in_range(0..at) {
        for &byte in chunk.as_bytes() {
            offset += 1;
            if byte == b'\n' {
                open = line.close(open);
                line = Line::new(offset);
            } else {
                line.read(byte);
            }
        }
    }
    open.map(|fence| fence.start)
}

/// A fence open at a line.
#[derive(Clone, Copy)]
struct Fence {
    start: usize,
    mark: u8,
    count: usize,
}

/// What a line is read as, byte by byte, for a fence.
struct Line {
    start: usize,
    indent: usize,
    mark: Option<u8>,
    count: usize,
    /// Whether the mark's run ended.
    after: bool,
    /// Whether anything but whitespace followed the run.
    words: bool,
    /// Whether a backtick followed the run, which a fence of backticks may not have.
    backtick: bool,
    /// Whether the line cannot be a fence.
    not: bool,
}

impl Line {
    fn new(start: usize) -> Self {
        Self {
            start,
            indent: 0,
            mark: None,
            count: 0,
            after: false,
            words: false,
            backtick: false,
            not: false,
        }
    }

    fn read(&mut self, byte: u8) {
        if self.not {
            return;
        }
        match self.mark {
            None if byte == b' ' && self.indent < 3 => self.indent += 1,
            None if byte == b'`' || byte == b'~' => {
                self.mark = Some(byte);
                self.count = 1;
            }
            None => self.not = true,
            Some(mark) if !self.after && byte == mark => self.count += 1,
            Some(_) => {
                self.after = true;
                self.words |= !byte.is_ascii_whitespace();
                self.backtick |= byte == b'`';
            }
        }
    }

    /// What is open after this line, given what was open before it.
    fn close(&self, open: Option<Fence>) -> Option<Fence> {
        let Some(mark) = self.mark.filter(|_| !self.not && self.count >= 3) else {
            return open;
        };
        match open {
            None if mark == b'`' && self.backtick => None,
            None => Some(Fence {
                start: self.start,
                mark,
                count: self.count,
            }),
            Some(fence) if fence.mark == mark && self.count >= fence.count && !self.words => None,
            Some(fence) => Some(fence),
        }
    }
}
