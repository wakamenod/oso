//! Reading one line of Kotlin (ADR 0359): the brackets it opens and closes, its strings and
//! comments, and what each token leaves for the line after it.
//!
//! Must not depend on: `buffer`; it reads bytes. Every loop moves forward.

use super::super::pass::{Columns, HEAD_BYTES, MAX_DEPTH, is_word_byte};
use super::{Inside, Join, Kind, Kotlin, Last, Open, is_accessor};

/// A line as it is read.
struct Text<'a> {
    bytes: &'a [u8],
    columns: Columns<'a>,
    indent: usize,
}

/// What a template in a string is inside.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// A `"` string.
    Plain,
    /// A `"""` string.
    Raw,
    /// The code between `{` and `}`.
    Code,
}

/// Where the string whose text goes on at `at` ends, and whether it does on this line: past its
/// closing quotes, with the strings in its templates read as strings of their own.
fn string_end(line: &[u8], mut at: usize, raw: bool) -> (usize, bool) {
    let first = if raw { Part::Raw } else { Part::Plain };
    let mut part = first;
    // Around `part`; empty for a string with no template, which allocates nothing.
    let mut around: Vec<Part> = Vec::new();
    while let Some(&byte) = line.get(at) {
        let rest = &line[at..];
        let mut enter = None;
        let mut leave = false;
        match (part, byte) {
            (Part::Plain, b'\\') => at += 1,
            (Part::Plain, b'"') => leave = true,
            (Part::Raw, b'"') if rest.starts_with(b"\"\"\"") => {
                // More than three end with the last three.
                at += rest.iter().take_while(|&&byte| byte == b'"').count() - 1;
                leave = true;
            }
            (Part::Plain | Part::Raw, b'$') if rest.get(1) == Some(&b'{') => {
                at += 1;
                enter = Some(Part::Code);
            }
            (Part::Code, b'{') => enter = Some(Part::Code),
            (Part::Code, b'}') => leave = true,
            (Part::Code, b'"') if rest.starts_with(b"\"\"\"") => {
                at += 2;
                enter = Some(Part::Raw);
            }
            (Part::Code, b'"') => enter = Some(Part::Plain),
            (Part::Code, b'\'') => at = quoted_end(line, at + 1, b'\'') - 1,
            _ => {}
        }
        at += 1;
        if leave {
            match around.pop() {
                Some(outer) => part = outer,
                None => return (at.min(line.len()), true),
            }
        } else if let Some(inner) = enter {
            if around.len() >= MAX_DEPTH {
                return (line.len(), false);
            }
            around.push(part);
            part = inner;
        }
    }
    (line.len(), false)
}

/// Where the character or name opened before `at` by `quote` ends: past its closing quote, or at
/// the line's end.
fn quoted_end(line: &[u8], mut at: usize, quote: u8) -> usize {
    while let Some(&byte) = line.get(at) {
        at += 1;
        match byte {
            b'\\' if quote == b'\'' => at += 1,
            _ if byte == quote => break,
            _ => {}
        }
    }
    at.min(line.len())
}

/// How long the word or number `rest` starts with is: a number with its fraction.
fn word_len(rest: &[u8]) -> usize {
    let word = |from: usize| {
        rest[from..]
            .iter()
            .take_while(|&&byte| is_word_byte(byte) || byte == b'$')
            .count()
    };
    let len = word(0);
    let digit = |at: usize| rest.get(at).is_some_and(u8::is_ascii_digit);
    if digit(0) && rest.get(len) == Some(&b'.') && digit(len + 1) {
        return len + 1 + word(len + 1);
    }
    len
}

/// How long the `@` and the name `rest` starts with are, as `@get:JvmName` or `@a.B`.
fn annotation_len(rest: &[u8]) -> usize {
    1 + rest[1..]
        .iter()
        .take_while(|&&byte| is_word_byte(byte) || matches!(byte, b'.' | b':'))
        .count()
}

