//! What Objective-C adds to C++'s indentation rules (ADR 0364).
//!
//! Must not depend on: `buffer`; it reads the lexer's state and one line's text.
//!
//! - The parts of a message and of a method's head line up by their colons. When the first one starts
//!   a line, the others go to its column.
//! - A block's body goes one level past the line its `{` is on, as a lambda's, and so do the lines in
//!   `@{ }` and `@[ ]` whose opener ends its line.
//! - A `case` goes one level in from its `switch`, and its lines one more.
//! - `@interface` and its kin end with their line, and the pass starts afresh at one at column 0, and at
//!   a method.

use super::scan::Scan;
use super::{C, Frame, Header, Kind, Owner, Statement, Token};
use crate::indent::pass::{is_word_byte, starts_with_word};

/// The parts of a message or of a method's head, `a:b c:d`, and what a statement or a bracket has of
/// Objective-C's own.
#[derive(Clone, Copy, Debug)]
pub(super) struct Parts {
    /// It is a message, or a method's head.
    pub(super) on: bool,
    /// The first part, once its `:` came.
    first: Option<Part>,
    /// The column of the token before, and whether it is the first on its line.
    last: (usize, bool),
    /// How many `?` came whose `:` did not.
    ternaries: u32,
    /// The column of the value after the last part's `:`, waiting for it while `value_next`.
    value: Option<usize>,
    value_next: bool,
    /// A block's `^` came whose `{` did not.
    pub(super) caret: bool,
    /// It is an `NS_ENUM(…)` or its kin.
    pub(super) is_enum: bool,
}

/// The first part of a message or a method's head.
#[derive(Clone, Copy, Debug)]
struct Part {
    /// The column its name starts at.
    name: usize,
    /// The column of its `:`.
    colon: usize,
    /// Whether it starts its line.
    leads: bool,
}

impl Parts {
    pub(super) const NONE: Self = Self {
        on: false,
        first: None,
        last: (0, false),
        ternaries: 0,
        value: None,
        value_next: false,
        caret: false,
        is_enum: false,
    };

    /// Of a message or a method's head.
    pub(super) const SOME: Self = Self {
        on: true,
        ..Self::NONE
    };

    /// Before the token that starts with `byte` at `column`, its line's first when `leads`.
    pub(super) fn token(&mut self, column: usize, leads: bool, byte: u8) {
        if byte != b':' {
            self.last = (column, leads);
        }
        if self.value_next {
            self.value = Some(column);
            self.value_next = false;
        }
    }

    /// A `:` at `column`: the end of a part's name, or a `?`'s.
    pub(super) fn colon(&mut self, column: usize) {
        if self.ternaries > 0 {
            self.ternaries -= 1;
        } else if self.on {
            let (name, leads) = self.last;
            self.first.get_or_insert(Part {
                name,
                colon: column,
                leads,
            });
            self.value = None;
            self.value_next = true;
        }
    }

    /// An operator that is no `:`.
    pub(super) fn operator(&mut self, token: &[u8]) {
        match token {
            b"?" => self.ternaries = self.ternaries.saturating_add(1),
            b"^" => self.caret = true,
            _ => {}
        }
    }

    /// The column of a line that starts with `text`: a part's by its `:`, but no farther left than
    /// `least`, or in the first one's column if that starts its line; a value's that goes on under the
    /// value; and any other's at `body`. After a value that `is_whole`, an empty line waits for a part.
    fn column_for(&self, text: &[u8], is_whole: bool, least: usize, body: usize) -> usize {
        let Some(first) = self.first else {
            return body;
        };
        let part = part_len(text).filter(|_| self.ternaries == 0);
        match part {
            Some(_) if first.leads => first.name,
            Some(len) => first.colon.saturating_sub(len).max(least),
            None if text.is_empty() && is_whole => first.name,
            None => self.value.unwrap_or(body),
        }
    }
}

/// Whether a value may end after `token`.
fn is_whole(token: Token) -> bool {
    !matches!(token, Token::None | Token::Comma | Token::Operator)
}

/// The length of the part of a selector `text` starts with, up to its `:`.
fn part_len(text: &[u8]) -> Option<usize> {
    let len = text.iter().take_while(|&&byte| is_word_byte(byte)).count();
    (text.get(len) == Some(&b':') && text.get(len + 1) != Some(&b':')).then_some(len)
}

/// Whether `text` starts with `@private` or its kin.
pub(super) fn is_access(text: &[u8]) -> bool {
    text.first() == Some(&b'@')
        && [b"private".as_slice(), b"public", b"protected", b"package"]
            .iter()
            .any(|word| starts_with_word(&text[1..], word))
}

