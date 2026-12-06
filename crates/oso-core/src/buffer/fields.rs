//! Fields: the only parts of an internal buffer's lines that take typing while it has them, as
//! a directory listing's names while they are edited (ADR 0134, "Editing names").
//!
//! Must not depend on: `window`, `editor` or `command`.
//!
//! - A field is one line's, from a column to a number of bytes before the line's end, so no edit
//!   inside one moves another, and finding the one an edit is in costs O(log n).
//! - An edit outside every field, across two, or that puts in a line break is refused whole, so
//!   the lines stay the ones the host knows by number. Undo replays only such edits, as the
//!   history is cleared when fields come and go.
//! - The text from before the first edit is kept, an O(1) clone, so that what changed can be
//!   told and taken back field by field.

use std::collections::BTreeMap;
use std::ops::Range;

use super::{Buffer, Replacement};
use crate::rope::Rope;

/// The fields of a buffer, and its text when they came.
#[derive(Clone, Debug)]
pub(crate) struct Fields {
    /// The byte column each field starts at.
    column: usize,
    /// Each line with a field, and how many bytes at its end are not in it.
    tails: BTreeMap<usize, usize>,
    /// The text when the fields came.
    before: Rope,
}

impl Fields {
    /// Fields from `column` on each of `lines` of `text`, each the given number of bytes long; a
    /// line too short for its field has none.
    pub(crate) fn new(
        text: &Rope,
        column: usize,
        lines: impl IntoIterator<Item = (usize, usize)>,
    ) -> Self {
        let last = text.max_point().row;
        let tails = lines
            .into_iter()
            .filter(|(line, _)| *line <= last)
            .filter_map(|(line, len)| {
                let tail = text.line_len(line).checked_sub(column)?.checked_sub(len)?;
                Some((line, tail))
            })
            .collect();
        Self {
            column,
            tails,
            before: text.clone(),
        }
    }

    /// The field of `line` in `text`, if it has one.
    fn range(&self, text: &Rope, line: usize) -> Option<Range<usize>> {
        let tail = *self.tails.get(&line)?;
        let start = text.line_start(line);
        let len = text.line_len(line);
        Some(start + self.column.min(len)..start + len.saturating_sub(tail))
    }

    /// Whether replacing `range` of `text` with `with` stays inside one field and puts in no
    /// line break.
    pub(crate) fn holds(&self, text: &Rope, range: &Range<usize>, with: &str) -> bool {
        if with.contains(['\n', '\r']) {
            return false;
        }
        let line = text.offset_to_point(range.start).row;
        self.range(text, line)
            .is_some_and(|field| field.start <= range.start && range.end <= field.end)
    }

    /// Each field whose text is not what it was, by its line, with its text now.
    pub(crate) fn changed(&self, text: &Rope) -> Vec<(usize, String)> {
        (self.tails.keys())
            .filter_map(|line| {
                let now = text.slice(self.range(text, *line)?).to_string();
                let was = self.range(&self.before, *line);
                let was = was.map(|was| self.before.slice(was).to_string());
                (was.as_deref() != Some(now.as_str())).then_some((*line, now))
            })
            .collect()
    }

    /// The replacements that give each changed field of `text` back its text from before.
    pub(crate) fn restoring(&self, text: &Rope) -> Vec<(Range<usize>, String)> {
        (self.changed(text).into_iter())
            .filter_map(|(line, _)| {
                let now = self.range(text, line)?;
                let was = self.range(&self.before, line)?;
                Some((now, self.before.slice(was).to_string()))
            })
            .collect()
    }
}

impl Buffer {
    /// Whether it has fields: the only parts of it that take typing (ADR 0134, "Editing
    /// names").
    pub fn has_fields(&self) -> bool {
        self.fields.is_some()
    }

    /// Gives it `fields`, or takes them away, its undo history cleared either way.
    pub(crate) fn set_fields(&mut self, fields: Option<Fields>) {
        self.fields = fields.map(Box::new);
        self.history.clear();
    }

    pub(crate) fn fields(&self) -> Option<&Fields> {
        self.fields.as_deref()
    }

    /// Whether every one of `edits` stays inside one of its fields, if it has any.
    pub(super) fn edits_in_fields(&self, edits: &[Replacement<'_>]) -> bool {
        let Some(fields) = &self.fields else {
            return true;
        };
        (edits.iter()).all(|edit| fields.holds(&self.text, &edit.range, edit.text))
    }
}

#[cfg(test)]
mod tests;
