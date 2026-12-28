//! A prompt that reads on the first row of the buffer float it was opened over (ADR 0253, as
//! amended on 2026-12-28): what narrows a list as it is typed. Any other prompt hides the float;
//! under this one it stays, a row shorter, so that the list shows what is typed as it is typed.
//!
//! Must not depend on: `command` or `keymap`, or the host's window; the host opens the prompt,
//! reads what is typed and writes the list.
//!
//! - It reads so only as the one prompt open, over the float, with a row left for the float's
//!   own: a prompt opened over it hides both, and in a float too short it floats as any other.
//! - The prompt's window is the selected one, so the keys and the input method are the prompt's;
//!   [`Editor::buffer_float_layout`] stays the layout of a float that has the keys itself.

use super::super::Editor;
use crate::buffer::{Buffer, BufferId};
use crate::frame::{CellRect, FloatRegions};
use crate::minibuffer::{self, Kind, Prompt, PromptId, PromptLayout};
use crate::selection::SelectionSet;
use crate::window::Window;

impl Editor {
    /// Makes the open prompt `prompt`, which reads a text, read on the first row of the buffer
    /// float it was opened over, which then stays shown below it. A prompt not open, or of
    /// another kind, is left as it is. Over a buffer withheld from agents, what is typed says
    /// something of that text, so it is kept as beside a secret: no history or socket gets it.
    pub fn set_prompt_in_float(&mut self, prompt: PromptId) {
        let withheld = (self.buffer_float().and_then(|id| self.buffer(id)))
            .is_some_and(Buffer::withheld_from_agents);
        let Some(each) = (self.prompts.iter_mut())
            .find(|each| each.id == prompt && matches!(each.kind, Kind::Text { .. }))
        else {
            return;
        };
        each.in_float = true;
        each.around_secret |= withheld;
        self.relayout_prompt();
    }

    /// Whether the prompt open reads on the first row of the buffer float, which shows below it.
    pub fn prompt_in_float(&self) -> bool {
        self.float_ask_row().is_some()
    }

    /// Closes the prompt that reads on the float's first row, as the float closes. One under
    /// another prompt stays, a float of its own from now on.
    pub(super) fn leave_float_prompt(&mut self) {
        if self.prompt_in_float() {
            self.close_innermost();
        } else if let Some(outermost) = self.prompts.first_mut() {
            outermost.in_float = false;
        }
    }

    /// The buffer float's window, the buffer it shows and where it goes, while it is on the
    /// screen: as [`Editor::buffer_float_layout`], and also under a prompt that reads on its
    /// first row, its text then starting on the row below.
    pub fn buffer_float_shown(&self) -> Option<(&Window, &Buffer, FloatRegions)> {
        let float = self.buffer_float.as_ref()?;
        let regions = match self.buffer_float_layout() {
            Some(regions) => regions,
            None => {
                self.float_ask_row()?;
                below_first(self.buffer_float_cells(float))
            }
        };
        let window = self.window_by_id(float.window)?;
        Some((window, self.shown(window), regions))
    }

    /// Puts the cursor of the buffer float's window at `at`, a list's chosen row, while the float
    /// shows `buffer` on the screen, also under a prompt on its first row. Nothing if it is there.
    pub fn set_buffer_float_cursor(&mut self, buffer: BufferId, at: usize) {
        if self.buffer_float() != Some(buffer) || self.buffer_float_shown().is_none() {
            return;
        }
        let Some(index) = self.buffer_float_index() else {
            return;
        };
        if self.windows[index].selections.primary().cursor == at {
            return;
        }
        self.windows[index].selections = SelectionSet::new(at);
        self.follow_window(index);
    }

    /// Where `prompt`, the innermost, reads with `message` on the buffer float's first row, if it
    /// does.
    pub(in crate::editor) fn float_ask_layout(
        &self,
        prompt: &Prompt,
        message: Option<&str>,
    ) -> Option<PromptLayout> {
        let row = self.float_ask_row()?;
        minibuffer::echo_row::on_line(row, &prompt.label, prompt.kind, message)
    }

    /// The row of the buffer float the one prompt open reads on, if it does.
    fn float_ask_row(&self) -> Option<CellRect> {
        let float = self.buffer_float.as_ref()?;
        let [prompt] = self.prompts.as_slice() else {
            return None;
        };
        if !prompt.in_float || prompt.beneath != float.window {
            return None;
        }
        let inner = self.buffer_float_cells(float).inner;
        (inner.rows > 1).then_some(CellRect { rows: 1, ..inner })
    }

    /// Sizes the buffer float's window to the rows it has, as a prompt on its first row opens and
    /// closes.
    pub(in crate::editor) fn fit_float_to_prompt(&mut self) {
        let (Some(float), Some(index)) = (self.buffer_float, self.buffer_float_index()) else {
            return;
        };
        if self.windows[index].size() != self.buffer_float_view(&float) {
            self.relayout_buffer_float();
        }
    }

    /// The size of `float`'s window: its text's cells, but for a prompt's row.
    pub(super) fn buffer_float_view(&self, float: &super::BufferFloat) -> crate::window::ViewSize {
        let regions = self.buffer_float_cells(float);
        Self::float_view(&match self.float_ask_row() {
            Some(_) => below_first(regions),
            None => regions,
        })
    }
}

/// `regions` with the text's first row given up.
fn below_first(regions: FloatRegions) -> FloatRegions {
    let inner = regions.inner;
    FloatRegions {
        inner: CellRect {
            row: inner.row + 1,
            rows: inner.rows.saturating_sub(1),
            ..inner
        },
        ..regions
    }
}

#[cfg(test)]
#[path = "narrowing_tests.rs"]
mod tests;
