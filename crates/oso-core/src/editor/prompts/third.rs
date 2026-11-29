//! A question's third answer (ADR 0133): asking a question that has one, on `w`, and giving
//! it, which leaves its command to run as `y` leaves its own; and a question whose `n` runs a
//! command of its own (ADR 0191, E5).
//!
//! Must not depend on: `command` or `keymap`; the dispatcher runs what the answer names.

use super::super::Editor;
use crate::minibuffer::{self, Kind, Outcome, Prompt, PromptError, PromptId, Third};

impl Editor {
    /// Asks `question` as [`Self::ask_with`] does, with a third answer on `w`, which runs
    /// `third.command`, confirmed, as `y` runs `yes` (ADR 0133).
    ///
    /// # Errors
    ///
    /// [`PromptError::TooDeep`] with [`MAX_DEPTH`](crate::minibuffer::MAX_DEPTH) open already.
    pub fn ask_with_third(
        &mut self,
        question: impl Into<String>,
        yes: &'static str,
        verbs: [&'static str; 2],
        third: Third,
    ) -> Result<PromptId, PromptError> {
        self.ask_question(question, (yes, verbs), Some(third), None)
    }

    /// Asks `question` as [`Self::ask`] does, with `n` running `no`, confirmed, as `y` runs
    /// `yes`: for a question whose no is an answer, not a stop, as `y-or-n-p`'s in a chain of
    /// questions (ADR 0191, E5). `C-g` still runs nothing.
    ///
    /// # Errors
    ///
    /// [`PromptError::TooDeep`] with [`MAX_DEPTH`](crate::minibuffer::MAX_DEPTH) open already.
    pub fn ask_with_no(
        &mut self,
        question: impl Into<String>,
        yes: &'static str,
        no: &'static str,
    ) -> Result<PromptId, PromptError> {
        self.ask_question(question, (yes, minibuffer::VERBS), None, Some(no))
    }

    /// Opens the question `question`, `y` running `yes` and saying `verbs`, with its third
    /// answer and its `n` command, if any: what every way of asking comes to.
    pub(super) fn ask_question(
        &mut self,
        question: impl Into<String>,
        (yes, verbs): (&'static str, [&'static str; 2]),
        third: Option<Third>,
        no: Option<&'static str>,
    ) -> Result<PromptId, PromptError> {
        let kind = Kind::Question {
            yes,
            verbs,
            third,
            no,
        };
        self.open_prompt(question, kind)
    }

    /// Answers the innermost prompt's question with its third answer and closes it, leaving
    /// that answer's command for [`Editor::take_prompt_outcome`], as `y` does (ADR 0133).
    ///
    /// # Errors
    ///
    /// [`PromptError::NoPrompt`] unless the innermost prompt is a question with a third
    /// answer.
    pub fn answer_question_third(&mut self) -> Result<(), PromptError> {
        let Some(Kind::Question {
            third: Some(third), ..
        }) = self.prompt().map(Prompt::kind)
        else {
            return Err(PromptError::NoPrompt);
        };
        let agents = self.prompt().is_some_and(Prompt::from_agent);
        self.close_innermost();
        self.note_agents_answer(agents);
        self.outcome = Some(Outcome::Run(third.command));
        Ok(())
    }
}
