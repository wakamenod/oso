//! opam's files read line by line (ADR 0378, step 6): what each piece of a line is, where its brackets are, and
//! where the sections and top fields start and end, for highlighting, the outline and indentation to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one line's
//! text at a time.
//!
//! - A line is read from the [`State`] the line before left. Its size is fixed, and nothing looks past the
//!   line, so a pass costs what the text's length does.
//! - **A field or a section at the line's start is a top one,** but for a field right in a section: a bracket that was
//!   forgotten spoils the item it is in and no more.
//! - `"…"` and `"""…"""` go on over lines, and so does `(* … *)`, which nests. `#` starts a comment to the line's end.
//! - It checks nothing: which fields there are, opam says.

use std::ops::Range;

#[cfg(test)]
mod tests;

/// What a piece of a line is. Blanks, brackets, signs and other words are given as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Comment,
    /// The word of a section: `url`.
    Keyword,
    /// A field's name, without its `:`.
    Field,
    /// `true` or `false`.
    Constant,
    /// `%{…}%` in a string.
    Variable,
    /// A string's text on this line, with its quotes, but for the variables in it.
    String,
}

/// Which string goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quotes {
    One,
    Three,
}

/// What a line leaves for the next: the start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// How many brackets are open.
    depth: u32,
    /// Whether the outermost of them is a section's.
    in_section: bool,
    /// How many comments are open, one in the other.
    comments: u32,
    string: Option<Quotes>,
}

/// A part of a line as [`State::scan`] finds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Comment,
    Open,
    /// A closing bracket, and how many are open after it.
    Close(u32),
    /// A field's name, and whether it is a top one.
    Field(bool),
    /// A section's word.
    Section,
    Word,
    /// A string's part on this line.
    Text,
    /// `:`, `&` and the other signs, one at a time.
    Sign,
}

/// What an item of a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Field,
    Section,
}

/// A section or a top field, in the offsets of the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// To its last piece that is no comment.
    pub range: Range<usize>,
    /// `depends`, or `extra-source "x.patch"`.
    pub name: Range<usize>,
    pub kind: ItemKind,
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'+')
}

