//! The person's saves that wait for their server's formatting (ADR 0343, "Format on save"): each
//! asked of the server the buffer already has, and gone on with when it answers, when it cannot,
//! or [`WAIT`] after it was asked.
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server, starts
//! one or writes a file: the event loop wakes at a deadline, and `saves` writes.
//!
//! - The save always goes on. With no formatting the text is written as it is, and once it is,
//!   the echo area says why: `Saved, not formatted: syntax errors`.
//! - An edit meanwhile ends the wait, and is written with the text; so do `C-g` and leaving oso.
//! - While an undo or a redo goes on in steps, no save goes on: its text is no one's (ADR 0119).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use oso_core::buffer::{Acted, BufferId};
use oso_core::editor::{AskAt, BufferEdit};
use oso_lsp::server::{Answered, AskFailure, AskKind};

use super::super::App;
use super::super::asks::{Asker, Who};
use super::{failure, options_of};

/// How long a save waits for its formatting (ADR 0343, Q2).
const WAIT: Duration = Duration::from_secs(1);

/// How long before the echo area says that a save formats.
const SAY_AFTER: Duration = Duration::from_millis(200);

/// The saves that wait for a server, and why those going on now were not formatted.
#[derive(Debug, Default)]
pub(in crate::app::servers) struct SaveFormats {
    waiting: Vec<Waiting>,
    /// Why each save being written was not formatted, said once it is written.
    unformatted: HashMap<BufferId, String>,
}

/// A save that waits: its server, by its root and entry, the buffer, at which revision, its
/// ask's serial, when it was asked, and whether the echo area said so.
#[derive(Debug)]
struct Waiting {
    server: (PathBuf, String),
    buffer: BufferId,
    revision: u64,
    serial: u64,
    asked: Instant,
    said: bool,
}

/// What a save that waits does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Now {
    /// It waits on.
    Wait,
    /// It waits on, and the echo area says that it formats.
    Say,
    /// The buffer changed: it goes on.
    Changed,
    /// Its time is up: it goes on.
    Overdue,
}

impl Waiting {
    /// What it does at `now`, with the buffer at `revision`.
    fn at(&self, now: Instant, revision: u64) -> Now {
        let waited = now.saturating_duration_since(self.asked);
        if revision != self.revision {
            Now::Changed
        } else if waited >= WAIT {
            Now::Overdue
        } else if waited >= SAY_AFTER && !self.said {
            Now::Say
        } else {
            Now::Wait
        }
    }

    /// When it next does something by itself.
    fn due(&self) -> Instant {
        self.asked + if self.said { WAIT } else { SAY_AFTER }
    }
}

impl SaveFormats {
    /// Whether a save waits.
    pub(super) fn wait(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Whether a save of `buffer` waits.
    pub(super) fn waits_for(&self, buffer: BufferId) -> bool {
        self.waiting.iter().any(|waiting| waiting.buffer == buffer)
    }
}

impl App {
    /// The person's save of `buffer` waits for its formatting: asks the server that formats it,
    /// or goes on at once if none can be asked.
    pub(in crate::app::servers) fn format_for_save(&mut self, buffer: BufferId) {
        self.servers.save_formats.unformatted.remove(&buffer);
        // The save's ask replaces an `lsp-format-buffer` of the buffer.
        if (self.servers.format.as_ref()).is_some_and(|format| format.buffer == buffer) {
            self.drop_format(None);
        }
        let Some(shown) = self.editor.buffer(buffer) else {
            self.editor.save_formatted(buffer, None);
            return;
        };
        let at = AskAt {
            buffer,
            revision: shown.revision(),
            offset: 0,
            agent: false,
        };
        let context = options_of(shown.indent_settings());
        let index = match self.asked_server(buffer, self.formatter_for(buffer)) {
            Ok(index) => index,
            Err(why) => {
                let why = why.unwrap_or_else(|| "no language server follows it".to_owned());
                return self.go_on_with_save(buffer, None, Some(why));
            }
        };
        let running = &self.servers.running[index];
        let server = (running.root.clone(), running.entry.name.clone());
        self.send_ask(index, (at, AskKind::Format, context), Who::Person);
        self.servers.save_formats.waiting.push(Waiting {
            server,
            buffer,
            revision: at.revision,
            serial: self.servers.serial,
            asked: Instant::now(),
            said: false,
        });
        self.sync_format_waits();
    }

    /// Takes the save that waits for `taken`'s answer from server `index`, if one does.
    fn take_save_format(
        &mut self,
        index: usize,
        taken: Option<&(BufferId, Asker)>,
    ) -> Option<Waiting> {
        let (asked, asker) = taken?;
        let found = (self.servers.save_formats.waiting.iter()).position(|waiting| {
            waiting.buffer == *asked
                && waiting.serial == asker.serial()
                && self.servers.find(&waiting.server.0, &waiting.server.1) == Some(index)
        })?;
        Some(self.servers.save_formats.waiting.swap_remove(found))
    }

