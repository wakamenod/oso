//! The indentation rules of the languages of braces that a line reader of oso's own reads: SCSS (ADR 0386),
//! HCL (ADR 0387) and GraphQL (ADR 0388).
//!
//! Must not depend on: `buffer`, or what highlighting found; it reads the text itself.
//!
//! - What is a bracket, a string or a comment, the reader that the colours come from tells ([`Braces`]).
//! - A line in brackets goes one size in from the line that opened the innermost one, once however many it opened. A
//!   line that starts with a closer stands with the line that opened it, and what that line opens after it counts from there.
//! - What goes on with a statement outside them stands where the language says: one size in, or with its first line.
//! - A line in a string over lines keeps its indentation; a new one takes the line before's. So does one in a block
//!   comment, but one that starts with `*` goes one past the comment's opening column.

use std::marker::PhantomData;
use std::ops::Range;

use super::pass::{Columns, Head, Lexer, MAX_DEPTH, measure};
use super::{Answer, Settings};

mod graphql;
mod hcl;
mod scss;

pub(super) use graphql::Graphql;
pub(super) use hcl::Hcl;
pub(super) use scss::Scss;

/// What a piece of a line is, as far as the rules care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Piece {
    Open,
    Close,
    Comment,
    /// A `,` between the lines of a list.
    Comma,
    /// A `:` after a name.
    Colon,
    Other,
}

/// What a line starts inside of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Inside {
    /// A statement starts.
    Code,
    /// What a statement has in its brackets goes on.
    Brackets,
    /// A statement goes on, one size in from its first line.
    Statement,
    /// A list goes on, whose lines stand with its first one after a `,`, and else one size in.
    List,
    Comment,
    String,
}

/// A language's reader.
pub(super) trait Braces {
    type State: Copy + Default;

    /// Reads `line` from `state`, which it leaves as the next line's.
    fn read(state: &mut Self::State, line: &str, piece: impl FnMut(Range<usize>, Piece));

    fn inside(state: &Self::State) -> Inside;

    /// Whether a line that starts with `head`, or a new empty one, goes on with the statement before it, whose last piece
    /// is `last` and whose line before this one `is_indented` past its first: always, where the language ends statements.
    fn goes_on(head: Option<u8>, last: Piece, is_indented: bool) -> bool {
        let _ = (head, last, is_indented);
        true
    }

    /// Whether a line in brackets that starts with `head` adds to the one before it, and so goes one level further in.
    fn adds_to_the_line_before(head: u8) -> bool {
        let _ = head;
        false
    }

    /// Whether a line that starts with `line`, at column 0, starts outside everything.
    fn is_anchor(line: &[u8]) -> bool;
}

pub(super) struct Rules<B: Braces> {
    settings: Settings,
    state: B::State,
    /// The column that the lines in each bracket open count from, and how many more are open.
    open: Vec<usize>,
    deeper: usize,
    /// The indentation of the statement's first line.
    statement: usize,
    /// The last piece that is no comment.
    last: Piece,
    /// The indentation of the nearest line before that is not blank.
    last_indent: usize,
    /// The column of the block comment at hand.
    comment: usize,
    language: PhantomData<B>,
}

impl<B: Braces> Lexer for Rules<B> {
    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            state: B::State::default(),
            open: Vec::new(),
            deeper: 0,
            statement: 0,
            last: Piece::Other,
            last_indent: 0,
            comment: 0,
            language: PhantomData,
        }
    }

    fn reset(&mut self, settings: Settings) {
        let mut open = std::mem::take(&mut self.open);
        open.clear();
        *self = Self {
            open,
            ..Self::fresh(settings)
        };
    }

    fn is_anchor(line: &[u8]) -> bool {
        B::is_anchor(line)
    }

    fn after_line_before(settings: Settings, line: &[u8], column: usize, head: &[u8]) -> usize {
        let size = settings.indent_size();
        let mut column = column;
        if matches!(line.trim_ascii_end().last(), Some(b'{' | b'[' | b'(')) {
            column = column.saturating_add(size);
        }
        if matches!(head.first(), Some(b'}' | b']' | b')')) {
            column = column.saturating_sub(size);
        }
        column
    }

    fn is_inside(&self) -> bool {
        matches!(B::inside(&self.state), Inside::Comment | Inside::String)
    }

    fn is_in_comment(&self) -> bool {
        B::inside(&self.state) == Inside::Comment
    }

    fn line(&mut self, text: &str, indent: usize) {
        let written = measure(text, self.settings.tab_width());
        if written.blank {
            return;
        }
        self.last_indent = indent;
        let inside = B::inside(&self.state);
        if inside == Inside::Code {
            self.statement = indent;
        }
        // A block counts from the first line of its head.
        let head = match inside {
            Inside::Statement | Inside::List => self.statement,
            _ => indent,
        };
        let mut columns = Columns::new(text, written.bytes, indent, self.settings.tab_width());
        // What the line opens past what it closes stands with the line that opened that.
        let mut base = indent;
        let (open, deeper, comment) = (&mut self.open, &mut self.deeper, &mut self.comment);
        let last = &mut self.last;
        B::read(&mut self.state, text, |range, piece| {
            if piece != Piece::Comment {
                *last = piece;
            }
            match piece {
                Piece::Comment => {
                    if text[range.clone()].starts_with("/*") {
                        *comment = columns.at(range.start);
                    }
                }
                Piece::Open if open.len() < MAX_DEPTH => {
                    let of_head = base == indent && &text[range] == "{";
                    open.push(if of_head { head } else { base });
                }
                Piece::Open => *deeper += 1,
                Piece::Close if *deeper > 0 => *deeper -= 1,
                Piece::Close => base = open.pop().unwrap_or(base),
                Piece::Comma | Piece::Colon | Piece::Other => {}
            }
        });
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        let inside = B::inside(&self.state);
        match inside {
            Inside::Comment => {
                return Some(head.in_comment(new, Some(self.comment), self.last_indent));
            }
            Inside::String if new => return Some(Answer::Column(self.last_indent)),
            Inside::String => return Some(Answer::Keep),
            _ => {}
        }
        if self.deeper > 0 {
            return None;
        }
        let size = self.settings.indent_size();
        let innermost = self.open.last().copied();
        if let Some(column) = innermost
            && matches!(head.first(), Some(b')' | b']' | b'}'))
        {
            return Some(Answer::Column(column));
        }
        Some(Answer::Column(match inside {
            // The `{` of its block, on a line of its own, stands with its first line.
            Inside::Statement if head.first() == Some(b'{') => self.statement,
            Inside::Statement
                if !B::goes_on(head.first(), self.last, self.last_indent > self.statement) =>
            {
                self.statement
            }
            Inside::Statement => self.statement.saturating_add(size),
            Inside::List if self.last == Piece::Comma => self.statement,
            Inside::List => self.statement.saturating_add(size),
            _ => {
                let column = innermost.map_or(0, |column| column.saturating_add(size));
                // The value of a map's key, on a line of its own.
                let value = inside == Inside::Brackets
                    && (self.last == Piece::Colon
                        || head.first().is_some_and(B::adds_to_the_line_before));
                column.saturating_add(if value { size } else { 0 })
            }
        }))
    }
}
