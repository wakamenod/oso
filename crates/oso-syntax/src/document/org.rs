//! Org's highlighting engine (ADR 0228): no tree-sitter grammar, but `oso_core::org`'s line
//! parser, read once a revision into a table of the lines that are not plain text, and each
//! piece's lines painted from it with their inline markup.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - A pass reads the whole text with one `org::lines` call, which is linear in the text (ADR
//!   0228, step 2 as built), and a piece never calls it over more than one heading line: a call
//!   a piece would read on to the next heading for a block's end, so pieces over a text with
//!   no headings would cost the square of its length.
//! - After a pass, only the lines whose kind changed since the last one are highlighted again,
//!   with the lines the edits touched: the last table follows each edit, and the two are
//!   compared in one walk, as tree-sitter's changed ranges are.
//! - The table holds one entry for each line that is not plain text, and one for each raw
//!   block's body, so it costs at most a few times the text, as a tree does.
//! - A line is painted by [`line`], from its kind and `org::inline`'s spans.
//! - The same pass notes each src block with the grammar its language word names
//!   ([`src_block`]), found as [`org::Outline`] finds them; [`super::nested`] parses the body of
//!   one of at most [`org::MAX_SRC_BYTES`] with that grammar (step 4). A piece holds one such
//!   block whole, or those within its own bytes, so that it parses at most one block's code past
//!   its size. Any other block's body stays plain.

use std::ops::Range;
use std::time::Instant;

use oso_core::org::{self, Element};
use oso_core::rope::Rope;
use oso_core::syntax::Splice;

use self::line::paint_line;
use self::src_block::{Src, block_language, src_language};
use super::Document;
use super::highlight::{Piece, lines};
use super::nested::included;
use crate::language::Language;
use crate::paint::{Capture, paint};
use crate::pending::Mapper;
use crate::queries::Queries;

/// A span's first byte and the byte past it, in its line: small, as a table holds one a heading.
type Span = (u32, u32);

/// What a line that is not plain text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A heading: its level, and its TODO keyword's and tags' bytes in the line.
    Heading {
        level: usize,
        todo: Option<Span>,
        tags: Option<Span>,
    },
    Keyword,
    /// A block's or a drawer's first or last line.
    Delimiter,
    Property,
    ListItem,
    TableRow,
    Comment,
}

/// A document's lines as Org reads them, for one revision of its text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Table {
    /// The lines that are not plain text, ascending: each line without its line break, and
    /// what it is.
    marks: Vec<(Range<usize>, Kind)>,
    /// The bodies of raw blocks (`src`, `example`, `export`, `comment` and `verse`), ascending:
    /// their lines are text, with no Org markup.
    raw: Vec<Range<usize>>,
    /// The src blocks in a language oso parses, ascending, whatever their size.
    src: Vec<Src>,
}

impl Table {
    /// Reads all of `text`, and counts the lines it read for the tests.
    pub(super) fn read(text: &Rope) -> (Self, usize) {
        let mut table = Self::default();
        let mut lines = 0;
        // The body of a raw block opened and not yet closed, from its first line's start.
        let mut raw_body: Option<usize> = None;
        // A src block opened and not yet closed: its first line's start, the grammar its
        // language word names, if any, and its body's start, the next line's.
        let mut src: Option<(usize, Option<Language>, Option<usize>)> = None;
        let mut line = String::new();
        for (range, element) in org::lines(text, 0..text.len()) {
            lines += 1;
            // After `\n` or `\r\n`: a line's range is without its break, whichever it is.
            if let Some((_, _, body @ None)) = &mut src {
                *body = Some(range.start);
            }
            let kind = match element {
                Element::Heading { level, todo, tags } => {
                    // In the line, so that they follow it through edits with its start.
                    let within = |at: Range<usize>| {
                        let at = at.start - range.start..at.end - range.start;
                        Some((u32::try_from(at.start).ok()?, u32::try_from(at.end).ok()?))
                    };
                    Kind::Heading {
                        level,
                        todo: todo.and_then(within),
                        tags: tags.and_then(within),
                    }
                }
                Element::Keyword => Kind::Keyword,
                Element::BlockBegin => {
                    read_line(text, range.clone(), &mut line);
                    if opens_raw(&line) {
                        raw_body = Some(range.end);
                        src = src_language(&line).map(|word| {
                            let word = word.map(|word| &line[word]);
                            (range.start, word.and_then(block_language), None)
                        });
                    }
                    Kind::Delimiter
                }
                Element::BlockEnd => {
                    // A raw block holds no block, so the first end closes it.
                    if let Some(start) = raw_body.take() {
                        table.raw.push(start..range.start);
                        if let Some((begin, Some(language), Some(body))) = src.take() {
                            table.src.push(Src {
                                block: begin..range.end,
                                body: body..range.start,
                                language,
                            });
                        }
                    }
                    Kind::Delimiter
                }
                Element::DrawerBegin | Element::DrawerEnd => Kind::Delimiter,
                Element::Property => Kind::Property,
                Element::ListItem => Kind::ListItem,
                Element::TableRow => Kind::TableRow,
                Element::Comment => Kind::Comment,
                Element::Text => continue,
            };
            table.marks.push((range, kind));
        }
        (table, lines)
    }

