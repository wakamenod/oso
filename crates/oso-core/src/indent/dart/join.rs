//! Where a Dart line goes after the tokens before it (ADR 0343): it closes a bracket, starts a
//! statement or element, or goes on with one, at a level that says how tightly its operator
//! binds. The same answer is given for a line asked about and applied when one is read.
//!
//! Must not depend on: `buffer`; it reads the lexer's state and the line's start.
//!
//! A level is where the operands of one operator, a chain's calls or a conditional's branches
//! sit. A line that goes on ends the levels that bind tighter than what it goes on with, then
//! sits at the level of its own binding, or opens one two levels past the one left. Only what
//! came before is read, so an operand split before a looser operator after it is known, as in
//! `a ==\n    b &&`, is not told from one that stands alone.

use super::super::pass::{is_word_byte, starts_with_word};
use super::token::{Operator, operator};
use super::{Annotation, Binding, Dart, Kind, Last, Level, Open};

/// The most levels kept, across all the brackets open: past them, a line that goes on sits with
/// the one before.
const MAX_LEVELS: usize = 256;

/// How wide `? ` and `: ` are: what follows one counts from past it.
const PAST_OPERATOR: usize = 2;

/// The words that start a clause on its own line.
const CLAUSE_WORDS: [&[u8]; 10] = [
    b"extends",
    b"implements",
    b"with",
    b"on",
    b"show",
    b"hide",
    b"when",
    b"case",
    b"in",
    b"if",
];

/// What a line that starts here does.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// It closes the bracket at hand.
    Close,
    /// It starts a statement or element.
    Start,
    /// It goes on: `keep` levels stay, then come its own, and one more inside that.
    GoOn {
        keep: usize,
        level: Level,
        inner: Option<Level>,
    },
}

/// Where a line goes, and what it does.
#[derive(Clone, Copy, Debug)]
pub(super) struct Join {
    pub(super) column: usize,
    step: Step,
}

fn start(column: usize) -> Join {
    Join {
        column,
        step: Step::Start,
    }
}

/// Whether `text` starts with a string: a quote, or an `r` before one.
fn starts_string(text: &[u8]) -> bool {
    let quote = |byte: Option<&u8>| matches!(byte, Some(b'"' | b'\''));
    quote(text.first()) || (text.first() == Some(&b'r') && quote(text.get(1)))
}

impl Dart {
    /// Where a line that starts with `text`, past its indentation, goes.
    pub(super) fn join(&self, text: &[u8]) -> Join {
        let Some(top) = self.top() else {
            return start(0);
        };
        let closes = match text.first() {
            Some(b'}' | b')' | b']') => true,
            Some(b'>') => top.kind == Kind::Angle,
            _ => false,
        };
        if closes {
            return Join {
                column: top.indent,
                step: Step::Close,
            };
        }
        if starts_with_word(text, b"else") {
            return start(top.condition);
        }
        if top.annotation != Annotation::None {
            return start(top.statement);
        }
        if top.last == Last::Header {
            let body = top.statement.saturating_add(self.settings.indent_size());
            return start(body);
        }
        let chain = text.starts_with(b".") || text.starts_with(b"?.");
        if top.is_between() && !(top.last == Last::BlockEnd && chain) {
            return start(self.rest(top, text));
        }
        self.goes_on(top, text)
    }

    /// Where a statement or element that starts with `text` goes in `open`.
    fn rest(&self, open: &Open, text: &[u8]) -> usize {
        let size = self.settings.indent_size();
        if open.kind == Kind::File {
            return 0;
        }
        let base = open.indent.saturating_add(size);
        let label =
            open.switch && (starts_with_word(text, b"case") || starts_with_word(text, b"default"));
        if (open.cases && !label) || (open.kind == Kind::Paren && !open.split) {
            base.saturating_add(size)
        } else {
            base
        }
    }

