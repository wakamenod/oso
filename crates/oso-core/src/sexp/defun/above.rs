//! The lines just above a defun's head that go with it (ADR 0190, Q2): comments, and what the
//! language writes before a definition, such as attributes, annotations or decorators.
//!
//! Must not depend on: `window` or `word`; it reads text over a display snapshot.

use super::lines::{LineAt, LinesBehind};
use super::{ByLines, Found, indent};
use crate::motion::{SEEK_COST, WalkBudget};
use crate::sexp::{Kind, ScanError, Table, charge, heads, lex};
use crate::syntax::Highlight;

/// How many lines a Python decorator may take after its first.
const DECORATOR_LINES: usize = 100;

/// Whether a line of Python starts with a decorator's `@`.
fn decorates(text: &[u8]) -> bool {
    text[indent(text)..].starts_with(b"@")
}

impl ByLines<'_> {
    /// Where the lines that go with `found` start above it, but not above `floor`.
    pub(super) fn above(
        &mut self,
        found: &Found,
        floor: usize,
        budget: &mut WalkBudget,
    ) -> Result<usize, ScanError> {
        self.above_line(found.line, floor, budget)
    }

    /// Where the lines that go with the line that starts at `line` start above it, but not
    /// above `floor`: comments alone, and in Rust and Swift attributes, in Dart, Java
    /// and Kotlin annotations, in Python decorators.
    pub(super) fn above_line(
        &mut self,
        line: usize,
        floor: usize,
        budget: &mut WalkBudget,
    ) -> Result<usize, ScanError> {
        let mut start = line;
        let mut lines = LinesBehind::new(self.syntax.display, line);
        // The lines passed in search of the `@` of a decorator over several, if any.
        let mut inside = 0;
        while start > floor {
            let Some(line) = lines.next(budget)? else {
                break;
            };
            if line.start < floor {
                break;
            }
            if self.is_above(line, lines.text(), budget)? {
                // A comment in the decorator's brackets does not say that there is one.
                if inside == 0 || decorates(lines.text()) {
                    (start, inside) = (line.start, 0);
                }
                continue;
            }
            // One over several lines ends with its bracket. Any other statement between a
            // decorator and here is after the definition it decorates.
            let goes_on = self.syntax.table == Table::Python
                && !line.blank
                && (inside > 0 || line.last == Some(b')'))
                && inside < DECORATOR_LINES
                && self.head_of(line, lines.text(), budget)?.is_none();
            if !goes_on {
                break;
            }
            inside += 1;
        }
        Ok(start)
    }

    /// Whether a line goes with the head below it: a comment alone, in Rust or PHP an attribute, in
    /// Python a decorator, or in Dart, Java, Kotlin or Groovy an annotation or in Swift or C# an attribute
    /// with no declaration after it.
    pub(super) fn is_above(
        &self,
        line: LineAt,
        text: &[u8],
        budget: &mut WalkBudget,
    ) -> Result<bool, ScanError> {
        let table = self.syntax.table;
        let blanks = indent(text);
        if line.blank {
            return Ok(false);
        }
        if table == Table::Rust && text[blanks..].starts_with(b"#[") {
            return Ok(true);
        }
        // One with a declaration on its line is a head, and is not asked about here.
        if table == Table::Php && text[blanks..].starts_with(b"#[") {
            return Ok(!matches!(line.last, Some(b';' | b'{' | b'}' | b',')));
        }
        if matches!(table, Table::Dart | Table::Java) && text[blanks..].starts_with(b"@") {
            return Ok(!matches!(line.last, Some(b';' | b'{' | b'}' | b',')));
        }
        // C#'s attributes stand in `[…]` alone on their line.
        if table == Table::CSharp && text[blanks..].starts_with(b"[") {
            return Ok(line.last == Some(b']'));
        }
        // Nothing ends a declaration on an annotation's line in Kotlin or Groovy, so the line is read.
        if (table == Table::Kotlin && heads::kotlin_stands_above(&text[blanks..]))
            || (table == Table::Groovy && heads::groovy_stands_above(&text[blanks..]))
        {
            return Ok(true);
        }
        if table == Table::ObjectiveC && blanks == 0 && heads::objc_stands_above(text, line.last) {
            // One that holds the lines to its fellow goes with no one of them.
            let text = text.trim_ascii_end();
            return Ok(!text.ends_with(b"_BEGIN") && !text.ends_with(b"_END"));
        }
        if table == Table::Python && decorates(text) {
            return Ok(true);
        }
        if table == Table::Swift && text[blanks..].starts_with(b"@") {
            return Ok(heads::swift_attributes(text));
        }
        if let Some(highlights) = self.syntax.highlights {
            charge(budget, SEEK_COST)?;
            let at = line.start + blanks;
            return Ok(highlights
                .run_at(at)
                .is_some_and(|(_, highlight)| highlight == Some(Highlight::Comment)));
        }
        if !lex::lexes(table) {
            return Ok(false);
        }
        let mut runs = Vec::new();
        lex::lex(table, text, 0, &mut runs);
        Ok(runs
            .iter()
            .find(|(range, _)| range.contains(&blanks))
            .is_some_and(|(_, kind)| *kind == Kind::Comment))
    }
}
