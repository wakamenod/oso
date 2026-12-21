//! The conflicts git writes into a file when a merge, a rebase, a cherry-pick, a revert or a
//! stash pop stops (ADR 0335): which lines are markers, the whole conflicts a text holds, read
//! line by line as a load decodes it, their sides, and what keeping a side writes, for
//! smerge-mode's tints, moves and keeps to share.
//!
//! Must not depend on: `buffer`, `selection`, `display_map` or anything that runs: reading a
//! conflict here changes no text.
//!
//! - A marker is a line that starts with exactly [`MARK`] of one character: `<`, `|` or `>`, then
//!   the line's end or a space and a label, or `=` alone on its line. Only its first [`HEAD`]
//!   bytes are read, so a pass is linear in the number of lines, whatever their length.
//! - A conflict is an upper marker, at most one base marker, a middle marker and a lower marker,
//!   in that order. An upper marker before one ends starts a new one; any other marker out of
//!   order ends none and starts none, so a file that only shows one marker holds no conflict.
//! - A conflict is kept as its markers' line starts, which the buffer moves through edits;
//!   [`holds`] says whether they still are its markers.

use std::ops::Range;

use crate::rope::Rope;
use crate::sum_tree::Bias;

/// How many times a marker's character is repeated: git's default `conflict-marker-size`.
pub const MARK: usize = 7;

/// The bytes of a line read to tell a marker: the marks, then a space, or a line's end.
pub(crate) const HEAD: usize = MARK + 2;

/// The most conflicts a text's list keeps; one past them still counts as having conflicts.
pub(crate) const MOST: usize = 10_000;

/// Which marker a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Marker {
    /// Seven `<` and the upper side's label: the upper side follows.
    Upper,
    /// Seven `|` and the base's label, with `merge.conflictStyle` `diff3` or `zdiff3`.
    Base,
    /// Seven `=` alone: the lower side follows.
    Middle,
    /// Seven `>` and the lower side's label: the conflict ends.
    Lower,
}

/// The marker a line starts with, given its first bytes (at least [`HEAD`] of them when it is
/// longer), with or without its line break.
pub(crate) fn marker(line: &[u8]) -> Option<Marker> {
    let (&first, _) = line.split_first()?;
    let kind = match first {
        b'<' => Marker::Upper,
        b'|' => Marker::Base,
        b'=' => Marker::Middle,
        b'>' => Marker::Lower,
        _ => return None,
    };
    let (marks, rest) = line.split_at_checked(MARK)?;
    if marks.iter().any(|&byte| byte != first) {
        return None;
    }
    let ends = matches!(rest, [] | [b'\n', ..] | [b'\r'] | [b'\r', b'\n', ..]);
    let labelled = kind != Marker::Middle && rest.first() == Some(&b' ');
    (ends || labelled).then_some(kind)
}

/// A whole conflict, by the line starts of its markers, in the text's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub upper: usize,
    pub base: Option<usize>,
    pub middle: usize,
    pub lower: usize,
}

impl Conflict {
    /// Its markers' line starts with what each must be, in order.
    pub(crate) fn markers(&self) -> impl Iterator<Item = (usize, Marker)> {
        [
            Some((self.upper, Marker::Upper)),
            self.base.map(|base| (base, Marker::Base)),
            Some((self.middle, Marker::Middle)),
            Some((self.lower, Marker::Lower)),
        ]
        .into_iter()
        .flatten()
    }
}

/// A conflict begun and not ended.
#[derive(Clone, Copy, Debug)]
struct Open {
    upper: usize,
    base: Option<usize>,
    middle: Option<usize>,
}

/// Reads a text's lines as its pieces come, and keeps its whole conflicts, at most [`MOST`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Reader {
    /// The bytes read so far.
    offset: usize,
    /// Where the line being read starts.
    line: usize,
    /// Its first bytes, as far as they have come.
    head: [u8; HEAD],
    head_len: usize,
    /// Whether the rest of the line is skipped, its head read.
    skipping: bool,
    open: Option<Open>,
    found: Vec<Conflict>,
    /// More conflicts were found than are kept.
    more: bool,
}

impl Reader {
    /// A reader at a text's start.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Reads the next piece of the text. Linear in its size, with a look at each line's first
    /// [`HEAD`] bytes only.
    pub(crate) fn push(&mut self, text: &str) {
        let mut bytes = text.as_bytes();
        while !bytes.is_empty() {
            if self.skipping {
                match bytes.iter().position(|&byte| byte == b'\n') {
                    Some(at) => {
                        self.offset += at + 1;
                        bytes = &bytes[at + 1..];
                        self.start_line();
                    }
                    None => {
                        self.offset += bytes.len();
                        return;
                    }
                }
                continue;
            }
            let byte = bytes[0];
            bytes = &bytes[1..];
            self.offset += 1;
            self.head[self.head_len] = byte;
            self.head_len += 1;
            if byte == b'\n' {
                self.end_line();
                self.start_line();
            } else if self.head_len == HEAD {
                self.end_line();
                self.skipping = true;
            }
        }
    }