    /// Follows a batch of edits, as [`Splice`] says: an entry keeps its place in the text around
    /// the splices. What the splices touched is highlighted again whatever this says.
    pub(super) fn map(&mut self, splices: &[Splice]) {
        if splices.is_empty() {
            return;
        }
        let (mut starts, mut ends) = (Mapper::new(splices), Mapper::new(splices));
        for (range, _) in &mut self.marks {
            *range = starts.start(range.start)..ends.end(range.end).max(range.start);
        }
        let (mut starts, mut ends) = (Mapper::new(splices), Mapper::new(splices));
        for range in &mut self.raw {
            let start = starts.start(range.start);
            *range = start..ends.end(range.end).max(start);
        }
        // A pass reads them again before any piece is painted, and nothing compares them.
        self.src.clear();
        // An entry a splice took in whole may now sit out of order; the walk that compares
        // tables needs them ascending.
        self.marks.sort_by_key(|(range, _)| range.start);
        self.raw.sort_by_key(|range| range.start);
    }

    /// The src blocks that meet `piece` and are at most [`org::MAX_SRC_BYTES`], whose bodies
    /// their grammar parses, in order.
    fn src_in(&self, piece: &Range<usize>) -> impl Iterator<Item = &Src> {
        let first = self.src.partition_point(|src| src.block.end < piece.start);
        self.src[first..]
            .iter()
            .take_while(|src| src.block.start < piece.end.max(piece.start + 1))
            .filter(|src| src.block.len() <= org::MAX_SRC_BYTES)
    }

    /// The ranges of the text whose lines `self` and `old` tell apart, ascending: each entry
    /// that only one of them has, and each part of a raw body that only one of them holds.
    pub(super) fn changed(&self, old: &Self) -> Vec<Range<usize>> {
        let mut changed = Vec::new();
        let (mut new, mut was) = (self.marks.iter().peekable(), old.marks.iter().peekable());
        loop {
            match (new.peek(), was.peek()) {
                (Some(a), Some(b)) if a == b => {
                    new.next();
                    was.next();
                }
                (Some(a), Some(b)) if a.0.start <= b.0.start => {
                    changed.push(a.0.clone());
                    new.next();
                }
                (Some(_) | None, Some(b)) => {
                    changed.push(b.0.clone());
                    was.next();
                }
                (Some(a), None) => {
                    changed.push(a.0.clone());
                    new.next();
                }
                (None, None) => break,
            }
        }
        changed.extend(apart(&self.raw, &old.raw));
        // A line's range is without its break: an empty line still counts.
        for range in &mut changed {
            range.end = range.end.max(range.start + 1);
        }
        changed.sort_by_key(|range| range.start);
        changed
    }

    /// The captures of the lines of `piece`, as layer 0, a src block's body's none. Its lines
    /// are read in one piece: a seek in the rope for each would cost more than the line.
    fn captures(&self, text: &Rope, piece: Range<usize>) -> Vec<Capture> {
        let mut captures = Vec::new();
        let mut mark = self
            .marks
            .partition_point(|(range, _)| range.end < piece.start);
        let mut raw = self.raw.partition_point(|range| range.end <= piece.start);
        // From the start of the line `piece` starts in to the end of the one it ends in.
        let from = text.line_start(text.offset_to_point(piece.start).row);
        let last = text
            .offset_to_point(piece.end.saturating_sub(1).max(piece.start))
            .row;
        let to = text.line_end(last).max(piece.end.min(text.len()));
        let mut lines = String::new();
        read_line(text, from..to, &mut lines);
        let mut start = from;
        for line in lines.split('\n') {
            let line_start = start;
            start += line.len() + 1;
            let line = line.strip_suffix('\r').unwrap_or(line);
            while self
                .marks
                .get(mark)
                .is_some_and(|(range, _)| range.start < line_start)
            {
                mark += 1;
            }
            while self
                .raw
                .get(raw)
                .is_some_and(|range| range.end <= line_start)
            {
                raw += 1;
            }
            let kind = self
                .marks
                .get(mark)
                .filter(|(range, _)| range.start == line_start)
                .map(|(_, kind)| *kind);
            let in_raw = self
                .raw
                .get(raw)
                .is_some_and(|range| range.start <= line_start);
            if kind.is_none() && in_raw {
                continue;
            }
            paint_line(line_start, line, kind, &mut captures);
        }
        captures
    }

