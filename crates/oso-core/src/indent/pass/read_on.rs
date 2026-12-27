//! Reading on past where a pass stands, apart from it, for what follows a line rather than
//! what leads to it: Ruby's `end` that `RET` adds looks for the block's own (ADR 0217), and
//! Python's places for a line depend on the word it starts with (ADR 0347).
//!
//! Must not depend on: `buffer`, `motion` or `search`; it reads a rope.

use super::{Budget, Head, Lexer, Pass, Reader, Settings, measure};

impl<'a, L: Lexer + Clone> Pass<'a, L> {
    /// A pass where this one is, in its state, to read on apart from it.
    pub(in crate::indent) fn fork(&self) -> Self {
        Self {
            reader: Reader::new(self.reader.rope, self.reader.at),
            lexer: self.lexer.clone(),
            indent: None,
            moved: self.moved,
        }
    }
}

impl<L: Lexer> Pass<'_, L> {
    /// The start of the line here, without passing it, or none past the budget.
    pub(in crate::indent) fn head(
        &mut self,
        settings: Settings,
        budget: &mut Budget,
    ) -> Option<Head> {
        self.reader.head(settings.tab_width(), budget)
    }

    /// Reads on a line at a time, never starting afresh at an anchor, until `done` holds of
    /// the lexer after a line, given the line's indentation: true if it did, false at the end
    /// of the text, none past the budget.
    pub(in crate::indent) fn read_until(
        &mut self,
        settings: Settings,
        budget: &mut Budget,
        mut done: impl FnMut(&L, usize) -> bool,
    ) -> Option<bool> {
        while let Some(text) = self.reader.next(usize::MAX, budget) {
            let text = text.ok()?;
            let column = measure(text, settings.tab_width()).column;
            self.lexer.line(text, column);
            if done(&self.lexer, column) {
                return Some(true);
            }
        }
        Some(false)
    }
}
