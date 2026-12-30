//! What OCaml's words and brackets open and close, and the columns that gives (ADR 0378).
//!
//! Must not depend on: a new line's text; `place` tells where it goes.

use super::Lexer as _;
use super::open::{Kind, Tail};
use super::words::{is_binding, is_item, is_operator_word};
use super::{At, Before, Ocaml};

impl Ocaml {
    /// Notes that something starts at `at`, and gives the column a construct there has.
    pub(super) fn start(&mut self, at: At) -> usize {
        let fresh = self.before == Before::Fresh;
        let valued = matches!(self.before, Before::Value(_));
        let leads = std::mem::take(&mut self.leads);
        let width = at.indent.saturating_sub(self.top().column);
        if at.first
            && self.is_first_body()
            && (1..=2 * self.settings.indent_size()).contains(&width)
        {
            let arms = self.open.len() - 2;
            self.open[arms].width = Some(width);
        }
        let top = self.top_mut();
        if fresh {
            (top.operand, top.value) = (None, None);
        }
        if at.first && valued {
            (top.operand, top.value) = (Some(at.indent), Some(at.indent));
        } else if leads && !at.first {
            top.operand = Some(at.column);
        }
        if top.content.is_none() {
            top.hung = !at.first;
        } else if at.first && fresh {
            top.hung = false;
        }
        let column = match top.content {
            Some(_) if at.first && fresh => at.indent,
            Some(content) => {
                return if at.first { at.indent } else { content };
            }
            None if at.first => at.indent,
            None if matches!(top.kind, Kind::Bracket | Kind::Arms) => at.column,
            None => top.body,
        };
        top.content = Some(column);
        column
    }

    /// Opens a block or a bracket at `at`: where its closer goes, and its contents on a line of their own.
    fn hang(&mut self, at: At) -> (usize, usize) {
        let size = self.settings.indent_size();
        let top = *self.top();
        if let Some(tail) = top.tail.filter(|_| top.line == self.line) {
            self.start(at);
            return (tail.end, tail.end + size);
        }
        // `module M : S with type t = u = struct`: the item's, whatever stands before it.
        if matches!(top.kind, Kind::Item { .. }) && !at.first {
            self.start(at);
            return (top.column, top.column + size);
        }
        let around = top.content.is_none() && !at.first && top.kind != Kind::Bracket;
        let column = self.start(at);
        if around {
            (top.column, top.body)
        } else {
            (column, column + size)
        }
    }

    pub(super) fn bracket(&mut self, len: usize, at: At) {
        let size = self.settings.indent_size();
        let after = self.leads;
        let starts = at.first || self.top().content.is_none();
        self.start(at);
        let base = match self.label {
            Some(open) if open == self.open.len() => at.indent,
            _ => self.top().base(size),
        };
        self.push(Kind::Bracket, at.column, at.column + len);
        let tail = if at.first {
            Tail {
                end: at.indent,
                bar: at.indent + size,
                body: at.column + len + size,
            }
        } else if after {
            Tail {
                end: at.indent + 1,
                bar: at.indent + 1,
                body: at.indent + size,
            }
        } else {
            Tail {
                end: base + size,
                bar: base + size,
                body: base + size,
            }
        };
        if !self.lost {
            self.top_mut().tail = (at.first || !starts).then_some(tail);
        }
        self.before = Before::Fresh;
    }

    pub(super) fn operand(&mut self, at: At) {
        self.start(at);
        self.before = Before::Operand;
    }

    /// A `;` or, after its `else`, a `,` ends an `if`, but not a `let … in` in its branch.
    pub(super) fn leave_conditions(&mut self) {
        while matches!(self.top().kind, Kind::Then | Kind::Else) && !self.top().greedy {
            self.open.pop();
        }
    }

    pub(super) fn bar(&mut self, at: At) {
        let size = self.settings.indent_size();
        let found = self.nearest(|kind| matches!(kind, Kind::Arms | Kind::Type { .. }));
        let Some(found) = found else {
            self.start(at);
            self.before = Before::Operator;
            return;
        };
        self.open.truncate(found + 1);
        let stood = self.stood.cast_signed() - at.indent.cast_signed();
        let top = self.top_mut();
        (top.operand, top.value) = (None, None);
        if top.kind == Kind::Arms {
            if at.first {
                top.column = at.indent;
            }
            top.content = None;
            top.stood = top.column.saturating_add_signed(stood);
            // What goes on with a pattern, as its `when`.
            top.body = top.column + 2 * size;
        } else {
            let column = if at.first { at.indent } else { top.body };
            top.content = Some(column);
        }
        self.before = Before::Operator;
    }

