//! Org's plain lists (ADR 0228, step 10f): the items of the list around a line, where each
//! starts, how far it is indented and where it ends, as Org 9.8's `org-list-struct` reads
//! them, for `TAB` on an item.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.
//!
//! - Written from Org 9.8.10's behaviour and checked against the items `emacs -Q --batch`
//!   printed for generated documents (`list/corpus.txt`, made by `list/corpus.el`); no Org Lisp
//!   is copied.
//! - A bullet is `-`, `+`, an indented `*`, or digits and `.` or `)`, then white space or the
//!   line's end. A tab indents to the next multiple of 8 columns, Org's `tab-width`.
//! - The list is read as Org reads it, from the item's line up and then down, within the
//!   item's context: its section between headings, or the drawer or block it is in. Up, the
//!   list starts past text at the margin, two blank lines or the context's start; down, it
//!   ends at text indented no more than its first item, two blank lines or the context's end.
//!   A block or a drawer inside an item is passed over whole. An item ends at the next item,
//!   or text, indented no more than it, or where the list ends.
//! - Reading a list copies the item's section out of the rope once and indexes its lines:
//!   O(s) for a section of s bytes, as Org's own scans up to the section's start for a drawer
//!   or a block. A line that is not an item costs only its own bytes.

use std::ops::Range;

use super::outline::Outline;
use crate::rope::Rope;

pub(crate) mod cycle;
pub(crate) mod write;

/// The columns a tab indents to the next multiple of, as Org's `tab-width`.
const TAB_WIDTH: usize = 8;

/// The blocks inside which no line is an item, `org-list-forbidden-blocks`.
const FORBIDDEN_BLOCKS: [&str; 4] = ["example", "verse", "src", "export"];

/// An item of a plain list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ListItem {
    /// Its first line, without the line break.
    pub(crate) line: Range<usize>,
    /// The column its bullet starts at.
    pub(crate) indent: usize,
    /// Where it ends: the start of the line after it, or the end of its context.
    pub(crate) end: usize,
}

/// A plain list: its items in order, and which of them a line asked for is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct List {
    pub(crate) items: Vec<ListItem>,
    /// The index of the item the list was read from.
    pub(crate) at: usize,
}

impl List {
    /// Where item `index` ends before the blank lines it ends with: the end of its last line
    /// with text, `org-list-get-item-end-before-blank`.
    pub(crate) fn end_before_blank(&self, rope: &Rope, index: usize) -> usize {
        let mut end = self.items[index].end;
        while end > 0
            && rope
                .byte_at(end - 1)
                .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r'))
        {
            end -= 1;
        }
        rope.line_end(rope.offset_to_point(end).row)
    }

    /// The first child of item `index`: the item after it, if it is indented more.
    pub(crate) fn child(&self, index: usize) -> Option<usize> {
        let next = self.items.get(index + 1)?;
        (next.indent > self.items[index].indent).then_some(index + 1)
    }

    /// The children of item `index`: the items whose parent it is.
    pub(crate) fn children(&self, index: usize) -> Vec<usize> {
        let parents = self.parents();
        (index + 1..self.items.len())
            .filter(|&item| parents[item] == Some(index))
            .collect()
    }

    /// Each item's parent, as `org-list-parents-alist` reads the indentations: an item
    /// indented more than the one before it is that one's child; one indented less goes back
    /// to the sub-list of its indentation, or else to the first less indented, or else to the
    /// top.
    fn parents(&self) -> Vec<Option<usize>> {
        let Some(first) = self.items.first() else {
            return Vec::new();
        };
        // The open sub-lists, innermost last: (indentation, parent).
        let mut open: Vec<(usize, Option<usize>)> = vec![(first.indent, None)];
        let mut parents = vec![None];
        for (index, item) in self.items.iter().enumerate().skip(1) {
            let (last, parent) = open.last().copied().unwrap_or((item.indent, None));
            let parent = if last > item.indent {
                // Back to the sub-list of its indentation, else into the innermost less
                // indented, else to the top: the open indentations grow inward.
                while open.last().is_some_and(|&(indent, _)| indent > item.indent) {
                    open.pop();
                }
                if open.is_empty() {
                    open.push((item.indent, None));
                }
                open.last().and_then(|&(_, parent)| parent)
            } else if last < item.indent {
                open.push((item.indent, Some(index - 1)));
                Some(index - 1)
            } else {
                parent
            };
            parents.push(parent);
        }
        parents
    }
}

