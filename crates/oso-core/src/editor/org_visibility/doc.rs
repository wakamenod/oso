//! An Org buffer as a visibility command reads it, for [`super`]: its text and outline, the
//! folds it has, and where its headings, blocks and drawers are.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads.

use std::ops::Range;

use crate::buffer::BufferId;
use crate::editor::Editor;
use crate::org::{Hidden, Outline};
use crate::rope::Rope;

/// A fold's range as a key to sort and search by.
pub(super) fn key(range: &Range<usize>) -> (usize, usize) {
    (range.start, range.end)
}

/// An Org buffer as a command reads it: its text and outline.
pub(super) struct Doc<'a> {
    pub(super) id: BufferId,
    pub(super) name: &'a str,
    pub(super) text: &'a Rope,
    pub(super) outline: &'a Outline,
}

impl Doc<'_> {
    /// The folds now, told apart by kind.
    pub(super) fn hidden(&self, editor: &Editor) -> Hidden {
        let folds = editor
            .buffer(self.id)
            .map(|buffer| buffer.display().every_fold())
            .unwrap_or_default();
        Hidden::of(self.outline, folds)
    }

    /// The blocks' folds, sorted.
    pub(super) fn blocks(&self) -> Vec<Range<usize>> {
        let mut blocks: Vec<_> = self.outline.blocks.iter().map(|b| b.fold()).collect();
        blocks.sort_by_key(key);
        blocks
    }

    /// The fold of the innermost block or drawer whose first or last line holds `at`, as
    /// Org's element at point is.
    pub(super) fn container_at(&self, at: usize) -> Option<Range<usize>> {
        let row = self.text.offset_to_point(at).row;
        let line = self.text.line_start(row)..self.text.line_end(row);
        self.outline
            .blocks
            .iter()
            .chain(&self.outline.drawers)
            .filter(|container| {
                let first = container.range.start..container.opening_end;
                let last_start = self
                    .text
                    .line_start(self.text.offset_to_point(container.range.end).row);
                let last = last_start..container.range.end;
                contains(&first, &line) || contains(&last, &line)
            })
            .max_by_key(|container| container.range.start)
            .map(|container| container.fold())
    }

    /// Where the block or drawer whose fold is `fold` starts.
    pub(super) fn container_start(&self, fold: &Range<usize>) -> usize {
        self.outline
            .blocks
            .iter()
            .chain(&self.outline.drawers)
            .find(|container| container.fold() == *fold)
            .map_or(fold.start, |container| container.range.start)
    }

    /// The heading whose line holds `at`.
    pub(super) fn heading_at(&self, at: usize) -> Option<usize> {
        let index = self
            .outline
            .headings
            .partition_point(|heading| heading.line.start <= at)
            .checked_sub(1)?;
        (at <= self.outline.headings[index].line.end).then_some(index)
    }

    /// The start of the heading at or before `at`, as `org-back-to-heading` finds it.
    pub(super) fn heading_before(&self, at: usize) -> Result<usize, String> {
        let index = self
            .outline
            .headings
            .partition_point(|heading| heading.line.start <= at);
        match index.checked_sub(1) {
            Some(index) => Ok(self.outline.headings[index].line.start),
            None => Err(format!(
                "Before first headline at position {} in buffer {}",
                self.text.offset_to_char(at) + 1,
                self.name
            )),
        }
    }

    /// Where heading `index`'s subtree ends: at the next heading of its level or above, or
    /// the end.
    pub(super) fn subtree_end(&self, index: usize) -> usize {
        let level = self.outline.headings[index].level;
        self.outline.headings[index + 1..]
            .iter()
            .find(|heading| heading.level <= level)
            .map_or(self.text.len(), |heading| heading.line.start)
    }
}

/// Whether `line` lies within `lines`, a whole line or more.
fn contains(lines: &Range<usize>, line: &Range<usize>) -> bool {
    lines.start <= line.start && line.end <= lines.end
}
