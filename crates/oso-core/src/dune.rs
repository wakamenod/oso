//! dune's files read line by line (ADR 0378, step 6): what each piece of a line is, where its brackets are, and
//! where the stanzas start and end, for highlighting, the outline and indentation to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one line's
//! text at a time.
//!
//! - A line is read from the [`State`] the line before left. Its size is fixed, and nothing looks past the
//!   line, so a pass costs what the text's length does.
//! - **A `(` at the line's start opens a stanza,** whatever is still open: a bracket that was forgotten spoils
//!   the stanza it is in and no more.
//! - A string goes on over lines. One that starts with `"\|` or `"\>` ends with its line. `;` starts a comment, and
//!   there is no other: `#` is a letter, as in `copy_files#`.
//! - It checks nothing: which stanzas and fields there are, dune says, and each version has more.

use std::ops::Range;

#[cfg(test)]
mod tests;

/// What a piece of a line is. Blanks, brackets and other words are given as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Comment,
    /// The first word of a stanza: `library`.
    Keyword,
    /// The first word of a list in one: `name`.
    Field,
    /// A word that starts with `:`, as `:standard`.
    Constant,
    /// `%{…}`, in a word or a string.
    Variable,
    /// A string's text on this line, with its quotes, but for the variables in it.
    String,
}

/// Where the reader is in the list it is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Next {
    /// Past the first element, or in no list.
    #[default]
    Any,
    /// The first element of a stanza comes next.
    Stanza,
    /// That of a list in one.
    List,
}

/// What a line leaves for the next: the start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// How many brackets are open.
    depth: u32,
    next: Next,
    /// Whether a string goes on.
    in_string: bool,
}

/// A part of a line as [`State::scan`] finds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Comment,
    /// `(`, and whether it opens a stanza.
    Open(bool),
    /// `)`, and how many brackets are open after it.
    Close(u32),
    Word(First),
    /// A string's part on this line.
    Text(Text),
}

/// Whether a word is the first of its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum First {
    OfStanza,
    OfList,
    No,
}

/// Which string it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Text {
    /// One that ends at its `"`.
    Quoted,
    /// One that starts with `"\|` and ends with its line.
    Block,
    /// The same with `"\>`, in which nothing is a variable.
    Raw,
}

/// How far a stanza's name was read: to the end of its first word and of the element after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Naming {
    /// Its first word comes next.
    Word,
    /// The element after that comes next, on that line or a later one.
    Element,
    /// It is in words, which end with their line, unless a string goes on.
    Words,
    /// It is in a list.
    List,
    Done,
}

/// A stanza, in the offsets of the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stanza {
    /// From its `(` to its `)`, or to its last piece that is no comment.
    pub range: Range<usize>,
    /// Its first word and what follows that: `library (name tide)`, or `lang dune 3.0`. Empty where it starts with no
    /// word.
    pub name: Range<usize>,
    naming: Naming,
}

impl Stanza {
    /// Whether its name was read whole, and else what comes next in it: with the state, all that
    /// reading on depends on.
    pub fn progress(&self) -> u8 {
        self.naming as u8
    }

    /// Takes in `part`, at `range`, of the text it is in.
    fn take(&mut self, range: &Range<usize>, part: Part) {
        if part != Part::Comment {
            self.range.end = range.end;
        }
        let naming = match (self.naming, part) {
            (Naming::Done, _) => return,
            (Naming::Words, Part::Comment) => Naming::Done,
            (naming, Part::Comment) => naming,
            (Naming::Word, Part::Word(_)) => {
                self.name.start = range.start;
                Naming::Element
            }
            (Naming::Word, _) => {
                self.naming = Naming::Done;
                return;
            }
            // A list or the stanza's end ends the words.
            (Naming::Element | Naming::Words, Part::Close(_)) | (Naming::Words, Part::Open(_)) => {
                self.naming = Naming::Done;
                return;
            }
            (Naming::Element, Part::Open(_)) => Naming::List,
            (Naming::Element | Naming::Words, _) => Naming::Words,
            (Naming::List, Part::Close(depth)) if depth <= 1 => Naming::Done,
            (Naming::List, _) => Naming::List,
        };
        if part != Part::Comment {
            self.name.end = range.end;
        }
        self.naming = naming;
    }
}

/// The text of a stanza's name, a [`Stanza::name`]'s, without the comments in it.
pub fn without_comments(name: &str) -> String {
    let mut state = State::default();
    let mut left = String::with_capacity(name.len());
    for line in name.split_inclusive('\n') {
        let mut end = line.len();
        state.scan(line, |range, part| {
            if part == Part::Comment {
                end = range.start;
            }
        });
        left.push_str(&line[..end]);
        // What the comment stood between stays apart.
        if end < line.len() {
            left.push('\n');
        }
    }
    left
}

/// Whether a word ends before `byte`.
fn ends_word(byte: u8) -> bool {
    matches!(byte, b';' | b'(' | b')' | b'"') || byte <= b' ' || byte == 0x7f
}

impl State {
    /// Whether a string goes on past the line.
    pub(crate) fn is_in_string(&self) -> bool {
        self.in_string
    }

