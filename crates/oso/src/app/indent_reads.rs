//! Reading the indentation of files from their own text (ADR 0392): each round of readings runs on
//! a thread of its own, once a file's whole text came from the disk and is judged, and as a mode or
//! the configuration changes.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here logs what a reading found.

use std::thread;

use oso_core::buffer::BufferId;

use super::{App, UserEvent};

impl App {
    /// The whole text of `id`'s file came in, and the file is judged: its indentation is read.
    pub(super) fn read_indent(&mut self, id: BufferId) {
        self.editor.read_indent(id);
        self.start_indent_reads();
    }

    /// Turns reading `on` or off as `[indent] from-text` says, on every look, as it has no run-time
    /// switch. Turned on again, every file is read.
    pub(super) fn apply_indent_from_text(&mut self, on: bool) {
        self.editor.set_indent_from_text(on);
        self.start_indent_reads();
    }

    /// Runs the readings asked for since the last call on one thread, one after the other. Each
    /// ends in a [`UserEvent::IndentRead`]. With none, no thread starts.
    pub(super) fn start_indent_reads(&mut self) {
        let jobs = self.editor.take_indent_jobs();
        if jobs.is_empty() {
            return;
        }
        let waker = self.waker.clone();
        let spawned = thread::Builder::new()
            .name("oso-indent-read".into())
            .spawn(move || {
                for job in jobs {
                    // It fails only once the event loop is gone.
                    let _ = waker.send(UserEvent::IndentRead(job.run()));
                }
            });
        if spawned.is_err() {
            // The next command in each buffer reads it itself.
            log::warn!("the thread that reads files' indentation could not start");
        }
    }
}

#[cfg(test)]
mod tests;
