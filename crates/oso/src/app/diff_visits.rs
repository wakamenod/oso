//! `diff-goto-source`'s look for a hunk's file (ADR 0334): the places the command named are tried
//! in order on a thread of its own, and the first that is a regular file opens at its line, in
//! the window the command ran in.
//!
//! Must not depend on: key presses or the diff's text; the command chose the places.
//!
//! - A place on another computer, an automounter's or a device's, also through a link, is never
//!   looked at ([`resolved`]).
//! - At most [`MAX_LOOKS`] looks run at once: one a hung disk holds is not waited for.
//! - The file opens only while the window the command ran in is still selected and still shows
//!   the diff; otherwise the look's answer is dropped.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use oso_core::buffer::BufferId;
use oso_core::editor::FirstVisit;
use oso_core::window::WindowId;

use super::dired::lexically_clean;
use super::{App, UserEvent};
use crate::sessions::paths::resolved;

/// The most looks that run at once.
const MAX_LOOKS: usize = 4;

/// What a look found: the file, or what to say.
#[derive(Debug)]
pub(crate) struct Done {
    window: WindowId,
    diff: BufferId,
    found: Result<PathBuf, String>,
    line: usize,
    column: usize,
}

/// The looks under way.
#[derive(Debug, Default)]
pub(super) struct DiffVisits {
    running: Arc<AtomicUsize>,
}

impl App {
    /// Starts the looks `diff-goto-source` asked for.
    pub(super) fn serve_diff_visits(&mut self) {
        for visit in self.editor.take_first_visits() {
            self.look_for_source(visit);
        }
    }

    fn look_for_source(&mut self, visit: FirstVisit) {
        let running = Arc::clone(&self.diff_visits.running);
        if running.fetch_add(1, Ordering::AcqRel) >= MAX_LOOKS {
            running.fetch_sub(1, Ordering::AcqRel);
            return self
                .editor
                .message("Still looking for the files asked before; not looked for");
        }
        let diff = self.editor.window().buffer();
        let waker = self.waker.clone();
        let held = Arc::clone(&running);
        let spawned = thread::Builder::new()
            .name("oso-diff-look".into())
            .spawn(move || {
                let found = first_file(&visit.candidates).ok_or(visit.missing);
                held.fetch_sub(1, Ordering::AcqRel);
                waker.send(UserEvent::DiffVisit(Done {
                    window: visit.window,
                    diff,
                    found,
                    line: visit.line,
                    column: visit.column,
                }));
            });
        if let Err(e) = spawned {
            running.fetch_sub(1, Ordering::AcqRel);
            self.editor.error(format!(
                "Cannot look for the file: cannot start a thread: {e}"
            ));
        }
    }

    pub(super) fn diff_visit_done(&mut self, done: Done) {
        let here = self.editor.window();
        if here.id() != done.window || here.buffer() != done.diff {
            return;
        }
        match done.found {
            Ok(path) => {
                self.editor
                    .request_visit_at(path, oso_core::load::UNASKED, done.line, done.column);
                self.serve_files();
            }
            Err(said) => self.editor.message(said),
        }
        self.request_redraw();
    }
}

/// The first of `candidates` that is a regular file, cleaned by its words: none on another
/// computer or a device.
fn first_file(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find_map(|path| {
        let path = lexically_clean(path, Path::new("/"));
        let real = resolved(&path)?;
        std::fs::metadata(real).ok()?.is_file().then_some(path)
    })
}

#[cfg(test)]
mod tests;