    /// Server `index`'s answer to who asked, `taken`: a save that waits for it goes on, with its
    /// edits if it gave some. Gives the answer back if none does.
    pub(super) fn save_format_answered(
        &mut self,
        index: usize,
        taken: Option<&(BufferId, Asker)>,
        outcome: Result<Answered, AskFailure>,
    ) -> Option<Result<Answered, AskFailure>> {
        let Some(waiting) = self.take_save_format(index, taken) else {
            return Some(outcome);
        };
        let (buffer, name) = (waiting.buffer, waiting.server.1.as_str());
        let changed =
            (self.editor.buffer(buffer)).map(|shown| shown.revision()) != Some(waiting.revision);
        if changed || self.editor.crossing().is_some() {
            if let Ok(answered) = outcome {
                self.freer.free(answered);
            }
            // The next step goes on with it, once no undo goes on.
            self.servers.save_formats.waiting.push(waiting);
            return None;
        }
        let (edit, why) = match outcome {
            Ok(Answered::Formatted(edit))
                if (edit.document, edit.revision) == (buffer.get(), waiting.revision) =>
            {
                let edit = BufferEdit {
                    buffer,
                    revision: waiting.revision,
                    edits: edit.edits,
                };
                (Some(edit), None)
            }
            Ok(Answered::NotFormatted) => (None, Some(no_formatting(name))),
            Ok(other) => {
                self.freer.free(other);
                (None, Some(no_formatting(name)))
            }
            Err(why) => (None, Some(failure(name, &why))),
        };
        self.go_on_with_save(buffer, edit, why);
        self.sync_format_waits();
        None
    }

    /// The saves that wait, after each event: one whose buffer changed or whose time is up goes
    /// on, and the echo area says so of one that waits a while.
    pub(in crate::app::servers) fn step_save_formats(&mut self) {
        if !self.servers.save_formats.wait() || self.editor.crossing().is_some() {
            return;
        }
        let now = Instant::now();
        for waiting in std::mem::take(&mut self.servers.save_formats.waiting) {
            let shown = self.editor.buffer(waiting.buffer);
            // A buffer gone meanwhile has nothing to save.
            let state = shown.map_or(Now::Changed, |shown| waiting.at(now, shown.revision()));
            let why = match state {
                Now::Wait | Now::Say => {
                    if state == Now::Say {
                        self.editor.message("Formatting\u{2026}");
                        self.request_redraw();
                    }
                    let said = waiting.said || state == Now::Say;
                    let kept = Waiting { said, ..waiting };
                    self.servers.save_formats.waiting.push(kept);
                    continue;
                }
                Now::Changed => "the buffer changed meanwhile".to_owned(),
                Now::Overdue => format!("{} did not answer in 1 s", waiting.server.1),
            };
            self.give_up_format(&waiting, why);
        }
        self.sync_format_waits();
    }

    /// Goes on, unformatted, with every save that waits, as at `C-g` or as oso leaves. While an
    /// undo goes on in steps they wait for its end.
    pub(in crate::app) fn end_save_formats(&mut self) {
        if self.editor.crossing().is_some() {
            return;
        }
        for waiting in std::mem::take(&mut self.servers.save_formats.waiting) {
            self.give_up_format(&waiting, "stopped".to_owned());
        }
        self.sync_format_waits();
    }

    /// Cancels `waiting`'s ask, and goes on with its save, not formatted for `why`.
    fn give_up_format(&mut self, waiting: &Waiting, why: String) {
        self.cancel_format_ask(&waiting.server, waiting.buffer);
        self.go_on_with_save(waiting.buffer, None, Some(why));
    }

    /// Goes on with the save of `buffer`, which waited, with the server's `edit`, or without, for
    /// `why`: what it queued starts, as the person's.
    fn go_on_with_save(&mut self, buffer: BufferId, edit: Option<BufferEdit>, why: Option<String>) {
        let Some(went) = self.editor.save_formatted(buffer, edit) else {
            return;
        };
        if let Some(refused) = went.refused {
            self.editor.message(format!("Not saved: {refused}"));
        } else if let Some(why) = why.or_else(|| went.unapplied.map(str::to_owned)) {
            self.servers.save_formats.unformatted.insert(buffer, why);
        }
        let _ = self.spawn_saves(false);
        self.start_trims();
        self.dispatcher.publish_for_emergency(&self.editor);
        self.request_redraw();
    }

    /// A save of `buffer` by `by` ended, its own message said: one written, `wrote`, but not
    /// formatted says why in its place, and one that had nothing to write says it too. A save
    /// that failed, or that the disk did not confirm, keeps its own message.
    pub(in crate::app) fn say_not_formatted(
        &mut self,
        buffer: BufferId,
        by: Acted,
        (wrote, plainly): (bool, bool),
    ) {
        let Some(why) = self.servers.save_formats.unformatted.remove(&buffer) else {
            return;
        };
        if by != Acted::Person || !plainly {
            return;
        }
        let said = if wrote { "Saved, not" } else { "Not" };
        // The server's text may quote what it read: shown, not logged.
        self.editor
            .message_unlogged(format!("{said} formatted: {why}"));
    }

    /// When a save that waits next does something by itself, for the loop's wake. None while an
    /// undo goes on in steps, whose end is an event.
    pub(in crate::app) fn save_format_deadline(&self) -> Option<Instant> {
        if self.editor.crossing().is_some() {
            return None;
        }
        (self.servers.save_formats.waiting.iter())
            .map(Waiting::due)
            .min()
    }
}

/// What is said of `name`'s answer that holds no formatting: Dart's server gives it for a file
/// with syntax errors.
fn no_formatting(name: &str) -> String {
    if name == "dart" {
        "syntax errors".to_owned()
    } else {
        format!("{name} gave no formatting")
    }
}

#[cfg(test)]
mod tests;
