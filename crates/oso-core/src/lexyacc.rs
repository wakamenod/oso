//! What stands where in the files of ocamllex (`.mll`) and of menhir and ocamlyacc (`.mly`) (ADR 0378, step 7): the pieces
//! of OCaml in their braces, the words of their own language, and their rules.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads text.
//!
//! - **OCaml stands** between `{` and its `}`, between `%{` and `%}`, and in a parser behind the second `%%`. A brace in a
//!   comment, a string or a character closes nothing, as OCaml has it. A piece that nothing closes holds the rest of the text.
//! - **Each piece is a text of its own:** read as one, an action's end would run on into the next one's start.
//! - `$1` and `$startpos` in a parser's piece are menhir's own, and no OCaml: they are words.
//! - One pass, which reads each byte once. What is open is counted or held by its first bytes, never looked for again.

use std::ops::Range;

/// The longest name of a quoted string, the `id` of `{id|…|id}`, that is taken for one: OCaml has no bound.
const LONGEST_ID: usize = 32;

/// Which of the two languages a file is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    Lexer,
    Parser,
}

/// What a word of the file's own language is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Comment,
    /// A string or a character.
    String,
    /// `rule`, `parse` and the like, and `%token` and the like.
    Keyword,
    /// The name that a rule or a `let` defines.
    Name,
    /// `$1` or `$startpos`, in a piece of OCaml.
    Variable,
    /// A type in `<…>`, after `%token` and the like.
    Type,
}

/// A rule or a pattern with a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// From its first word to the last thing before the next one.
    pub range: Range<usize>,
    pub name: Range<usize>,
    /// Whether it is a pattern that a `let` of a lexer names, and not a rule.
    pub is_pattern: bool,
}

/// What a file is made of, each in order and apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Read {
    /// Its OCaml, each piece without its braces. None is empty.
    pub code: Vec<Range<usize>>,
    /// The words of its own language; of those in its OCaml only [`Token::Variable`].
    pub words: Vec<(Range<usize>, Token)>,
    pub items: Vec<Item>,
}

/// What `text`, a file of `file`, is made of.
#[must_use]
pub fn read(text: &str, file: File) -> Read {
    let mut reader = Reader {
        text: text.as_bytes(),
        file,
        at: 0,
        read: Read::default(),
        sections: 0,
        start: None,
        waits: Waits::Nothing,
        in_rules: false,
        last: 0,
        fresh: true,
        after_piece: false,
    };
    reader.run();
    reader.end_item(reader.last);
    reader.read
}

/// What the next word is, by the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waits {
    Nothing,
    /// The name of a rule or, if `is_pattern`, of a pattern. It starts at `from`, and what is before it ends at `before`.
    Name {
        from: usize,
        before: usize,
        is_pattern: bool,
    },
}

struct Reader<'a> {
    text: &'a [u8],
    file: File,
    at: usize,
    read: Read,
    /// How many `%%` were passed.
    sections: u8,
    /// The item at hand: where it starts, its name, and whether it is a pattern.
    start: Option<(usize, Range<usize>, bool)>,
    waits: Waits,
    /// Whether a lexer's `rule` was passed, whose `and` begins another one.
    in_rules: bool,
    /// Where the last thing that is no comment ends.
    last: usize,
    /// Whether nothing stands before this on its line.
    fresh: bool,
    /// Whether the last thing was a piece of OCaml.
    after_piece: bool,
}