    /// Where a line that goes on with the statement at hand goes: by the token before it, or,
    /// if that ends an operand, by its own first one.
    fn goes_on(&self, top: &Open, text: &[u8]) -> Join {
        let size = self.settings.indent_size();
        match top.last {
            Last::Comma => return self.at(Binding::List),
            Last::ClauseWord => {
                return self.open_level(Binding::Clause, Binding::List, self.continuation());
            }
            Last::Assign => {
                return self.open_level(self.assigned(), Binding::Value, self.continuation());
            }
            Last::CaseArrow => {
                let mut join = self.open_level(Binding::Value, Binding::Value, size);
                if let Step::GoOn { level, .. } = &mut join.step {
                    level.open = false;
                }
                return join;
            }
            Last::Operator(binding) => return self.at(binding),
            _ => {}
        }
        if text.starts_with(b"//") || text.starts_with(b"/*") {
            return self.comment_line();
        }
        if text.starts_with(b"..") || text.starts_with(b"?..") {
            return self.cascade(size);
        }
        if text.starts_with(b".") || text.starts_with(b"?.") {
            return self.at(Binding::Chain);
        }
        if top.last == Last::Str && starts_string(text) {
            return self.at(Binding::Adjacent);
        }
        if text.starts_with(b"{") {
            return start(top.statement);
        }
        match operator(text) {
            Some((Operator::Question, _)) => return self.question(),
            Some((Operator::Colon, _)) => return self.conditional_or_initializers(top),
            Some((Operator::Binary(binding), _)) => return self.at(binding),
            _ => {}
        }
        if starts_with_word(text, b"as") || starts_with_word(text, b"is") {
            return self.at(Binding::TypeTest);
        }
        if CLAUSE_WORDS.iter().any(|word| starts_with_word(text, word)) {
            return self.at(Binding::Clause);
        }
        // A name after its type, or a statement after one with no `;`.
        if matches!(top.last, Last::Operand | Last::AngleEnd)
            && text.first().is_some_and(|&byte| is_word_byte(byte))
        {
            return match self.levels_here().last() {
                Some(&level) => self.go_on(self.levels.len() - 1, level, None),
                None => start(top.statement),
            };
        }
        self.at(Binding::Bare)
    }

    /// How many levels stay open for one that binds as `binding`: those that bind as loosely.
    fn keep(&self, binding: Binding) -> usize {
        let here = self.levels_here();
        let tighter = here
            .iter()
            .rev()
            .take_while(|level| level.binding > binding)
            .count();
        self.levels.len() - tighter
    }

    /// The column that the innermost of `keep` levels of the statement at hand counts from.
    fn column_of(&self, keep: usize) -> usize {
        let top = self.top();
        if keep > top.map_or(0, |open| open.levels)
            && let Some(level) = self.levels.get(keep - 1)
        {
            return level.column;
        }
        top.map_or(0, |open| open.statement)
    }

    /// A line whose part of the statement binds as `binding`: at its level, or one opened.
    fn at(&self, binding: Binding) -> Join {
        let keep = self.keep(binding);
        let from = self.top().map_or(0, |open| open.levels);
        let around = self.levels.get(from..keep).and_then(<[Level]>::last);
        if let Some(own) = around.filter(|level| level.binding == binding) {
            return self.go_on(keep - 1, *own, None);
        }
        let past = if self.lines_up(binding, around) {
            0
        } else {
            self.continuation()
        };
        let level = Level {
            binding,
            column: self.column_of(keep).saturating_add(past),
            open: false,
        };
        self.go_on(keep, level, None)
    }

    /// Whether the operands of `binding` line up with the first, inside `around` alone.
    fn lines_up(&self, binding: Binding, around: Option<&Level>) -> bool {
        let operator = (Binding::IfNull..Binding::Chain).contains(&binding);
        let infix = operator && binding != Binding::TypeTest;
        match (around, self.top()) {
            // Those of a value that starts on its own line.
            (Some(level), _) => {
                level.binding == Binding::Value
                    && level.open
                    && (infix || matches!(binding, Binding::Conditional | Binding::Adjacent))
            }
            // The one string among a call's arguments.
            (None, Some(top)) if binding == Binding::Adjacent => {
                top.call && top.split && !top.strings
            }
            // The patterns of a switch expression's case.
            (None, Some(top)) if binding == Binding::Or => {
                top.switch && top.kind == Kind::Elements && !top.arrow
            }
            _ => false,
        }
    }

    /// A line `past` past the level left once those tighter than `keep` are ended, at a new
    /// level that binds as `binding`.
    fn open_level(&self, keep: Binding, binding: Binding, past: usize) -> Join {
        let keep = self.keep(keep);
        let level = Level {
            binding,
            column: self.column_of(keep).saturating_add(past),
            open: true,
        };
        self.go_on(keep, level, None)
    }

    /// What an `=` ends the levels tighter than: what it assigns to, but not the cascade it is a
    /// section of.
    pub(super) fn assigned(&self) -> Binding {
        let cascade = |level: &Level| level.binding == Binding::Cascade;
        if self.levels_here().iter().any(cascade) {
            Binding::Cascade
        } else {
            Binding::Value
        }
    }

    /// A cascade's line: with its others, whose values may be open past them.
    fn cascade(&self, size: usize) -> Join {
        let from = self.top().map_or(0, |open| open.levels);
        let own = self
            .levels_here()
            .iter()
            .rposition(|level| level.binding == Binding::Cascade);
        match own {
            Some(own) => self.go_on(from + own, self.levels[from + own], None),
            None => self.open_level(Binding::Cascade, Binding::Cascade, size),
        }
    }