    /// The src blocks it holds, for the tests.
    #[cfg(test)]
    fn src(&self) -> &[Src] {
        &self.src
    }
}

impl Document {
    /// Paints `piece` of an Org text from its table, with the src blocks it meets whose grammar
    /// parses their bodies whole, each block's grammar's captures a layer over Org's (ADR 0228,
    /// step 4); and says what range it painted: `piece`, a block alone, or `piece` ending
    /// before a block that runs past it.
    pub(super) fn highlight_org(
        &mut self,
        queries: &mut Queries,
        piece: Range<usize>,
        deadline: Instant,
    ) -> (Range<usize>, Piece) {
        // Never: it is called only for an Org document's table.
        let Some(table) = &self.org else {
            return (piece, Piece::Limit);
        };
        // At most one block's code past the piece's own bytes: a block the piece starts in, or
        // that starts with it and runs past its end, is the piece alone; one that starts later
        // and runs past its end is the next piece's, which starts at its first line. So a piece
        // holds one block, or blocks within its own bytes, and still shrinks when it is slow.
        let (mut widened, mut code, mut blocks) = (piece.clone(), Vec::new(), Vec::new());
        for src in table.src_in(&piece) {
            if self.slow.holds(src.block.start) {
                self.slow.met.push(src.block.clone());
                continue;
            }
            // Whole lines, its last line's break too.
            let block = lines(&self.text, src.block.clone(), usize::MAX);
            let alone =
                block.start < piece.start || (block.start == piece.start && block.end > piece.end);
            if !alone && block.end > piece.end {
                widened.end = block.start;
                break;
            }
            if alone {
                widened = block;
            }
            code.push((src.body.clone(), src.language));
            blocks.push(src.block.clone());
            if alone {
                break;
            }
        }
        // A block's grammar's query is compiled when one of it is first met, one a call, as a
        // fence's is (`highlight_piece`).
        let untried = code
            .iter()
            .map(|&(_, language)| crate::queries::Kind::Highlights(language))
            .find(|&kind| !queries.tried(kind));
        if let Some(kind) = untried {
            queries.prepare(kind);
            return (piece, Piece::Compiled);
        }
        let mut captures = table.captures(&self.text, widened.clone());
        let texts = code
            .into_iter()
            .map(|(body, language)| (included(&self.text, body), language))
            .collect();
        let at = (widened.clone(), 2);
        if let Some(outcome) =
            self.highlight_nested(queries, (texts, &blocks), at, deadline, &mut captures)
        {
            return (widened, outcome);
        }
        let runs = paint(&self.text, widened.clone(), captures);
        (widened, Piece::Done(runs, blocks, None))
    }
}

/// The parts of `a` and `b`, each ascending and apart, that only one of them covers.
fn apart(a: &[Range<usize>], b: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut edges: Vec<usize> = a
        .iter()
        .chain(b)
        .flat_map(|range| [range.start, range.end])
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let mut apart: Vec<Range<usize>> = Vec::new();
    let (mut in_a, mut in_b) = (0, 0);
    for pair in edges.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        if covered(a, &mut in_a, from) != covered(b, &mut in_b, from) {
            match apart.last_mut() {
                Some(last) if last.end == from => last.end = to,
                _ => apart.push(from..to),
            }
        }
    }
    apart
}

/// Whether `ranges`, ascending, cover `offset`, going on from `next`, which only moves forward.
fn covered(ranges: &[Range<usize>], next: &mut usize, offset: usize) -> bool {
    while ranges.get(*next).is_some_and(|range| range.end <= offset) {
        *next += 1;
    }
    ranges.get(*next).is_some_and(|range| range.start <= offset)
}

/// Puts the text of `range`, one line without its break, in `line`.
fn read_line(text: &Rope, range: Range<usize>, line: &mut String) {
    line.clear();
    line.extend(text.chunks_in_range(range));
}

/// Whether `line`, a block's first line, opens a raw block: one whose lines are text.
fn opens_raw(line: &str) -> bool {
    let rest = line.trim_start_matches([' ', '\t']);
    let Some(name) = rest.get("#+begin_".len()..) else {
        return false;
    };
    let name = name.split([' ', '\t']).next().unwrap_or("");
    ["src", "example", "export", "comment", "verse"]
        .iter()
        .any(|raw| name.eq_ignore_ascii_case(raw))
}

mod line;
mod src_block;

#[cfg(test)]
mod nested_tests;
#[cfg(test)]
mod src_block_cost;
#[cfg(test)]
mod src_block_tests;
#[cfg(test)]
mod tests;
