//! The prompts' histories as the host has them: carried from another instance, handed over
//! answer by answer for it to keep, and cleared (ADR 0072, ADR 0395).
//!
//! Must not depend on: `command` or `keymap`, or which histories the host keeps and where.
//!
//! - Only a prompt's answer that its history took is handed over. What isearch and a replace
//!   from it record, and a search that is listed, is words searched for, and is not.

use crate::editor::Editor;
use crate::minibuffer::RecordedAnswer;

impl Editor {
    /// Each history's name and answers, the newest first, which a restart carries to the
    /// instance that replaces this one (ADR 0090).
    pub fn histories(&self) -> impl Iterator<Item = (&str, impl Iterator<Item = &str>)> {
        self.histories.all()
    }

    /// Puts answers another instance's history `name` held, or the host's file (ADR 0395),
    /// behind what this one holds, the newest first, leaving out what a history would not keep
    /// (ADR 0090).
    pub fn carry_history(&mut self, name: &str, newest_first: impl IntoIterator<Item = String>) {
        self.histories.extend_older(name, newest_first);
    }

    /// The answers that went in a history since the last call, the oldest first, for the host to
    /// keep those it keeps.
    pub fn take_recorded_answers(&mut self) -> Vec<RecordedAnswer> {
        std::mem::take(&mut self.histories.answers)
    }

    /// Empties every prompt's history, and asks the host to empty what it keeps of them.
    pub fn clear_histories(&mut self) {
        self.histories.clear();
    }

    /// Whether the histories were cleared since the last call, for the host to clear its file.
    pub fn take_histories_cleared(&mut self) -> bool {
        std::mem::take(&mut self.histories.cleared)
    }

    /// Notes whether the answer the innermost prompt is about to give is a row of its list.
    pub(super) fn note_answer_listed(&mut self, listed: bool) {
        self.note_run_row(listed || self.default_taken().is_some());
        if let Some(prompt) = self.prompts.last_mut() {
            prompt.listed = listed;
        }
    }
}

#[cfg(test)]
mod tests;
