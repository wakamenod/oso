//! Where a line of OCaml goes, by what it starts with and what is open before it (ADR 0378).
//!
//! Must not depend on: the lines before; the lexer has read them.

use super::open::Kind;
use super::words::{Token, is_binding, is_item, next_token};
use super::{Before, Ocaml};

/// How far in the first arm or constructor goes with no `|` before it, which the others have.
const BAR: usize = 2;

/// Whether the word of `len` bytes `text` starts with is a constructor, not a module in a path.
fn is_constructor(text: &[u8], len: usize) -> bool {
    text[0].is_ascii_uppercase() && text.get(len) != Some(&b'.')
}

impl Ocaml {
    /// Where a line that starts with `text` goes, or none if the rules cannot tell.
    pub(super) fn column_of(&self, text: &[u8]) -> Option<usize> {
        let size = self.settings.indent_size();
        let top = self.top();
        let of = |found: Option<usize>| found.map(|found| self.open[found].column);
        let token = next_token(text);
        let told = match token {
            Token::Close(_) => of(self.innermost(|kind| kind == Kind::Bracket)),
            Token::Bar => self
                .nearest(|kind| matches!(kind, Kind::Arms | Kind::Type { .. }))
                .map(|found| match self.open[found].kind {
                    Kind::Arms => self.open[found].column,
                    _ => self.open[found].body,
                })
                .or_else(|| (top.kind == Kind::Bracket).then_some(top.column)),
            Token::Semicolon | Token::Comma => of(self.nearest(|kind| kind == Kind::Bracket)),
            Token::End | Token::Attribute(_) => {
                (self.nearest(|kind| kind == Kind::Items)).map(|found| self.open[found].next())
            }
            Token::Word(len) => self.column_of_word(&text[..len]),
            _ => None,
        };
        if told.is_some() {
            return told;
        }
        // The first constructor, after `type t =` or `type t = u =`.
        let defines = self.before == Before::Fresh || self.before == Before::Value(top.body);
        if defines
            && top.kind == (Kind::Type { head: false })
            && let Token::Word(len) = token
            && is_constructor(text, len)
        {
            return Some(top.body + BAR);
        }
        Some(match (self.before, token) {
            // Whose a comment is after a whole statement, nothing tells.
            (Before::Operand, Token::Comment) => return None,
            // The `=` below a long type.
            (Before::Operand, Token::Equals(_))
                if matches!(
                    top.kind,
                    Kind::Let { head: true } | Kind::Item { head: true }
                ) =>
            {
                top.column + size
            }
            (Before::Operand, Token::Operator(_) | Token::Arrow | Token::Equals(_)) => {
                top.value.unwrap_or_else(|| top.next())
            }
            (Before::Operand, Token::Colon) => top.column + size,
            // A parameter, further in than the body.
            (Before::Operand, _) if top.kind == (Kind::Let { head: true }) => top.column + 3 * size,
            (Before::Operand, _) => top.operand.unwrap_or_else(|| top.next()) + size,
            (Before::Value(column) | Before::Label(column), _) => column,
            // A first arm with no `|` leaves the place for one.
            (Before::Fresh, Token::Comment) if top.kind == Kind::Arms => top.column,
            (Before::Fresh, _) if top.kind == Kind::Arms => top.column + BAR,
            _ => top.next(),
        })
    }

    /// Where a line that starts with `word` goes, if the word tells.
    fn column_of_word(&self, word: &[u8]) -> Option<usize> {
        let of = |wanted: fn(Kind) -> bool| {
            let found = self.nearest(wanted)?;
            Some(self.open[found].column)
        };
        match word {
            b"end" | b"done" => (self.innermost(|kind| matches!(kind, Kind::Block | Kind::Items)))
                .map(|found| self.open[found].column),
            b"struct" | b"sig" => {
                let top = self.top();
                let bound = top.kind == (Kind::Item { head: false }) && top.content.is_none();
                bound.then_some(top.column)
            }
            b"in" => of(|kind| matches!(kind, Kind::Let { .. })),
            b"then" => of(|kind| kind == Kind::If),
            b"else" => of(|kind| kind == Kind::Then),
            b"with" => of(|kind| kind == Kind::Match).or_else(|| {
                let item = of(|kind| matches!(kind, Kind::Item { .. }))?;
                Some(item + self.settings.indent_size())
            }),
            b"do" => of(|kind| kind == Kind::Loop),
            b"when" => {
                let top = self.top();
                (top.kind == Kind::Arms).then(|| top.column + self.settings.indent_size())
            }
            _ if is_binding(word, b"and") => of(|kind| {
                matches!(
                    kind,
                    Kind::Let { .. } | Kind::Type { .. } | Kind::Item { .. }
                )
            }),
            _ if is_item(word) || is_binding(word, b"let") => {
                self.items().map(|items| self.open[items].next())
            }
            _ => None,
        }
    }
}
