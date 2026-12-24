//! A plan's text as rows, and which of its bytes each stretch of them shows (ADR 0353, "A plan").
//!
//! Must not depend on: the app, the editor, the syntax threads or the theme; a pure function of what a
//! plan's request says and a [`Look`].
//!
//! - Its lines are a reply's (`shown`), with every word of them. Columns 0 and 1 are oso's, as in any
//!   request's block: a line of the plan's starts after two spaces, and one of oso's words at column 0.
//! - A stretch shows bytes of the plan as they are, or stands for some: a bullet for a `- `, a table
//!   between rules for all of its lines. What else is drawn is oso's own and says nothing of the plan's.
//! - A stretch that stands for bytes shows them once all of it was read, and one that shows them as they
//!   are, just those that were. A mark that nothing stands for goes with the text on both its sides.
//! - A plan with a carriage return is drawn as written, so that each shows, as in a call's block.

use std::ops::Range;

use super::{Asked, Look};
use crate::sessions::native::render::{Face, Rendered, break_face};
use crate::sessions::native::request::body::{BASE, joins, unended};
use crate::sessions::native::shown::{Of, Piece, table_width, walk_every};

/// What stands before a line of the plan's.
const INDENT: &str = "  ";
/// Oso's words under a plan that its request cut.
const CUT: &str = "(the request cut it)";
/// Oso's words over the other fields of its request.
const OTHERS: &str = "Its request also gives, beside the plan:";

/// Bytes of the text drawn, and those of the plan that they show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stretch {
    pub(super) drawn: Range<usize>,
    pub(super) plan: Range<usize>,
    /// They are the plan's, byte for byte.
    pub(super) same: bool,
}

/// A plan as drawn. Where it is in the plan counts the bytes of its other fields after those of the plan
/// and a line break.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Drawn {
    pub(super) out: Rendered,
    /// In order, in the text drawn and in the plan, and none empty in either.
    pub(super) stretches: Vec<Stretch>,
    /// The bytes of the plan and its other fields.
    len: usize,
    /// A table is among its lines, whose box goes by the width.
    tables: bool,
}

impl Drawn {
    /// What `asked` says, in `look`.
    pub(super) fn new(asked: &Asked, look: Look) -> Self {
        let plan = asked.plan.as_str();
        let mut drawn = Self::default();
        if !look.written && !plan.contains('\r') {
            let width = table_width(0, look.width);
            walk_every(plan, width, |pieces, of| {
                drawn.tables |= of.table.is_some();
                drawn.line(plan, pieces, &of);
            });
        }
        // One of marks alone may draw nothing of itself.
        if drawn.stretches.is_empty() {
            drawn = Self::default();
            drawn.written(plan);
        }
        drawn.len = plan.len();
        if asked.cut {
            drawn.says(CUT);
        }
        if let Some((others, _)) = &asked.others {
            drawn.says(OTHERS);
            let (at, from) = (drawn.out.text.len(), plan.len() + 1);
            let faces = others.faces.iter();
            let moved = faces.map(|(range, face)| (at + range.start..at + range.end, *face));
            drawn.out.faces.extend(moved);
            drawn.put(&others.text, None, Some(from));
            drawn.len = from + others.text.len();
        }
        drawn.end()
    }

    /// Whether it is another drawn for `width` than for `before`, in the same look.
    pub(super) fn differs(&self, before: usize, width: usize) -> bool {
        self.tables && table_width(0, before) != table_width(0, width)
    }

    /// The byte of the plan that byte `at` of the text drawn shows, or the next one shown.
    pub(super) fn byte_at(&self, at: usize) -> usize {
        let next = self.stretches.partition_point(|s| s.drawn.end <= at);
        match self.stretches.get(next) {
            Some(s) if s.same => s.plan.start + at.saturating_sub(s.drawn.start),
            Some(s) => s.plan.start,
            None => self.len,
        }
    }

