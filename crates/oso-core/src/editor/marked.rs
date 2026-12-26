//! Adding text with faces at the end of a log the host writes: a Flutter app's (ADR 0343) and a
//! run's (ADR 0361).
//!
//! Must not depend on: `command` or `keymap`, or what the text means; the host says which parts
//! have which face.

use std::ops::Range;

use super::Editor;
use crate::buffer::BufferId;
use crate::syntax::{Highlight, Highlights, Splice};

/// Where a text added to a log lies: `from` is the offset of its byte `cut`, as what was before
/// `cut` did not fit, and `taken` bytes of the log's start went for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Added {
    pub from: usize,
    pub cut: usize,
    pub taken: usize,
}

impl Added {
    /// Where `range` of the text added is in the log, if all of it is there.
    pub fn place(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let start = range.start.checked_sub(self.cut)?;
        Some(self.from + start..self.from + range.end - self.cut)
    }
}

impl Editor {
    /// Adds `text` at the end of the log `id`, an internal buffer whose highlights the host
    /// gives, with each of `marks`, byte ranges of `text` in order, in its face, taking out the
    /// oldest lines past `max` bytes. Cursors at the end stay at the end. Says where it lies.
    pub(super) fn append_marked(
        &mut self,
        id: BufferId,
        text: &str,
        max: usize,
        marks: &[(Range<usize>, Highlight)],
    ) -> Added {
        let Some(buffer) = self.buffer_mut(id) else {
            return Added::default();
        };
        let old = buffer.text().len();
        let mut highlights = (buffer.take_generated_highlights())
            .filter(|highlights| highlights.len() == old)
            .unwrap_or_else(|| Highlights::new(old));
        self.append_keeping_last(id, text, max);
        let Some(buffer) = self.buffer_mut(id) else {
            return Added::default();
        };
        let new = buffer.text().len();
        // A text past the whole was cut at its start, so what was before it is gone.
        let gone = (old + text.len()).saturating_sub(new);
        let added = Added {
            from: new.saturating_sub(text.len()),
            cut: gone.saturating_sub(old),
            taken: gone.min(old),
        };
        highlights.splice(&[Splice {
            start: 0,
            old_len: added.taken,
            new_len: 0,
        }]);
        let end = highlights.len();
        highlights.splice(&[Splice {
            start: end,
            old_len: 0,
            new_len: new - added.from,
        }]);
        highlights.replace(added.from..new, [(new - added.from, None)]);
        for (range, face) in marks {
            let start = added.from + range.start.saturating_sub(added.cut);
            let end = added.from + range.end.saturating_sub(added.cut);
            highlights.replace(start..end, [(end - start, Some(*face))]);
        }
        let _ = buffer.set_generated_highlights(highlights);
        added
    }
}
