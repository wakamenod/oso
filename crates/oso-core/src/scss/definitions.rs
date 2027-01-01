//! What an outline lists of SCSS, and where each starts and ends, from the pieces the reader gives: mixins,
//! functions, and the rules of the two outer levels.
//!
//! Must not depend on: anything but the reader's own types.
//!
//! - A rule is named by its selector, as it stands on its first line. An at-rule with a block of rules, as
//!   `@media`, is none, and counts as no level.
//! - Only the [`MAX_OPEN`] outermost of those open at a place are followed, so that what is kept along the text
//!   has a fixed size.

use std::ops::Range;

use super::{Inside, Place, State, Token};

/// The most definitions, one in another, that are followed.
const MAX_OPEN: usize = 8;

/// The longest name, in bytes: a longer one is cut.
const MAX_NAME: usize = 200;

/// How many rules deep a rule is listed.
const RULE_LEVELS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mixin,
    Function,
    Rule,
}

/// A definition, in the offsets of the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    /// From its first piece to its `}`, or to the last piece read while it is open.
    pub range: Range<usize>,
    pub name: Range<usize>,
    pub kind: Kind,
    /// How many braces it is in.
    depth: u32,
    opened: bool,
    /// How many rules it is in.
    level: usize,
}

impl Definition {
    /// It, if it is one to list: one whose block has opened, and a rule not too deep.
    pub fn listed(self) -> Option<Self> {
        let shown = self.kind != Kind::Rule || self.level < RULE_LEVELS;
        (self.opened && shown && !self.name.is_empty()).then_some(self)
    }

    /// What it is, as far as it was read, with all that the reader goes on from.
    pub fn read_so_far(&self) -> (Kind, u32, bool, usize) {
        (self.kind, self.depth, self.opened, self.level)
    }
}

impl State {
    /// Reads `line`, which starts at the offset `start`, as [`Self::read`] does, and follows in `open` the
    /// definitions it is in, the outermost first, and one whose block has not opened yet. Gives `defined` each
    /// to list that ends in the line, the inner before the outer.
    pub fn read_definitions(
        &mut self,
        (start, line): (usize, &str),
        open: &mut Vec<Definition>,
        mut defined: impl FnMut(Definition),
    ) {
        // Whether a statement starts at the next piece.
        let mut starts = self.place == Place::Start && self.inside == Inside::Code;
        // Whether the statement at hand started on this line, so that its name may go on.
        let mut names = false;
        let mut depth = self.depth;
        let text = line.as_bytes();
        self.read(line, |range, token| {
            let at = start + range.start..start + range.end;
            match token {
                Token::Comment => return,
                Token::Open(inside) => {
                    if let Some(last) = open.last_mut().filter(|last| !last.opened) {
                        last.opened = true;
                        last.range.end = at.end;
                    }
                    depth = inside.saturating_add(1);
                    starts = true;
                    return;
                }
                Token::Close(inside) => {
                    open.pop_if(|last| !last.opened);
                    depth = inside;
                    while let Some(mut last) = open.pop_if(|last| last.depth >= inside) {
                        last.range.end = at.end;
                        last.listed().into_iter().for_each(&mut defined);
                    }
                    starts = true;
                    return;
                }
                Token::Semicolon => {
                    open.pop_if(|last| !last.opened);
                    starts = true;
                    return;
                }
                _ => {}
            }
            if !std::mem::take(&mut starts) {
                let Some(last) = open.last_mut().filter(|last| names && !last.opened) else {
                    return;
                };
                let within = at.end - last.name.start <= MAX_NAME;
                match last.kind {
                    // Without the `,` that ends a line of a list.
                    Kind::Rule if within && text[range.clone()] != *b"," => last.name.end = at.end,
                    Kind::Mixin | Kind::Function
                        if last.name.is_empty() && token == Token::Call =>
                    {
                        last.name = at;
                    }
                    _ => {}
                }
                return;
            }
            let kind = match token {
                Token::Keyword if &text[range.clone()] == b"@mixin" => Kind::Mixin,
                Token::Keyword if &text[range.clone()] == b"@function" => Kind::Function,
                Token::Keyword | Token::Property | Token::Variable | Token::Call => return,
                _ => Kind::Rule,
            };
            names = true;
            if open.len() < MAX_OPEN {
                let level = open.iter().filter(|open| open.kind == Kind::Rule).count();
                let name = if kind == Kind::Rule {
                    at.clone()
                } else {
                    at.start..at.start
                };
                open.push(Definition {
                    range: at,
                    name,
                    kind,
                    depth,
                    opened: false,
                    level,
                });
            }
        });
    }
}
