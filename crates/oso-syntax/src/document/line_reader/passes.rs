//! A document in a language read line by line: its passes, and what they tell the rest of the document.
//!
//! Must not depend on: buffers, windows or faces, or a language's reader.

use std::time::Instant;

use super::super::clock::{Spent, Stopwatch};
use super::super::{Document, Failure, Parsed};
use super::of;
use crate::language::Language;
use crate::pending::Pending;
use crate::queries::Defined;

impl Document {
    /// Reads the text line by line until `deadline`, timed by `watch`, started now, and marks the lines it read
    /// again as to highlight; it fails once it has passed its limit. `None` once the table is
    /// current, as for a parse.
    pub(in crate::document) fn read_lines(
        &mut self,
        deadline: Instant,
        watch: &Stopwatch,
    ) -> Option<Parsed> {
        let limit = match self.lines {
            None => self.limits.0,
            Some(_) => self.limits.1,
        };
        let (limit, mut spent) = self.running.unwrap_or((limit, Spent::default()));
        let len = self.text.len();
        if self.lines.is_none() {
            self.lines = of(self.language).map(|reader| (reader.table)(len));
        }
        let read = match &mut self.lines {
            Some(table) => table.read(&self.text, deadline),
            None => Some(Vec::new()),
        };
        spent.add(watch);
        let Some(changed) = read else {
            if spent.total() >= limit {
                return Some(self.fail(Failure::TooSlow));
            }
            self.running = Some((limit, spent));
            return Some(Parsed::Paused);
        };
        match &self.waiting {
            // Edits that cannot be mapped: the next pass starts from nothing.
            Some((None, _)) => {}
            Some((Some(batch), _)) => {
                let mut moved = Pending::default();
                moved.add(changed);
                moved.map(batch);
                self.pending.add(moved.ranges().iter().cloned());
            }
            None => self.pending.add(changed),
        }
        self.current = true;
        self.running = None;
        None
    }

    /// Whether the document has what its pieces are painted from: a tree, or for a language with
    /// no grammar what its own reader keeps.
    pub(in crate::document) fn is_read(&self) -> bool {
        self.tree.is_some()
            || self.org.is_some()
            || self.diff.is_some()
            || self.lexyacc.is_some()
            || self.lines.is_some()
            || self.parts.is_some()
    }

    /// Whether the defuns of its language are found with its highlights: by a query, a walk or a line reader's pass.
    pub(crate) fn finds_defuns(&self) -> bool {
        matches!(
            self.language,
            Language::Vue
                | Language::Blade
                | Language::Literate
                | Language::Ocamllex
                | Language::Menhir
        ) || of(self.language).is_some()
            || Defined::of(self.language).is_some()
            || super::super::defuns::by_walk(self.language)
    }
}
