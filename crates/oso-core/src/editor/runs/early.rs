//! What is asked for a file whose project the host still looks for (ADR 0361): a file just opened is in none for
//! a moment, and a run or a debugger asked for then would be for its directory in place of its project.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads; the host's answer comes by
//! [`Editor::project_found`].
//!
//! - A request made from such a file waits, and goes to the host once the project is known, or known to be
//!   none. It goes only if the person is still in that file: else it is dropped, and the echo area says so.
//! - It waits for the record of trusted projects too, which is read as oso starts: until then every project counts as
//!   not trusted. Waiting trusts nothing: the host checks trust itself, when it gets the request.
//! - `C-g` with nothing else to quit drops what waits.
//! - A prompt opened meanwhile names the wrong place: [`Editor::take_early_prompts`] gives it to be put right.

use super::{Editor, RunRequest};
use crate::buffer::BufferId;
use crate::editor::DebugRequest;
use crate::minibuffer::PromptId;

/// Said while a request waits.
const FINDING: &str = "Finding the file's project\u{2026}";
const WENT_ON: &str = "Not run, as you went on; ask again";

/// A prompt for a run or for the debugger that opened before its file's project was known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EarlyPrompt {
    pub prompt: PromptId,
    /// It opened with a prefix argument.
    pub prefix: bool,
    /// The command that opened it.
    pub command: &'static str,
    buffer: BufferId,
}

/// What waits for a project.
#[derive(Debug, Default)]
pub(in crate::editor) struct Early {
    runs: Vec<RunRequest>,
    debugs: Vec<DebugRequest>,
    prompts: Vec<EarlyPrompt>,
    /// The host still reads the record of trusted projects for the first time.
    record_unread: bool,
}

impl RunRequest {
    /// The buffer whose project it is for, if it is for one.
    fn from(&self) -> Option<BufferId> {
        match *self {
            Self::Compile { buffer, .. }
            | Self::Test { buffer, .. }
            | Self::Again { buffer, .. }
            | Self::OnSave { buffer, .. }
            | Self::Kill { buffer }
            | Self::Show { buffer }
            | Self::Send { buffer, .. }
            | Self::Step { buffer, .. }
            | Self::First { buffer }
            | Self::List { buffer } => Some(buffer),
            Self::Offer { .. }
            | Self::Replace
            | Self::Unsaved { .. }
            | Self::SendTo(_)
            | Self::Turn { .. }
            | Self::Visit { .. }
            | Self::Listed
            | Self::Pick(_) => None,
        }
    }
}

impl DebugRequest {
    /// The buffer whose project it is for, if it starts a program there.
    fn from(&self) -> Option<BufferId> {
        match *self {
            Self::Start { buffer, .. } | Self::Test { buffer, .. } => Some(buffer),
            _ => None,
        }
    }
}

impl Editor {
    /// Says whether the host still reads the record of trusted projects for the first time, as it does when oso starts.
    pub fn set_trust_record_unread(&mut self, unread: bool) {
        self.runs.early.record_unread = unread;
    }

    /// Whether what a run from `id` needs is not known yet: the file's project, or whether that is trusted. A worktree
    /// counts as trusted only once its main repository was checked, which the host does after it read the record.
    pub fn run_place_looked_for(&self, id: BufferId) -> bool {
        let project = (self.buffer(id)).and_then(|buffer| self.project(buffer.project()?));
        let Some(project) = project else {
            return self.project_looked_for(id);
        };
        let found = project.found();
        let unchecked = found.worktree_of.is_some() && found.checked_main.is_none();
        self.runs.early.record_unread
            || (unchecked
                && self
                    .projects_sought
                    .iter()
                    .any(|sought| sought.buffer == id))
    }

    /// Asks the host to carry out `request`.
    pub fn request_run(&mut self, request: RunRequest) {
        self.say_if_early(request.from());
        self.runs.requests.push(request);
    }

    /// What commands asked of the host for runs, oldest first, but for what waits for a file's project.
    pub fn take_run_requests(&mut self) -> Vec<RunRequest> {
        let new = std::mem::take(&mut self.runs.requests);
        let held = std::mem::take(&mut self.runs.early.runs);
        let (go, wait) = self.not_early(held, new, RunRequest::from);
        self.runs.early.runs = wait;
        go
    }

    /// Asks the host for `request`.
    pub fn request_debug(&mut self, request: DebugRequest) {
        self.say_if_early(request.from());
        self.tools.debugging.requests.push(request);
    }

    /// What commands asked of the host for the debugger, oldest first, but for what waits for a file's project.
    pub fn take_debug_requests(&mut self) -> Vec<DebugRequest> {
        let new = std::mem::take(&mut self.tools.debugging.requests);
        let held = std::mem::take(&mut self.runs.early.debugs);
        let (go, wait) = self.not_early(held, new, DebugRequest::from);
        self.runs.early.debugs = wait;
        go
    }

    fn say_if_early(&mut self, from: Option<BufferId>) {
        if from.is_some_and(|buffer| self.run_place_looked_for(buffer)) {
            self.echo(FINDING);
        }
    }

    /// Those of `held`, which waited, and of `new` that go to the host now, and those that wait.
    fn not_early<T>(
        &mut self,
        held: Vec<T>,
        new: Vec<T>,
        from: impl Fn(&T) -> Option<BufferId>,
    ) -> (Vec<T>, Vec<T>) {
        let (mut go, mut wait) = (Vec::new(), Vec::new());
        let here = self.window().buffer();
        let mut went_on = false;
        for (request, waited) in
            (held.into_iter().map(|of| (of, true))).chain(new.into_iter().map(|of| (of, false)))
        {
            match from(&request) {
                Some(buffer) if self.run_place_looked_for(buffer) => wait.push(request),
                Some(buffer) if waited && buffer != here => went_on = true,
                _ => go.push(request),
            }
        }
        if went_on {
            self.message(WENT_ON);
        }
        (go, wait)
    }

    /// Drops what waits for a file's project, as `C-g` does. Whether anything did.
    pub fn drop_early(&mut self) -> bool {
        let early = &mut self.runs.early;
        let waits = !(early.runs.is_empty() && early.debugs.is_empty());
        early.runs.clear();
        early.debugs.clear();
        waits
    }

    /// Notes that the `prompt` of `command`, for a run in the selected tiled window's file or for the debugger there, opened with a
    /// `prefix` or none, if the file's project is not known yet.
    pub fn note_early_prompt(&mut self, prompt: PromptId, prefix: bool, command: &'static str) {
        let buffer = self.tiled().0.buffer();
        if self.run_place_looked_for(buffer) {
            self.runs.early.prompts.push(EarlyPrompt {
                prompt,
                prefix,
                command,
                buffer,
            });
        }
    }

    /// The prompts still open that were noted for a file whose project is known by now.
    pub fn take_early_prompts(&mut self) -> Vec<EarlyPrompt> {
        let early = std::mem::take(&mut self.runs.early.prompts);
        let (wait, known): (Vec<_>, Vec<_>) =
            (early.into_iter()).partition(|of| self.run_place_looked_for(of.buffer));
        self.runs.early.prompts = wait;
        let here = self.tiled().0.buffer();
        let open = |of: &EarlyPrompt| self.prompts().iter().any(|open| open.id() == of.prompt);
        (known.into_iter())
            .filter(|of| of.buffer == here && open(of))
            .collect()
    }
}

#[cfg(test)]
mod tests;
