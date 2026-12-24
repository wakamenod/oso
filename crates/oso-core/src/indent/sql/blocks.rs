//! What each word of SQL does to the brackets and blocks open, and to the statement at hand.
//!
//! Must not depend on: `buffer`; it follows the pieces the rules hand it.

use super::frames::{Kind, Last, Statement, With};
use super::words::is_query;
use super::{Reading, Sql};
use crate::sql::{Defines, Token};

impl Sql {
    /// A statement or an element starts with `word`, unless one is at hand: at `place`, if it
    /// starts its line. Whether it does.
    pub(super) fn begins(&mut self, word: &str, place: Option<usize>) -> bool {
        let next = self.next_statement();
        if let Some(frame) = self.open.last_mut() {
            let fresh = std::mem::replace(&mut frame.fresh, false);
            if frame.kind == Kind::List && fresh && is_query(word) {
                frame.kind = Kind::Query;
            }
        }
        if self.statement().begun {
            return false;
        }
        *self.statement_mut() = Statement::at(place.unwrap_or(next), word);
        true
    }

    /// The `$tag$` that opens or closes a string of code.
    pub(super) fn tag(&mut self, place: Option<usize>) {
        if let Some(at) = self.innermost(|kind| kind == Kind::Tag) {
            self.close(at);
        } else {
            self.begins("", place);
            // In a bracket, the code goes with what the bracket's line starts.
            self.push(Kind::Tag, self.statement().column);
        }
        if let Some(statement) = self.tag_statement() {
            statement.last = Last::Operand;
        }
    }

    /// The statement at hand, unless a `$tag$` has just opened and it has none yet.
    fn tag_statement(&mut self) -> Option<&mut Statement> {
        (self.kind() != Some(Kind::Tag) || self.statement().begun).then(|| self.statement_mut())
    }

    /// Reads a word, in lower case, at `place` if it starts its line.
    pub(super) fn word(
        &mut self,
        line: &Reading<'_>,
        word: &str,
        token: Token,
        place: Option<usize>,
    ) {
        // `END IF`, `END LOOP` and their kin open nothing.
        if std::mem::take(&mut self.statement_mut().after_end)
            && matches!(word, "if" | "case" | "loop" | "while" | "repeat" | "for")
        {
            return;
        }
        if word == "end" && self.end() {
            return;
        }
        if word == "begin" && self.kind() == Some(Kind::Declare) && !self.statement().begun {
            self.close(self.open.len() - 1);
            let column = self.statement().column;
            *self.statement_mut() = Statement::at(place.unwrap_or(column), "begin");
            self.push(Kind::Block, self.statement().column);
            return;
        }
        // `CASE a WHEN`: the arms start past what it compares.
        let compared = word == "when"
            && self
                .open
                .last()
                .is_some_and(|frame| frame.kind == Kind::Arms && frame.condition);
        if (compared || !self.statement().begun) && self.parts(word) {
            return;
        }
        let first = self.begins(word, place);
        let size = self.size();
        let statement = self.statement_mut();
        statement.declares &= first;
        if !first && statement.starts_query(word) {
            statement.query = Some(statement.query_column(size));
        }
        statement.with = match (word, statement.with) {
            ("with", With::None) if first || statement.last == Last::As => With::Next,
            ("recursive", With::Next) => With::Next,
            ("select" | "insert" | "update" | "delete" | "values" | "merge", _) => With::None,
            (_, With::Next) => With::SameLine,
            (_, with) => with,
        };
        statement.last = match word {
            "as" => Last::As,
            "for" => Last::For,
            "then" => Last::Then,
            "and" | "or" | "xor" | "not" | "like" | "in" | "is" | "between" => Last::Operator,
            _ => Last::Operand,
        };
        statement.routine |= matches!(token, Token::Defines(Defines::Routine | Defines::Trigger));
        self.opens(line, word, first);
    }

    /// `END`: closes the innermost block or `CASE`, if there is one.
    fn end(&mut self) -> bool {
        let Some(at) = self.innermost(Kind::has_end) else {
            return false;
        };
        let value = self.open[at].kind == Kind::Case;
        self.close(at);
        let statement = self.statement_mut();
        statement.after_end = !value;
        statement.last = Last::Operand;
        true
    }

    /// A word that, where a statement would start, parts the block it is in: true if it did.
    fn parts(&mut self, word: &str) -> bool {
        let Some(frame) = self.open.last_mut() else {
            return false;
        };
        match (frame.kind, word) {
            (Kind::If, "else") => {}
            (Kind::If, "elsif" | "elseif") => {
                frame.condition = true;
                frame.statement = Statement::at(frame.close, word);
            }
            (Kind::Arms, "else") => frame.arm = true,
            (Kind::Block, "exception") => {
                frame.handlers = true;
                frame.arm = false;
            }
            (kind, "when") if kind == Kind::Arms || (kind == Kind::Block && frame.handlers) => {
                frame.condition = true;
                frame.arm = false;
                frame.statement = Statement::at(frame.body, word);
            }
            _ => return false,
        }
        true
    }

    /// Opens the block or `CASE` that `word` starts, if it does; `first` if it starts a statement.
    fn opens(&mut self, line: &Reading<'_>, word: &str, first: bool) {
        let body = self.bodies > 0;
        let column = self.statement().column;
        let routine = self.statement().routine;
        match word {
            "case" if first && body && self.kind().is_some_and(Kind::is_body) => {
                self.push(Kind::Arms, column);
                self.reads_condition(column);
            }
            "case" => {
                // On a clause's line, it stands where the clause's next lines go.
                let inside = if line.clause { self.size() } else { 0 };
                self.push(Kind::Case, line.indent.saturating_add(inside));
            }
            "begin" if body || routine => self.push(Kind::Block, column),
            "if" if first && body => {
                self.push(Kind::If, column);
                self.reads_condition(column);
            }
            "loop" if body => self.push(Kind::Loop, column),
            "repeat" if first && body => self.push(Kind::Loop, column),
            "do" if self.statement().repeats => self.push(Kind::Loop, column),
            "then" => {
                if let Some(frame) = self.open.last_mut().filter(|frame| frame.condition) {
                    frame.condition = false;
                    frame.arm = frame.kind != Kind::If;
                    frame.statement = Statement::default();
                }
            }
            _ => {}
        }
    }

    /// What follows in the block just opened, whose word is at `column`, is no statement: an `IF`'s
    /// condition, or what a `CASE` compares.
    fn reads_condition(&mut self, column: usize) {
        if let Some(frame) = self.open.last_mut().filter(|frame| frame.fresh) {
            frame.condition = true;
            frame.statement = Statement::at(column, "");
        }
    }

    /// The line ends: a `DECLARE` alone on it takes the lines after it.
    pub(super) fn line_ends(&mut self) {
        let statement = self.statement();
        if statement.declares && self.deeper == 0 && self.bodies > 0 {
            let column = statement.column;
            self.statement_mut().declares = false;
            self.push(Kind::Declare, column);
        }
    }
}
