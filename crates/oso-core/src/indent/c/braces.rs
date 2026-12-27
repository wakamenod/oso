//! What a C or C++ `{` opens and where it closes (ADR 0215): a block, as a function's or a
//! statement's body, a lambda's or a header's; a class's members; a namespace's declarations;
//! or a brace list, as an initializer or an `enum`'s values. And what its `}` ends.
//!
//! Must not depend on: `buffer`; it reads the lexer's state.

use super::{C, Decl, Header, Kind, Owner, Statement, Token};

impl<const CPP: bool, const OBJC: bool> C<CPP, OBJC> {
    /// A `{` at `column`, the first token on its line when `first`, on a line indented to
    /// `indent`; in Objective-C, past an `@` when `boxed`.
    pub(super) fn open_brace(
        &mut self,
        column: usize,
        first: bool,
        indent: usize,
        label: Option<usize>,
        boxed: bool,
    ) {
        let size = self.settings.indent_size();
        if self.deeper > 0 {
            self.push(Kind::List, column, column, column);
            return;
        }
        if !self.at_statements() {
            self.brace_in_list(column, first, indent, boxed);
            return;
        }
        let (subs_from, _) = self.level_from();
        let statement = *self.statement();
        let (kind, close, header) = match (statement.header, statement.start) {
            (Header::Ready(owner), start) => {
                let start = start.unwrap_or(column);
                (
                    Kind::Block(owner),
                    if first { indent } else { start },
                    start,
                )
            }
            (_, None) => {
                if self.subs.len() > subs_from
                    && let Some(sub) = self.subs.pop()
                {
                    // A header's body, on the line after it.
                    (
                        Kind::Block(sub.owner),
                        if first { indent } else { sub.header },
                        sub.header,
                    )
                } else {
                    let close = if first {
                        indent
                    } else {
                        label.unwrap_or(column)
                    };
                    (Kind::Block(Owner::Plain), close, close)
                }
            }
            (_, Some(start)) => {
                let own = Self::brace(&statement, boxed);
                let kind = own.unwrap_or_else(|| brace_kind(&statement));
                let close = match kind {
                    _ if first => indent,
                    Kind::Block(Owner::Lambda) => indent,
                    _ if boxed => indent,
                    _ => start,
                };
                (kind, close, start)
            }
        };
        if !matches!(kind, Kind::Block(Owner::Lambda) | Kind::Class | Kind::List) {
            // The statement is its header and this body; it ends with the body's `}`.
            let statement = self.statement_mut();
            statement.header = Header::None;
            statement.start.get_or_insert(close);
        }
        if OBJC {
            self.parts().caret = false;
        }
        self.push(kind, close, close + size, header);
    }

    /// A `{` inside brackets: a lambda's body after `)`, `]` or `mutable`, a brace list
    /// otherwise.
    fn brace_in_list(&mut self, column: usize, first: bool, indent: usize, boxed: bool) {
        let size = self.settings.indent_size();
        let Some(&frame) = self.open.last() else {
            return;
        };
        if OBJC && std::mem::take(&mut self.parts().caret) {
            self.push(Kind::Block(Owner::Lambda), indent, indent + size, indent);
            return;
        }
        // C has no lambdas: there, `(T) {` is a compound literal's list.
        let lambda = matches!(frame.prev, Token::Close | Token::Blocky)
            || (frame.prev == Token::Word && frame.arrow);
        if CPP && lambda {
            self.push(Kind::Block(Owner::Lambda), indent, indent + size, indent);
            return;
        }
        let close = if first || boxed {
            indent
        } else if frame.kind == Kind::List && frame.element != Some(column) {
            frame.element.unwrap_or(frame.body)
        } else if frame.kind == Kind::List {
            // A list that starts an element, as the inner of `{{`, goes a level in.
            frame.body
        } else {
            // In brackets, as cc-mode, a list's `}` goes a level past its line for each
            // bracket it is in.
            let depth = self.open.len() - self.level;
            indent + size * depth
        };
        self.push(Kind::List, close, close + size, close);
    }

    /// A `}`: closes the innermost brace, and the brackets left open in it, and ends what it
    /// ends. Returns where the statement it closed the body of starts, for a `catch` after it.
    pub(super) fn close_brace(&mut self) -> Option<usize> {
        if self.deeper > 0 {
            self.deeper -= 1;
            return None;
        }
        while self
            .open
            .last()
            .is_some_and(|frame| matches!(frame.kind, Kind::Paren | Kind::Bracket | Kind::Angle))
        {
            self.pop();
        }
        let frame = self.pop()?;
        let lambda_in_list = !self.at_statements();
        match frame.kind {
            Kind::Block(Owner::If) if !lambda_in_list => self.end_statement(Some(frame.header)),
            Kind::Block(Owner::Do) if !lambda_in_list => {
                let statement = self.statement_mut();
                *statement = Statement::NONE;
                statement.after_do = Some(frame.header);
            }
            Kind::Block(Owner::Lambda) | Kind::Class | Kind::List => self.set_prev(Token::Brace),
            _ if lambda_in_list => self.set_prev(Token::Brace),
            _ => self.end_statement(None),
        }
        Some(frame.header)
    }
}

/// What a `{` in the statement `statement`, past its start, opens.
fn brace_kind(statement: &Statement) -> Kind {
    let block = if statement.value {
        Owner::Lambda
    } else {
        Owner::Plain
    };
    match statement.decl {
        Decl::Namespace if !statement.paren && !statement.value => return Kind::Namespace,
        Decl::Class if !statement.paren && !statement.value => return Kind::Class,
        Decl::Enum if !statement.paren && !statement.value => return Kind::List,
        _ => {}
    }
    match statement.prev {
        // `= (T) {` is a compound literal's list.
        Token::Paren if statement.value => Kind::List,
        Token::Paren => Kind::Block(Owner::Plain),
        Token::Close | Token::Blocky => Kind::Block(block),
        Token::Word if statement.arrow => Kind::Block(block),
        Token::None => Kind::Block(Owner::Plain),
        _ => Kind::List,
    }
}
