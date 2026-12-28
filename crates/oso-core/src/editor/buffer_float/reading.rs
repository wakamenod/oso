//! A buffer float of text to read (ADR 0193, "A float of text to read"): a test's results, a side
//! question's answers or the plan's usage, which motion, the region, isearch and a jump act in, as
//! they do in the floating terminal's copy (`copy`).
//!
//! Must not depend on: the host's keys, which say what runs in it and what does nothing.
//!
//! - Its buffer's mode says that it is text to read; a list, whose rows are chosen, and a call's
//!   questions are not.
//! - What its owner writes leaves a cursor and a region where they are, but a cursor at the end
//!   with no region, which follows the end.

use std::ops::Range;

use super::Shows;
use crate::buffer::{BufferId, Mode, Replacement};
use crate::editor::Editor;
use crate::editor::follow::Selected;
use crate::rope::Rope;
use crate::syntax::Highlights;

impl Shows {
    /// Whether the float is a window that keys and text commands act in, as a tiled one.
    pub(super) fn takes_keys(self) -> bool {
        matches!(self, Self::TerminalCopy | Self::Reading)
    }
}

impl Editor {
    /// Whether the buffer float shows now, and shows text to read, in which the host runs the
    /// commands that move and read (ADR 0193): not a list, a call's questions, a picture, a page
    /// or a terminal.
    pub fn buffer_float_reads(&self) -> bool {
        self.buffer_float_layout().is_some() && self.reading_float()
    }

    /// Replaces the text of the internal buffer `id` with `text`, highlighted as `highlights`,
    /// with no undo record. Only what differs between the first and the last changed character is
    /// written, so the cursors, the marks and the regions around it stay on their text; one in
    /// it goes to its start. A buffer float's cursor at the end follows it (ADR 0193). It costs
    /// one pass over both texts. Nothing happens to a buffer that is not internal, a terminal's,
    /// or one the editor shows by rules of its own.
    pub fn rewrite_internal_text(&mut self, id: BufferId, text: &str, highlights: Highlights) {
        let taken = |buffer: &&crate::buffer::Buffer| buffer.is_internal() && !buffer.is_terminal();
        let Some(buffer) = self.buffer(id).filter(taken) else {
            return;
        };
        if self.editor_shows_itself(id) {
            return;
        }
        let (old, new) = changed(buffer.text(), text);
        let edits = [Replacement {
            range: old,
            text: &text[new],
        }];
        if let Some(staged) = buffer.stage_internal(&edits) {
            let (display, steps) = (staged.display(), staged.steps());
            let moved =
                self.moved_selections(id, &display, steps, staged.changed(), Selected::Kept);
            let views = self.moved_views(id, &staged.drawn(), steps, staged.rewrap());
            // Nothing past this point can panic part way.
            if let Some(buffer) = self.buffer_mut(id) {
                buffer.commit_internal(staged);
            }
            for (index, set) in moved {
                self.windows[index].selections = set;
            }
            self.commit_views(id, views);
        }
        let _ = self.set_internal_highlights(id, highlights);
        if self.window().buffer() == id {
            self.follow_cursor();
        }
        self.wrap_views_on(id);
    }

    /// What the float opened on the internal buffer `buffer` shows.
    pub(super) fn shows_of(&self, buffer: BufferId) -> Shows {
        match self.buffer(buffer).map(crate::buffer::Buffer::mode) {
            Some(Mode::Fundamental | Mode::Jejeje | Mode::SideQuestion | Mode::Usage) => {
                Shows::Reading
            }
            _ => Shows::Internal,
        }
    }

    /// Whether a float of text to read is open, hidden or not.
    fn reading_float(&self) -> bool {
        (self.buffer_float.as_ref()).is_some_and(|float| float.shows == Shows::Reading)
    }

    /// Whether the prompts open were opened from a float of text to read.
    pub(in crate::editor) fn over_reading_float(&self) -> bool {
        self.reading_float() && !self.prompts.is_empty() && self.text_float_keys().is_some()
    }

    /// Whether a float of text to read shows the buffer `id` with a region.
    pub(super) fn float_region_shown(&self, id: BufferId) -> bool {
        self.reading_float()
            && self.buffer_float() == Some(id)
            && (self.buffer_float_index())
                .is_some_and(|at| self.windows[at].selections.mark_active().is_active())
    }

    /// Ends a search or a jump that goes on in the float as it closes, so that neither is left
    /// with its text gone from view.
    pub(super) fn leave_float_search(&mut self) {
        if self.reading_float() && self.buffer_float_index() == Some(self.selected) {
            self.isearch_leave();
            self.jump_end();
        }
    }
}

/// The part of `old` that differs from `new`, and the part of `new` that takes its place: what
/// is left once the longest start and end that both share are taken off, on character boundaries.
fn changed(old: &Rope, new: &str) -> (Range<usize>, Range<usize>) {
    let bytes = new.as_bytes();
    let mut start = 0;
    for chunk in old.chunks() {
        let rest = &bytes[start..];
        let same = (chunk.bytes().zip(rest)).take_while(|(a, b)| a == *b);
        let same = same.count();
        start += same;
        if same < chunk.len() {
            break;
        }
    }
    // Both hold the same bytes before it, so a boundary of one is a boundary of the other.
    start = floor(new, start);
    let most = old.len().min(new.len()) - start;
    let tail = old.slice(old.len() - most..old.len()).to_string();
    // `tail` may begin a little earlier, on a boundary: no byte is taken twice.
    let ends = tail.bytes().rev().zip(bytes.iter().rev()).take(most);
    let same = ends.take_while(|(a, b)| a == *b);
    let mut end = new.len() - same.count();
    while !new.is_char_boundary(end) {
        end += 1;
    }
    (start..old.len() - (new.len() - end), start..end)
}

/// The character boundary of `text` at or before `at`.
fn floor(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[cfg(test)]
mod tests;