/// The list whose item's first line holds `at`, in `outline`, a document of `rope`, as
/// `org-list-struct` reads it from there; `None` if no item starts on that line.
pub(crate) fn list_at(rope: &Rope, outline: &Outline, at: usize) -> Option<List> {
    let at = at.min(rope.len());
    // The item's section: from its heading's line, or the text's start, to the next heading.
    let headings = &outline.headings;
    let index = headings.partition_point(|heading| heading.line.start <= at);
    let up = index.checked_sub(1).map_or(0, |i| headings[i].line.start);
    let down = headings
        .get(index)
        .map_or(rope.len(), |heading| heading.line.start);
    // Most `TAB`s are not on an item: those read one line.
    let row = rope.offset_to_point(at).row;
    let line: String = rope
        .chunks_in_range(rope.line_start(row)..rope.line_end(row))
        .collect();
    if !is_item(&line) {
        return None;
    }
    let lines = Lines::new(rope, up..down);
    let pos = lines.start_of(at);
    let context = Context::around(&lines, pos)?;
    Some(read(&lines, &context, pos))
}

/// The text around an item that bounds its list.
struct Context {
    /// The start of its first line.
    up: usize,
    /// Its end: the start of a heading, the end of the text, or the line break before a
    /// drawer's or block's closing line.
    down: usize,
}

impl Context {
    /// The context of the line at `pos`, as `org-list-context` finds it; `None` inside a
    /// block where no list goes.
    fn around(lines: &Lines, pos: usize) -> Option<Self> {
        let mut context = Self {
            up: lines.base,
            down: lines.end(),
        };
        // In a drawer: the nearest line above that looks like a drawer's first or last line,
        // and the next `:END:` from it, at or past `pos`.
        if let Some(open) = lines.find_up(pos, context.up, is_drawer) {
            let end = lines
                .find_down(open, context.down, is_drawer_end)
                .map_or(context.down, |close| close - 1);
            if end >= pos {
                context = Self {
                    up: lines.next(open),
                    down: end,
                };
            }
        }
        // Strictly in a block: the nearest line above that opens or closes one opens it, and
        // the next such line closes it at or past `pos`.
        if let Some(open) = lines.find_up(pos, context.up, |line| block_line(line).is_some()) {
            let kind = block_line(lines.text(open));
            if let Some(Block::Begin(name)) =
                kind.filter(|kind| !matches!(kind, Block::Begin(name) if name.is_empty()))
            {
                let first = lines.next(open);
                let close = lines.find_down(first, context.down, |line| block_line(line).is_some());
                let end = close.map_or(context.down, |close| close - 1);
                let closes = close
                    .is_some_and(|close| matches!(block_line(lines.text(close)), Some(Block::End)));
                if end >= pos && closes {
                    if FORBIDDEN_BLOCKS.contains(&name.as_str()) {
                        return None;
                    }
                    context = Self {
                        up: first,
                        down: end,
                    };
                }
            }
        }
        Some(context)
    }
}

/// Reads the list around the item at `pos` within `context`, as `org-list-struct` does.
fn read(lines: &Lines, context: &Context, pos: usize) -> List {
    // Where items and text lines could end an item, as (indentation, offset), in order.
    let mut ends: Vec<(usize, usize)> = Vec::new();
    let (mut items, first) = read_up(lines, context, pos, &mut ends);
    // The item at `pos` is the last read up: its line is an item's.
    let index = items.len().saturating_sub(1);
    read_down(lines, context, pos, first, &mut items, &mut ends);
    set_ends(&mut items, &ends, context.down);
    List { items, at: index }
}