    pub(super) fn arrow(&mut self) {
        let size = self.settings.indent_size();
        let top = *self.top();
        match top.kind {
            Kind::Fun { chained: true, .. } => {
                self.open.pop();
                let top = self.top_mut();
                top.body = top.next();
                top.content = None;
                top.greedy = true;
                self.before = Before::Fresh;
            }
            Kind::Fun { head: true, .. } => {
                let kind = Kind::Fun {
                    head: false,
                    chained: false,
                };
                self.top_mut().starts(kind, top.body);
                self.before = Before::Fresh;
            }
            Kind::Arms => {
                let width = top.width.unwrap_or(2 * size);
                self.push(Kind::Arm, top.column, top.column + width);
                self.top_mut().stood = top.stood;
                self.before = Before::Fresh;
            }
            _ => self.before = Before::Operator,
        }
    }

    pub(super) fn equals(&mut self, at: At) {
        let body = self.top().column + self.settings.indent_size();
        let kind = match self.top().kind {
            Kind::Let { head: true } => Kind::Let { head: false },
            Kind::Type { head: true } => Kind::Type { head: false },
            Kind::Item { head: true } => Kind::Item { head: false },
            _ => {
                self.start(at);
                let top = self.top();
                let from = if matches!(top.kind, Kind::Type { .. }) {
                    top.column
                } else {
                    top.next()
                };
                self.before = Before::Value(from + self.settings.indent_size());
                return;
            }
        };
        self.top_mut().starts(kind, body);
        self.before = Before::Fresh;
    }

    /// Starts an item in the items at `items`.
    fn item(&mut self, items: usize, kind: Kind, at: At) {
        self.open.truncate(items + 1);
        self.before = Before::Fresh;
        let column = self.start(at);
        self.push(kind, column, column + self.settings.indent_size());
        self.before = Before::Operator;
    }

    /// Opens a construct of an expression at `at`.
    fn construct(&mut self, kind: Kind, at: At) {
        let tail = self.top().tail.filter(|_| self.top().content.is_none());
        let after = self.leads && matches!(kind, Kind::Let { .. });
        let around = *self.top();
        let mut column = self.start(at);
        // `begin match` and `else match` are one thing.
        let begins = matches!(around.kind, Kind::Block | Kind::Else)
            && around.content.is_none()
            && !at.first;
        if begins && kind == Kind::Match {
            column = around.column;
        } else if after {
            column = at.column;
        } else if let (Kind::Arms, Some(Tail { bar, .. }), false) = (kind, tail, at.first) {
            column = bar;
        }
        self.push(kind, column, column + self.settings.indent_size());
        self.before = Before::Fresh;
    }

    pub(super) fn word(&mut self, word: &[u8], at: At) {
        let size = self.settings.indent_size();
        match word {
            _ if is_binding(word, b"let") => {
                let binds = matches!(word.get(3), None | Some(b'%'));
                let kind = Kind::Let { head: true };
                match self.items().filter(|_| binds) {
                    Some(items) => self.item(items, kind, at),
                    None => {
                        self.construct(kind, at);
                        self.before = Before::Operator;
                    }
                }
            }
            _ if is_binding(word, b"and") => self.and(at),
            b"in" => self.end_binding(),
            _ if is_item(word) => match self.items() {
                Some(items) => {
                    let kind = if word == b"type" {
                        Kind::Type { head: true }
                    } else {
                        Kind::Item { head: true }
                    };
                    self.item(items, kind, at);
                }
                None => self.before = Before::Operator,
            },
            b"struct" | b"sig" | b"object" | b"begin" => {
                let (column, _) = self.hang(at);
                let kind = if word == b"begin" {
                    Kind::Block
                } else {
                    Kind::Items
                };
                self.push(kind, column, column + size);
                self.before = Before::Fresh;
            }
            b"end" | b"done" => self.end_block(),
            b"match" | b"try" => self.construct(Kind::Match, at),
            b"function" => {
                self.construct(Kind::Arms, at);
                let top = self.top_mut();
                top.body = top.column;
            }
            b"fun" => self.fun(at),
            b"while" | b"for" => self.construct(Kind::Loop, at),
            b"if" => self.condition(at),
            b"with" | b"do" | b"then" | b"else" => self.middle(word),
            b"of" => {
                let top = self.top();
                let deep = if matches!(top.kind, Kind::Type { .. }) {
                    2
                } else {
                    1
                };
                self.before = Before::Value(top.next() + deep * size);
            }
            _ if is_operator_word(word) => self.before = Before::Operator,
            b"rec" | b"nonrec" | b"mutable" | b"private" | b"virtual" => {}
            _ => self.operand(at),
        }
    }

