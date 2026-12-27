//! Saving some buffers, one question a file (`C-x s`): which buffers it asks about, what each
//! answer does, and what it says once its saves have ended.
//!
//! Must not depend on: `command` or `keymap`, or files. The command words the questions, and
//! the host writes.
//!
//! - A buffer is looked at again when its question comes and when it is answered: one killed or
//!   saved meanwhile is passed over.
//! - The run ends when its question closes with no answer, and speaks once more at most: when its
//!   last save has ended, however that went. So each save it started tells it of its end.
//! - A file a save found changed on disk is saved over only by an answer to a question that said
//!   so, about the file as it was found then.

use std::collections::VecDeque;

use super::{Asked, SaveRefused, refusal};
use crate::buffer::{Buffer, BufferId, FileStamp};
use crate::editor::Editor;
use crate::minibuffer::PromptId;

/// An answer to a question about saving one buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveSomeAnswer {
    /// Save it, and ask about the next.
    Save,
    /// Leave it, and ask about the next.
    Skip,
    /// Save it and all that are left, but those whose file changed on disk, which are asked
    /// about.
    Rest,
    /// Save it, and ask about no other.
    Last,
    /// Leave it and all that are left.
    Stop,
}

/// A buffer to ask about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveSomeAsk {
    pub buffer: BufferId,
    /// A save found its file changed on disk, so saving it goes over that.
    pub over: bool,
    /// Which it is of the buffers there were to ask about, from 1.
    pub at: usize,
    /// How many there were.
    pub of: usize,
}

/// A run of questions, and the saves it started.
#[derive(Debug, Default)]
pub(in crate::editor) struct SavingSome {
    /// The buffers there were to ask about.
    all: Vec<BufferId>,
    /// Those still to ask about, each with its place in `all`, from 1.
    left: VecDeque<(usize, BufferId)>,
    /// The one asked about, and its file as a save found it.
    asked: Option<((usize, BufferId), Option<FileStamp>)>,
    /// The question that asks about it.
    prompt: Option<PromptId>,
    /// The saves that have not ended.
    running: Vec<BufferId>,
    /// Those that ended well.
    saved: Vec<BufferId>,
    /// One of its saves said something is wrong.
    errors: bool,
}

/// Whether there is something of `buffer` to save, and a file to save it to.
pub(in crate::editor) fn to_save(buffer: &Buffer) -> bool {
    buffer.is_modified() && refusal(buffer, false).is_none()
}

impl Editor {
    /// Begins a run over the modified buffers that visit a file, in the order they were opened,
    /// in place of any before it. Returns how many there are.
    pub fn save_some_begin(&mut self) -> usize {
        let all: Vec<BufferId> = (self.buffers())
            .filter(|(_, buffer)| to_save(buffer))
            .map(|(id, _)| id)
            .collect();
        let left = (1..).zip(all.iter().copied()).collect();
        let of = all.len();
        self.saving_some = (of > 0).then(|| SavingSome {
            all,
            left,
            ..SavingSome::default()
        });
        of
    }

    /// The next buffer of the run to ask about, passing over those with nothing to save now.
    /// With none, the run asks no more.
    pub fn save_some_next(&mut self) -> Option<SaveSomeAsk> {
        loop {
            let run = self.saving_some.as_mut()?;
            run.prompt = None;
            run.asked = None;
            let (at, id) = run.left.pop_front()?;
            let of = run.all.len();
            let Some(buffer) = self.buffer(id).filter(|buffer| to_save(buffer)) else {
                continue;
            };
            let found = buffer.save_over();
            let over = found.is_some();
            if let Some(run) = &mut self.saving_some {
                run.asked = Some(((at, id), found));
            }
            return Some(SaveSomeAsk {
                buffer: id,
                over,
                at,
                of,
            });
        }
    }

    /// Notes the question that asks about the buffer [`Editor::save_some_next`] gave.
    pub fn save_some_asked(&mut self, prompt: PromptId) {
        if let Some(run) = &mut self.saving_some {
            run.prompt = Some(prompt);
        }
    }

    /// Takes `answer` for the buffer asked about, and starts the saves it calls for. A buffer
    /// whose file was found changed since the question is asked about again.
    pub fn save_some_answer(&mut self, answer: SaveSomeAnswer) {
        let Some(run) = &mut self.saving_some else {
            return;
        };
        run.prompt = None;
        let asked = run.asked.take();
        match answer {
            SaveSomeAnswer::Skip => {}
            SaveSomeAnswer::Stop => run.left.clear(),
            SaveSomeAnswer::Rest => {
                if let Some((one, _)) = asked {
                    run.left.push_front(one);
                }
                self.save_some_rest();
            }
            SaveSomeAnswer::Save | SaveSomeAnswer::Last => {
                if answer == SaveSomeAnswer::Last {
                    run.left.clear();
                }
                if let Some((one, found)) = asked
                    && !self.save_one_of_some(one.1, found)
                    && let Some(run) = &mut self.saving_some
                {
                    run.left.push_front(one);
                }
            }
        }
    }

