//! A prompt's default (ADR 0138, step 14; ADR 0315, step 6): the host gives it once the prompt
//! is open, in one of three ways.
//!
//! Must not depend on: `command` or `keymap`; `M-n` and `M-p` reach it through `walk_history`.
//!
//! - **Offered** (`offer_prompt_default`), such as a rename's old name: while the answer is
//!   empty it shows dim at the answer's right, and `RET` takes it. `M-n` from what was typed
//!   shows it, and `M-p` from it gives what was typed back; past it, `M-n` is at the end. A
//!   walk of the history goes on from what was typed, as before.
//! - **Filled** (`fill_prompt`), such as a space's name to edit: the answer opens holding it,
//!   and `M-p` gives an empty one back. It is no default: an empty answer stays empty.
//! - **Said** (`say_prompt_default`), such as query-replace's last pair: it shows dim as an
//!   offered one does, but an empty `RET` gives the empty answer, for the command to take its
//!   own default, and `M-n` walks the history.
//!
//! A passphrase takes none, and in a prompt with a list the selected row is the default.

use crate::buffer::Replacement;
use crate::minibuffer::{Kind, Offer, OfferedBy, PromptError, PromptId};

use super::super::Editor;

impl Editor {
    /// Offers `text` as the default of the open prompt `prompt`: shown dim while its answer is
    /// empty, given by `RET` then, and by `M-n` from what was typed. Nothing changes for a
    /// prompt not open, or one whose buffer may hold secrets.
    pub fn offer_prompt_default(&mut self, prompt: PromptId, text: impl Into<String>) {
        self.give_default(prompt, text.into(), OfferedBy::Offer);
    }

    /// Fills the answer of the open prompt `prompt`, the innermost, with `text`, a value to
    /// edit; `M-p` gives an empty answer back, and `M-n` `text` again. It is no default: an
    /// empty answer stays empty. Nothing changes for a prompt not open or not the innermost, or
    /// one whose buffer may hold secrets.
    pub fn fill_prompt(&mut self, prompt: PromptId, text: impl Into<String>) {
        if self.prompts.last().is_some_and(|open| open.id == prompt) {
            self.give_default(prompt, text.into(), OfferedBy::Fill);
            let _ = self.walk_default(false);
        }
    }

    /// [`Editor::fill_prompt`] with a text that holds a secret yanked before: the prompt's buffer
    /// may hold secrets from then on, as if it were yanked there again.
    pub fn fill_prompt_with_secret(&mut self, prompt: PromptId, text: impl Into<String>) {
        self.fill_prompt(prompt, text);
        let buffer = (self.prompts.last()).filter(|open| open.id == prompt);
        if let Some(buffer) = buffer
            .map(|open| open.buffer)
            .and_then(|id| self.buffer_mut(id))
        {
            buffer.treat_as_secret();
        }
    }

    /// Says `text` as what an empty answer of the open prompt `prompt` stands for, shown dim
    /// while the answer is empty; `RET` gives the empty answer still, for its command to take
    /// its default, and `M-n` walks the history. Nothing changes for a prompt not open, or one
    /// whose buffer may hold secrets.
    pub fn say_prompt_default(&mut self, prompt: PromptId, text: impl Into<String>) {
        self.give_default(prompt, text.into(), OfferedBy::Say);
    }

    fn give_default(&mut self, prompt: PromptId, text: String, by: OfferedBy) {
        if let Some(open) = (self.prompts.iter_mut()).find(|open| open.id == prompt)
            && !matches!(open.kind, Kind::Passphrase)
        {
            open.default = Some(Offer {
                text: text.into(),
                in_answer: false,
                by,
            });
        }
    }

    /// A date prompt's day before anything is typed, offered as its default, as it opens.
    pub(in crate::editor) fn offer_date_default(&mut self) {
        let Some(prompt) = self.prompts.last_mut() else {
            return;
        };
        if let Kind::Date { default, .. } = prompt.kind {
            prompt.default = Some(Offer {
                text: default.to_string().into(),
                in_answer: false,
                by: OfferedBy::Offer,
            });
        }
    }

    /// The innermost prompt's answer: `selected`, its list's row, if any; else what is typed;
    /// else, for nothing typed, the offered default it shows, which an empty `RET` takes
    /// (ADR 0315).
    pub(super) fn answer_or_default(&self, selected: Option<String>) -> String {
        if let Some(selected) = selected {
            return selected;
        }
        if let Some(default) = self.default_taken() {
            return default.to_owned();
        }
        (self.prompts.last())
            .and_then(|prompt| self.buffer(prompt.buffer))
            .map_or_else(String::new, |buffer| buffer.text().to_string())
    }

    /// The offered default that the innermost prompt's `RET` takes now, as nothing is typed.
    pub(super) fn default_taken(&self) -> Option<&str> {
        let prompt = self.prompts.last()?;
        let empty = (self.buffer(prompt.buffer)).is_none_or(|buffer| buffer.text().is_empty());
        let offer = (prompt.default.as_ref()).filter(|offer| offer.by == OfferedBy::Offer)?;
        (empty && prompt.shown_default().is_some()).then_some(&*offer.text)
    }

    /// The innermost prompt's walk to or from its default, as `M-n` or (`older`) `M-p` makes it;
    /// `None` when the walk is the history's.
    pub(super) fn walk_default(&mut self, older: bool) -> Option<Result<(), PromptError>> {
        let prompt = self.prompts.last()?;
        let offer = prompt
            .default
            .as_ref()
            .filter(|offer| offer.by != OfferedBy::Say)?;
        let shown = offer.in_answer;
        let text = match (shown, older, prompt.walk) {
            // From what was typed, to the default.
            (false, false, None) => offer.text.to_string(),
            // From the default, back to what was typed.
            (true, true, _) => prompt.typed.clone().unwrap_or_default(),
            (true, false, _) => return Some(Err(PromptError::Invalid)),
            _ => return None,
        };
        let id = prompt.buffer;
        let typed = (!shown).then(|| self.buffer(id).map(|buffer| buffer.text().to_string()));
        let end = self.buffer(id).map_or(0, |buffer| buffer.text().len());
        let edit = Replacement {
            range: 0..end,
            text: &text,
        };
        if self.apply_edits(id, &[edit]).is_err() {
            return Some(Err(PromptError::NoPrompt));
        }
        let prompt = self.prompts.last_mut()?;
        if let Some(offer) = prompt.default.as_mut() {
            offer.in_answer = !offer.in_answer;
        }
        match typed {
            Some(typed) => prompt.typed = typed,
            None => prompt.typed = None,
        }
        Some(Ok(()))
    }
}

#[cfg(test)]
mod tests;