    /// A line that starts with `?`: inside the branch of one whose `:` is still to come, or with
    /// the one whose `:` it follows.
    fn question(&self) -> Join {
        let keep = self.keep(Binding::Branch);
        let from = self.top().map_or(0, |open| open.levels);
        let own = keep
            .checked_sub(2)
            .filter(|&own| own >= from && self.levels[own].binding == Binding::Conditional);
        let mut join = match own {
            Some(own) if !self.levels[own].open => self.go_on(own, self.levels[own], None),
            Some(_) => self.open_level(Binding::Branch, Binding::Conditional, self.continuation()),
            None => self.at(Binding::Conditional),
        };
        self.branch(&mut join, true);
        join
    }

    /// A line that starts with `:`: its `?`'s, or a constructor's initializers.
    fn conditional_or_initializers(&self, top: &Open) -> Join {
        let own = self
            .levels_here()
            .iter()
            .rposition(|level| level.binding == Binding::Conditional && level.open);
        if let Some(own) = own {
            let own = top.levels + own;
            let mut join = self.go_on(own, self.levels[own], None);
            self.branch(&mut join, false);
            return join;
        }
        if top.has_elements() || top.conditions > 0 {
            let mut join = self.at(Binding::Conditional);
            self.branch(&mut join, false);
            return join;
        }
        let column = top.statement.saturating_add(self.settings.indent_size());
        let level = Level {
            binding: Binding::Clause,
            column,
            open: false,
        };
        let first = Level {
            binding: Binding::List,
            column: column.saturating_add(PAST_OPERATOR),
            open: false,
        };
        self.go_on(top.levels, level, Some(first))
    }

    /// Opens the level past a `?` or `:`, whose `:` is still to come if `open`.
    fn branch(&self, join: &mut Join, open: bool) {
        let column = join.column.saturating_add(PAST_OPERATOR);
        if let Step::GoOn { level, inner, .. } = &mut join.step {
            level.open = open;
            *inner = Some(Level {
                binding: Binding::Branch,
                column,
                open: false,
            });
        }
    }

    /// A comment line inside a statement: with the line the statement goes on at.
    fn comment_line(&self) -> Join {
        let here = self.levels_here();
        let level = here
            .iter()
            .rfind(|level| !matches!(level.binding, Binding::Branch | Binding::Value));
        match level {
            Some(level) => start(level.column),
            None => self.at(Binding::Bare),
        }
    }

    fn go_on(&self, keep: usize, level: Level, inner: Option<Level>) -> Join {
        Join {
            column: level.column,
            step: Step::GoOn { keep, level, inner },
        }
    }

    /// Applies what the line at hand, indented to `indent`, does, as its first token is read:
    /// what goes on after it counts from where it is.
    pub(super) fn apply(&mut self, join: Join, indent: usize) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        match join.step {
            Step::Close => {}
            Step::Start => {
                self.levels.truncate(top.levels);
                top.start();
                top.statement = indent;
                top.last = Last::LineStart;
            }
            Step::GoOn { keep, level, inner } => {
                self.levels.truncate(keep);
                top.last = Last::LineStart;
                let moved = |level: Level| Level {
                    column: level
                        .column
                        .saturating_add(indent)
                        .saturating_sub(join.column),
                    ..level
                };
                for level in std::iter::once(level).chain(inner) {
                    if matches!(level.binding, Binding::Clause) {
                        top.heading = true;
                    }
                    if self.levels.len() < MAX_LEVELS {
                        self.levels.push(moved(level));
                    }
                }
            }
        }
    }

    /// Ends the levels that bind tighter than `binding`, which comes on the line at hand.
    pub(super) fn end_tighter(&mut self, binding: Binding) {
        let keep = self.keep(binding);
        self.levels.truncate(keep);
    }

    /// Opens a level at `column` for the initializers after a constructor's `:`.
    pub(super) fn initializers_at(&mut self, column: usize) {
        let from = self.top().map_or(0, |open| open.levels);
        self.levels.truncate(from);
        if self.levels.len() < MAX_LEVELS {
            self.levels.push(Level {
                binding: Binding::List,
                column,
                open: false,
            });
        }
    }

    /// The `:` of the innermost conditional still open came: whether there was one.
    pub(super) fn close_conditional(&mut self) -> bool {
        let from = self.top().map_or(0, |open| open.levels);
        let own = self.levels[from..]
            .iter()
            .rposition(|level| level.binding == Binding::Conditional && level.open);
        let Some(own) = own else {
            return false;
        };
        self.levels
            .truncate((from + own + 2).min(self.levels.len()));
        self.levels[from + own].open = false;
        true
    }
}