    /// Saves every buffer left to ask about, but those whose file a save found changed on disk,
    /// which stay to be asked about.
    pub fn save_some_rest(&mut self) {
        let Some(run) = &mut self.saving_some else {
            return;
        };
        let left = std::mem::take(&mut run.left);
        let changed = (left.into_iter())
            .filter(|(_, id)| !self.save_one_of_some(*id, None))
            .collect();
        if let Some(run) = &mut self.saving_some {
            run.left = changed;
        }
    }

    /// Starts the save of `id`, over its file only as it was `found`. Returns whether nothing is
    /// left to ask about it.
    fn save_one_of_some(&mut self, id: BufferId, found: Option<FileStamp>) -> bool {
        let Some(buffer) = self.buffer(id).filter(|buffer| to_save(buffer)) else {
            return true;
        };
        let now = buffer.save_over();
        if now.is_some() && now != found {
            return false;
        }
        let started = self.queue_save_of(
            id,
            Asked {
                over: now.is_some(),
                ..Asked::default()
            },
        );
        if started.is_ok()
            && let Some(run) = &mut self.saving_some
        {
            run.running.push(id);
        }
        started != Err(SaveRefused::ChangedOnDisk)
    }

    /// Notes how the save of `id` ended, if the run started it, or for a command that waits for it
    /// (ADR 0361).
    pub(super) fn save_some_ended(&mut self, id: BufferId, saved: bool) {
        self.run_save_ended(id, saved);
        if let Some(run) = &mut self.saving_some
            && let Some(at) = run.running.iter().position(|running| *running == id)
        {
            run.running.swap_remove(at);
            if saved {
                run.saved.push(id);
            }
        }
    }

    /// Notes that the save of `id` was dropped before it wrote, and says what the run saved if that
    /// was its last.
    pub(in crate::editor) fn save_some_dropped(&mut self, id: BufferId) {
        self.save_some_ended(id, false);
        self.save_some_say(Some(id));
    }

    /// Ends the run if the prompt `closed` is its question, closed with no answer, as `C-g` does:
    /// it asks no more, and says what it saved once its saves have ended.
    pub(in crate::editor) fn save_some_closed(&mut self, closed: PromptId) {
        if let Some(run) = &mut self.saving_some
            && run.prompt == Some(closed)
        {
            run.prompt = None;
            run.asked = None;
            run.left.clear();
            self.save_some_say(None);
        }
    }

    /// Notes that the question `prompt` was answered, so that its closing does not end the run.
    pub(in crate::editor) fn save_some_answered(&mut self, prompt: PromptId) {
        if let Some(run) = &mut self.saving_some
            && run.prompt == Some(prompt)
        {
            run.prompt = None;
        }
    }

    /// Whether a run asks, or waits for its saves.
    pub fn saves_some(&self) -> bool {
        self.saving_some.is_some()
    }

    /// Says what the run saved, once it asks nothing and its saves have ended. Whoever says how a
    /// save ended calls it after that, with the buffer if something is wrong. Returns whether it
    /// said so, which ends the run.
    pub fn save_some_say(&mut self, wrong: Option<BufferId>) -> bool {
        let Some(run) = &mut self.saving_some else {
            return false;
        };
        run.errors |= wrong.is_some_and(|id| run.all.contains(&id));
        // Answered or not yet put, a buffer it is on is `asked`, and those after it `left`.
        if run.asked.is_some() || !run.left.is_empty() || !run.running.is_empty() {
            return false;
        }
        let Some(run) = self.saving_some.take() else {
            return false;
        };
        let left = (run.all.iter())
            .filter(|id| !run.saved.contains(id))
            .filter(|id| self.buffer(**id).is_some_and(Buffer::is_modified))
            .count();
        let mut said = match run.saved.len() {
            0 => "Saved no files".to_owned(),
            1 => "Saved 1 file".to_owned(),
            saved => format!("Saved {saved} files"),
        };
        if left > 0 {
            said.push_str(&format!(", {left} left unsaved"));
        }
        if run.errors {
            said.push_str("; *Messages* says more");
        }
        self.message(said);
        true
    }
}

#[cfg(test)]
mod tests;
