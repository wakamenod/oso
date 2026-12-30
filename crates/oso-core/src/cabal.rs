//! `.cabal` files and `cabal.project` read line by line (ADR 0375, step 6): what each piece of a line is,
//! and where the sections start and end, for highlighting, the outline and the keys to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one line's
//! text at a time.
//!
//! - A line is read from the [`State`] the line before left: how far in the field is whose value may go
//!   on. Its size is fixed, and nothing looks past the line, so a pass costs what the text's length does.
//! - **A line deeper than its field is the field's value,** also where it looks like a field or a section, as in a
//!   `description`. A comment is a line of its own: `--` after a value is a part of that.
//! - It checks nothing: which fields a section may have, Cabal says.
//! - Sections in braces, which Cabal still reads, get their colours and no end of their own.

use std::ops::Range;

#[cfg(test)]
mod tests;

/// The words that start a section, in a package's file or a project's. In small letters: Cabal takes either.
const SECTIONS: [&str; 14] = [
    "library",
    "executable",
    "test-suite",
    "benchmark",
    "common",
    "foreign-library",
    "flag",
    "source-repository",
    "custom-setup",
    "package",
    "repository",
    "source-repository-package",
    "program-options",
    "program-locations",
];

/// The longest name, in bytes: a longer one is not listed whole.
const MAX_NAME: usize = 200;

/// What a piece of a line is. Blanks, and a value's text, are given as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Comment,
    /// The word that starts a section, or `if`, `elif`, `else` or `import`.
    Keyword,
    /// A section's name.
    Name,
    /// A field's name, without its `:`.
    Field,
    /// What a condition asks: `os`, `arch`, `impl` or `flag`.
    Asked,
    /// `true` or `false` in a condition.
    Constant,
    /// A text in `"`, with its quotes, that ends on its line.
    String,
}

/// What a line leaves for the next: the start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// The indentation of the field that lines further in go on with.
    field: Option<usize>,
}

/// A section, in the offsets of the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// From its first word to the end of the last line in it that is no comment.
    pub range: Range<usize>,
    /// Its word and its name: `test-suite spec`.
    pub name: Range<usize>,
    indent: usize,
}

impl Section {
    /// How far in it stands.
    pub fn indent(&self) -> usize {
        self.indent
    }
}

/// What a line is, but for its value.
enum Line<'a> {
    Blank,
    Comment,
    /// A line of the field before it.
    Value,
    /// With its first word and what follows that.
    Section(&'a str, &'a str),
    Condition(&'a str, &'a str),
    /// With its name, and where its value starts in the line.
    Field(&'a str, usize),
    Other,
}

/// How many bytes of blanks `line` starts with.
fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// The first word of `text`, and what follows it.
fn word(text: &str) -> (&str, &str) {
    let end = text.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')));
    text.split_at(end.unwrap_or(text.len()))
}

/// Whether `text`, a line without its indentation, starts a section.
pub fn starts_section(text: &str) -> bool {
    let (word, rest) = word(text);
    let known = SECTIONS
        .iter()
        .any(|known| known.eq_ignore_ascii_case(word));
    // `package: a` would be a field, and `library.x` nothing.
    let after = rest.trim_start();
    let apart = after.is_empty() || rest.len() > after.len() || rest.starts_with('{');
    known && apart && !after.starts_with(':')
}

