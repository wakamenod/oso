//! What SQL's indentation rules keep of the brackets and blocks open at a line, and of the
//! statement at hand in each.
//!
//! Must not depend on: `buffer`, or the pieces' reader.

use super::words::{is_query, opens_query_inside};

/// What a frame is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// A bracket of elements.
    List,
    /// A bracket with a query in it.
    Query,
    /// A `CASE` that is a value.
    Case,
    /// A `CASE` that is a statement, whose arms hold statements.
    Arms,
    /// `BEGIN … END`.
    Block,
    If,
    /// `LOOP`, `REPEAT` or `WHILE … DO`.
    Loop,
    /// What a `DECLARE` alone on its line declares, up to `BEGIN`.
    Declare,
    /// The code in `$tag$ … $tag$`.
    Tag,
}

impl Kind {
    pub(super) fn is_bracket(self) -> bool {
        matches!(self, Self::List | Self::Query)
    }

    /// Whether what it holds is statements.
    pub(super) fn is_body(self) -> bool {
        !self.is_bracket() && self != Self::Case
    }

    /// Whether an `END` closes it.
    pub(super) fn has_end(self) -> bool {
        matches!(
            self,
            Self::Case | Self::Arms | Self::Block | Self::If | Self::Loop
        )
    }
}

/// What a statement's last piece was, as far as the line after cares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Last {
    #[default]
    Operand,
    Comma,
    Operator,
    As,
    For,
    Then,
}

/// How far a `WITH` has been read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum With {
    #[default]
    None,
    /// Its first query's name is next, on this line.
    Next,
    /// It is on `WITH`'s line, so the others start at `WITH`'s column.
    SameLine,
}

/// The statement, or a bracket's element, at hand.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Statement {
    /// Whether anything of it was read.
    pub(super) begun: bool,
    /// Where it starts.
    pub(super) column: usize,
    /// Where its query's clauses go, once it has one.
    pub(super) query: Option<usize>,
    /// Whether its query is one level in from it, as `FOR … IN`'s is.
    pub(super) query_inside: bool,
    /// Whether its `SELECT` and the like name rights or actions, not a query: `GRANT`'s.
    pub(super) no_query: bool,
    pub(super) merge: bool,
    /// Whether it makes a routine, whose `BEGIN` opens a block.
    pub(super) routine: bool,
    /// Whether it is a `WHILE` or `FOR`, whose `LOOP` or `DO` opens a block.
    pub(super) repeats: bool,
    /// Whether it is only a `DECLARE` so far.
    pub(super) declares: bool,
    /// Whether a block's `END` came just before, so that `IF` after it opens none.
    pub(super) after_end: bool,
    pub(super) with: With,
    pub(super) last: Last,
}

impl Statement {
    /// One that starts at `column` with `word`, or with something else if it is empty.
    pub(super) fn at(column: usize, word: &str) -> Self {
        Self {
            begun: true,
            column,
            query: is_query(word).then_some(column),
            query_inside: opens_query_inside(word),
            no_query: matches!(word, "grant" | "revoke" | "alter"),
            merge: word == "merge",
            repeats: matches!(word, "for" | "foreach" | "while"),
            declares: word == "declare",
            ..Self::default()
        }
    }

    /// Whether `word`, further on in it, starts its query.
    pub(super) fn starts_query(&self, word: &str) -> bool {
        self.query.is_none()
            && !self.no_query
            && match word {
                // `CREATE POLICY … FOR SELECT` names an action.
                "select" => self.last != Last::For || self.query_inside,
                _ => is_query(word) && self.last == Last::As,
            }
    }

    /// Where the clauses of a query that starts in it go.
    pub(super) fn query_column(&self, size: usize) -> usize {
        let inside = if self.query_inside { size } else { 0 };
        self.column.saturating_add(inside)
    }

    /// A line starts in it.
    pub(super) fn line_starts(&mut self) {
        if self.with == With::Next {
            self.with = With::None;
        }
    }
}

/// A bracket or block still open.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub(super) kind: Kind,
    /// Where its closer goes, and a word that parts it, such as `ELSE`.
    pub(super) close: usize,
    /// Where what it holds goes.
    pub(super) body: usize,
    /// Whether nothing in it was read yet.
    pub(super) fresh: bool,
    /// Whether an `IF`'s or a `WHEN`'s condition is being read, up to its `THEN`.
    pub(super) condition: bool,
    /// Whether what follows is an arm's statements, a level further in.
    pub(super) arm: bool,
    /// Whether a block's `EXCEPTION` came, after which it has arms.
    pub(super) handlers: bool,
    pub(super) statement: Statement,
}

impl Frame {
    pub(super) fn new(kind: Kind, close: usize, body: usize) -> Self {
        Self {
            kind,
            close,
            body,
            fresh: true,
            condition: false,
            arm: false,
            handlers: false,
            statement: Statement::default(),
        }
    }

    /// Where a statement or an element that starts in it goes.
    pub(super) fn next(&self, size: usize) -> usize {
        self.body.saturating_add(if self.arm { size } else { 0 })
    }
}