/// From the item at `pos` up: the list's items to that one, and the first's indentation. The
/// ends met are added to `ends`.
fn read_up(
    lines: &Lines,
    context: &Context,
    pos: usize,
    ends: &mut Vec<(usize, usize)>,
) -> (Vec<ListItem>, usize) {
    // The items from the one at `pos` up, last first.
    let mut above: Vec<ListItem> = Vec::new();
    let mut first = (pos, lines.indent(pos));
    let mut text_min = usize::MAX;
    let mut at = pos;
    loop {
        let line = lines.text(at);
        let indent = indentation(line);
        if at <= context.up {
            if is_item(line) {
                first = (at, indent);
                above.push(lines.item(at, indent));
            }
            break;
        }
        if lines.ends_list(at) {
            break;
        }
        if is_item(line) {
            above.push(lines.item(at, indent));
            ends.push((indent, at));
            if indent < text_min {
                first = (at, indent);
            }
            at = lines.previous(at);
            continue;
        }
        if is_block_end(line)
            && let Some(begin) = lines.find_up(at, context.up, is_block_begin)
        {
            at = begin;
            continue;
        }
        if is_drawer_end(line)
            && let Some(open) = lines.find_up(at, context.up, is_drawer)
        {
            at = open;
            continue;
        }
        if is_blank(line) {
            at = lines.previous(at);
            continue;
        }
        if indent == 0 {
            break;
        }
        text_min = text_min.min(indent);
        ends.push((indent, at));
        at = lines.previous(at);
    }
    // The items above the list's first are not its.
    above.retain(|item| item.line.start >= first.0);
    above.reverse();
    ends.reverse();
    (above, first.1)
}

/// From the line after the item at `pos` down: the items after it, added to `items`, and the
/// ends met, added to `ends`, the list's own last. `first` is its first item's indentation.
fn read_down(
    lines: &Lines,
    context: &Context,
    pos: usize,
    first: usize,
    items: &mut Vec<ListItem>,
    ends: &mut Vec<(usize, usize)>,
) {
    let mut at = lines.next(pos);
    loop {
        if at >= context.down {
            ends.push((0, lines.end_before_blank(at, context.down)));
            break;
        }
        if lines.ends_list(at) {
            ends.push((0, at));
            break;
        }
        let line = lines.text(at);
        let indent = indentation(line);
        if is_item(line) {
            items.push(lines.item(at, indent));
            ends.push((indent, at));
            at = lines.next(at);
            continue;
        }
        if is_blank(line) {
            at = lines.next(at);
            continue;
        }
        if indent <= first {
            ends.push((0, lines.end_before_blank(at, context.down)));
            break;
        }
        if items.last().is_some_and(|item| indent <= item.indent) {
            ends.push((indent, at));
        }
        if is_block_begin(line) {
            if let Some(end) = lines.find_down(at, context.down, is_block_end) {
                at = end;
            }
        } else if is_drawer(line)
            && let Some(end) = lines.find_down(at, context.down, is_drawer_end)
        {
            at = end;
        }
        at = lines.next(at);
    }
}

/// Each item ends at the first of `ends` past it indented no more than it, else at `down`.
fn set_ends(items: &mut [ListItem], ends: &[(usize, usize)], down: usize) {
    // From the last item back, the ends past it that no nearer end indented as little or less
    // hides, nearest last: their indentations grow toward the nearest.
    let mut nearest: Vec<(usize, usize)> = Vec::new();
    let mut next = ends.len();
    for item in items.iter_mut().rev() {
        while next > 0 && ends[next - 1].1 > item.line.start {
            next -= 1;
            let (indent, end) = ends[next];
            while nearest.last().is_some_and(|&(top, _)| top >= indent) {
                nearest.pop();
            }
            nearest.push((indent, end));
        }
        let fits = nearest.partition_point(|&(indent, _)| indent <= item.indent);
        item.end = fits.checked_sub(1).map_or(down, |last| nearest[last].1);
    }
}