impl State {
    /// What `line` is, from this state, which it leaves as the next line's.
    fn take<'a>(&mut self, line: &'a str) -> Line<'a> {
        let indent = indent_of(line);
        let text = line[indent..].trim_end();
        if text.is_empty() {
            return Line::Blank;
        }
        if text.starts_with("--") {
            return Line::Comment;
        }
        if self.field.is_some_and(|field| indent > field) {
            return Line::Value;
        }
        self.field = None;
        let (first, rest) = word(text);
        if ["if", "elif", "else"]
            .iter()
            .any(|known| known.eq_ignore_ascii_case(first))
            && !rest.trim_start().starts_with(':')
        {
            return Line::Condition(first, rest);
        }
        if starts_section(text) {
            return Line::Section(first, rest);
        }
        let blanks = indent_of(rest);
        if !first.is_empty() && rest[blanks..].starts_with(':') {
            self.field = Some(indent);
            return Line::Field(first, indent + first.len() + blanks + 1);
        }
        Line::Other
    }

    /// Reads `line`, one line's text with or without its line break, from this state, which it
    /// leaves as the next line's. Gives each piece's bytes in the line, ascending and apart, and
    /// what it is.
    pub fn read(&mut self, line: &str, mut piece: impl FnMut(Range<usize>, Token)) {
        let indent = indent_of(line);
        let end = line.trim_end().len();
        match self.take(line) {
            Line::Blank | Line::Other => {}
            Line::Comment => piece(indent..end, Token::Comment),
            Line::Value => strings(line, indent, &mut piece),
            Line::Section(word, rest) => {
                let at = indent + word.len();
                piece(indent..at, Token::Keyword);
                let name = name_in(rest);
                if !name.is_empty() {
                    piece(at + name.start..at + name.end, Token::Name);
                }
            }
            Line::Condition(word, rest) => {
                let at = indent + word.len();
                piece(indent..at, Token::Keyword);
                condition(rest, at, &mut piece);
            }
            Line::Field(name, value) => {
                let import = name.eq_ignore_ascii_case("import");
                let token = if import { Token::Keyword } else { Token::Field };
                piece(indent..indent + name.len(), token);
                strings(line, value, &mut piece);
            }
        }
    }

    /// Reads `line`, which starts at the offset `start`, as [`Self::read`] does, and follows in `open` the
    /// section it is in. Gives `ended` one that ends before the line.
    pub fn read_sections(
        &mut self,
        (start, line): (usize, &str),
        open: &mut Vec<Section>,
        mut ended: impl FnMut(Section),
    ) {
        let indent = indent_of(line);
        let end = start + line.trim_end().len();
        let read = self.take(line);
        if matches!(read, Line::Blank | Line::Comment) {
            return;
        }
        if let Some(section) = open.pop_if(|section| indent <= section.indent) {
            ended(section);
        }
        if let Some(section) = open.last_mut() {
            section.range.end = end;
        }
        if let (Line::Section(word, rest), true) = (read, open.is_empty()) {
            let at = start + indent;
            let name = name_in(rest);
            let name_end = if name.is_empty() { 0 } else { name.end };
            open.push(Section {
                range: at..end,
                name: at..at + word.len() + name_end,
                indent,
            });
        }
    }
}

/// Where the name is in `rest`, what follows a section's word: to the line's end or a brace.
fn name_in(rest: &str) -> Range<usize> {
    let start = indent_of(rest);
    let text = rest[start..].split(['{', '\r', '\n']).next().unwrap_or("");
    let end = text.floor_char_boundary(MAX_NAME.min(text.len()));
    start..start + text[..end].trim_end().len()
}

/// The pieces of a condition, `rest`, which starts at `at` in its line.
fn condition(rest: &str, at: usize, piece: &mut impl FnMut(Range<usize>, Token)) {
    let mut from = 0;
    while let Some(start) = rest[from..].find(|c: char| c.is_ascii_alphabetic()) {
        let start = from + start;
        let (name, after) = word(&rest[start..]);
        let is = |known: &str| known.eq_ignore_ascii_case(name);
        let asks = after.trim_start().starts_with('(');
        let token = if asks && ["os", "arch", "impl", "flag"].into_iter().any(is) {
            Some(Token::Asked)
        } else if is("true") || is("false") {
            Some(Token::Constant)
        } else {
            None
        };
        from = start + name.len();
        if let Some(token) = token {
            piece(at + start..at + from, token);
        }
        if asks && token == Some(Token::Asked) {
            // What it asks for is a name, `flag(true)` too.
            from += after.find(')').unwrap_or(after.len());
        }
    }
}

/// The texts in quotes in `line`, a value's, from `from` on.
fn strings(line: &str, from: usize, piece: &mut impl FnMut(Range<usize>, Token)) {
    let mut open = None;
    let mut escaped = false;
    for (at, byte) in line.bytes().enumerate().skip(from) {
        match (byte, open) {
            _ if escaped => escaped = false,
            (b'\\', Some(_)) => escaped = true,
            (b'"', Some(start)) => {
                piece(start..at + 1, Token::String);
                open = None;
            }
            (b'"', None) => open = Some(at),
            _ => {}
        }
    }
}
