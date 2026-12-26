//! Reads one line's pieces, and keeps the state as it goes.
//!
//! Must not depend on: anything but the reader's own types; it sees one line's bytes.
//!
//! - It works on bytes: every sign that means something is ASCII, and the bytes of any other
//!   character belong to a name or a text, so a piece never ends inside a character.
//! - Each step passes at least a byte, or changes what it is inside of to one whose step does, and
//!   looks ahead only within the line, for what it then passes.

use std::ops::Range;

use super::{Doctype, Inside, Names, State, Token};

/// The longest `&name;` read as one.
const MAX_ENTITY: usize = 64;

/// How many elements a property list's own keys are in: `<plist>` and its `<dict>`.
const PLIST_KEYS: u32 = 2;

/// Reads one line.
pub(super) struct Reader<'a, F> {
    pub(super) state: &'a mut State,
    pub(super) line: &'a [u8],
    pub(super) at: usize,
    pub(super) piece: F,
}

fn starts_name(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || matches!(byte, b'_' | b':') || byte >= 0x80
}

/// Whether `byte` goes on with a tag's or an attribute's name: all but what ends one, so that a
/// name with a sign XML allows none of is still one piece.
fn in_name(byte: u8) -> bool {
    !byte.is_ascii_whitespace() && !matches!(byte, b'=' | b'/' | b'>' | b'<' | b'"' | b'\'')
}

fn find(bytes: &[u8], sign: &[u8]) -> Option<usize> {
    bytes.windows(sign.len()).position(|part| part == sign)
}

impl<'a, F: FnMut(Range<usize>, Token)> Reader<'a, F> {
    pub(super) fn line(&mut self) {
        while self.at < self.line.len() {
            match self.state.inside {
                Inside::Text if self.state.doctype == Doctype::Outside => self.text(),
                Inside::Text => self.doctype(),
                Inside::Comment => self.until(b"-->", Token::Comment),
                Inside::Cdata => self.cdata(),
                Inside::Instruction => self.instruction(),
                Inside::StartTag | Inside::EndTag => self.tag(),
                Inside::Declaration => self.declaration(),
            }
        }
    }

