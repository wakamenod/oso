//! Shell commands (ADR 0261): what `M-!`, `M-&` and their keys ask of the host, which runs each
//! command on a thread of its own, and what the editor keeps of them: the output buffers, which
//! of them a command runs in, and the places a `C-u M-!` puts its output.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host finds the shell, starts it and reads what it writes off the UI thread.
//!
//! - An output buffer is internal, read-only, of [`Mode::ShellOutput`], and withheld from
//!   agents, as a command may print a token. It keeps the last [`MAX_ASYNC_OUTPUT`] bytes in
//!   whole lines as output is added at its end.
//! - While a command runs in one, `C-x k` asks before it goes, `C-x C-c` names it, and the
//!   host ends the command once the buffer is gone.
//! - A run's buffer (ADR 0361, `runs`) is one of these buffers too: what is here of a command that
//!   runs holds for a run.
//! - A `C-u M-!`'s places are the buffer's cursors, kept as tracked ranges that follow the
//!   edits made while the command runs, and given its output in one undo step.

use super::Editor;
use crate::buffer::{Buffer, BufferId, EditError, Mode, Replacement, Tracking};

/// The most bytes an `*Async Shell Command*` keeps: its last ones, in whole lines (ADR 0261).
pub const MAX_ASYNC_OUTPUT: usize = 8 * 1024 * 1024;

/// What a command asks of the host for a shell command (ADR 0261).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellCommandRequest {
    /// `M-!`: run `command` in the directory `buffer` stands in, and show what it wrote; with
    /// `places`, `C-u M-!`'s, put that in at them instead.
    Run {
        buffer: BufferId,
        command: String,
        places: Option<ShellPlaces>,
    },
    /// `M-&`: run `command` in the directory `buffer` stands in, its output streamed into
    /// `*Async Shell Command*`.
    Async { buffer: BufferId, command: String },
    /// The person agreed to run the `M-&` that waits in a buffer of its own, as another runs
    /// in `*Async Shell Command*`.
    NewBuffer,
    /// `C-g` with nothing else to quit: stop the `M-!` that runs.
    Stop,
    /// `C-c C-c` in an output buffer: interrupt the command that runs there.
    Interrupt { buffer: BufferId },
}

/// The places a `C-u M-!` puts its output in a buffer, which follow the edits made while the
/// command runs. Only [`Editor::insert_shell_output`] or [`Editor::drop_shell_places`] ends
/// them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellPlaces {
    buffer: BufferId,
    tracking: Tracking,
}

impl ShellPlaces {
    /// The buffer they are in.
    pub fn buffer(&self) -> BufferId {
        self.buffer
    }
}

/// Why a `C-u M-!`'s output did not go in at its places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacesLost {
    /// The buffer is gone.
    Gone,
    /// The buffer became read-only.
    ReadOnly,
}

/// What the editor keeps of shell commands.
#[derive(Debug, Default)]
pub(super) struct Shells {
    requests: Vec<ShellCommandRequest>,
    /// The output buffers a command runs in, in the order they began.
    running: Vec<BufferId>,
    /// The commands of those the person is told by name, not by the buffer alone (ADR 0374).
    commands: Vec<(BufferId, String)>,
}

impl Editor {
    /// Asks the host to carry out `request` (ADR 0261).
    pub fn request_shell_command(&mut self, request: ShellCommandRequest) {
        self.shells.requests.push(request);
    }

    /// What commands asked of the host for shell commands, oldest first.
    pub fn take_shell_command_requests(&mut self) -> Vec<ShellCommandRequest> {
        std::mem::take(&mut self.shells.requests)
    }

    /// Adds an output buffer named `name`: internal, read-only, of [`Mode::ShellOutput`], and
    /// withheld from agents.
    pub fn add_shell_output_buffer(&mut self, name: impl Into<String>) -> BufferId {
        let id = self.add_internal_buffer(name, Mode::ShellOutput);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        id
    }

    /// The output buffer named `name`, if there is one: never a buffer of the person's that
    /// took the name.
    pub fn shell_output_named(&self, name: &str) -> Option<BufferId> {
        (self.buffers.iter())
            .find(|(_, buffer)| buffer.name() == name && is_shell_output(buffer))
            .map(|(id, _)| *id)
    }

    /// Adds `text` at the end of the output buffer `id`, taking out the oldest lines past
    /// [`MAX_ASYNC_OUTPUT`] bytes. Cursors at the end stay at the end. Nothing happens to
    /// another buffer.
    pub fn append_shell_output(&mut self, id: BufferId, text: &str) {
        if self.buffer(id).is_some_and(is_shell_output) {
            self.append_keeping_last(id, text, MAX_ASYNC_OUTPUT);
        }
    }

    /// Notes whether a command runs in the output buffer `id`: `C-x k` asks before it goes,
    /// and `C-x C-c` names it. Nothing happens to another buffer.
    pub fn set_shell_running(&mut self, id: BufferId, running: bool) {
        let Some(buffer) = self.buffer_mut(id).filter(|buffer| is_shell_output(buffer)) else {
            return;
        };
        buffer.set_running(running);
        self.shells.running.retain(|of| *of != id);
        if running {
            self.shells.running.push(id);
        } else {
            self.shells.commands.retain(|(of, _)| *of != id);
        }
    }