impl Kotlin {
    /// Reads a line, `text` without its line break, indented to `indent`.
    pub(super) fn lex(&mut self, text: &str, indent: usize) {
        let bytes = text.as_bytes();
        let lead = bytes
            .iter()
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .count();
        let mut line = Text {
            bytes,
            columns: Columns::new(text, lead, indent, self.settings.tab_width()),
            indent,
        };
        let mut at = lead;
        while at < bytes.len() {
            at = match self.inside {
                Inside::Comment { column, depth } => self.comment(bytes, at, column, depth),
                Inside::Raw { opens_at } => self.raw(bytes, at, opens_at),
                Inside::Code => self.code(&mut line, at),
            };
        }
    }

    /// Reads block comments, `depth` of them, on from `at`, as far as their end or the line's.
    fn comment(&mut self, line: &[u8], mut at: usize, column: usize, mut depth: usize) -> usize {
        while at < line.len() {
            if line[at..].starts_with(b"/*") {
                depth = depth.saturating_add(1);
                at += 2;
            } else if line[at..].starts_with(b"*/") {
                depth -= 1;
                at += 2;
                if depth == 0 {
                    self.inside = Inside::Code;
                    return at;
                }
            } else {
                at += 1;
            }
        }
        self.inside = Inside::Comment { column, depth };
        at
    }

    /// Reads a raw string on from `at`, as far as its end or the line's.
    fn raw(&mut self, line: &[u8], at: usize, opens_at: usize) -> usize {
        let (end, closed) = string_end(line, at, true);
        if closed {
            self.inside = Inside::Code;
            self.opens_at = opens_at;
        }
        end
    }

    /// Reads code from `at`, one token.
    fn code(&mut self, line: &mut Text<'_>, at: usize) -> usize {
        let bytes = line.bytes;
        let rest = &bytes[at..];
        let byte = rest[0];
        if matches!(byte, b' ' | b'\t' | b'\r') {
            return at + 1;
        }
        if rest.starts_with(b"//") || rest.starts_with(b"#!") {
            return bytes.len();
        }
        if rest.starts_with(b"/*") {
            let column = line.columns.at(at);
            self.inside = Inside::Comment { column, depth: 1 };
            return at + 2;
        }
        let last = |kotlin: &Self| kotlin.open.last().map(|top| top.last);
        if self.deeper == 0 {
            // An annotation's arguments, which stand right after its name.
            let arguments = matches!(byte, b'(' | b'[')
                && last(self) == Some(Last::Annotation)
                && at > 0
                && !matches!(bytes[at - 1], b' ' | b'\t');
            if !arguments {
                self.begin(rest, line.indent);
            }
            if byte == b'@' && last(self) == Some(Last::Start) {
                self.set_last(Last::Annotation);
                return at + annotation_len(rest);
            }
        }
        match byte {
            b'"' if rest.starts_with(b"\"\"\"") => {
                self.inside = Inside::Raw {
                    opens_at: self.opens_at,
                };
                self.raw_at = self.level(line.indent);
                self.set_last(Last::Operand);
                return at + 3;
            }
            b'"' => {
                self.set_last(Last::Operand);
                return string_end(bytes, at + 1, false).0;
            }
            b'\'' | b'`' => {
                self.set_last(Last::Operand);
                return quoted_end(bytes, at + 1, byte);
            }
            b'(' | b'[' | b'{' => {
                self.open_bracket(byte);
                return at + 1;
            }
            b')' | b']' | b'}' => {
                self.close_bracket();
                return at + 1;
            }
            _ => {}
        }
        if is_word_byte(byte) || byte == b'$' {
            let len = word_len(rest);
            let word = &rest[..len];
            if rest.get(len) != Some(&b'@') {
                if self.deeper == 0 {
                    self.word(word);
                }
                return at + len;
            }
            // `return@label`, or a label, which leaves what follows it as it was.
            if matches!(
                word,
                b"return" | b"break" | b"continue" | b"this" | b"super"
            ) {
                self.set_last(Last::Operand);
                return at + len + 1 + word_len(&rest[len + 1..]);
            }
            return at + len + 1;
        }
        if self.deeper > 0 {
            return at + 1;
        }
        let spaced = at > 0 && matches!(bytes[at - 1], b' ' | b'\t');
        at + self.operator(rest, spaced)
    }

