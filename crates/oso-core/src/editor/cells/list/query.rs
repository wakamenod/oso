//! A table's text as it was read for a list, with what was done to the table since, and what is asked of it (ADR 0384,
//! step 7).
//!
//! Must not depend on: `command` or `keymap`, or the lists' buffers.

use super::ListFailed;
use crate::buffer::Buffer;
use crate::csv::{Direction, Form};
use crate::rope::Rope;
use crate::selection::{OffsetEdit, follow_offset};
use crate::sum_tree::Bias;

/// The most edits that rows are followed through.
const MOST_EDITS: usize = 1 << 16;

/// The most columns that a list is sorted by, one where those before are equal.
const MOST_KEYS: usize = 3;

/// A table's text as it was read for a list.
pub(super) struct Read {
    pub(super) text: Rope,
    pub(super) form: Form,
    /// What was done to the table since, a step's edits each; none if that is not known.
    edits: Option<Vec<Vec<OffsetEdit>>>,
    pub(super) count: usize,
}

/// Which rows a list has, and how they go.
#[derive(Clone, Default)]
pub(super) struct Query {
    /// By which columns, the one that counts most last.
    pub(super) order: Vec<(usize, Direction)>,
    pub(super) words: String,
}

impl Read {
    pub(super) fn of(buffer: &Buffer) -> Result<Self, ListFailed> {
        let form = buffer.columns().ok_or(ListFailed::NoColumns)?;
        if buffer.loading().is_some() {
            return Err(ListFailed::Loading);
        }
        Ok(Self {
            text: buffer.text().clone(),
            form,
            edits: Some(Vec::new()),
            count: 0,
        })
    }

    /// The same text, with what was done to the table since.
    pub(super) fn again(&self) -> Self {
        Self {
            text: self.text.clone(),
            edits: self.edits.clone(),
            ..*self
        }
    }

    pub(super) fn follow(&mut self, steps: Option<&[Vec<OffsetEdit>]>) {
        let count = steps.map_or(MOST_EDITS, |steps| steps.iter().map(Vec::len).sum());
        self.count = self.count.saturating_add(count);
        match (&mut self.edits, steps) {
            (Some(edits), Some(steps)) if self.count < MOST_EDITS => {
                edits.extend_from_slice(steps);
            }
            (edits, _) => *edits = None,
        }
    }

    pub(super) fn is_changed(&self) -> bool {
        self.edits.as_ref().is_none_or(|edits| !edits.is_empty())
    }

    /// Where `offset` of this text is in the table's now.
    pub(super) fn now(&self, offset: usize) -> Option<usize> {
        let steps = self.edits.as_ref()?.iter();
        Some(steps.fold(offset, |at, edits| follow_offset(at, edits, Bias::Right)))
    }
}

impl Query {
    /// Sorts by `column` too, which then counts most: up, down where it was up, and by nothing where it was down.
    pub(super) fn sort_by(&mut self, column: usize) {
        match self.order.last() {
            Some(&(last, Direction::Up)) if last == column => {
                self.order.pop();
                self.order.push((column, Direction::Down));
            }
            Some(&(last, Direction::Down)) if last == column => self.order.clear(),
            _ => {
                self.order.retain(|(other, _)| *other != column);
                self.order.push((column, Direction::Up));
                let more = self.order.len().saturating_sub(MOST_KEYS);
                self.order.drain(..more);
            }
        }
    }
}
