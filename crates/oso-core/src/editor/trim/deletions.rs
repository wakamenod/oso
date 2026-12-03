//! Applying what a cleanup found (ADR 0113): its deletions as one edit, a splice each or, past
//! [`MANY_DELETIONS`], a few replacements of spans, with every window's cursors and marks
//! following the deletions themselves; and ranges moved through them.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads.

use std::ops::Range;

use super::MANY_DELETIONS;
use crate::buffer::{BufferId, Replacement, as_spans};
use crate::editor::Editor;
use crate::editor::follow::clip_selections;
use crate::selection::{OffsetEdit, SelectionSet, follow_ranges};
use crate::sum_tree::Bias;

/// `ranges` moved through `deletions`, both ascending and apart.
pub(super) fn after_deletions(
    mut ranges: Vec<Range<usize>>,
    deletions: &[Range<usize>],
) -> Vec<Range<usize>> {
    let edits: Vec<OffsetEdit> = deletions
        .iter()
        .map(|deletion| OffsetEdit {
            start: deletion.start,
            old_len: deletion.len(),
            new_len: 0,
        })
        .collect();
    follow_ranges(&mut ranges, &edits);
    ranges
}

impl Editor {
    /// Deletes `deletions` from `id`, as one edit. Many go in as `spans`, or spans built
    /// here, and every window's cursors and marks then follow the deletions themselves, not
    /// the spans, which would take them to a span's edge. Returns whether the text changed.
    pub(super) fn delete_ranges(
        &mut self,
        id: BufferId,
        deletions: &[Range<usize>],
        spans: Option<Vec<(Range<usize>, String)>>,
    ) -> bool {
        if deletions.is_empty() {
            return false;
        }
        if deletions.len() <= MANY_DELETIONS {
            let edits: Vec<Replacement<'_>> = deletions
                .iter()
                .map(|range| Replacement {
                    range: range.clone(),
                    text: "",
                })
                .collect();
            return self.apply_edits(id, &edits).is_ok();
        }
        let Some(buffer) = self.buffer(id) else {
            return false;
        };
        let spans = spans.unwrap_or_else(|| as_spans(buffer.text(), deletions));
        let steps: Vec<OffsetEdit> = deletions
            .iter()
            .map(|deletion| OffsetEdit {
                start: deletion.start,
                old_len: deletion.len(),
                new_len: 0,
            })
            .collect();
        let followed: Vec<(usize, SelectionSet)> = self
            .windows
            .iter()
            .enumerate()
            .filter(|(_, window)| window.buffer() == id)
            .map(|(index, window)| {
                let mut selections = window.selections.clone();
                selections.follow_edits(&steps, Bias::Left);
                (index, selections)
            })
            .collect();
        let edits: Vec<Replacement<'_>> = spans
            .iter()
            .map(|(range, text)| Replacement {
                range: range.clone(),
                text,
            })
            .collect();
        if self.apply_edits(id, &edits).is_err() {
            return false;
        }
        let Some(display) = self.buffer(id).map(crate::buffer::Buffer::display) else {
            return true;
        };
        for (index, mut selections) in followed {
            clip_selections(&mut selections, &display, &[], true, None);
            self.windows[index].selections = selections;
        }
        true
    }
}
