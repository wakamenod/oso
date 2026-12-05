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
//! - A line's markup is painted from `org::inline`'s spans, and its timestamps found here, each
//!   in one pass over the line; a line is at most 16 KiB, as in every grammar (ADR 0147).

use std::ops::Range;

use oso_core::org::{self, Element, Inline};
use oso_core::rope::Rope;
use oso_core::syntax::{Highlight, Splice};

use crate::paint::{Capture, paint};
use crate::pending::Mapper;

/// How many heading levels have faces of their own: a deeper one takes the level its depth
/// comes to when they repeat, as Org's level faces do.
const LEVELS: usize = 8;

/// The most bytes a timestamp holds after its date and before its closing bracket: a weekday,
/// a time or a range of times, a repeater and a warning.
const MAX_DATE_TAIL: usize = 48;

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
}

impl Table {
    /// Reads all of `text`, and counts the lines it read for the tests.
    pub(super) fn read(text: &Rope) -> (Self, usize) {
        let mut table = Self::default();
        let mut lines = 0;
        // The body of a raw block opened and not yet closed, from its first line's start.
        let mut raw_body: Option<usize> = None;
        let mut line = String::new();
        for (range, element) in org::lines(text, 0..text.len()) {
            lines += 1;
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
                    }
                    Kind::Delimiter
                }
                Element::BlockEnd => {
                    // A raw block holds no block, so the first end closes it.
                    if let Some(start) = raw_body.take() {
                        table.raw.push(start..range.start);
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
        // An entry a splice took in whole may now sit out of order; the walk that compares
        // tables needs them ascending.
        self.marks.sort_by_key(|(range, _)| range.start);
        self.raw.sort_by_key(|range| range.start);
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

    /// The runs of `piece`, whole lines of `text` or part of one long line, as [`paint`] gives
    /// them. Its lines are read in one piece: a seek in the rope for each would cost more than
    /// the line.
    pub(super) fn paint(
        &self,
        text: &Rope,
        piece: Range<usize>,
    ) -> Vec<(usize, Option<Highlight>)> {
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
        paint(text, piece, captures)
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

/// The captures of one line, `line`, starting at `start` in `text`, of `kind`, or plain text.
fn paint_line(start: usize, line: &str, kind: Option<Kind>, captures: &mut Vec<Capture>) {
    let mut add = |range: Range<usize>, class: Highlight| {
        if range.start < range.end {
            captures.push(Capture {
                range: start + range.start..start + range.end,
                layer: 0,
                pattern: 0,
                class,
            });
        }
    };
    let markup = match kind {
        Some(Kind::Heading { level, todo, tags }) => {
            heading(line, level, (todo, tags), &mut add);
            // The title's markup: the stars are none of it.
            inline(line, level.min(line.len()), &mut add);
            false
        }
        Some(Kind::Keyword) => {
            keyword(line, &mut add);
            false
        }
        Some(Kind::Delimiter) => {
            add(0..line.len(), Highlight::OrgMeta);
            false
        }
        Some(Kind::Property) => {
            let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
            let key = line[indent..]
                .find([' ', '\t'])
                .map_or(line.len(), |n| indent + n);
            add(indent..key, Highlight::OrgProperty);
            false
        }
        Some(Kind::ListItem) => {
            list_item(line, &mut add);
            true
        }
        Some(Kind::TableRow) => {
            add(0..line.len(), Highlight::Table);
            true
        }
        Some(Kind::Comment) => {
            add(0..line.len(), Highlight::Comment);
            false
        }
        None if is_rule(line) => {
            add(0..line.len(), Highlight::Markup);
            false
        }
        None => true,
    };
    if markup {
        inline(line, 0, &mut add);
    }
}

/// A heading's stars dim, its title in its level's face, and its TODO keyword and tags, their
/// bytes in the line.
fn heading(
    line: &str,
    level: usize,
    (todo, tags): (Option<Span>, Option<Span>),
    add: &mut impl FnMut(Range<usize>, Highlight),
) {
    add(0..level.min(line.len()), Highlight::OrgMeta);
    let face = u8::try_from((level - 1) % LEVELS + 1).unwrap_or(1);
    add(level..line.len(), Highlight::OrgHeading(face));
    let within = |(start, end): Span| start as usize..end as usize;
    if let Some(todo) = todo.map(within) {
        let class = match line.get(todo.clone()) {
            Some("DONE") => Highlight::Done,
            _ => Highlight::Todo,
        };
        add(todo, class);
    }
    if let Some(tags) = tags.map(within) {
        add(tags, Highlight::Tag);
    }
}

/// A `#+KEY: VALUE` line: dim, but for a title's value.
fn keyword(line: &str, add: &mut impl FnMut(Range<usize>, Highlight)) {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let key_end = line[indent..]
        .find([' ', '\t'])
        .map_or(line.len(), |n| indent + n);
    let key = &line[indent..key_end];
    if key.eq_ignore_ascii_case("#+title:") {
        add(0..key_end, Highlight::OrgMeta);
        add(key_end..line.len(), Highlight::OrgTitle);
    } else {
        add(0..line.len(), Highlight::OrgMeta);
    }
}

/// A list item's bullet, and its checkbox if it has one.
fn list_item(line: &str, add: &mut impl FnMut(Range<usize>, Highlight)) {
    let bytes = line.as_bytes();
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut end = indent;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    // A number's `.` or `)`, or the bullet itself.
    end += 1;
    let end = end.min(line.len());
    add(indent..end, Highlight::Bullet);
    let rest = line[end..].trim_start_matches([' ', '\t']);
    let at = line.len() - rest.len();
    let checkbox = rest.as_bytes();
    if checkbox.len() >= 3
        && checkbox[0] == b'['
        && matches!(checkbox[1], b' ' | b'X' | b'x' | b'-')
        && checkbox[2] == b']'
        && checkbox.get(3).is_none_or(|&b| b == b' ' || b == b'\t')
    {
        add(at..at + 3, Highlight::Checkbox);
    }
}

/// Whether `line` is a horizontal rule: five dashes or more, and nothing else but blanks
/// before them.
fn is_rule(line: &str) -> bool {
    let rule = line.trim_matches([' ', '\t']);
    rule.len() >= 5 && rule.bytes().all(|b| b == b'-')
}

/// The markup of `line` from `from`: emphasis and code with their markers dim, links with their
/// brackets and a described link's target dim, and timestamps outside code and links.
fn inline(line: &str, from: usize, add: &mut impl FnMut(Range<usize>, Highlight)) {
    let mut add = |range: Range<usize>, class| add(from + range.start..from + range.end, class);
    let line = &line[from..];
    let spans = org::inline(line);
    // Code, verbatim text and links hold no timestamp: their ranges, in the order they start.
    let mut opaque = Vec::new();
    for (range, span) in &spans {
        let class = match span {
            Inline::Strong => Highlight::Strong,
            Inline::Emphasis => Highlight::Emphasis,
            Inline::Underline => Highlight::Underline,
            Inline::Strike => Highlight::Strike,
            Inline::Verbatim => Highlight::Verbatim,
            Inline::Code => Highlight::Code,
            Inline::Link {
                target,
                description,
            } => {
                opaque.push(range.clone());
                if !line[range.clone()].starts_with("[[") {
                    add(range.clone(), Highlight::Link);
                    continue;
                }
                add(range.clone(), Highlight::OrgMeta);
                add(
                    description.clone().unwrap_or(target.clone()),
                    Highlight::Link,
                );
                continue;
            }
        };
        if matches!(span, Inline::Verbatim | Inline::Code) {
            opaque.push(range.clone());
        }
        add(range.clone(), class);
        // A marker is one byte at each end.
        add(range.start..range.start + 1, Highlight::OrgMeta);
        add(range.end - 1..range.end, Highlight::OrgMeta);
    }
    opaque.sort_by_key(|range| range.start);
    let mut next = 0;
    for date in dates(line) {
        while opaque
            .get(next)
            .is_some_and(|range| range.end <= date.start)
        {
            next += 1;
        }
        if opaque.get(next).is_some_and(|range| range.start < date.end) {
            continue;
        }
        add(date, Highlight::Date);
    }
}

/// The timestamps in `line`, in order: `<YYYY-MM-DD>` or `[YYYY-MM-DD]`, with up to
/// [`MAX_DATE_TAIL`] bytes after a blank before the closing bracket, and no other bracket
/// inside. Each `<` or `[` reads a bounded stretch, so a line costs its length.
fn dates(line: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let bytes = line.as_bytes();
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < bytes.len() {
            let start = at;
            at += 1;
            let close = match bytes[start] {
                b'<' => b'>',
                b'[' => b']',
                _ => continue,
            };
            if let Some(end) = date_at(bytes, start, close) {
                at = end;
                return Some(start..end);
            }
        }
        None
    })
}

/// The end of a timestamp opened by the bracket at `start` and closed by `close`, if one is
/// there.
fn date_at(bytes: &[u8], start: usize, close: u8) -> Option<usize> {
    let date = bytes.get(start + 1..start + 11)?;
    let digit = |at: usize| date[at].is_ascii_digit();
    let shape = (0..4).all(digit)
        && date[4] == b'-'
        && (5..7).all(digit)
        && date[7] == b'-'
        && (8..10).all(digit);
    if !shape {
        return None;
    }
    let after = start + 11;
    match bytes.get(after) {
        Some(&b) if b == close => return Some(after + 1),
        Some(b' ') => {}
        _ => return None,
    }
    let tail = &bytes[after..bytes.len().min(after + 1 + MAX_DATE_TAIL)];
    for (n, &b) in tail.iter().enumerate() {
        if b == close {
            return Some(after + n + 1);
        }
        // No bracket of either kind inside.
        if matches!(b, b'<' | b'>' | b'[' | b']') {
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests;