    /// Ends the text: its last line, if it has no line break.
    pub(crate) fn finish(&mut self) {
        if !self.skipping && self.head_len > 0 {
            self.end_line();
        }
        self.skipping = true;
        self.head_len = 0;
    }

    /// The whole conflicts read so far, in order.
    pub(crate) fn found(&self) -> &[Conflict] {
        &self.found
    }

    /// Whether more conflicts were read than [`Reader::found`] keeps: the rest are left out.
    #[cfg(test)]
    pub(crate) fn more(&self) -> bool {
        self.more
    }

    /// The whole conflicts read.
    pub(crate) fn into_found(self) -> Vec<Conflict> {
        self.found
    }

    fn start_line(&mut self) {
        self.line = self.offset;
        self.head_len = 0;
        self.skipping = false;
    }

    fn end_line(&mut self) {
        let start = self.line;
        match (marker(&self.head[..self.head_len]), self.open.as_mut()) {
            (Some(Marker::Upper), _) => {
                self.open = Some(Open {
                    upper: start,
                    base: None,
                    middle: None,
                });
            }
            (Some(Marker::Base), Some(open)) if open.base.is_none() && open.middle.is_none() => {
                open.base = Some(start);
            }
            (Some(Marker::Middle), Some(open)) if open.middle.is_none() => {
                open.middle = Some(start);
            }
            (
                Some(Marker::Lower),
                Some(&mut Open {
                    upper,
                    base,
                    middle: Some(middle),
                }),
            ) => {
                self.open = None;
                if self.found.len() < MOST {
                    self.found.push(Conflict {
                        upper,
                        base,
                        middle,
                        lower: start,
                    });
                } else {
                    self.more = true;
                }
            }
            _ => {}
        }
    }
}

/// The whole conflicts of `text`, read from its first line: for a thread, never the UI's.
pub fn scan(text: &Rope) -> Vec<Conflict> {
    let mut reader = Reader::new();
    for chunk in text.chunks_in_range(0..text.len()) {
        reader.push(chunk);
    }
    reader.finish();
    reader.into_found()
}

/// The first [`HEAD`] bytes of the line that starts at `offset`, or fewer at the text's end.
fn head(text: &Rope, offset: usize, out: &mut [u8; HEAD]) -> usize {
    let end = text.clip_offset((offset + HEAD).min(text.len()), Bias::Left);
    let mut len = 0;
    for chunk in text.chunks_in_range(offset..end) {
        let bytes = chunk.as_bytes();
        out[len..len + bytes.len()].copy_from_slice(bytes);
        len += bytes.len();
    }
    len
}

/// Whether `offset` starts a line of `text` that is `marker`.
pub(crate) fn is_marker_at(text: &Rope, offset: usize, marker: Marker) -> bool {
    if offset > text.len() || text.offset_to_point(offset).column != 0 {
        return false;
    }
    let mut bytes = [0; HEAD];
    let len = head(text, offset, &mut bytes);
    self::marker(&bytes[..len]) == Some(marker)
}

/// Whether `conflict`'s markers are still its markers in `text`, in order: an edit may have
/// taken one out, or made it some other line.
pub fn holds(text: &Rope, conflict: &Conflict) -> bool {
    let mut last = None;
    conflict.markers().all(|(offset, marker)| {
        let after = last.is_none_or(|last| offset > last);
        last = Some(offset);
        after && is_marker_at(text, offset, marker)
    })
}

/// The start of the line after the one `offset` is on, or the text's end.
fn next_line(text: &Rope, offset: usize) -> usize {
    let row = text.offset_to_point(offset).row;
    if row >= text.max_point().row {
        text.len()
    } else {
        text.line_start(row + 1)
    }
}

/// A conflict's parts in `text`, as byte ranges: each side's lines, with their breaks, and the
/// whole conflict from its upper marker through its lower marker's line break.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sides {
    pub upper: Range<usize>,
    pub base: Option<Range<usize>>,
    pub lower: Range<usize>,
    pub whole: Range<usize>,
}