/// The lines of a section of a rope, copied out once, by the offsets they start at in the
/// rope: each line costs a search of the starts and no copy.
pub(super) struct Lines {
    /// The section's text.
    text: String,
    /// Where it starts in the rope.
    base: usize,
    /// Where its lines start in `text`, with an empty last line after a closing line break:
    /// at a heading's start that line is past the section, and nothing reads it.
    starts: Vec<usize>,
}

impl Lines {
    pub(super) fn new(rope: &Rope, section: std::ops::Range<usize>) -> Self {
        let text: String = rope.chunks_in_range(section.clone()).collect();
        let mut starts = vec![0];
        starts.extend(
            text.bytes()
                .enumerate()
                .filter(|&(_, byte)| byte == b'\n')
                .map(|(at, _)| at + 1),
        );
        Self {
            text,
            base: section.start,
            starts,
        }
    }

    /// Where the section starts.
    pub(super) fn base(&self) -> usize {
        self.base
    }

    /// The end of the section.
    pub(super) fn end(&self) -> usize {
        self.base + self.text.len()
    }

    fn row(&self, offset: usize) -> usize {
        let at = offset.saturating_sub(self.base);
        self.starts
            .partition_point(|&start| start <= at)
            .saturating_sub(1)
    }

    /// The end of line `row` in `text`, before its line break.
    fn row_end(&self, row: usize) -> usize {
        self.starts
            .get(row + 1)
            .map_or(self.text.len(), |&next| next - 1)
    }

    pub(super) fn start_of(&self, offset: usize) -> usize {
        self.base + self.starts[self.row(offset)]
    }

    /// The end of the line at `start`, before its line break, in the rope.
    pub(super) fn line_end(&self, start: usize) -> usize {
        self.base + self.row_end(self.row(start))
    }

    /// The text of the line at `start`, without its line break.
    pub(super) fn text(&self, start: usize) -> &str {
        let row = self.row(start);
        &self.text[self.starts[row]..self.row_end(row)]
    }

    /// The start of the line after the one at `start`, or the end of the section.
    pub(super) fn next(&self, start: usize) -> usize {
        self.starts
            .get(self.row(start) + 1)
            .map_or(self.end(), |&next| self.base + next)
    }

    /// The start of the line before the one at `start`, or the first line's.
    pub(super) fn previous(&self, start: usize) -> usize {
        self.base + self.starts[self.row(start).saturating_sub(1)]
    }

    fn indent(&self, start: usize) -> usize {
        indentation(self.text(start))
    }

    /// Whether the line at `start` is blank and so is the next, each with its line break:
    /// two blank lines end every list.
    pub(super) fn ends_list(&self, start: usize) -> bool {
        let second = self.next(start);
        let ends_line = |start: usize| self.line_end(start) < self.end();
        is_blank(self.text(start))
            && ends_line(start)
            && second < self.end()
            && is_blank(self.text(second))
            && ends_line(second)
    }

    /// From `at`, back over white space, then to the start of the line after: where a list
    /// that ends at `at` ends, no further than `limit`. The section's first line is a heading
    /// or the text's start, so the white space never runs out of it.
    pub(super) fn end_before_blank(&self, at: usize, limit: usize) -> usize {
        let bytes = self.text.as_bytes();
        let mut end = at.min(self.end()) - self.base;
        while end > 0 && matches!(bytes[end - 1], b' ' | b'\t' | b'\n' | b'\r') {
            end -= 1;
        }
        (self.base + self.row_end(self.row(self.base + end)) + 1).min(limit)
    }

    /// The start of the nearest line before the one at `start`, starting at `limit` or
    /// after, whose text `matches`.
    fn find_up(&self, start: usize, limit: usize, matches: impl Fn(&str) -> bool) -> Option<usize> {
        let mut row = self.row(start);
        while row > 0 {
            row -= 1;
            let line = self.base + self.starts[row];
            if line < limit {
                return None;
            }
            if matches(self.text(line)) {
                return Some(line);
            }
        }
        None
    }

