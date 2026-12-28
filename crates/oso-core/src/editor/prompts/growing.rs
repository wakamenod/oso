//! The rows of a prompt's answer (ADR 0122, ADR 0241): a typed text's and a review draft's grow
//! with what is typed, wrapped as the prompt's window wraps it, up to what their kind takes, and
//! scroll past them.
//!
//! Must not depend on: `command` or `keymap`, or the host's window.
//!
//! - What an input method composes counts as typed text does, so its row is there before it is
//!   committed.
//! - On the echo row (ADR 0315, Q7) an answer keeps one row, and scrolls sideways.

use super::super::Editor;
use crate::buffer::{Buffer, BufferId};
use crate::minibuffer::{self, Prompt, PromptLayout};

/// The longest answer that is laid out again with what is composed in it, in bytes: it is
/// copied for that. A longer one has all its rows long before.
const MAX_COMPOSED_IN: usize = 16 * 1024;

impl Editor {
    /// Where `prompt`, one that reads no list, floats with `message`, saying `label`: its answer
    /// as many rows as its window wraps its text into, up to what its kind takes; low if its
    /// owner asked.
    pub(in crate::editor) fn text_prompt_layout(
        &self,
        prompt: &Prompt,
        label: &str,
        message: Option<&str>,
    ) -> PromptLayout {
        let anchor = self.float_anchor(self.family_of(prompt));
        let at = |rows| {
            minibuffer::growing_layout(anchor, label, prompt.kind, message, (rows, prompt.low))
        };
        let one = at(1);
        let most = minibuffer::most_rows(prompt.kind);
        if most == 1 {
            return one;
        }
        match self.answer_rows(prompt, one.input.columns, most) {
            1 => one,
            rows => at(rows),
        }
    }

    /// The rows `prompt`'s answer takes `columns` wide, what is being composed in it included,
    /// at most `most`.
    fn answer_rows(&self, prompt: &Prompt, columns: usize, most: usize) -> usize {
        let Some(buffer) = self.buffer(prompt.buffer) else {
            return 1;
        };
        let text = buffer.text();
        let composed = (self.inline_preedit())
            .filter(|_| self.current().0.buffer() == prompt.buffer && text.len() <= MAX_COMPOSED_IN)
            .map(|preedit| {
                let at = self.current().0.selections.primary().cursor;
                let mut whole = text.to_string();
                whole.insert_str(at, preedit.text());
                Buffer::from_text("composed", &whole)
            });
        let shown = composed.as_ref().unwrap_or(buffer);
        minibuffer::rows_taken(&shown.display(), columns, most)
    }

    /// Whether the window at `index` is the innermost prompt's, with an answer that grows: it
    /// wraps as a tiled window does.
    pub(in crate::editor) fn is_growing_window(&self, index: usize) -> bool {
        index == self.selected && self.prompt().is_some_and(grows)
    }

    /// Sizes the innermost prompt's window to where its answer goes, and keeps the cursor of one
    /// that grows in view, as it wraps at that width.
    pub(in crate::editor) fn size_answer(&mut self) {
        let Some(layout) = &self.prompt_layout else {
            return;
        };
        let (rows, columns) = (layout.input.rows.max(1), layout.input.columns);
        let one_row = self.prompt_on_echo_row() || self.prompt_in_float();
        self.windows[self.selected].set_size(crate::window::ViewSize::new(rows, columns));
        let Some(prompt) = self.prompt().filter(|prompt| grows(prompt)) else {
            return;
        };
        let id = prompt.buffer;
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_wraps(!one_row);
        }
        self.follow_window(self.selected);
    }

    /// Lays the innermost prompt out again when the text of its `buffer` changed, as its answer
    /// may take more rows or fewer.
    pub(in crate::editor) fn answer_edited(&mut self, buffer: BufferId) {
        if (self.prompt()).is_some_and(|prompt| prompt.buffer == buffer && grows(prompt)) {
            self.relayout_prompt();
        }
    }

    /// Lays the innermost prompt out again when what is composed in it changed, as
    /// [`Self::answer_edited`] does.
    pub(in crate::editor) fn answer_composed(&mut self) {
        if self.is_growing_window(self.selected) {
            self.relayout_prompt();
        }
    }
}

/// Whether `prompt`'s answer takes more rows as it is typed.
fn grows(prompt: &Prompt) -> bool {
    prompt.candidates().is_none() && minibuffer::most_rows(prompt.kind) > 1
}

#[cfg(test)]
mod tests;
