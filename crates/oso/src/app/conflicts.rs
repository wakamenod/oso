//! smerge-mode's scans (ADR 0335): a buffer that asked for its conflicts to be found again, after
//! an undo or an edit that touched a marker, has its text read on `oso-conflicts`, from a copy,
//! and takes the answer if its text is still that one, or asks again.
//!
//! Must not depend on: files, git or how a frame is drawn; a scan reads only the copy it is given.
//!
//! - At most one scan runs for a buffer: one asked for while its last runs waits for it.

use std::collections::HashSet;
use std::thread;

use oso_core::buffer::BufferId;
use oso_core::conflict::{self, Conflict};

use super::{App, UserEvent};

/// What a scan found.
#[derive(Debug)]
pub(crate) struct Done {
    buffer: BufferId,
    revision: u64,
    found: Vec<Conflict>,
}

/// The buffers whose scan runs.
#[derive(Debug, Default)]
pub(super) struct ConflictScans {
    running: HashSet<BufferId>,
}

impl App {
    /// Starts the scans buffers asked for, one at a time for each.
    pub(super) fn serve_conflict_scans(&mut self) {
        let running = &self.conflict_scans.running;
        let wanted: Vec<BufferId> = (self.editor.buffers())
            .filter(|(id, buffer)| buffer.wants_conflict_scan() && !running.contains(id))
            .map(|(id, _)| id)
            .collect();
        for buffer in wanted {
            let Some((text, revision)) = (self.editor.buffer_mut(buffer))
                .and_then(oso_core::buffer::Buffer::take_conflict_scan)
            else {
                continue;
            };
            let waker = self.waker.clone();
            let spawned = thread::Builder::new()
                .name("oso-conflicts".into())
                .spawn(move || {
                    let found = conflict::scan(&text);
                    waker.send(UserEvent::ConflictScan(Done {
                        buffer,
                        revision,
                        found,
                    }));
                });
            match spawned {
                Ok(_) => {
                    self.conflict_scans.running.insert(buffer);
                }
                Err(e) => self.editor.error(format!(
                    "Cannot look for conflicts: cannot start a thread: {e}"
                )),
            }
        }
    }

    /// Takes what a scan found, if its buffer's text is still the one it read.
    pub(super) fn conflict_scan_done(&mut self, done: Done) {
        self.conflict_scans.running.remove(&done.buffer);
        if let Some(buffer) = self.editor.buffer_mut(done.buffer) {
            buffer.conflicts_scanned(done.revision, done.found);
        }
        self.request_redraw();
    }
}
