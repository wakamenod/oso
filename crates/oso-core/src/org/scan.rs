//! Finding where a block or a drawer that a line opens is closed: the first `#+end_NAME` or
//! `:END:` line after it, before the next heading and before the end of the element around
//! it, as Org looks for one. Without one the opening line is text.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! The lines after are read once, whatever is asked: each search goes on from where the last
//! one stopped and keeps every heading and closing line it passes in an index, which the later
//! searches read first. The searches are asked in the order of the lines, so the index is read
//! forward too, and a million unclosed blocks cost a million lines read.

use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::ops::Range;

use super::line::{Shape, shape};
use super::reader::Reader;
use crate::rope::Rope;

/// What closes the element a line opens.
pub(super) enum Close<'n> {
    /// `#+end_NAME`, the name ignoring ASCII case.
    Block(&'n str),
    /// `:END:`.
    Drawer,
}

/// A `#+end_NAME` line passed.
struct End {
    /// The line's start.
    line: usize,
    /// Where its name lies in the rope.
    name: Range<usize>,
    /// The next one with a name of the same hash, or `NONE`.
    next: usize,
}

const NONE: usize = usize::MAX;

/// The first and last of the ends of one hash not yet passed by the searches.
struct Chain {
    first: usize,
    last: usize,
}

/// The index of the closing lines and headings after the lines parsed.
pub(super) struct Scan<'a> {
    rope: &'a Rope,
    reader: Reader<'a>,
    text: String,
    /// The start of the next line to read: the lines before it, from where the reader last
    /// started, are in the index.
    scanned: usize,
    headings: Vec<usize>,
    heading: usize,
    drawer_ends: Vec<usize>,
    drawer_end: usize,
    ends: Vec<End>,
    chains: HashMap<u64, Chain>,
    hasher: RandomState,
    /// Entries of the index read, for the tests' count of work.
    steps: usize,
    /// The bytes read by the readers before the current one.
    read: usize,
}

impl<'a> Scan<'a> {
    /// An index that reads from `start`, a line's start.
    pub fn new(rope: &'a Rope, start: usize) -> Self {
        Self {
            rope,
            reader: Reader::new(rope, start),
            text: String::new(),
            scanned: start,
            headings: Vec::new(),
            heading: 0,
            drawer_ends: Vec::new(),
            drawer_end: 0,
            ends: Vec::new(),
            chains: HashMap::new(),
            hasher: RandomState::new(),
            steps: 0,
            read: 0,
        }
    }

    /// The work done, in bytes read and entries passed.
    pub fn work(&self) -> usize {
        self.read + self.reader.read + self.steps
    }

    /// The start of the first line from `from` that closes `close`, before the first heading
    /// from `from` and before `limit`; `from` is a line's start, and never less than in the
    /// search before.
    pub fn find(&mut self, close: &Close<'_>, from: usize, limit: usize) -> Option<usize> {
        if self.scanned < from {
            // The lines between were parsed, not indexed; no later search reads them.
            self.read += self.reader.read;
            self.reader = Reader::new(self.rope, from);
            self.scanned = from;
        }
        let hash = match close {
            Close::Block(name) => Some(self.hash(name)),
            Close::Drawer => None,
        };
        let heading = self.first_heading(from);
        let found = match (close, hash) {
            (Close::Block(name), Some(hash)) => self.first_end(hash, name, from),
            _ => self.first_drawer_end(from),
        };
        if let Some(found) = found {
            let bound = heading.unwrap_or(usize::MAX).min(limit);
            return (found < bound).then_some(found);
        }
        // Nothing indexed closes it: a heading or the limit indexed already bounds it.
        if heading.is_some() || self.scanned >= limit {
            return None;
        }
        self.read_until(close, hash, limit)
    }