    /// Where the line of the text drawn starts that shows byte `byte` of the plan.
    pub(super) fn line_of(&self, byte: usize) -> usize {
        let next = self.stretches.partition_point(|s| s.plan.end <= byte);
        let at = match self.stretches.get(next) {
            Some(s) if s.same => s.drawn.start + byte.saturating_sub(s.plan.start),
            Some(s) => s.drawn.start,
            None => self.out.text.len(),
        };
        self.out.text.as_bytes()[..at]
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |broken| broken + 1)
    }

    /// Where the row starts that byte `at` of the text drawn is in, if only oso's own is before it there;
    /// else `at`.
    pub(super) fn row_or(&self, at: usize) -> usize {
        let start = (self.out.text.as_bytes()[..at].iter())
            .rposition(|b| *b == b'\n')
            .map_or(0, |broken| broken + 1);
        let next = self.stretches.partition_point(|s| s.drawn.end <= start);
        let shown = (self.stretches.get(next)).is_some_and(|s| s.drawn.start < at);
        if shown { at } else { start }
    }

    /// The plan as it is written.
    fn written(&mut self, plan: &str) {
        let mut from = 0;
        for line in plan.split('\n') {
            // What follows the last break is a line only if it holds something, or is all there is.
            if from > 0 && from == plan.len() {
                break;
            }
            self.lead(line);
            self.put(line, None, Some(from));
            if line.trim_end_matches(' ').ends_with('\r') {
                // So that the display shows it as it shows any other.
                self.put(" ", None, None);
            }
            from += line.len();
            let broken = (from < plan.len()).then_some(from);
            self.put("\n", Some(Face::RequestBody), broken);
            from += 1;
        }
    }

    /// A line of `plan` as `shown` draws it, `of` some of its bytes.
    fn line(&mut self, plan: &str, pieces: &[Piece<'_>], of: &Of) {
        let start = self.out.text.len();
        let first = pieces.iter().find(|piece| !piece.text.is_empty());
        self.lead(first.map_or("", |piece| piece.text));
        // Where the plan was shown to on this line, and what was put since.
        let (mut at, mut put) = (of.bytes.start, None);
        let mut any = false;
        for piece in pieces.iter().filter(|piece| !piece.text.is_empty()) {
            let here = self.out.text.len();
            if let Some(from) = piece.from {
                let marks = put.take().unwrap_or(here)..here;
                self.stands(marks, at..from);
                at = from + piece.text.len();
                any = true;
            } else {
                put.get_or_insert(here);
            }
            self.put(piece.text, piece.style.map(Face::Reply), piece.from);
        }
        let broken = plan[of.bytes.clone()].ends_with('\n');
        let end = of.bytes.end - usize::from(broken);
        if first.is_some() && !any {
            // Of oso's signs alone: a rule, or a line of a table's box, which is for all of its lines.
            self.put("\n", Some(Face::RequestBody), None);
            self.stands(start..self.out.text.len(), of.bytes.clone());
            return;
        }
        if let Some(put) = put {
            self.stands(put..self.out.text.len(), at..end);
        }
        let face = break_face(pieces).unwrap_or(Face::RequestBody);
        self.put("\n", Some(face), broken.then_some(end));
    }

    /// What stands before `text`, a line's: spaces, unless it is empty, and what a mark that would join
    /// them goes on.
    fn lead(&mut self, text: &str) {
        if !text.is_empty() {
            self.put(INDENT, Some(Face::RequestBody), None);
        }
        if joins(text.trim_start_matches(BASE)) {
            self.put(BASE, None, None);
        }
    }

    /// A line of oso's words.
    fn says(&mut self, words: &str) {
        self.put(words, Some(Face::RequestBody), None);
        self.put("\n", Some(Face::RequestBody), None);
    }

    /// Puts `text` in `face`: the plan's from byte `from` on, or oso's.
    fn put(&mut self, text: &str, face: Option<Face>, from: Option<usize>) {
        let start = self.out.text.len();
        self.out.put(text, face);
        let drawn = start..self.out.text.len();
        let Some(from) = from.filter(|_| !text.is_empty()) else {
            return;
        };
        let plan = from..from + text.len();
        match self.stretches.last_mut() {
            Some(last)
                if last.same && last.drawn.end == drawn.start && last.plan.end == plan.start =>
            {
                last.drawn.end = drawn.end;
                last.plan.end = plan.end;
            }
            _ => self.stretches.push(Stretch {
                drawn,
                plan,
                same: true,
            }),
        }
    }

    /// `drawn` stands for the bytes `plan`, if there are any of both.
    fn stands(&mut self, drawn: Range<usize>, plan: Range<usize>) {
        if drawn.is_empty() || plan.is_empty() {
            return;
        }
        match self.stretches.last_mut() {
            // The next line of a table's box.
            Some(last) if !last.same && last.plan == plan => last.drawn.end = drawn.end,
            _ => self.stretches.push(Stretch {
                drawn,
                plan,
                same: false,
            }),
        }
    }

    /// Itself, its last row the last of its text, as any block's.
    fn end(mut self) -> Self {
        if self.out.text.is_empty() {
            self.out.put("\n", Some(Face::RequestBody));
        }
        self.out = unended(self.out);
        let len = self.out.text.len();
        if let Some(last) = self.stretches.last_mut() {
            let past = last.drawn.end.saturating_sub(len);
            last.drawn.end -= past;
            if last.same {
                last.plan.end -= past;
            }
        }
        self.stretches.retain(|stretch| !stretch.drawn.is_empty());
        self
    }

    /// The plan's bytes that `rows` show, ranges of the text drawn, in order and apart.
    pub(super) fn bytes_of(&self, rows: &[Range<usize>]) -> Vec<Range<usize>> {
        let mut shown = Vec::new();
        // Whether what was shown last ends where its stretch does, and that stretch's end in the plan.
        let mut to = Some(0);
        let mut rows = rows.iter().peekable();
        for Stretch { drawn, plan, same } in &self.stretches {
            let mut ends = None;
            while let Some(row) = rows.peek() {
                let (start, end) = (row.start.max(drawn.start), row.end.min(drawn.end));
                if start < end && (*same || (start..end) == *drawn) {
                    let mut bytes = plan.clone();
                    if *same {
                        bytes =
                            plan.start + (start - drawn.start)..plan.start + (end - drawn.start);
                    }
                    if start == drawn.start
                        && let Some(to) = to
                    {
                        // The marks between two stretches that were both read up to there.
                        bytes.start = to;
                    }
                    ends = (end == drawn.end).then_some(plan.end);
                    add(&mut shown, bytes);
                }
                if row.end > drawn.end {
                    break;
                }
                rows.next();
            }
            to = ends;
        }
        if let (Some(to), false) = (to, self.stretches.is_empty()) {
            add(&mut shown, to..self.len);
        }
        shown
    }

    /// What of the text drawn shows the plan's `bytes`, in order and apart: ranges of it, those of oso's
    /// own among them, which hold nothing to read. None where nothing drawn is the plan's, as of an empty
    /// one: its row is to be read as any is.
    pub(super) fn rows_of(&self, bytes: &[Range<usize>]) -> Vec<Range<usize>> {
        let mut read = Vec::new();
        if self.stretches.is_empty() {
            return read;
        }
        let mut at = 0;
        for Stretch { drawn, plan, same } in &self.stretches {
            add(&mut read, at..drawn.start);
            at = drawn.end;
            let first = bytes.partition_point(|bytes| bytes.end <= plan.start);
            for bytes in bytes[first..].iter().take_while(|b| b.start < plan.end) {
                let (start, end) = (bytes.start.max(plan.start), bytes.end.min(plan.end));
                if *same {
                    let of = |at: usize| drawn.start + (at - plan.start);
                    add(&mut read, of(start)..of(end));
                } else if (start..end) == *plan {
                    add(&mut read, drawn.clone());
                }
            }
        }
        add(&mut read, at..self.out.text.len());
        read
    }
}

/// Puts `bytes` after `ranges`, one with the last where they meet.
fn add(ranges: &mut Vec<Range<usize>>, bytes: Range<usize>) {
    if bytes.is_empty() {
        return;
    }
    match ranges.last_mut() {
        Some(last) if last.end >= bytes.start => last.end = last.end.max(bytes.end),
        _ => ranges.push(bytes),
    }
}
