//! Reads a Markdown buffer's lines as markdown-mode reads them for its headings and fenced
//! code (ADR 0246, PR 7): a level-1 heading is `#` and a blank at a line's start, or a line
//! whose next line is `=` alone; a fence is three or more backticks or tildes after blanks.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state.
//!
//! - It reads a line's first bytes and goes on to its break a word at a time once nothing more
//!   of it counts, as Org's heading index does, so a pass over a buffer is about a `memchr`.
//! - Whether a line's code is a fence's is not read here: the lines' runs say how each fence
//!   line moves from one state to another, and the index sums them ([`super::Fence::step`]).

use super::{Fence, LONGEST, Line};
use crate::rope::Rope;

/// The bytes of a line kept past its leading blanks: a fence's marks and the first word of
/// its info string. A longer line is read as far as them.
pub(super) const HEAD: usize = 256;

/// The runs of the lines of `rope` from `from`, a line's start, to `to`, a line's start or the
/// text's end. The line at `to` is read too, as the line after the last, for its underline.
pub(super) fn lines(rope: &Rope, from: usize, to: usize) -> Vec<Line> {
    let end = if to < rope.len() {
        let row = rope.offset_to_point(to).row;
        match row + 1 < rope.line_count() {
            true => rope.line_start(row + 1),
            false => rope.len(),
        }
    } else {
        to
    };
    let mut reader = Reader {
        to,
        ..Reader::default()
    };
    let mut at = from;
    for chunk in rope.chunks_in_range(from..end) {
        let bytes = chunk.as_bytes();
        let mut index = 0;
        while index < bytes.len() {
            if reader.settled {
                // Nothing more of the line counts: on to its break. A byte that does not
                // start a character is no line break.
                while !chunk.is_char_boundary(index) {
                    index += 1;
                }
                match chunk[index..].find('\n') {
                    Some(found) => index += found,
                    None => break,
                }
            }
            reader.read(bytes[index], at + index);
            index += 1;
        }
        at += bytes.len();
    }
    reader.finish(at)
}

/// What a line is to the headings and fences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Class {
    /// `#` and a blank at its start.
    atx: bool,
    /// It may be a heading's text over an underline: it starts with other than a blank or `-`.
    text: bool,
    /// `=` alone, at least one.
    underline: bool,
    fence: Option<Fence>,
}

/// The lines read so far, byte by byte.
#[derive(Default)]
struct Reader {
    /// Where the lines whose runs are wanted end: the line that starts there is read only as
    /// the one after the last.
    to: usize,
    /// The runs of the lines read, but the last.
    runs: Vec<Line>,
    /// The last line read, its start, length and class, whose run waits for the next line's
    /// underline.
    last: Option<(usize, usize, Class)>,
    /// Where the line being read starts, once a byte of it is read.
    start: Option<usize>,
    /// Its leading blanks, while it has only those.
    lead: usize,
    /// Its bytes past its leading blanks, at most [`HEAD`], its break left out.
    head: Vec<u8>,
    /// Whether more than [`HEAD`] bytes follow its blanks.
    more: bool,
    /// Whether its bytes are all `=` so far, a `\r` before its break aside.
    equals: bool,
    /// A `\r` read last, which a break may follow.
    return_: bool,
    /// Whether what is left of it changes nothing.
    settled: bool,
}

impl Reader {
    fn read(&mut self, byte: u8, at: usize) {
        if self.start.is_none() {
            self.start = Some(at);
            self.lead = 0;
            self.head.clear();
            self.more = false;
            self.equals = true;
            self.return_ = false;
            self.settled = false;
        }
        if byte == b'\n' {
            self.end_line(at + 1);
            return;
        }
        if std::mem::take(&mut self.return_) {
            self.equals = false;
        }
        match byte {
            b'\r' => self.return_ = true,
            b'=' => {}
            _ => self.equals = false,
        }
        if self.head.is_empty() && matches!(byte, b' ' | b'\t') {
            self.lead += 1;
            return;
        }
        if self.head.len() < HEAD {
            self.head.push(byte);
        } else {
            self.more = true;
        }
        self.settled = self.settles();
    }

    /// Whether the rest of the line can change nothing: past `#` and a byte, past a first byte
    /// that starts no fence and no underline, past the first other byte on an underline, and
    /// past [`HEAD`] bytes of a fence.
    fn settles(&self) -> bool {
        let first = self.head[0];
        match first {
            b'#' => self.lead > 0 || self.head.len() >= 2,
            b'=' => self.lead > 0 || !self.equals,
            b'`' | b'~' => self.more,
            _ => true,
        }
    }

    /// Ends the line being read at `end`.
    fn end_line(&mut self, end: usize) {
        self.settled = false;
        let Some(start) = self.start.take() else {
            return;
        };
        let mut head = self.head.as_slice();
        if !self.more {
            head = head.strip_suffix(b"\r").unwrap_or(head);
        }
        let class = Class {
            atx: self.lead == 0 && matches!(head, [b'#', b' ' | b'\t', ..]),
            text: self.lead == 0
                && head
                    .first()
                    .is_some_and(|&byte| !matches!(byte, b'-' | b'\r')),
            underline: self.lead == 0 && !head.is_empty() && self.equals && !self.more,
            fence: fence(head, self.more),
        };
        self.settle_last(class.underline);
        self.last = Some((start, end - start, class));
    }

    /// Gives the last line read its run, under the next line, an underline if `under`, unless
    /// it starts at or past `to`.
    fn settle_last(&mut self, under: bool) {
        let Some((start, bytes, class)) = self.last.take() else {
            return;
        };
        if start >= self.to {
            return;
        }
        let run = match class.fence {
            Some(fence) => Line::Fence { bytes, fence },
            None if class.atx || (class.text && under) => Line::One(bytes),
            None => Line::Gap(bytes),
        };
        super::push(&mut self.runs, run);
    }

    /// The runs of the lines that start before `to`, the last line read ending at `end`.
    fn finish(mut self, end: usize) -> Vec<Line> {
        self.end_line(end);
        self.settle_last(false);
        self.runs
    }
}

/// The fence `head`, a line past its leading blanks, is, if it is one, as markdown-mode's
/// `markdown-regex-gfm-code-block-open`, `markdown-regex-tilde-fence-begin` and the closing
/// lines `markdown-make-gfm-fence-regex` and `markdown-make-tilde-fence-regex` make: three or
/// more marks; backticks open only if the first word after them, past a `{`, has none; and
/// marks with nothing after them close a block of their mark opened with as many or fewer.
pub(super) fn fence(head: &[u8], more: bool) -> Option<Fence> {
    let mark = *head.first()?;
    if !matches!(mark, b'`' | b'~') {
        return None;
    }
    let marks = head.iter().take_while(|&&byte| byte == mark).count();
    if marks < 3 {
        return None;
    }
    let rest = &head[marks..];
    let blank = |byte: &u8| matches!(byte, b' ' | b'\t');
    let opens = mark == b'~' || {
        let word = rest
            .iter()
            .position(|byte| !blank(byte))
            .map_or(&[][..], |at| &rest[at..]);
        let word = word.strip_prefix(b"{").unwrap_or(word);
        let word = word
            .iter()
            .position(|byte| !blank(byte))
            .map_or(&[][..], |at| &word[at..]);
        let word = &word[..word.iter().position(blank).unwrap_or(word.len())];
        !word.contains(&b'`')
    };
    Some(Fence {
        tilde: mark == b'~',
        len: u8::try_from(marks.min(LONGEST)).unwrap_or(u8::MAX),
        opens,
        closes: rest.is_empty() && !more,
    })
}