    /// Before a token, the first of `rest`: the first of its line starts or goes on with a
    /// statement there, and one after a statement's end, a `=` or a header starts one on the same
    /// line.
    fn begin(&mut self, rest: &[u8], indent: usize) {
        // No more is looked at than an answer sees of its line, so that a long one costs its length.
        let rest = &rest[..rest.len().min(HEAD_BYTES)];
        let depth = self.open.len();
        let opens_at = self.opens_at;
        let head = !std::mem::replace(&mut self.started, true);
        let Some(top) = self.open.last() else {
            return;
        };
        let join = if head {
            self.join(top, rest)
        } else {
            match top.last {
                _ if matches!(rest[0], b'}' | b')' | b']' | b'{') => return,
                _ if rest.starts_with(b"->") => return,
                Last::Annotation => Join::Annotated,
                Last::Start => Join::Start,
                Last::Assign | Last::Header => Join::Body(opens_at),
                _ => return,
            }
        };
        let from = if head { indent } else { opens_at };
        match join {
            // The statement before ended, and no `else` came: none can any more.
            Join::Start | Join::Accessor(_) => {
                while self.ifs.last().is_some_and(|&(at, _)| at >= depth) {
                    self.ifs.pop();
                }
            }
            Join::Body(_) => {}
            Join::Annotated => {
                let accessor = is_accessor(rest);
                if let Some(top) = self.open.last_mut() {
                    top.last = Last::Start;
                    if accessor && top.property.is_some() {
                        top.header = Some(from);
                    } else if rest[0] != b'@' {
                        top.property = None;
                    }
                }
                return;
            }
            Join::Close | Join::With(_) | Join::In | Join::Else(_) => return,
        }
        let Some(top) = self.open.last_mut() else {
            return;
        };
        top.start(from);
        match join {
            Join::Accessor(_) => top.header = Some(from),
            // An annotation may be of the property's `get` or `set`.
            Join::Start if rest[0] != b'@' => top.property = None,
            _ => {}
        }
    }

    fn set_last(&mut self, last: Last) {
        if self.deeper == 0
            && let Some(top) = self.open.last_mut()
        {
            top.last = last;
            top.control = false;
        }
    }

    fn open_bracket(&mut self, byte: u8) {
        if self.deeper > 0 || self.open.len() > MAX_DEPTH {
            self.deeper = self.deeper.saturating_add(1);
            return;
        }
        let opens_at = self.opens_at;
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let open = if byte == b'{' {
            let kind = std::mem::replace(&mut top.block, Kind::Block);
            top.class = false;
            Open::new(kind, top.header.take().unwrap_or(opens_at))
        } else if std::mem::take(&mut top.control) && byte == b'(' {
            Open::new(Kind::Control, top.header.unwrap_or(opens_at))
        } else {
            let mut open = Open::new(Kind::Paren, opens_at);
            open.annotation = top.last == Last::Annotation;
            open
        };
        self.open.push(open);
    }

