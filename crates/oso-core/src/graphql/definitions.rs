//! What an outline lists of GraphQL: its definitions by their names, and the words of those that have none.
//!
//! Must not depend on: anything but the reader's own types.

use std::ops::Range;

use super::{State, Token};

/// A definition, in the offsets of the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    /// From its word to its `}`, or to the last piece before the next one.
    pub range: Range<usize>,
    /// From its word to its name: `type User`, `query`, `extend type User`.
    pub name: Range<usize>,
}

impl State {
    /// Reads `line`, which starts at the offset `start`, as [`Self::read`] does, and keeps in `open` the definition
    /// it is in, if any. Gives `defined` each that ends in the line.
    pub fn read_definitions(
        &mut self,
        (start, line): (usize, &str),
        open: &mut Vec<Definition>,
        mut defined: impl FnMut(Definition),
    ) {
        // The word before, of `extend type`.
        let mut word = false;
        self.read(line, |range, token| {
            let at = start + range.start..start + range.end;
            match token {
                Token::Definition if !word => {
                    // One with no braces, as a scalar, ends before the next.
                    open.drain(..).for_each(&mut defined);
                    open.push(Definition {
                        range: at.clone(),
                        name: at,
                    });
                }
                Token::Definition | Token::Defined => {
                    if let Some(last) = open.last_mut() {
                        last.name.end = at.end;
                        last.range.end = at.end;
                    }
                }
                // A description of the next one is no part of this one.
                Token::Comment | Token::String => {}
                Token::Close(0) if line.as_bytes().get(range.start) == Some(&b'}') => {
                    if let Some(mut last) = open.pop() {
                        last.range.end = at.end;
                        defined(last);
                    }
                }
                _ => {
                    if let Some(last) = open.last_mut() {
                        last.range.end = at.end;
                    }
                }
            }
            word = token == Token::Definition;
        });
    }
}