    /// Reads on until a line closes `close`, a heading, `limit` or the end of the text.
    fn read_until(&mut self, close: &Close<'_>, hash: Option<u64>, limit: usize) -> Option<usize> {
        while self.scanned < limit {
            let line = self.reader.next(&mut self.text)?;
            self.scanned = line.next;
            match shape(&self.text) {
                Shape::Heading { .. } => {
                    self.headings.push(line.start);
                    return None;
                }
                Shape::DrawerEnd => {
                    self.drawer_ends.push(line.start);
                    if matches!(close, Close::Drawer) {
                        return Some(line.start);
                    }
                }
                Shape::BlockEnd { name } => {
                    let text_name = &self.text[name.clone()];
                    let end_hash = self.hash(text_name);
                    let rope_name = line.start + name.start..line.start + name.end;
                    let matched = match close {
                        Close::Block(wanted) => {
                            hash == Some(end_hash) && text_name.eq_ignore_ascii_case(wanted)
                        }
                        Close::Drawer => false,
                    };
                    self.push_end(end_hash, line.start, rope_name);
                    if matched {
                        return Some(line.start);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// The hash of `name` lowercased in ASCII, with no copy made.
    fn hash(&self, name: &str) -> u64 {
        let mut hasher = self.hasher.build_hasher();
        for byte in name.bytes() {
            hasher.write_u8(byte.to_ascii_lowercase());
        }
        hasher.write_usize(name.len());
        hasher.finish()
    }

    fn push_end(&mut self, hash: u64, line: usize, name: Range<usize>) {
        let index = self.ends.len();
        self.ends.push(End {
            line,
            name,
            next: NONE,
        });
        match self.chains.get_mut(&hash) {
            Some(chain) if chain.first != NONE => {
                self.ends[chain.last].next = index;
                chain.last = index;
            }
            Some(chain) => {
                chain.first = index;
                chain.last = index;
            }
            None => {
                self.chains.insert(
                    hash,
                    Chain {
                        first: index,
                        last: index,
                    },
                );
            }
        }
    }

    /// The first heading indexed from `from`.
    fn first_heading(&mut self, from: usize) -> Option<usize> {
        while self.headings.get(self.heading).is_some_and(|&at| at < from) {
            self.heading += 1;
            self.steps += 1;
        }
        self.headings.get(self.heading).copied()
    }

    /// The first `:END:` indexed from `from`.
    fn first_drawer_end(&mut self, from: usize) -> Option<usize> {
        while self
            .drawer_ends
            .get(self.drawer_end)
            .is_some_and(|&at| at < from)
        {
            self.drawer_end += 1;
            self.steps += 1;
        }
        self.drawer_ends.get(self.drawer_end).copied()
    }

    /// The first `#+end_NAME` indexed from `from` whose name is `name`, ignoring ASCII case.
    fn first_end(&mut self, hash: u64, name: &str, from: usize) -> Option<usize> {
        let chain = self.chains.get_mut(&hash)?;
        // Ends before `from` are never asked for again.
        while chain.first != NONE && self.ends[chain.first].line < from {
            chain.first = self.ends[chain.first].next;
            self.steps += 1;
        }
        let mut at = chain.first;
        while at != NONE {
            let end = &self.ends[at];
            self.steps += 1;
            if same_name(self.rope, end.name.clone(), name) {
                return Some(end.line);
            }
            // Another name of the same hash: as rare as a hash's collision.
            at = end.next;
        }
        None
    }
}

/// Whether the text at `range` is `name`, ignoring ASCII case.
fn same_name(rope: &Rope, range: Range<usize>, name: &str) -> bool {
    if range.len() != name.len() {
        return false;
    }
    let mut at = 0;
    for chunk in rope.chunks_in_range(range) {
        let Some(part) = name.as_bytes().get(at..at + chunk.len()) else {
            return false;
        };
        if !part.eq_ignore_ascii_case(chunk.as_bytes()) {
            return false;
        }
        at += chunk.len();
    }
    at == name.len()
}
