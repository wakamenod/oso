//! A save that waits for the buffer's language server to format it (ADR 0343, "Format on
//! save"): which saves wait, and how one goes on once the host has the server's edits or knows
//! that none come.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, servers or clock: the host
//! asks the server, bounds the wait and calls [`Editor::save_formatted`], whatever came.
//!
//! - Only the person's save of the selected window's buffer waits, in a mode `[save] format`
//!   names, never in a buffer that may hold secrets.
//! - The buffer counts as saving while it waits, so that a second save and a kill are refused.
//! - The edits, the whitespace cleanup and the final newline undo as one step.

use super::{SaveRefused, refusal};
use crate::buffer::{BufferId, Mode, Start};
use crate::editor::Editor;
use crate::editor::servers::{BufferEdit, ServerRequest};
use crate::editor::trim::{Cleaned, Then, Trimmed, UndoMark};

/// The modes a save formats, and the saves that wait for their server.
#[derive(Debug, Default)]
pub(in crate::editor) struct FormatSaves {
    modes: Vec<Mode>,
    waiting: Vec<Waiting>,
}

/// A save that waits: of which buffer, and whether the person agreed that it may go over a file
/// changed on disk.
#[derive(Debug)]
struct Waiting {
    buffer: BufferId,
    over: bool,
}

/// How a save that waited for its formatting went on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormattedSave {
    /// Why the server's edits did not apply, if they were given and did not.
    pub unapplied: Option<&'static str>,
    /// Why the save queued no job and waits for no scan, if it did neither.
    pub refused: Option<SaveRefused>,
}

impl Editor {
    /// Sets the modes whose buffers a save formats, `[save] format`. It applies from the next
    /// save.
    pub fn set_format_on_save(&mut self, modes: Vec<Mode>) {
        self.servers.format_saves.modes = modes;
    }

    /// Whether the person's save of `id` asks its server to format it: its mode is one of
    /// `[save] format`'s, it may not hold secrets, and it is not saved as it is (ADR 0384).
    pub fn formats_on_save(&self, id: BufferId) -> bool {
        self.buffer(id).is_some_and(|buffer| {
            !buffer.is_secret()
                && !buffer.is_saved_as_typed(None)
                && self.servers.format_saves.modes.contains(&buffer.mode())
        })
    }

    /// Makes the person's save of `id` wait for its formatting, over a file changed on disk if
    /// `over`, and asks the host for it, if it is one that formats: of a modified buffer, or of
    /// one where an agent's save left a format waiting (ADR 0118). Returns whether it waits.
    pub(super) fn wait_for_format(&mut self, id: BufferId, over: bool) -> bool {
        if self.runs_for_agent() || !self.formats_on_save(id) {
            return false;
        }
        let Some(buffer) = self.buffer_mut(id) else {
            return false;
        };
        if !buffer.is_modified() && !buffer.save_waits().contains(Start::Format) {
            return false;
        }
        buffer.set_saving(true);
        self.servers
            .format_saves
            .waiting
            .push(Waiting { buffer: id, over });
        self.request_server(ServerRequest::FormatForSave(id));
        true
    }

    /// Goes on with the save of `id` that waited for its formatting: `edit`, the server's, goes
    /// in if the buffer is still at its revision; with none, or one that does not apply, the
    /// text is saved as it is, reindented as `[save] indent` says. Then come the cleanup, the
    /// final newline and the job, all one undo step. `None` if no save of `id` waited, or the
    /// buffer is gone.
    pub fn save_formatted(
        &mut self,
        id: BufferId,
        edit: Option<BufferEdit>,
    ) -> Option<FormattedSave> {
        let index =
            (self.servers.format_saves.waiting.iter()).position(|waiting| waiting.buffer == id)?;
        let Waiting { over, .. } = self.servers.format_saves.waiting.swap_remove(index);
        let buffer = self.buffer_mut(id)?;
        buffer.set_saving(false);
        let before = buffer.undo_mark();
        self.begin_undo_group();
        self.keep_undo_step_apart();
        let applied = edit.map(|edit| self.apply_server_edit(vec![edit]));
        let formatted = matches!(applied, Some(Ok(_)));
        let changed = matches!(&applied, Some(Ok(applied)) if applied.edits > 0);
        let went = self.save_after_format(id, over, formatted, changed.then_some(before));
        self.end_undo_group();
        Some(FormattedSave {
            unapplied: applied.and_then(Result::err),
            refused: went.err(),
        })
    }

    /// Queues the save of `id` after its wait, or leaves it to a whitespace scan, which joins
    /// the undo step begun at `before`, if the formatting changed the text.
    fn save_after_format(
        &mut self,
        id: BufferId,
        over: bool,
        formatted: bool,
        before: Option<UndoMark>,
    ) -> Result<(), SaveRefused> {
        let buffer = self.buffer(id).ok_or(SaveRefused::NoFile)?;
        if let Some(refused) = refusal(buffer, true) {
            return Err(refused);
        }
        let only_if_gone = !buffer.is_modified();
        let found = buffer.save_over().filter(|_| !only_if_gone);
        if found.is_some() && !over {
            return Err(SaveRefused::ChangedOnDisk);
        }
        let cleaned = if only_if_gone {
            Cleaned::default()
        } else {
            match self.trim_for_save(
                id,
                Then::Save {
                    over,
                    only_if_there: false,
                },
                !formatted,
                before,
            ) {
                Trimmed::Done { cleaned, .. } => cleaned,
                Trimmed::Waiting => return Ok(()),
            }
        };
        let gone = super::Gone {
            only: only_if_gone,
            never: false,
        };
        self.finish_save(id, found, gone, cleaned);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