    /// `and` starts another binding of the `let` or the `type` it belongs to.
    fn and(&mut self, at: At) {
        let size = self.settings.indent_size();
        let found = self.nearest(|kind| {
            matches!(
                kind,
                Kind::Let { .. } | Kind::Type { .. } | Kind::Item { .. }
            )
        });
        if let Some(found) = found {
            self.open.truncate(found + 1);
            let top = self.top_mut();
            if at.first {
                top.column = at.indent;
            }
            let kind = match top.kind {
                Kind::Let { .. } => Kind::Let { head: true },
                Kind::Type { .. } => Kind::Type { head: true },
                _ => Kind::Item { head: true },
            };
            top.starts(kind, top.column + size);
        }
        self.before = Before::Operator;
    }

    fn fun(&mut self, at: At) {
        let size = self.settings.indent_size();
        let top = self.top();
        let chained = self.before == Before::Operator
            && top.content.is_some()
            && !matches!(top.kind, Kind::Bracket | Kind::Let { head: true });
        let top = *top;
        let bound = matches!(
            top.kind,
            Kind::Let { head: false } | Kind::Item { head: false }
        );
        let column = self.start(at);
        let body = match (top.content, at.first) {
            (None, true) if bound => at.indent,
            (_, true) => at.indent + size,
            (None, _) if top.kind == Kind::Bracket => {
                top.tail.map_or(at.column + size, |tail| tail.body)
            }
            (None, _) => top.body,
            _ => at.indent + size,
        };
        let kind = Kind::Fun {
            head: true,
            chained,
        };
        self.push(kind, column, body);
        self.before = Before::Fresh;
    }

    /// A word in the middle of a construct: what follows it is the construct's next part.
    fn middle(&mut self, word: &[u8]) {
        let size = self.settings.indent_size();
        let line = self.line;
        let (from, to) = match word {
            b"with" => (Kind::Match, Kind::Arms),
            b"do" => (Kind::Loop, Kind::Block),
            b"then" => (Kind::If, Kind::Then),
            _ => (Kind::Then, Kind::Else),
        };
        let Some(found) = self.nearest(|kind| kind == from) else {
            self.before = Before::Operator;
            return;
        };
        self.open.truncate(found + 1);
        let top = self.top_mut();
        // An early way out: `if … then … else` on one line, and the rest below.
        let level = match to {
            Kind::Arms => 0,
            Kind::Else if top.line == line => 0,
            _ => size,
        };
        top.starts(to, top.column + level);
        self.before = Before::Fresh;
    }

    /// A bracket that ends its line has its contents one level in from the line, not from itself.
    pub(super) fn end_of_line(&mut self) {
        if self.lost || self.is_inside() || self.before != Before::Fresh {
            return;
        }
        let size = self.settings.indent_size();
        let line = self.line;
        let [.., around, top] = &mut self.open[..] else {
            return;
        };
        if top.kind != Kind::Bracket || top.content.is_some() || top.line != line {
            return;
        }
        let column = around.base(size);
        (top.column, top.body) = (column, column + size);
    }

    /// What is no word, bracket or operator: a character, a label, or a `.`.
    pub(super) fn other(&mut self, text: &[u8], at: At) {
        // A `.` between two names starts nothing.
        if text != b"." || at.first {
            self.operand(at);
        } else {
            // On a line of its own after `type a.` stands the type.
            self.before = Before::Value(self.top().next() + self.settings.indent_size());
        }
        if text.last() == Some(&b':') {
            let mut from = self.top().next();
            if at.first {
                self.label = Some(self.open.len());
                from = at.indent;
            }
            self.before = Before::Label(from + self.settings.indent_size());
        }
    }

    pub(super) fn colon(&mut self) {
        let size = self.settings.indent_size();
        let top = self.top_mut();
        if let Kind::Item { head: true } = top.kind {
            top.content = None;
            self.before = Before::Fresh;
        } else {
            let deep = if matches!(top.kind, Kind::Type { .. }) {
                2
            } else {
                1
            };
            self.before = Before::Value(top.next() + deep * size);
        }
    }

    /// `in` ends a `let`: what follows goes under it.
    fn end_binding(&mut self) {
        if let Some(found) = self.nearest(|kind| matches!(kind, Kind::Let { .. })) {
            let column = self.open[found].column;
            self.open.truncate(found);
            let top = self.top_mut();
            top.content = Some(column);
            top.greedy = true;
        }
        self.before = Before::Fresh;
    }

    /// `end` or `done`.
    fn end_block(&mut self) {
        // The file's own items hold it all.
        let found = self.innermost(|kind| matches!(kind, Kind::Block | Kind::Items));
        if let Some(found) = found.filter(|&found| found > 0) {
            self.open.truncate(found);
        }
        self.before = Before::Operand;
    }

    /// `if`; an `else if` goes on with the `if` before.
    fn condition(&mut self, at: At) {
        let top = *self.top();
        if top.kind != Kind::Else || top.content.is_some() || at.first {
            return self.construct(Kind::If, at);
        }
        self.open.pop();
        let body = top.column + self.settings.indent_size();
        self.push(Kind::If, top.column, body);
        self.before = Before::Fresh;
    }
}
