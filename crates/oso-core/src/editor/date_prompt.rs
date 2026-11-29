//! The date prompt on the editor (ADR 0193): opening it on a default, following what is typed
//! with its calendar, the keys' moves, which write the date into the answer, and what `RET`
//! gives; and the local time zone's offset the host reads, for what day it is.
//!
//! Must not depend on: `command` or `keymap`, or the host's clock: today is given.
//!
//! The answer is read once a command ends, as a completion's is matched, and only when it
//! changed: input that names no date says so after the answer and leaves the calendar where it
//! was. No answer longer than [`MAX_INPUT_BYTES`] is read, as none names a date.

use super::Editor;
use crate::buffer::Replacement;
use crate::date::{self, Date};
use crate::minibuffer::{DateRead, Kind, PromptError, PromptId};

/// What a date prompt says after an answer that names no date.
const NOT_A_DATE: &str = "Not a date";

/// The longest answer read as a date: longer than any `parse` takes, a weekday's name or a
/// count of days with its sign and unit.
const MAX_INPUT_BYTES: usize = 32;

impl Editor {
    /// Opens a prompt that says `label` and reads a date, with a month's calendar under its
    /// answer, at a completion's place (ADR 0193). Nothing typed gives `default`, which the
    /// calendar selects first; `today` is the host's day, which the calendar marks and the
    /// answer's `.`, a day alone and a count on are read from. `RET` gives `YYYY-MM-DD`, and
    /// no history keeps it.
    ///
    /// # Errors
    ///
    /// [`PromptError::TooDeep`] with as many prompts open as may be. Nothing changes.
    pub fn open_date_prompt(
        &mut self,
        label: impl Into<String>,
        default: Date,
        today: Date,
    ) -> Result<PromptId, PromptError> {
        self.open_prompt(label, Kind::Date { default, today })
    }

    /// Starts the innermost prompt's calendar on its default, if it reads a date, as it opens.
    pub(super) fn start_date_read(&mut self) {
        let Some(Kind::Date { default, .. }) = self.prompts.last().map(|prompt| prompt.kind) else {
            return;
        };
        let read = self.date_read_now(default);
        if let Some(prompt) = self.prompts.last_mut() {
            prompt.date = Some(read);
        }
    }

    /// What a date prompt's answer on `selected` is read as, at its buffer's revision now.
    pub(super) fn date_read_now(&self, selected: Date) -> DateRead {
        DateRead {
            selected,
            read_at: self.prompt_revision().unwrap_or_default(),
            named: true,
        }
    }

    /// Moves the innermost date prompt's selected day `months` months on, then `days` days, or
    /// back for fewer than none, and writes it into the answer, the cursor after it, as
    /// `org-read-date`'s keys do. A move stops at the first or last day of the years 0001 to
    /// 9999.
    ///
    /// # Errors
    ///
    /// [`PromptError::NoPrompt`] unless the innermost prompt reads a date, or if its answer
    /// could not be written. The answer is read first, so the calendar follows what was typed;
    /// nothing else changes.
    pub fn move_date(&mut self, days: i64, months: i64) -> Result<(), PromptError> {
        // What was typed since is read first.
        self.follow_date_input();
        let (buffer, from) = self
            .prompts
            .last()
            .and_then(|prompt| Some((prompt.buffer, prompt.date()?)))
            .ok_or(PromptError::NoPrompt)?;
        let moved = from.add_months(months).days().saturating_add(days);
        let to = Date::from_days(moved.clamp(date::FIRST.days(), date::LAST.days()));
        let text = to.to_string();
        let end = self.buffer(buffer).map_or(0, |buffer| buffer.text().len());
        self.apply_edits(
            buffer,
            &[Replacement {
                range: 0..end,
                text: &text,
            }],
        )
        .map_err(|_| PromptError::NoPrompt)?;
        let read = self.date_read_now(to);
        if let Some(prompt) = self.prompts.last_mut() {
            prompt.date = Some(read);
        }
        self.clear_date_message();
        Ok(())
    }

    /// The local time zone's offset from UTC, in seconds east, as the host last read it, for
    /// what day it is; `None` until it is read, or where it is not, as dates then are UTC's.
    pub fn utc_offset(&self) -> Option<i32> {
        self.utc_offset
    }

    /// Keeps the local time zone's offset the host read off the UI thread (ADR 0193).
    pub fn set_utc_offset(&mut self, offset: Option<i32>) {
        self.utc_offset = offset;
    }

    /// Reads the innermost date prompt's answer again if it changed since: the date it names
    /// becomes the calendar's, and one that names none says so, again after each key that
    /// cleared it while it names none. Called as each command ends, with a completion's match.
    pub(super) fn follow_date_input(&mut self) {
        let Some(prompt) = self.prompts.last() else {
            return;
        };
        let (Kind::Date { .. }, Some(last)) = (prompt.kind, prompt.date) else {
            return;
        };
        let revision = self.prompt_revision().unwrap_or(last.read_at);
        if revision == last.read_at {
            if !last.named && prompt.message.is_none() {
                self.prompt_says(NOT_A_DATE);
            }
            return;
        }
        let named = self.named_date();
        let Some(prompt) = self.prompts.last_mut() else {
            return;
        };
        if let Some(read) = prompt.date.as_mut() {
            (read.read_at, read.named) = (revision, named.is_some());
            if let Some(named) = named {
                read.selected = named;
            }
        }
        if named.is_some() {
            self.clear_date_message();
        } else {
            self.prompt_says(NOT_A_DATE);
        }
    }

    /// The date the innermost date prompt's answer names, if it is one.
    fn named_date(&self) -> Option<Date> {
        let prompt = self.prompts.last()?;
        let Kind::Date { default, today } = prompt.kind else {
            return None;
        };
        let text = self.buffer(prompt.buffer)?.text();
        if text.len() > MAX_INPUT_BYTES {
            return None;
        }
        date::parse(&text.to_string(), today, default)
    }

    /// Takes the "Not a date" off the innermost prompt, once its answer names one.
    fn clear_date_message(&mut self) {
        if self
            .prompts
            .last()
            .is_some_and(|prompt| prompt.message() == Some(NOT_A_DATE))
        {
            self.clear_prompt_message();
        }
    }

    /// For a date prompt innermost, the date `RET` gives as `YYYY-MM-DD`, or why it gives none: an answer that
    /// names no date, which the prompt says, staying open. `None` for any other prompt.
    pub(super) fn date_answer(&mut self) -> Option<Result<Date, PromptError>> {
        let prompt = self.prompts.last()?;
        if !matches!(prompt.kind, Kind::Date { .. }) {
            return None;
        }
        let named = self.named_date();
        Some(named.ok_or_else(|| {
            self.prompt_says(NOT_A_DATE);
            PromptError::Invalid
        }))
    }
}

#[cfg(test)]
mod tests;