    fn rest(&self) -> &'a [u8] {
        &self.line[self.at..]
    }

    /// Gives the next `len` bytes as `token`.
    fn give(&mut self, len: usize, token: Token) {
        let start = self.at;
        self.at += len;
        (self.piece)(start..self.at, token);
    }

    /// How many of the next bytes `part` holds for.
    fn count(&self, part: impl Fn(u8) -> bool) -> usize {
        let rest = self.rest();
        rest.iter()
            .position(|&byte| !part(byte))
            .unwrap_or(rest.len())
    }

    /// Passes blanks. Whether something is left.
    fn blanks(&mut self) -> bool {
        self.at += self.count(|byte| byte.is_ascii_whitespace());
        self.at < self.line.len()
    }

    /// Gives what is left up to `end`, with it, as `token`, and goes back to the text; or all
    /// that is left.
    fn until(&mut self, end: &[u8], token: Token) {
        match find(self.rest(), end) {
            Some(at) => {
                self.give(at + end.len(), token);
                self.state.inside = Inside::Text;
            }
            None => self.give(self.rest().len(), token),
        }
    }

    /// An element's text, up to what is not.
    fn text(&mut self) {
        if !self.blanks() {
            return;
        }
        match self.rest()[0] {
            b'<' => self.markup(),
            b'&' => self.entity(),
            _ => {
                let len = self.count(|byte| !matches!(byte, b'<' | b'&'));
                let blank = self.rest()[..len].iter().rev();
                let blank = blank.take_while(|byte| byte.is_ascii_whitespace()).count();
                self.give(len - blank, Token::Text);
            }
        }
    }

    fn entity(&mut self) {
        let rest = self.rest();
        let name = rest[1..].iter().take(MAX_ENTITY);
        let len = name
            .take_while(|&&byte| byte.is_ascii_alphanumeric() || b"#_:.-".contains(&byte))
            .count();
        if len > 0 && rest.get(1 + len) == Some(&b';') {
            self.give(len + 2, Token::Entity);
        } else {
            self.give(1, Token::Punctuation);
        }
    }

    /// What starts at a `<`, outside a tag.
    fn markup(&mut self) {
        let rest = self.rest();
        if rest.starts_with(b"<!--") {
            self.state.inside = Inside::Comment;
            // `<!-->` ends nothing.
            let after = find(&rest[4..], b"-->");
            let len = after.map_or(rest.len(), |at| at + 7);
            self.give(len, Token::Comment);
            if after.is_some() {
                self.state.inside = Inside::Text;
            }
        } else if rest.starts_with(b"<![CDATA[") {
            self.state.inside = Inside::Cdata;
            self.give(9, Token::CdataMark);
        } else if rest.starts_with(b"<?") {
            self.state.inside = Inside::Instruction;
            let name = rest[2..].iter().take_while(|&&byte| in_name(byte));
            let name = name.take_while(|&&byte| byte != b'?').count();
            self.give(2 + name, Token::InstructionMark);
        } else if rest.starts_with(b"<!") {
            let word = rest[2..].iter();
            let word = word.take_while(|byte| byte.is_ascii_alphabetic()).count();
            self.state.quote = 0;
            if rest[2..2 + word].eq_ignore_ascii_case(b"DOCTYPE") {
                self.state.doctype = Doctype::Head;
            } else {
                self.state.inside = Inside::Declaration;
            }
            self.give(2 + word, Token::Declaration);
        } else {
            self.start_tag(rest);
        }
    }

    fn start_tag(&mut self, rest: &[u8]) {
        let closes = rest.get(1) == Some(&b'/');
        let sign = 1 + usize::from(closes);
        if !rest.get(sign).copied().is_some_and(starts_name) {
            // `<` or `</` alone, being typed, or a text's `a < b`.
            self.give(sign, Token::Punctuation);
            return;
        }
        self.state.quote = 0;
        self.state.after_equals = false;
        self.state.inside = if closes {
            Inside::EndTag
        } else {
            Inside::StartTag
        };
        self.give(sign, if closes { Token::Close } else { Token::Open });
        let len = self.count(in_name);
        let is_key = !closes && self.state.depth == PLIST_KEYS && &self.rest()[..len] == b"key";
        self.give(
            len,
            if is_key {
                Token::KeyName
            } else {
                Token::ElementName
            },
        );
    }

    /// The next piece in a tag, past its name.
    fn tag(&mut self) {
        if self.state.quote != 0 {
            self.value(0);
            return;
        }
        if !self.blanks() {
            return;
        }
        let ends = self.state.inside == Inside::EndTag;
        match self.rest()[0] {
            b'<' => self.state.inside = Inside::Text,
            b'>' if ends => {
                self.state.inside = Inside::Text;
                self.state.depth = self.state.depth.saturating_sub(1);
                self.give(1, Token::Closed(self.state.depth));
            }
            b'>' => {
                self.state.inside = Inside::Text;
                let depth = self.state.depth;
                self.state.depth = depth.saturating_add(1);
                self.give(1, Token::Opened(depth));
            }
            b'/' if !ends && self.rest().get(1) == Some(&b'>') => {
                self.state.inside = Inside::Text;
                self.give(2, Token::Emptied);
            }
            quote @ (b'"' | b'\'') => {
                self.state.quote = quote;
                self.value(1);
            }
            b'=' => {
                self.state.after_equals = true;
                self.give(1, Token::Equals);
            }
            b'/' => self.give(1, Token::Punctuation),
            _ => {
                let len = self.count(in_name);
                if std::mem::take(&mut self.state.after_equals) {
                    // A value whose quotes are missing.
                    self.give(len, Token::Value);
                } else {
                    self.give(len, Token::AttributeName(names(&self.rest()[..len])));
                }
            }
        }
    }

    /// A value from `from` bytes on, up to its quote or a `<`.
    fn value(&mut self, from: usize) {
        let quote = self.state.quote;
        let rest = &self.rest()[from..];
        let end = rest.iter().position(|&byte| byte == quote || byte == b'<');
        let len = match end {
            Some(at) => {
                self.state.quote = 0;
                self.state.after_equals = false;
                from + at + usize::from(rest[at] == quote)
            }
            None => from + rest.len(),
        };
        if len > 0 {
            self.give(len, Token::Value);
        }
    }

    fn cdata(&mut self) {
        match find(self.rest(), b"]]>") {
            Some(at) => {
                if at > 0 {
                    self.give(at, Token::Cdata);
                }
                self.give(3, Token::CdataMark);
                self.state.inside = Inside::Text;
            }
            None => self.give(self.rest().len(), Token::Cdata),
        }
    }

    /// The next piece of a processing instruction: `name="value"` as in a tag, as most have it.
    fn instruction(&mut self) {
        if !self.blanks() {
            return;
        }
        let rest = self.rest();
        match rest[0] {
            b'?' if rest.get(1) == Some(&b'>') => {
                self.state.inside = Inside::Text;
                self.give(2, Token::InstructionMark);
            }
            quote @ (b'"' | b'\'') => {
                // `?>` ends it in quotes too.
                let ends = |at: &usize| rest[*at] == quote || rest[*at..].starts_with(b"?>");
                match (1..rest.len()).find(ends) {
                    Some(at) if rest[at] == quote => self.give(at + 1, Token::Value),
                    _ => self.give(1, Token::Punctuation),
                }
            }
            b'=' => self.give(1, Token::Equals),
            byte if starts_name(byte) => {
                let len = self.count(|byte| in_name(byte) && byte != b'?');
                let assigned = rest[len..].trim_ascii_start().starts_with(b"=");
                let token = if assigned {
                    Token::AttributeName(Names::Not)
                } else {
                    Token::Punctuation
                };
                self.give(len, token);
            }
            _ => self.give(1, Token::Punctuation),
        }
    }

    /// The next piece in `<!DOCTYPE …>`, outside any declaration in its `[…]`.
    fn doctype(&mut self) {
        if self.state.quote != 0 {
            self.quoted(0);
            return;
        }
        if !self.blanks() {
            return;
        }
        let subset = self.state.doctype == Doctype::Subset;
        match self.rest()[0] {
            b'<' if subset && matches!(self.rest().get(1), Some(b'!' | b'?')) => self.markup(),
            b']' if subset => {
                self.state.doctype = Doctype::Head;
                self.give(1, Token::Punctuation);
            }
            b'[' if !subset => {
                self.state.doctype = Doctype::Subset;
                self.give(1, Token::Punctuation);
            }
            b'>' if !subset => {
                self.state.doctype = Doctype::Outside;
                self.give(1, Token::Punctuation);
            }
            // A tag here says that the declaration was left open.
            b'<' if self.rest().get(1).copied().is_some_and(starts_name) => {
                self.state.doctype = Doctype::Outside;
            }
            _ => self.declared(),
        }
    }

    /// The next piece in `<!ENTITY …>` and the like.
    fn declaration(&mut self) {
        if self.state.quote != 0 {
            self.quoted(0);
            return;
        }
        if !self.blanks() {
            return;
        }
        match self.rest()[0] {
            b'<' => self.state.inside = Inside::Text,
            b'>' => {
                self.state.inside = Inside::Text;
                self.give(1, Token::Punctuation);
            }
            _ => self.declared(),
        }
    }

    /// A word, a quoted text or a sign of a declaration.
    fn declared(&mut self) {
        match self.rest()[0] {
            quote @ (b'"' | b'\'') => {
                self.state.quote = quote;
                self.quoted(1);
            }
            byte if starts_name(byte) => {
                let len = self.count(|byte| {
                    starts_name(byte) || byte.is_ascii_digit() || b".-".contains(&byte)
                });
                let token = match &self.rest()[..len] {
                    b"SYSTEM" | b"PUBLIC" => Token::Declaration,
                    _ => Token::Punctuation,
                };
                self.give(len, token);
            }
            _ => self.give(1, Token::Punctuation),
        }
    }

    fn quoted(&mut self, from: usize) {
        let quote = self.state.quote;
        let rest = &self.rest()[from..];
        let len = match rest.iter().position(|&byte| byte == quote) {
            Some(at) => {
                self.state.quote = 0;
                from + at + 1
            }
            None => from + rest.len(),
        };
        self.give(len, Token::Quoted);
    }
}

/// How well the attribute `name` names its element, whatever its prefix: `x:Name`, `android:id`.
fn names(name: &[u8]) -> Names {
    if name.starts_with(b"xmlns:") {
        return Names::Not;
    }
    let colon = name.iter().rposition(|&byte| byte == b':');
    let own = &name[colon.map_or(0, |at| at + 1)..];
    if own.eq_ignore_ascii_case(b"name") {
        Names::Name
    } else if own.eq_ignore_ascii_case(b"id") {
        Names::Id
    } else if own.eq_ignore_ascii_case(b"key") {
        Names::Key
    } else {
        Names::Not
    }
}
