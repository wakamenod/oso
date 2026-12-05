//! Reading a rope's lines forward from an offset, with their offsets, into a buffer the caller
//! keeps, so that the parser reads each line in one piece whatever chunks it spans.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.

use crate::rope::{Chunks, Rope};

/// Where one line lies in the rope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Line {
    /// The offset of its first byte.
    pub start: usize,
    /// The offset after its last byte, before its line break.
    pub end: usize,
    /// The offset of the next line's first byte: past the line break, or the end of the text.
    pub next: usize,
}

/// Reads lines forward from a line's start.
pub(super) struct Reader<'a> {
    chunks: Chunks<'a>,
    /// The unread part of the current chunk.
    rest: &'a str,
    /// The offset of `rest`'s first byte.
    at: usize,
    /// Whether the line after the last line break has been read.
    done: bool,
    /// The bytes read, for the tests' count of work.
    pub read: usize,
}

impl<'a> Reader<'a> {
    /// Reads from `start`, which the caller gives at a line's start.
    pub fn new(rope: &'a Rope, start: usize) -> Self {
        Self {
            chunks: rope.chunks_in_range(start..rope.len()),
            rest: "",
            at: start.min(rope.len()),
            done: false,
            read: 0,
        }
    }

    /// The start of the next line to read, or none past the last line.
    pub fn at(&self) -> Option<usize> {
        (!self.done).then_some(self.at)
    }

    /// The next line, its text put in `text` without its line break; none past the last line.
    /// A text that ends with a line break ends with an empty line, as [`Rope::line_count`]
    /// counts.
    pub fn next(&mut self, text: &mut String) -> Option<Line> {
        if self.done {
            return None;
        }
        text.clear();
        let start = self.at;
        loop {
            if let Some(index) = self.rest.find('\n') {
                text.push_str(&self.rest[..index]);
                self.rest = &self.rest[index + 1..];
                self.at += index + 1;
                self.read += index + 1;
                let mut end = self.at - 1;
                if text.ends_with('\r') {
                    text.pop();
                    end -= 1;
                }
                return Some(Line {
                    start,
                    end,
                    next: self.at,
                });
            }
            text.push_str(self.rest);
            self.at += self.rest.len();
            self.read += self.rest.len();
            self.rest = "";
            match self.chunks.next() {
                Some(chunk) => self.rest = chunk,
                None => {
                    self.done = true;
                    // A lone `\r` at the end of the text is no line break.
                    return Some(Line {
                        start,
                        end: self.at,
                        next: self.at,
                    });
                }
            }
        }
    }
}
