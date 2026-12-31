//! A question with keys of its own: asking it, for the person or for the agent channel, and the key
//! that answers it, which leaves its command to run with that key.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher runs what the answer names.

use super::super::Editor;
use crate::minibuffer::{KeyAnswer, Kind, Outcome, PromptError, PromptId};

impl Editor {
    /// Asks `question`, answered by the keys of `answers`, at most
    /// [`MOST_KEYS`](crate::minibuffer::MOST_KEYS) and none a default: each runs `command`,
    /// confirmed, which is told the key, so any of them may act. `C-g` runs nothing.
    ///
    /// # Errors
    ///
    /// [`PromptError::TooDeep`] with [`MAX_DEPTH`](crate::minibuffer::MAX_DEPTH) open already.
    pub fn ask_keyed(
        &mut self,
        question: impl Into<String>,
        command: &'static str,
        answers: &'static [KeyAnswer],
    ) -> Result<PromptId, PromptError> {
        self.open_prompt(question, Kind::Keyed { command, answers })
    }

    /// Asks `question` for the agent channel, with keys of its own: it waits until the person goes to
    /// it, and `C-g` puts it off (ADR 0315). Each key of `answers` runs `command` as in
    /// a question of the person's own, the one that refuses too, so that the host learns which it was.
    ///
    /// # Errors
    ///
    /// [`PromptError::TooDeep`] with [`MAX_DEPTH`](crate::minibuffer::MAX_DEPTH) open already, if it
    /// is asked as what the person's answer runs, which opens at once.
    pub fn ask_for_agent_keyed(
        &mut self,
        question: impl Into<String>,
        command: &'static str,
        answers: &'static [KeyAnswer],
    ) -> Result<PromptId, PromptError> {
        self.for_agent(|editor| editor.open_prompt(question, Kind::Keyed { command, answers }))
    }

    /// Answers the innermost prompt's question with its key `key` and closes it, leaving its
    /// command and the key for [`Editor::take_prompt_outcome`].
    ///
    /// # Errors
    ///
    /// [`PromptError::NoPrompt`] unless the innermost prompt is a question with that key of its
    /// own.
    pub fn answer_question_key(&mut self, key: char) -> Result<(), PromptError> {
        let Some(prompt) = self.prompt() else {
            return Err(PromptError::NoPrompt);
        };
        let (id, agents) = (prompt.id(), prompt.from_agent());
        let Kind::Keyed { command, answers } = prompt.kind() else {
            return Err(PromptError::NoPrompt);
        };
        if !answers.iter().any(|answer| answer.key == key) {
            return Err(PromptError::NoPrompt);
        }
        self.save_some_answered(id);
        self.close_innermost();
        self.note_agents_answer(agents);
        self.outcome = Some(Outcome::RunKey(command, key));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
