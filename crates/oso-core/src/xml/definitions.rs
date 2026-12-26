//! Which elements name themselves, and where each starts and ends, from the pieces the reader
//! gives.
//!
//! Must not depend on: anything but the reader's own types.
//!
//! - An element is named by its attribute `name`, else `id`, else `key`, whatever their prefix, if
//!   the value is on one line. A property list's own keys are named by their text.
//! - It ends with its end tag, found by how many elements are open and not by the names; one that
//!   nothing ends is as long as its start tag.
//! - Only the [`MAX_OPEN`] outermost of those open at a place are followed, so that what is kept
//!   along the text has a fixed size.

use std::ops::Range;

use super::{Names, State, Token};

/// The most named elements, one in another, that are followed.
const MAX_OPEN: usize = 8;

/// The longest name, in bytes: a longer value names nothing.
const MAX_NAME: usize = 200;

/// An element that names itself, in the offsets of the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    /// From its `<` to the end of its end tag; to its start tag's while it is open,
    /// and to what names it if that is further on.
    pub range: Range<usize>,
    /// Its name, without quotes; empty, at its start, while none was read.
    pub name: Range<usize>,
    /// What it is, as far as it was read.
    pub kind: Kind,
}

/// What an element that may name itself is, as far as it was read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kind {
    /// What names it.
    names: Names,
    /// Whether it is a property list's key, which its text names.
    is_key: bool,
    /// How many elements it is in, once its start tag has ended.
    depth: Option<u32>,
}

impl Definition {
    fn new(open: Range<usize>) -> Self {
        Self {
            name: open.start..open.start,
            range: open,
            kind: Kind::default(),
        }
    }

    /// It, if it is one to list: it has a name.
    pub fn listed(self) -> Option<Self> {
        (!self.name.is_empty()).then_some(self)
    }
}

impl State {
    /// Reads `line`, which starts at the offset `start`, as [`Self::read`] does, and follows in
    /// `open` the elements it is in that name themselves, the outermost first, and a start tag not
    /// ended yet. Gives `defined` each that ends in the line, the inner before the outer.
    pub fn read_definitions(
        &mut self,
        (start, line): (usize, &str),
        open: &mut Vec<Definition>,
        mut defined: impl FnMut(Definition),
    ) {
        // What the value that comes may do. An attribute's name and its value on two lines name
        // nothing.
        let mut next = Names::Not;
        self.read(line, |range, token| {
            let quotes = &line.as_bytes()[range.clone()];
            let range = range.start + start..range.end + start;
            match token {
                Token::Open | Token::Close => {
                    // A tag left open before this one.
                    open.pop_if(|last| last.kind.depth.is_none());
                    if token == Token::Open && open.len() < MAX_OPEN {
                        open.push(Definition::new(range));
                    }
                }
                Token::KeyName => {
                    if let Some(tag) = open.last_mut().filter(|last| last.kind.depth.is_none()) {
                        tag.kind.is_key = true;
                    }
                }
                Token::AttributeName(names) => next = names,
                Token::Value => {
                    let names = std::mem::take(&mut next);
                    if let Some(tag) = open.last_mut().filter(|last| last.kind.depth.is_none())
                        && names > tag.kind.names
                        && let [b'"' | b'\'', name @ .., b'"' | b'\''] = quotes
                        && (1..=MAX_NAME).contains(&name.len())
                    {
                        tag.kind.names = names;
                        tag.name = range.start + 1..range.end - 1;
                        // One that nothing ends holds its name too, for an edit to move both.
                        tag.range.end = range.end;
                    }
                }
                Token::Opened(depth) => {
                    if let Some(tag) = open.last_mut().filter(|last| last.kind.depth.is_none()) {
                        tag.range.end = range.end;
                        tag.kind.depth = Some(depth);
                        if tag.name.is_empty() && !tag.kind.is_key {
                            open.pop();
                        }
                    }
                }
                Token::Text => {
                    if let Some(key) = open.last_mut()
                        && key.kind.is_key
                        && key.name.is_empty()
                        && range.len() <= MAX_NAME
                    {
                        key.range.end = range.end;
                        key.name = range;
                    }
                }
                Token::Emptied => {
                    if let Some(mut tag) = open.pop_if(|last| last.kind.depth.is_none()) {
                        tag.range.end = range.end;
                        tag.listed().into_iter().for_each(&mut defined);
                    }
                }
                Token::Closed(depth) => {
                    while let Some(mut ended) =
                        open.pop_if(|last| last.kind.depth.is_some_and(|its| its >= depth))
                    {
                        ended.range.end = range.end;
                        ended.listed().into_iter().for_each(&mut defined);
                    }
                }
                _ => {}
            }
        });
    }
}
