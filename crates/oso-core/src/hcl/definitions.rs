//! What an outline lists of HCL: its blocks with their labels, `resource "aws_instance" "web"`, at the outer level.
//!
//! Must not depend on: anything but the reader's own types.

use std::ops::Range;

use super::{State, Token};

/// A block, in the offsets of the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    /// From its word to its `}`, or to the last piece read while it is open.
    pub range: Range<usize>,
    /// Its word and its labels.
    pub name: Range<usize>,
}

impl State {
    /// Reads `line`, which starts at the offset `start`, as [`Self::read`] does, and keeps in `open` the block it
    /// is in, if any. Gives `defined` each that ends in the line.
    pub fn read_definitions(
        &mut self,
        (start, line): (usize, &str),
        open: &mut Vec<Definition>,
        mut defined: impl FnMut(Definition),
    ) {
        let mut depth = self.depth;
        self.read(line, |range, token| {
            let at = start + range.start..start + range.end;
            match token {
                Token::Open(inside) => depth = inside.saturating_add(1),
                Token::Close(inside) => {
                    depth = inside;
                    if let Some(mut last) = open.pop_if(|_| inside == 0) {
                        last.range.end = at.end;
                        defined(last);
                    }
                }
                Token::Block if depth == 0 => {
                    // One whose `}` never came ends before the next.
                    open.drain(..).for_each(&mut defined);
                    open.push(Definition {
                        range: at.clone(),
                        name: at,
                    });
                }
                Token::Label if depth == 0 => {
                    if let Some(last) = open.last_mut() {
                        last.name.end = at.end;
                        last.range.end = at.end;
                    }
                }
                _ => {}
            }
        });
    }
}
