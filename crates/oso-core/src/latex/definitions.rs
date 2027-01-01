//! What an outline lists of LaTeX: its sections, by their titles.
//!
//! Must not depend on: anything but the reader's own types.

use std::ops::Range;

use super::{State, Token};

/// A section, in the offsets of the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    /// From its command to the next one of its kind or a wider one, or to `\end{document}`.
    pub range: Range<usize>,
    /// Its title, with no braces.
    pub name: Range<usize>,
    /// How deep its kind is: 0 is a part.
    pub level: u8,
    /// Its title is still being read.
    pub titling: bool,
}

impl State {
    /// Reads `line`, which starts at the offset `start`, as [`Self::read`] does, and keeps in `open` the sections it
    /// is in, the widest first: at most one of each kind. Gives `defined` each that ends before the line's end.
    pub fn read_definitions(
        &mut self,
        (start, line): (usize, &str),
        open: &mut Vec<Definition>,
        mut defined: impl FnMut(Definition),
    ) {
        // Where the `\end` just before starts.
        let mut ends = None;
        // One that ends in the line it starts on goes as far as what ends it.
        let ended = |mut one: Definition, at: usize| {
            if one.range.end > start {
                one.range.end = at;
            }
            one
        };
        self.read(line, |range, token| {
            let at = start + range.start..start + range.end;
            match token {
                Token::Section(level) => {
                    while let Some(one) = open.pop_if(|one| one.level >= level) {
                        defined(ended(one, at.start));
                    }
                    open.push(Definition {
                        range: at.clone(),
                        name: at.end..at.end,
                        level,
                        titling: false,
                    });
                }
                Token::TitleStart => {
                    if let Some(last) = open.last_mut() {
                        (last.name, last.titling) = (at.end..at.end, true);
                    }
                }
                Token::TitleEnd => {
                    if let Some(last) = open.last_mut() {
                        (last.name.end, last.titling) = (at.start.max(last.name.start), false);
                        last.range.end = at.end;
                    }
                }
                _ => match open.last_mut().filter(|last| last.titling) {
                    Some(last) => (last.name.end, last.range.end) = (at.end, at.end),
                    None if token == Token::Environment && &line[range] == "document" => {
                        if let Some(end) = ends {
                            for one in open.drain(..).rev() {
                                defined(ended(one, end));
                            }
                        }
                    }
                    None => {}
                },
            }
            ends = (token == Token::End).then_some(at.start);
        });
        // What a section holds is text too, which comes as no piece: it goes on to the line's end. A blank line ends a
        // title.
        let end = start + line.trim_end().len();
        for one in open {
            one.range.end = one.range.end.max(end).max(one.name.end);
            one.titling &= self.title > 0;
        }
    }
}