fn is_blank(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

/// Where the bytes that `is` holds for end, from `at` on.
fn past(text: &[u8], at: usize, is: impl Fn(u8) -> bool) -> usize {
    let len = text[at..].iter().position(|&byte| !is(byte));
    len.map_or(text.len(), |len| at + len)
}

/// Whether the word that ends at `end` is a field's name.
fn names_field(text: &[u8], end: usize) -> bool {
    let colon = past(text, end, is_blank);
    text.get(colon) == Some(&b':') && text.get(colon + 1) != Some(&b'=')
}

/// Whether the word that ends at `end` is a section's: its `{` follows, or a string and then that.
fn names_section(text: &[u8], end: usize) -> bool {
    let mut at = past(text, end, is_blank);
    if text.get(at) == Some(&b'"') {
        at = past(text, at + 1, |byte| byte != b'"');
        at = past(text, (at + 1).min(text.len()), is_blank);
    }
    text.get(at) == Some(&b'{')
}

/// Whether a line that starts with `text` starts a field.
pub(crate) fn starts_field(text: &[u8]) -> bool {
    let end = word_end(text, 0);
    end > 0 && names_field(text, end)
}

/// Whether a line that starts with `text`, maybe not all of it, starts a field or a section.
pub(crate) fn starts_item(text: &[u8]) -> bool {
    let end = word_end(text, 0);
    starts_field(text)
        || end > 0 && matches!(text.get(past(text, end, is_blank)), Some(b'{' | b'"'))
}

/// Where the word at `at` ends: `with-test`, or `ocaml:native` whole.
fn word_end(text: &[u8], at: usize) -> usize {
    let end = past(text, at, is_word_byte);
    if end == at || text.get(end) != Some(&b':') {
        return end;
    }
    let variable = past(text, end + 1, is_word_byte);
    let has_letter = text[end + 1..variable].iter().any(u8::is_ascii_alphabetic);
    if has_letter { variable } else { end }
}

impl State {
    /// Whether a string or a comment goes on past the line.
    pub(crate) fn is_inside(&self) -> bool {
        self.string.is_some() || self.comments > 0
    }

    /// Whether a comment does.
    pub(crate) fn is_in_comment(&self) -> bool {
        self.comments > 0
    }

    /// Whether fields stand here: in no bracket, or right in a section.
    pub(crate) fn is_among_items(&self) -> bool {
        self.depth == 0 || self.in_section && self.depth == 1
    }

    /// Reads `line`, one line's text with or without its line break, from this state, which it leaves as
    /// the next line's. Gives each part's bytes in the line, ascending and apart.
    pub(crate) fn scan(&mut self, line: &str, mut part: impl FnMut(Range<usize>, Part)) {
        let text = line.trim_end_matches(['\n', '\r']).as_bytes();
        let mut at = 0;
        if self.comments > 0 {
            at = self.comment(text, 0);
            give(0..at, Part::Comment, &mut part);
        } else if let Some(quotes) = self.string {
            at = self.string(text, 0, quotes);
            give(0..at, Part::Text, &mut part);
        }
        // Only a line's first word is a section's, so that no more than one looks ahead for its `{`.
        let mut first = at == 0;
        while let Some(&byte) = text.get(at) {
            let start = at;
            if is_blank(byte) {
                at += 1;
                continue;
            }
            let is_first = std::mem::take(&mut first);
            let kind = match byte {
                b'#' => {
                    at = text.len();
                    Part::Comment
                }
                b'(' if text.get(at + 1) == Some(&b'*') => {
                    self.comments = 1;
                    at = self.comment(text, at + 2);
                    Part::Comment
                }
                b'"' => {
                    let quotes = if text[at..].starts_with(b"\"\"\"") {
                        at += 3;
                        Quotes::Three
                    } else {
                        at += 1;
                        Quotes::One
                    };
                    at = self.string(text, at, quotes);
                    Part::Text
                }
                b'(' | b'[' | b'{' => {
                    at += 1;
                    self.depth = self.depth.saturating_add(1);
                    Part::Open
                }
                b')' | b']' | b'}' => {
                    at += 1;
                    self.depth = self.depth.saturating_sub(1);
                    self.in_section &= self.depth > 0;
                    Part::Close(self.depth)
                }
                _ if is_word_byte(byte) => {
                    at = word_end(text, at);
                    self.word(text, start..at, is_first)
                }
                _ => {
                    at += 1;
                    // A character of more bytes is one sign.
                    at = past(text, at, |byte| byte & 0xc0 == 0x80);
                    Part::Sign
                }
            };
            part(start..at, kind);
        }
    }

    /// What the word at `word` is, the line's first thing if `is_first`.
    fn word(&mut self, text: &[u8], word: Range<usize>, is_first: bool) -> Part {
        if names_field(text, word.end) {
            if word.start == 0 && !self.is_among_items() {
                self.depth = 0;
                self.in_section = false;
            }
            if self.is_among_items() {
                return Part::Field(self.depth == 0);
            }
        } else if is_first && (self.depth == 0 || word.start == 0) && names_section(text, word.end)
        {
            self.depth = 0;
            self.in_section = true;
            return Part::Section;
        }
        Part::Word
    }

    /// Reads a comment's text from `at` on, to past its end or the line's.
    fn comment(&mut self, text: &[u8], mut at: usize) -> usize {
        while at < text.len() {
            match &text[at..(at + 2).min(text.len())] {
                b"(*" => {
                    self.comments = self.comments.saturating_add(1);
                    at += 2;
                }
                b"*)" => {
                    self.comments -= 1;
                    at += 2;
                    if self.comments == 0 {
                        return at;
                    }
                }
                _ => at += 1,
            }
        }
        text.len()
    }

    /// Reads a string's text from `at` on, to past its quotes or the line's end, and notes whether it goes on.
    fn string(&mut self, text: &[u8], mut at: usize, quotes: Quotes) -> usize {
        let end: &[u8] = match quotes {
            Quotes::One => b"\"",
            Quotes::Three => b"\"\"\"",
        };
        self.string = None;
        while at < text.len() {
            if text[at..].starts_with(end) {
                return at + end.len();
            }
            at += if text[at] == b'\\' { 2 } else { 1 };
        }
        self.string = Some(quotes);
        text.len()
    }

    /// Reads `line` as [`Self::scan`] does. Gives each piece's bytes in the line, ascending and apart, and
    /// what it is.
    pub fn read(&mut self, line: &str, mut piece: impl FnMut(Range<usize>, Token)) {
        self.scan(line, |range, part| {
            let text = &line.as_bytes()[range.clone()];
            match part {
                Part::Comment => piece(range, Token::Comment),
                Part::Field(_) => piece(range, Token::Field),
                Part::Section => piece(range, Token::Keyword),
                Part::Word if matches!(text, b"true" | b"false") => piece(range, Token::Constant),
                Part::Word | Part::Open | Part::Close(_) | Part::Sign => {}
                Part::Text => {
                    let mut from = 0;
                    while let Some(variable) = variable(text, from) {
                        if from < variable.start {
                            let before = range.start + from..range.start + variable.start;
                            piece(before, Token::String);
                        }
                        from = variable.end;
                        let variable = range.start + variable.start..range.start + variable.end;
                        piece(variable, Token::Variable);
                    }
                    if from < text.len() {
                        piece(range.start + from..range.end, Token::String);
                    }
                }
            }
        });
    }

    /// Reads `line`, which starts at the offset `start`, as [`Self::scan`] does, and follows in `open` the
    /// item it is in. Gives `ended` one that ends in the line, or before it.
    pub fn read_items(
        &mut self,
        (start, line): (usize, &str),
        open: &mut Vec<Item>,
        mut ended: impl FnMut(Item),
    ) {
        // Whether the section's string may come, which is on its word's line.
        let mut naming = false;
        self.scan(line, |range, part| {
            let range = range.start + start..range.end + start;
            let kind = match part {
                Part::Comment => return,
                Part::Field(true) => Some(ItemKind::Field),
                Part::Section => Some(ItemKind::Section),
                _ => None,
            };
            if let Some(kind) = kind {
                open.drain(..).for_each(&mut ended);
                naming = kind == ItemKind::Section;
                open.push(Item {
                    name: range.clone(),
                    range,
                    kind,
                });
                return;
            }
            let Some(item) = open.last_mut() else { return };
            item.range.end = range.end;
            if naming && part == Part::Text {
                item.name.end = range.end;
            }
            naming = false;
            if part == Part::Close(0) && item.kind == ItemKind::Section {
                open.drain(..).for_each(&mut ended);
            }
        });
    }
}

/// Gives `part` a piece unless it is empty.
fn give(range: Range<usize>, kind: Part, part: &mut impl FnMut(Range<usize>, Part)) {
    if !range.is_empty() {
        part(range, kind);
    }
}

/// The first `%{…}%` in `text` from `from` on, whose `%` no backslash is before.
fn variable(text: &[u8], from: usize) -> Option<Range<usize>> {
    let mut at = from;
    while at < text.len() {
        match text[at] {
            b'\\' => at += 1,
            b'%' if text.get(at + 1) == Some(&b'{') => {
                let len = text[at..].windows(2).position(|two| two == b"}%")?;
                return Some(at..at + len + 2);
            }
            _ => {}
        }
        at += 1;
    }
    None
}
