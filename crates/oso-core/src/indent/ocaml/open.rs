//! What is open at a place in OCaml's code, for its indentation rules (ADR 0378).
//!
//! Must not depend on: the text; the rules tell it what they read.

/// What a frame is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// The items of the file, of a `struct`, a `sig` or an `object`.
    Items,
    /// `begin` or `do`.
    Block,
    Bracket,
    /// `let` or `and`, to its `in` or the next item. `head` until its `=`.
    Let {
        head: bool,
    },
    /// A `type`: a `|` in it is a constructor's. `head` until its `=`.
    Type {
        head: bool,
    },
    /// Any other item.
    Item {
        head: bool,
    },
    /// `match` or `try`, to its `with`.
    Match,
    /// The arms after a `with` or a `function`.
    Arms,
    /// What stands after an arm's `->`.
    Arm,
    /// `fun`, and past its `->`.
    Fun {
        head: bool,
        /// Whether it is an operator's last operand, as in `f >>= fun x ->`: what follows goes on below
        /// the statement, so that a chain does not walk to the right.
        chained: bool,
    },
    If,
    Then,
    Else,
    /// `while` or `for`, to its `do`.
    Loop,
}

impl Kind {
    /// Whether nothing in it can end or go on with what is around it.
    pub(super) fn holds(self) -> bool {
        matches!(self, Self::Items | Self::Block | Self::Bracket)
    }
}

/// Where the parts of a construct that a bracket holds alone go.
#[derive(Clone, Copy, Debug)]
pub(super) struct Tail {
    /// The `end` of a `struct`.
    pub(super) end: usize,
    /// The `|` of a `function`.
    pub(super) bar: usize,
    /// The body of a `fun`.
    pub(super) body: usize,
}

/// Something open.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub(super) kind: Kind,
    /// Where its closer goes, and what stands in it beside its contents: a `|`, `then`, `in`, `and`.
    pub(super) column: usize,
    /// Where its contents go if they start on a line of their own.
    pub(super) body: usize,
    /// Where the statement or the element at hand in it starts, once one has.
    pub(super) content: Option<usize>,
    /// The line it was opened on.
    pub(super) line: usize,
    /// Whether what it holds goes on past a `;`: after a `let … in` in it, or a chained `fun`.
    pub(super) greedy: bool,
    /// Whether that starts on the line of what the frame is of, past it.
    pub(super) hung: bool,
    /// Where the operand after the operator its last line starts with is: its arguments go one level in from it.
    pub(super) operand: Option<usize>,
    /// Where a value on a line of its own is, below the `=` or the `:` it belongs to: what goes on with it, as a
    /// `->`, goes there too.
    pub(super) value: Option<usize>,
    /// In a bracket: where the parts of what follows it at once go.
    pub(super) tail: Option<Tail>,
    /// The column the `|` of an arm stood at before the command moved its line.
    pub(super) stood: usize,
    /// How far in from their `|` the bodies of its arms are, once one stands on a line of its own.
    pub(super) width: Option<usize>,
}

impl Frame {
    pub(super) fn new(kind: Kind, column: usize, body: usize, line: usize) -> Self {
        Self {
            kind,
            column,
            body,
            content: None,
            line,
            greedy: false,
            hung: false,
            operand: None,
            value: None,
            tail: None,
            stood: column,
            width: None,
        }
    }

    /// Where the next statement in it goes.
    pub(super) fn next(&self) -> usize {
        self.content.unwrap_or(self.body)
    }

    /// The column that what a bracket at the end of the statement at hand holds is counted from.
    pub(super) fn base(&self, size: usize) -> usize {
        match (self.hung, self.kind) {
            (true, Kind::Arm) => self.body.saturating_sub(size),
            (true, _) if !self.kind.holds() => self.column,
            _ => self.next(),
        }
    }

    /// Its head has ended: what it holds starts, `body` in.
    pub(super) fn starts(&mut self, kind: Kind, body: usize) {
        self.kind = kind;
        self.body = body;
        self.content = None;
        self.operand = None;
        self.value = None;
        self.greedy = false;
    }
}