    /// Reads `line`, one line's text with or without its line break, from this state, which it leaves as
    /// the next line's. Gives each part's bytes in the line, ascending and apart.
    pub(crate) fn scan(&mut self, line: &str, mut part: impl FnMut(Range<usize>, Part)) {
        let text = line.trim_end_matches(['\n', '\r']).as_bytes();
        let mut at = 0;
        if self.in_string {
            at = self.string(text, 0);
            if at > 0 {
                part(0..at, Part::Text(Text::Quoted));
            }
        }
        while let Some(&byte) = text.get(at) {
            let start = at;
            match byte {
                b';' => {
                    part(start..text.len(), Part::Comment);
                    return;
                }
                b'(' => {
                    let stanza = start == 0 || self.depth == 0;
                    self.depth = if stanza {
                        1
                    } else {
                        self.depth.saturating_add(1)
                    };
                    self.next = if stanza { Next::Stanza } else { Next::List };
                    at += 1;
                    part(start..at, Part::Open(stanza));
                }
                b')' => {
                    self.depth = self.depth.saturating_sub(1);
                    self.next = Next::Any;
                    at += 1;
                    part(start..at, Part::Close(self.depth));
                }
                b'"' => {
                    self.next = Next::Any;
                    let kind = match text.get(start + 1..start + 3) {
                        Some(b"\\|") => Text::Block,
                        Some(b"\\>") => Text::Raw,
                        _ => Text::Quoted,
                    };
                    at = match kind {
                        Text::Quoted => self.string(text, start + 1),
                        Text::Block | Text::Raw => text.len(),
                    };
                    part(start..at, Part::Text(kind));
                }
                _ if ends_word(byte) => at += 1,
                _ => {
                    let rest = &text[start..];
                    let len = rest.iter().position(|&byte| ends_word(byte));
                    at = start + len.unwrap_or(rest.len());
                    let first = match std::mem::take(&mut self.next) {
                        Next::Stanza => First::OfStanza,
                        Next::List => First::OfList,
                        Next::Any => First::No,
                    };
                    part(start..at, Part::Word(first));
                }
            }
        }
    }

    /// Reads a string's text from `at` on, to past its `"` or the line's end, and notes whether it goes on.
    fn string(&mut self, text: &[u8], mut at: usize) -> usize {
        while let Some(&byte) = text.get(at) {
            at += 1;
            match byte {
                b'"' => {
                    self.in_string = false;
                    return at;
                }
                b'\\' => at += 1,
                _ => {}
            }
        }
        self.in_string = true;
        text.len()
    }

    /// Reads `line` as [`Self::scan`] does. Gives each piece's bytes in the line, ascending and apart, and
    /// what it is.
    pub fn read(&mut self, line: &str, mut piece: impl FnMut(Range<usize>, Token)) {
        self.scan(line, |range, part| {
            let text = &line.as_bytes()[range.clone()];
            let around = match part {
                Part::Open(_) | Part::Close(_) => return,
                Part::Comment => return piece(range, Token::Comment),
                Part::Text(Text::Raw) => return piece(range, Token::String),
                Part::Text(_) => Some(Token::String),
                Part::Word(_) if text[0] == b':' => Some(Token::Constant),
                // `=` and `<>` are no field's name.
                Part::Word(_) if !text.iter().any(u8::is_ascii_alphabetic) => None,
                Part::Word(First::OfStanza) => Some(Token::Keyword),
                Part::Word(First::OfList) => Some(Token::Field),
                Part::Word(First::No) => None,
            };
            let mut give = |from: usize, to: usize, token: Option<Token>| {
                if let Some(token) = token
                    && from < to
                {
                    piece(range.start + from..range.start + to, token);
                }
            };
            let mut from = 0;
            while let Some(variable) = variable(text, from) {
                give(from, variable.start, around);
                give(variable.start, variable.end, Some(Token::Variable));
                from = variable.end;
            }
            give(from, text.len(), around);
        });
    }

    /// Reads `line`, which starts at the offset `start`, as [`Self::scan`] does, and follows in `open` the
    /// stanza it is in. Gives `ended` one that ends in the line, or before it.
    pub fn read_stanzas(
        &mut self,
        (start, line): (usize, &str),
        open: &mut Vec<Stanza>,
        mut ended: impl FnMut(Stanza),
    ) {
        self.scan(line, |range, part| {
            let range = range.start + start..range.end + start;
            if part == Part::Open(true) {
                open.drain(..).for_each(&mut ended);
                open.push(Stanza {
                    name: range.end..range.end,
                    range,
                    naming: Naming::Word,
                });
                return;
            }
            if let Some(stanza) = open.last_mut() {
                stanza.take(&range, part);
            }
            if part == Part::Close(0) {
                open.drain(..).for_each(&mut ended);
            }
        });
        if let Some(stanza) = open.last_mut()
            && stanza.naming == Naming::Words
            && !self.in_string
        {
            stanza.naming = Naming::Done;
        }
    }
}

/// The first `%{…}` in `text` from `from` on, whose `%` no backslash is before.
fn variable(text: &[u8], from: usize) -> Option<Range<usize>> {
    let mut at = from;
    while at < text.len() {
        match text[at] {
            b'\\' => at += 1,
            b'%' if text.get(at + 1) == Some(&b'{') => {
                let len = text[at..].iter().position(|&byte| byte == b'}')?;
                return Some(at..at + len + 1);
            }
            _ => {}
        }
        at += 1;
    }
    None
}
