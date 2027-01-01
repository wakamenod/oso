//! What an outline lists of Perl: packages and classes, named `sub`s and methods, and POD's headings.
//!
//! Must not depend on: anything but the reader's own types.

use std::ops::Range;

use super::{State, Token};

/// What a definition is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Package,
    Sub,
    /// A POD heading, which holds the text under it.
    Heading(u8),
}

/// What is read of a definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// Its name came, and no `{` nor `;` yet.
    Head,
    Braces,
    /// A `package NAME;`, which lasts to the next one.
    Rest,
}

/// A definition, in the offsets of the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    /// From its word to its end, or to the last piece read while it is open.
    pub range: Range<usize>,
    pub name: Range<usize>,
    pub kind: Kind,
    /// How many `{` it is in.
    depth: u32,
    part: Part,
}

impl Definition {
    /// What it is, whether its head is read, and how deep it stands: what reading on from it depends on.
    pub fn read_so_far(&self) -> (Kind, bool, u32) {
        (self.kind, self.part != Part::Head, self.depth)
    }
}

/// The most definitions in one another that are followed.
const MOST_OPEN: usize = 8;

impl State {
    /// Reads `line`, which starts at the offset `start`, as [`Self::read`] does, and follows in `open` the definitions it
    /// is in, the outermost first. Gives `defined` each that ends in the line.
    pub fn read_definitions(
        &mut self,
        (start, line): (usize, &str),
        open: &mut Vec<Definition>,
        mut defined: impl FnMut(Definition),
    ) {
        let mut depth = self.depth;
        let mut word = start;
        self.read(line, |range, token| {
            let at = start + range.start..start + range.end;
            let text = &line[range];
            if !matches!(token, Token::Pod)
                && let Some(heading) = open.pop_if(|last| matches!(last.kind, Kind::Heading(_)))
            {
                defined(heading);
            }
            let kind = match token {
                Token::Definition => {
                    word = at.start;
                    return;
                }
                Token::Defined => Kind::Sub,
                Token::Package => Kind::Package,
                Token::Heading(level) => Kind::Heading(level),
                Token::Open(inside) if text == "{" => {
                    if let Some(last) = open.last_mut()
                        && last.part == Part::Head
                    {
                        last.part = Part::Braces;
                    }
                    depth = inside.saturating_add(1);
                    return extend(open, at.end);
                }
                Token::Close(inside) if text == "}" => {
                    depth = inside;
                    extend(open, at.end);
                    while let Some(last) =
                        open.pop_if(|last| last.part != Part::Rest && last.depth >= inside)
                    {
                        defined(last);
                    }
                    return;
                }
                Token::Sign if text == ";" => {
                    extend(open, at.end);
                    if let Some(last) = open.pop_if(|last| last.part == Part::Head) {
                        match last.kind {
                            Kind::Package => open.push(Definition {
                                part: Part::Rest,
                                ..last
                            }),
                            _ => defined(last),
                        }
                    }
                    return;
                }
                Token::Comment => return,
                Token::Pod => {
                    if let Some(last) = open.last_mut()
                        && matches!(last.kind, Kind::Heading(_))
                    {
                        last.range.end = at.end;
                    }
                    return;
                }
                _ => return extend(open, at.end),
            };
            if matches!(kind, Kind::Heading(_)) {
                word = start;
            }
            begin(
                open,
                Definition {
                    range: word..at.end,
                    name: at,
                    kind,
                    depth,
                    part: Part::Head,
                },
                &mut defined,
            );
        });
    }
}

/// Opens `new`, after what ends before it: a package before the next, and a `sub` whose `}` never came.
fn begin(open: &mut Vec<Definition>, new: Definition, mut defined: impl FnMut(Definition)) {
    let ends = |last: &mut Definition| match new.kind {
        Kind::Package => last.depth >= new.depth,
        Kind::Sub => last.part != Part::Rest && last.depth >= new.depth,
        Kind::Heading(_) => false,
    };
    while let Some(last) = open.pop_if(ends) {
        defined(last);
    }
    if open.len() < MOST_OPEN {
        open.push(new);
    }
}

/// Takes the definitions open to `end`.
fn extend(open: &mut [Definition], end: usize) {
    for one in open {
        one.range.end = end;
    }
}