impl Reader<'_> {
    fn run(&mut self) {
        while let Some(&byte) = self.text.get(self.at) {
            let start = self.at;
            match byte {
                b'\n' => {
                    self.at += 1;
                    self.fresh = true;
                    continue;
                }
                _ if byte.is_ascii_whitespace() => {
                    self.at += 1;
                    continue;
                }
                b'(' if self.follows(b"(*") => {
                    self.comment();
                    self.word(start, Token::Comment);
                    continue;
                }
                b'/' if self.is_c_comment() => {
                    self.word(start, Token::Comment);
                    continue;
                }
                b'"' => {
                    self.string();
                    self.word(start, Token::String);
                }
                b'\'' => {
                    if self.character() {
                        self.word(start, Token::String);
                    }
                }
                b'{' => {
                    // A lexer's rule ends before the OCaml at the file's end, which follows no pattern.
                    if self.file == File::Lexer && self.after_piece {
                        self.end_item(self.last);
                    }
                    self.piece(1, b"}");
                    (self.last, self.fresh, self.after_piece) = (self.at, false, true);
                    continue;
                }
                b'%' if self.file == File::Parser => {
                    if self.percent() {
                        return;
                    }
                }
                b'<' if self.file == File::Parser && self.sections == 0 => self.type_in_brackets(),
                _ if is_name_byte(byte) => self.name(),
                _ => self.at += 1,
            }
            (self.last, self.fresh, self.after_piece) = (self.at, false, false);
        }
    }

    fn follows(&self, bytes: &[u8]) -> bool {
        self.text[self.at..].starts_with(bytes)
    }

    fn word(&mut self, start: usize, token: Token) {
        self.read.words.push((start..self.at, token));
    }

    /// Past a comment and those in it. A string in one closes nothing, as OCaml has it.
    fn comment(&mut self) {
        let mut depth = 0_usize;
        while self.at < self.text.len() {
            if self.follows(b"(*") {
                depth += 1;
                self.at += 2;
            } else if self.follows(b"*)") {
                depth -= 1;
                self.at += 2;
                if depth == 0 {
                    return;
                }
            } else if self.text[self.at] == b'"' {
                self.string();
            } else if self.text[self.at] == b'\'' {
                self.character();
            } else {
                self.at += 1;
            }
        }
    }

    /// Past `/* … */` or `// …`, which a parser has outside of its OCaml; whether there was one.
    fn is_c_comment(&mut self) -> bool {
        if self.file != File::Parser {
            return false;
        }
        if self.follows(b"//") {
            while self.text.get(self.at).is_some_and(|byte| *byte != b'\n') {
                self.at += 1;
            }
            return true;
        }
        if !self.follows(b"/*") {
            return false;
        }
        self.at += 2;
        while self.at < self.text.len() && !self.follows(b"*/") {
            self.at += 1;
        }
        self.at = (self.at + 2).min(self.text.len());
        true
    }

    /// Past the string that starts here.
    fn string(&mut self) {
        self.at += 1;
        while let Some(&byte) = self.text.get(self.at) {
            self.at += 1 + usize::from(byte == b'\\');
            if byte == b'"' {
                break;
            }
        }
        self.at = self.at.min(self.text.len());
    }

    /// Past the character that starts here, or its quote alone, as one in a name or a type is; whether it was one.
    fn character(&mut self) -> bool {
        let rest = &self.text[self.at + 1..];
        let length = match rest.first() {
            // `'\n'`, `'\''`, `'\123'`, `'\xff'` and `'\o377'`.
            Some(b'\\') => (rest.iter().take(6).skip(2))
                .position(|byte| *byte == b'\'')
                .map(|at| at + 2),
            Some(b'\'' | b'\n') | None => None,
            // A letter of several bytes too, which menhir takes in no character, but a person may type.
            Some(first) => {
                let one = match first {
                    0xf0.. => 4,
                    0xe0.. => 3,
                    0xc0.. => 2,
                    _ => 1,
                };
                (rest.get(one) == Some(&b'\'')).then_some(one)
            }
        };
        self.at += length.map_or(1, |length| length + 2);
        length.is_some()
    }

    /// Reads a piece of OCaml behind an opening of `open` bytes, to `close`.
    fn piece(&mut self, open: usize, close: &[u8]) {
        // No OCaml stands between `rule` and its name. A name that still waited would begin an item from before this piece,
        // though the item at hand may have ended behind it.
        self.waits = Waits::Nothing;
        self.at += open;
        let from = self.at;
        let mut depth = 0_usize;
        while let Some(&byte) = self.text.get(self.at) {
            if depth == 0 && !close.is_empty() && self.follows(close) {
                break;
            }
            match byte {
                b'(' if self.follows(b"(*") => self.comment(),
                b'"' => self.string(),
                b'\'' => {
                    self.character();
                }
                b'{' => match self.quoted() {
                    true => {}
                    false => {
                        depth += 1;
                        self.at += 1;
                    }
                },
                b'}' => {
                    depth = depth.saturating_sub(1);
                    self.at += 1;
                }
                b'$' if self.file == File::Parser => {
                    let start = self.at;
                    self.at += 1;
                    self.skip_name();
                    if self.at > start + 1 {
                        self.word(start, Token::Variable);
                    }
                }
                // A name may hold a quote, which starts no character then.
                _ if is_name_byte(byte) => self.skip_name(),
                _ => self.at += 1,
            }
        }
        if from < self.at {
            self.read.code.push(from..self.at);
        }
        self.at = (self.at + close.len()).min(self.text.len());
    }

    /// Past `{|…|}` or `{id|…|id}`, if that starts here; whether it does.
    fn quoted(&mut self) -> bool {
        let rest = &self.text[self.at + 1..];
        let length = (rest.iter().take(LONGEST_ID + 1))
            .take_while(|byte| byte.is_ascii_lowercase() || **byte == b'_')
            .count();
        if length > LONGEST_ID || rest.get(length) != Some(&b'|') {
            return false;
        }
        let id = &rest[..length];
        self.at += length + 2;
        while self.at < self.text.len() {
            let rest = &self.text[self.at..];
            self.at += 1;
            if rest[0] == b'|' && rest[1..].starts_with(id) && rest.get(length + 1) == Some(&b'}') {
                self.at += length + 1;
                break;
            }
        }
        true
    }

    /// Reads what starts with `%` in a parser. Whether the rest of the file is read.
    fn percent(&mut self) -> bool {
        let start = self.at;
        if self.follows(b"%{") {
            self.piece(2, b"%}");
        } else if self.follows(b"%%") {
            self.at += 2;
            self.word(start, Token::Keyword);
            self.sections += 1;
            if self.sections == 2 {
                self.end_item(self.last);
                self.piece(0, b"");
                return true;
            }
        } else {
            self.at += 1;
            self.skip_name();
            self.word(start, Token::Keyword);
            // `%inline name:` and `%public name:` begin a rule.
            if self.sections == 1 && self.fresh {
                self.waits = self.waits_from(start, false);
            }
        }
        false
    }

    fn waits_from(&self, from: usize, is_pattern: bool) -> Waits {
        Waits::Name {
            from,
            before: self.last,
            is_pattern,
        }
    }

    /// Past the type in `<…>`, in which `->` closes nothing.
    fn type_in_brackets(&mut self) {
        self.at += 1;
        let start = self.at;
        while let Some(&byte) = self.text.get(self.at) {
            if byte == b'>' && self.text[self.at - 1] != b'-' {
                break;
            }
            // No type goes on so: one that nothing closes takes no more than its line.
            if byte == b'\n' {
                break;
            }
            self.at += 1;
        }
        if self.at > start {
            self.word(start, Token::Type);
        }
        self.at = (self.at + 1).min(self.text.len());
    }

    fn skip_name(&mut self) {
        while (self.text.get(self.at)).is_some_and(|byte| is_name_byte(*byte) || *byte == b'\'') {
            self.at += 1;
        }
    }

    /// Reads a word of the file's own language.
    fn name(&mut self) {
        let start = self.at;
        let waits = std::mem::replace(&mut self.waits, Waits::Nothing);
        self.skip_name();
        let name = &self.text[start..self.at];
        match self.file {
            File::Lexer => {
                match name {
                    b"rule" => {
                        self.in_rules = true;
                        self.waits = self.waits_from(start, false);
                    }
                    b"and" if self.in_rules => self.waits = self.waits_from(start, false),
                    b"let" => self.waits = self.waits_from(start, true),
                    b"parse" | b"shortest" | b"as" | b"eof" | b"refill" | b"and" => {}
                    _ => {
                        self.begin(waits, start);
                        return;
                    }
                }
                self.word(start, Token::Keyword);
            }
            File::Parser if self.sections == 1 => {
                if name == b"let" && self.fresh {
                    self.waits = self.waits_from(start, false);
                    self.word(start, Token::Keyword);
                    return;
                }
                let waits = match waits {
                    Waits::Nothing if self.fresh && self.is_defined() => {
                        self.waits_from(start, false)
                    }
                    _ => waits,
                };
                self.begin(waits, start);
            }
            File::Parser => {}
        }
    }

    /// Whether the name that ends here is one that a `:` defines, with its parameters in one pair of brackets.
    fn is_defined(&self) -> bool {
        /// The most bytes looked at behind a name: so a line costs its length.
        const MOST: usize = 256;
        let rest = &self.text[self.at..];
        let rest = &rest[..rest.len().min(MOST)];
        let mut blanks = rest.iter().position(|byte| !byte.is_ascii_whitespace());
        if let Some(open) = blanks.filter(|at| rest[*at] == b'(') {
            let Some(close) = rest.iter().position(|byte| *byte == b')') else {
                return false;
            };
            debug_assert!(open < close);
            blanks = (rest[close + 1..].iter())
                .position(|byte| !byte.is_ascii_whitespace())
                .map(|at| close + 1 + at);
        }
        blanks.is_some_and(|at| rest[at] == b':' && rest.get(at + 1) != Some(&b':'))
    }

    /// The name from `start` to here is that of the item that `waits` for one, if any does.
    fn begin(&mut self, waits: Waits, start: usize) {
        if let Waits::Name {
            from,
            before,
            is_pattern,
        } = waits
        {
            self.end_item(before);
            self.start = Some((from, start..self.at, is_pattern));
            self.word(start, Token::Name);
        }
    }

    /// The item at hand ends at `end`.
    fn end_item(&mut self, end: usize) {
        if let Some((start, name, is_pattern)) = self.start.take() {
            self.read.items.push(Item {
                range: start..end.max(name.end),
                name,
                is_pattern,
            });
        }
    }
}

fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

#[cfg(test)]
mod tests;