    /// Closes the innermost bracket, or one counted past the depth kept. One with no bracket open, as
    /// an anchor's `}` or `})`, ends a block before the text read.
    fn close_bracket(&mut self) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        let mut last = Last::Operand;
        if self.open.len() > 1
            && let Some(open) = self.open.pop()
        {
            self.opens_at = self.opens_at.min(open.indent);
            last = match open.kind {
                Kind::Control => Last::Header,
                Kind::Do => Last::DoEnd,
                _ if open.annotation => Last::Annotation,
                _ => Last::Operand,
            };
        }
        let depth = self.open.len();
        while self.ifs.last().is_some_and(|&(at, _)| at > depth) {
            self.ifs.pop();
        }
        self.set_last(last);
    }

    fn word(&mut self, word: &[u8]) {
        let depth = self.open.len();
        let owner = self.owner();
        let opens_at = self.opens_at;
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let before = top.last;
        top.control = false;
        top.last = Last::Operand;
        if before == Last::Dot {
            return;
        }
        match word {
            // The `while` of a `do` has no body.
            b"while" if before != Last::Start => {}
            b"if" | b"for" | b"while" => {
                if word == b"if" && self.ifs.len() < MAX_DEPTH {
                    self.ifs.push((depth, opens_at));
                }
                top.header = Some(opens_at);
                top.control = true;
            }
            // A `when`'s last branch.
            b"else" if top.kind == Kind::When && before == Last::Start => {}
            b"else" => {
                if owner.is_some() {
                    self.ifs.pop();
                }
                top.header = Some(owner.unwrap_or(opens_at));
                top.last = Last::Header;
            }
            b"do" => {
                top.header = Some(opens_at);
                top.block = Kind::Do;
                top.last = Last::Header;
            }
            b"when" => {
                top.header = Some(opens_at);
                top.block = Kind::When;
            }
            b"try" | b"catch" | b"finally" => top.header = Some(opens_at),
            b"class" | b"interface" | b"object" | b"fun" | b"constructor" | b"init" => {
                top.class |= matches!(word, b"class" | b"object");
                top.header.get_or_insert(opens_at);
            }
            b"val" | b"var" if top.has_statements() && top.header.is_none() => {
                top.property = Some(top.statement);
            }
            b"as" | b"by" | b"in" | b"is" | b"throw" => top.last = Last::GoesOn,
            _ => {}
        }
    }

    /// Reads the operator or mark `rest` starts with, after a blank or not, and tells its length.
    fn operator(&mut self, rest: &[u8], spaced: bool) -> usize {
        let Some(top) = self.open.last_mut() else {
            return 1;
        };
        top.control = false;
        let ends = matches!(top.last, Last::Operand | Last::DoEnd);
        let (last, len) = match rest {
            [b'-', b'>', ..] => {
                top.header = None;
                let last = match top.kind {
                    Kind::When => Last::Assign,
                    // A lambda's parameters.
                    Kind::Block if top.property.is_none() => Last::Start,
                    _ => Last::GoesOn,
                };
                (last, 2)
            }
            [b'?', b'.', ..] | [b':', b':', ..] => (Last::Dot, 2),
            [b'.', b'.', ..] => (Last::GoesOn, 2),
            [b'.', ..] => (Last::Dot, 1),
            [b'?', b':', ..] => (Last::GoesOn, 2),
            // A type's `?`, `!!`, `++` and `--` after what they are of.
            [b'?', ..] => (Last::Operand, 1),
            [b'!', b'!', ..] | [b'+', b'+', ..] | [b'-', b'-', ..] if ends => (Last::Operand, 2),
            [b'=' | b'!' | b'<' | b'>', b'=', ..] => {
                let more = usize::from(rest.get(2) == Some(&b'='));
                (Last::GoesOn, 2 + more)
            }
            [b'=', ..] => {
                top.header = None;
                top.class = false;
                (Last::Assign, 1)
            }
            [b'+' | b'-' | b'*' | b'/' | b'%', b'=', ..] => (Last::Assign, 2),
            // `import a.*`.
            [b'*', ..] if top.last == Last::Dot => (Last::Operand, 1),
            // A type's arguments end, unless it stands apart after an operand.
            [b'>', ..] if !(spaced && ends) => (Last::Operand, 1),
            [b';', ..] => (Last::Start, 1),
            // Of supertypes, or a constraint's or type parameters'.
            [b',', ..]
                if top.has_statements() && (top.header.is_some() || top.property.is_some()) =>
            {
                (Last::GoesOn, 1)
            }
            [b',', ..] => (Last::Start, 1),
            [b'@', ..] => (top.last, 1),
            _ => (Last::GoesOn, 1),
        };
        top.last = last;
        len
    }
}