    /// Keeps `command` as what runs in the output buffer `id`, until it ends: a question to the
    /// person names it, and nothing an agent is told does (ADR 0374).
    pub fn set_shell_run_command(&mut self, id: BufferId, command: impl Into<String>) {
        self.shells.commands.retain(|(of, _)| *of != id);
        self.shells.commands.push((id, command.into()));
    }

    /// The command that runs in the output buffer `id`, if it was kept, for the person alone.
    pub fn shell_run_command(&self, id: BufferId) -> Option<&str> {
        (self.shells.commands.iter())
            .find_map(|(of, command)| (*of == id).then_some(command.as_str()))
    }

    /// The output buffers a command runs in now, still there, in the order they began.
    pub fn shell_runs(&self) -> impl Iterator<Item = BufferId> + '_ {
        (self.shells.running.iter().copied()).filter(|id| self.buffer(*id).is_some())
    }

    /// Keeps the cursors of the selected window as the places a `C-u M-!` puts its output in
    /// its buffer, following the edits made from now on.
    ///
    /// # Errors
    ///
    /// [`EditError::ReadOnly`] for a read-only buffer, before anything runs, as Emacs's
    /// `shell-command` refuses one.
    pub fn hold_shell_places(&mut self) -> Result<ShellPlaces, EditError> {
        let (window, buffer) = self.current();
        if let Some(reason) = buffer.read_only() {
            return Err(EditError::ReadOnly(reason));
        }
        let id = window.buffer();
        let mut points: Vec<usize> = window.selections.iter().map(|s| s.cursor).collect();
        points.sort_unstable();
        points.dedup();
        let ranges = points.into_iter().map(|at| at..at).collect();
        let tracking = self.next_tracking();
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.track(tracking, ranges);
        }
        Ok(ShellPlaces {
            buffer: id,
            tracking,
        })
    }

    /// Puts `text` in at each of `places`, as they moved since, in one undo step, and ends
    /// them.
    ///
    /// # Errors
    ///
    /// Why it could not: the buffer went, or became read-only. The places end either way.
    pub fn insert_shell_output(
        &mut self,
        places: &ShellPlaces,
        text: &str,
    ) -> Result<(), PlacesLost> {
        let Some(buffer) = self.buffer_mut(places.buffer) else {
            return Err(PlacesLost::Gone);
        };
        let points = buffer.tracked(places.tracking).unwrap_or_default();
        buffer.untrack(places.tracking);
        if buffer.read_only().is_some() {
            return Err(PlacesLost::ReadOnly);
        }
        if text.is_empty() {
            return Ok(());
        }
        let mut points: Vec<usize> = points.iter().map(|range| range.start).collect();
        points.sort_unstable();
        points.dedup();
        let edits: Vec<Replacement<'_>> = (points.iter())
            .map(|&at| Replacement {
                range: at..at,
                text,
            })
            .collect();
        match self.apply_edits(places.buffer, &edits) {
            Ok(()) => {}
            Err(EditError::NoSuchBuffer) => return Err(PlacesLost::Gone),
            Err(_) => return Err(PlacesLost::ReadOnly),
        }
        // Each copy as it now lies: what came before it pushed it on.
        let copies: Vec<(usize, usize)> = (points.iter().enumerate())
            .map(|(index, at)| {
                let start = at + index * text.len();
                (start, start + text.len())
            })
            .collect();
        self.point_before_copies(places.buffer, &copies);
        Ok(())
    }

    /// Puts each cursor of a window showing `buffer` that ended after a copy in `copies` before
    /// it, and the primary's mark after it, as Emacs's `shell-command` leaves point and mark.
    fn point_before_copies(&mut self, buffer: BufferId, copies: &[(usize, usize)]) {
        for window in &mut self.windows {
            if window.buffer() != buffer {
                continue;
            }
            let primary = window.selections.primary_index();
            let mut index = 0;
            window.selections.update(|selection| {
                let at = copies.binary_search_by_key(&selection.cursor, |&(_, end)| end);
                if let Ok(at) = at {
                    let (start, end) = copies[at];
                    selection.move_to(start);
                    if index == primary {
                        selection.mark = Some(end);
                    }
                }
                index += 1;
                Ok::<(), ()>(())
            });
        }
    }

    /// Ends `places` with nothing put in: the command failed to start or was stopped.
    pub fn drop_shell_places(&mut self, places: &ShellPlaces) {
        if let Some(buffer) = self.buffer_mut(places.buffer) {
            buffer.untrack(places.tracking);
        }
    }
}

/// Whether `buffer` is a shell command's output buffer, a run's too (ADR 0361).
pub(super) fn is_shell_output(buffer: &Buffer) -> bool {
    buffer.is_internal() && matches!(buffer.mode(), Mode::ShellOutput | Mode::Run)
}

#[cfg(test)]
mod tests;