/// Whether `word`, after an `@`, is all of its statement with its line.
fn ends_with_line(word: &[u8]) -> bool {
    matches!(
        word,
        b"interface"
            | b"implementation"
            | b"protocol"
            | b"end"
            | b"optional"
            | b"required"
            | b"private"
            | b"public"
            | b"protected"
            | b"package"
    )
}

/// Whether a line at column 0 that starts with `line` starts a class, what one holds, or a method.
pub(super) fn is_anchor(line: &[u8]) -> bool {
    match line {
        [b'@', rest @ ..] => [
            b"interface".as_slice(),
            b"implementation",
            b"protocol",
            b"end",
            b"property",
            b"class",
            b"import",
            b"synthesize",
            b"dynamic",
            b"optional",
            b"required",
        ]
        .iter()
        .any(|word| starts_with_word(rest, word) && rest.get(word.len()) != Some(&b'(')),
        [b'-' | b'+', rest @ ..] => rest.trim_ascii_start().starts_with(b"("),
        _ => false,
    }
}

/// Whether a line that starts with `text` goes to column 0, whatever is left open before it: `@end` and
/// its kin do, and a method that `is_there` stays, as the same text may be a value's.
pub(super) fn is_at_column_0(text: &[u8], is_there: bool) -> bool {
    (is_there || text.first() == Some(&b'@')) && is_anchor(text)
}

impl<const CPP: bool, const OBJC: bool> C<CPP, OBJC> {
    /// Sets what a statement that starts with `byte` and `word` is, past an `@` with `at`.
    pub(super) fn starts(&mut self, scan: &Scan<'_>, byte: u8, word: &[u8]) {
        let top = self.level == 0;
        let statement = self.statement_mut();
        if top && matches!(byte, b'-' | b'+') {
            statement.parts = Parts::SOME;
        } else if scan.boxed {
            statement.line = ends_with_line(word);
            match word {
                b"finally" | b"autoreleasepool" => statement.header = Header::Ready(Owner::Plain),
                b"synchronized" => statement.header = Header::Condition(Owner::Other),
                _ => {}
            }
        }
    }

    /// The parts of the message or the head at hand.
    pub(super) fn parts(&mut self) -> &mut Parts {
        if self.at_statements() {
            &mut self.statement_mut().parts
        } else {
            let at = self.open.len() - 1;
            &mut self.open[at].parts
        }
    }

    /// What a `{` opens at the level of statements, past an `@` when `boxed`, where C's rules would
    /// tell otherwise.
    pub(super) fn brace(statement: &Statement, boxed: bool) -> Option<Kind> {
        let parts = statement.parts;
        match () {
            () if !OBJC => None,
            () if boxed || parts.is_enum => Some(Kind::List),
            () if parts.caret => Some(Kind::Block(Owner::Lambda)),
            // A class's variables.
            () if statement.line => Some(Kind::Class),
            () if parts.on => Some(Kind::Block(Owner::Plain)),
            () => None,
        }
    }

    /// Where a `}` goes: to the innermost `{`, past the brackets left open in it.
    pub(super) fn brace_column(&self) -> usize {
        let braces =
            |frame: &&Frame| !matches!(frame.kind, Kind::Paren | Kind::Bracket | Kind::Angle);
        self.open
            .iter()
            .rev()
            .find(braces)
            .map_or(0, |frame| frame.close)
    }

    /// A `;` ends a message left open before it, as none has one of its own.
    pub(super) fn ends_message(&mut self) {
        if (self.open.last()).is_some_and(|frame| frame.kind == Kind::Bracket) {
            while (self.open.last())
                .is_some_and(|frame| matches!(frame.kind, Kind::Paren | Kind::Bracket))
            {
                self.pop();
            }
        }
    }
}

/// Whether a `[` after `prev`, past an `@` when `boxed`, starts a message, not an index or an array.
pub(super) fn is_message(prev: Token, boxed: bool) -> bool {
    !boxed && !matches!(prev, Token::Word | Token::Close)
}

/// The column of a line that starts with `text` in the brackets `frame`, if it is a message.
pub(super) fn in_message(frame: &Frame, text: &[u8]) -> Option<usize> {
    let whole = is_whole(frame.prev);
    (frame.parts.on).then(|| frame.parts.column_for(text, whole, frame.close, frame.body))
}

/// The column of a line that starts with `text` and goes on with a method's head, from `start` with
/// levels of `size` columns.
pub(super) fn in_head(statement: &Statement, text: &[u8], start: usize, size: usize) -> usize {
    let whole = is_whole(statement.prev);
    (statement.parts).column_for(text, whole, start, start + size)
}
