//! Where a definition starts and ends, and its name, from the pieces the reader gives.
//!
//! Must not depend on: anything but the reader's own types.
//!
//! - A definition is a statement that starts with `CREATE`, outside any other. It ends at what
//!   ends the statement, or with the text's last piece that is no comment.
//! - It says what it makes, and that is not one of [`Defines::Other`].

use std::ops::Range;

use super::{Defines, State, Token};

/// A definition, in the offsets of the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    /// From its `CREATE` to what ends its statement; to its last piece while it is open.
    pub range: Range<usize>,
    /// Its name, with its schema's; empty, at its start, where it has none.
    pub name: Range<usize>,
    pub defines: Defines,
    /// Whether the next line may go on with its name, as one in quotes does over lines.
    name_goes_on: bool,
}

impl Definition {
    fn new(create: Range<usize>) -> Self {
        Self {
            name: create.start..create.start,
            range: create,
            defines: Defines::Other,
            name_goes_on: false,
        }
    }

    /// It, if it is one to list.
    pub fn listed(self) -> Option<Self> {
        (self.defines != Defines::Other).then_some(self)
    }

    /// What it is, as far as it was read, with all that the reader goes on from.
    pub fn read_so_far(&self) -> (Defines, bool) {
        (self.defines, self.name_goes_on)
    }

    /// Takes the piece `range` of its statement.
    fn take(&mut self, range: Range<usize>, token: Token) {
        match token {
            // The first says what it makes; the body may hold others.
            Token::Defines(defines) if self.defines == Defines::Other && self.name.is_empty() => {
                self.defines = defines;
            }
            Token::DefinitionName if self.name.is_empty() => self.name = range.clone(),
            // `a.b`: a part right after the dot after the name.
            Token::DefinitionName if range.start == self.name.end + 1 => {
                self.name.end = range.end;
            }
            _ => {}
        }
        self.range.end = range.end;
    }
}

impl State {
    /// Reads `line`, which starts at the offset `start`, as [`Self::read`] does, and follows in
    /// `open` the definition it is in, none at a text's start. Gives `piece` each piece, and
    /// `defined` each definition that ends in the line.
    pub fn read_definitions(
        &mut self,
        (start, line): (usize, &str),
        open: &mut Option<Definition>,
        mut piece: impl FnMut(Range<usize>, Token),
        mut defined: impl FnMut(Definition),
    ) {
        let mut outside = self.between_statements();
        self.read(line, |range, token| {
            let range = range.start + start..range.end + start;
            piece(range.clone(), token);
            match token {
                Token::Comment | Token::Data => {}
                Token::Create if outside => {
                    outside = false;
                    *open = Some(Definition::new(range));
                }
                Token::Terminator | Token::Directive => {
                    outside = true;
                    if let Some(mut ended) = open.take() {
                        if token == Token::Terminator {
                            ended.range.end = range.end;
                        }
                        ended.listed().into_iter().for_each(&mut defined);
                    }
                }
                _ => {
                    outside = false;
                    if let Some(open) = open {
                        open.take(range, token);
                    }
                }
            }
        });
        if let Some(open) = open {
            // As `take` joins the parts: right after the line break.
            open.name_goes_on = !open.name.is_empty() && open.name.end + 1 == start + line.len();
        }
    }
}