/// `conflict`'s parts in `text`, which it [`holds`] in.
pub fn sides(text: &Rope, conflict: &Conflict) -> Sides {
    let upper = next_line(text, conflict.upper)..conflict.base.unwrap_or(conflict.middle);
    let base = (conflict.base).map(|base| next_line(text, base)..conflict.middle);
    Sides {
        upper,
        base,
        lower: next_line(text, conflict.middle)..conflict.lower,
        whole: conflict.upper..next_line(text, conflict.lower),
    }
}

/// What a keep puts in a conflict's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Upper,
    Base,
    Lower,
    /// Upper, base and lower, in that order, with no marker.
    All,
}

impl Keep {
    /// What the echo area calls it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Upper => "upper side",
            Self::Base => "base",
            Self::Lower => "lower side",
            Self::All => "three sides",
        }
    }
}

/// The text `keep` puts in place of `conflict`'s whole in `text`: `None` for the base of a
/// conflict that has none.
pub fn kept(text: &Rope, conflict: &Conflict, keep: Keep) -> Option<String> {
    let sides = sides(text, conflict);
    let ranges: Vec<Range<usize>> = match keep {
        Keep::Upper => vec![sides.upper],
        Keep::Base => vec![sides.base?],
        Keep::Lower => vec![sides.lower],
        Keep::All => [Some(sides.upper), sides.base, Some(sides.lower)]
            .into_iter()
            .flatten()
            .collect(),
    };
    let mut out = String::new();
    for range in ranges {
        out.extend(text.chunks_in_range(range));
    }
    Some(out)
}

/// Which side of `conflict` the offset `at` is on: `None` on a marker's line.
pub fn side_at(text: &Rope, conflict: &Conflict, at: usize) -> Option<Keep> {
    let sides = sides(text, conflict);
    let within = |range: &Range<usize>| range.start <= at && at < range.end;
    if within(&sides.upper) {
        Some(Keep::Upper)
    } else if sides.base.as_ref().is_some_and(within) {
        Some(Keep::Base)
    } else if within(&sides.lower) {
        Some(Keep::Lower)
    } else {
        None
    }
}

/// The text that joins `first` and the `next` conflict after it into one: the lines between
/// them go into each side. `None` when one has a base and the other none.
pub fn combined(text: &Rope, first: &Conflict, next: &Conflict) -> Option<String> {
    if first.base.is_some() != next.base.is_some() {
        return None;
    }
    let (a, b) = (sides(text, first), sides(text, next));
    let between = a.whole.end..next.upper;
    let piece = |range: Range<usize>| text.chunks_in_range(range).collect::<String>();
    let mut out = piece(first.upper..a.upper.start);
    let side = |own: Range<usize>, theirs: Range<usize>, out: &mut String| {
        out.push_str(&piece(own));
        out.push_str(&piece(between.clone()));
        out.push_str(&piece(theirs));
    };
    side(a.upper, b.upper, &mut out);
    if let (Some(base), Some(other), Some(marker)) = (a.base, b.base, first.base) {
        out.push_str(&piece(marker..base.start));
        side(base, other, &mut out);
    }
    out.push_str(&piece(first.middle..a.lower.start));
    side(a.lower, b.lower, &mut out);
    out.push_str(&piece(next.lower..b.whole.end));
    Some(out)
}

/// The index in `list`, which is in order, of the conflict `at` is in, from its upper marker's
/// line start to its lower marker's line end, among those that [`holds`] in `text`.
pub fn at(text: &Rope, list: &[Conflict], at: usize) -> Option<usize> {
    let after = list.partition_point(|conflict| conflict.upper <= at);
    let index = after.checked_sub(1)?;
    let conflict = &list[index];
    let end = next_line(text, conflict.lower);
    (at < end || (at == end && end == text.len()))
        .then_some(index)
        .filter(|&index| holds(text, &list[index]))
}

/// The upper marker `n` conflicts after `from` (before it if `n` is negative) among those of
/// `list` that [`holds`] in `text`: back, the one `from` is in counts first unless `from` is at
/// its start. As far as there are, and whether it went all the way.
pub fn step(text: &Rope, list: &[Conflict], from: usize, n: isize) -> (Option<usize>, bool) {
    let mut to = None;
    let mut cursor = from;
    for _ in 0..n.unsigned_abs() {
        let found = if n > 0 {
            let first = list.partition_point(|conflict| conflict.upper <= cursor);
            list[first..].iter().find(|conflict| holds(text, conflict))
        } else {
            let before = list.partition_point(|conflict| conflict.upper < cursor);
            list[..before]
                .iter()
                .rev()
                .find(|conflict| holds(text, conflict))
        };
        let Some(conflict) = found else {
            return (to, false);
        };
        cursor = conflict.upper;
        to = Some(cursor);
    }
    (to, true)
}

#[cfg(test)]
mod tests;