    /// The start of the first line from the one at `start` on, ending at `limit` or before,
    /// whose text `matches`.
    fn find_down(
        &self,
        start: usize,
        limit: usize,
        matches: impl Fn(&str) -> bool,
    ) -> Option<usize> {
        let mut row = self.row(start);
        while row < self.starts.len() && self.base + self.starts[row] < self.end() {
            if self.base + self.row_end(row) > limit {
                return None;
            }
            let line = self.base + self.starts[row];
            if matches(self.text(line)) {
                return Some(line);
            }
            row += 1;
        }
        None
    }

    fn item(&self, start: usize, indent: usize) -> ListItem {
        ListItem {
            line: start..self.line_end(start),
            indent,
            end: start,
        }
    }
}

/// The column the text of `line` starts at.
pub(super) fn indentation(line: &str) -> usize {
    let mut column = 0;
    for byte in line.bytes() {
        match byte {
            b' ' => column += 1,
            b'\t' => column = (column / TAB_WIDTH + 1) * TAB_WIDTH,
            _ => break,
        }
    }
    column
}

/// `line` without the spaces and tabs it starts with, and how many there were.
pub(super) fn unindented(line: &str) -> (&str, usize) {
    let rest = line.trim_start_matches([' ', '\t']);
    (rest, line.len() - rest.len())
}

pub(super) fn is_blank(line: &str) -> bool {
    line.bytes().all(|byte| byte == b' ' || byte == b'\t')
}

/// Whether `line` starts with a bullet, as Org's `org-item-re` matches.
pub(super) fn is_item(line: &str) -> bool {
    let (rest, indent) = unindented(line);
    let bytes = rest.as_bytes();
    let bullet = match bytes.first() {
        Some(b'-' | b'+') => 1,
        Some(b'*') if indent > 0 => 1,
        Some(byte) if byte.is_ascii_digit() => {
            let digits = bytes
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            match bytes.get(digits) {
                Some(b'.' | b')') => digits + 1,
                _ => return false,
            }
        }
        _ => return false,
    };
    matches!(bytes.get(bullet), None | Some(b' ' | b'\t'))
}

/// Whether `line` looks like a drawer's first or last line, `:NAME:` alone.
pub(super) fn is_drawer(line: &str) -> bool {
    let (rest, _) = unindented(line);
    let Some(rest) = rest.strip_prefix(':') else {
        return false;
    };
    let name = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
        .unwrap_or(rest.len());
    name > 0 && rest[name..].strip_prefix(':').is_some_and(is_blank)
}

/// Whether `line` starts as a drawer's `:END:` line, in any case.
pub(super) fn is_drawer_end(line: &str) -> bool {
    let (rest, _) = unindented(line);
    rest.get(..5)
        .is_some_and(|head| head.eq_ignore_ascii_case(":end:"))
}

/// A block's opening line, with its name in lower case, or its closing line.
enum Block {
    Begin(String),
    End,
}

/// What `line` is of a block, by its start in any case: `#+begin_NAME` or `#+end_`.
fn block_line(line: &str) -> Option<Block> {
    let (rest, _) = unindented(line);
    let starts = |prefix: &str| {
        rest.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    };
    if starts("#+begin_") {
        let name: String = rest["#+begin_".len()..]
            .chars()
            .take_while(|c| !c.is_whitespace())
            .collect();
        return Some(Block::Begin(name.to_lowercase()));
    }
    starts("#+end_").then_some(Block::End)
}

fn is_block_begin(line: &str) -> bool {
    matches!(block_line(line), Some(Block::Begin(_)))
}

fn is_block_end(line: &str) -> bool {
    matches!(block_line(line), Some(Block::End))
}

#[cfg(test)]
mod tests;
