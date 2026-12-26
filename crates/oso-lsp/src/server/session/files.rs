//! Files changed on disk, told to the server with `workspace/didChangeWatchedFiles` (ADR 0346):
//! those inside the project whose name may not hold secrets, at once, or as the server is ready
//! when it still initializes. With no server running nothing is kept: the next run reads the
//! files as they are.
//!
//! Must not depend on: the disk; the UI says what changed, and nothing is looked at here.

use serde_json::json;

use crate::limits::FILE_CHANGES_MAX;
use crate::{protocol, uri};

use super::super::{FileChange, FileChangeKind};
use super::Session;
use super::run::Run;

impl Session {
    /// Tells `run`'s server of `changes`, or keeps them until it is ready. `Err` says why it
    /// stops the server.
    pub(super) fn files_changed(
        &mut self,
        run: &mut Run,
        changes: Vec<FileChange>,
    ) -> Result<(), String> {
        if run.stopping.is_some() {
            return Ok(());
        }
        self.build_files_changed(run, &changes);
        run.changed.extend(changes);
        if run.changed.len() > FILE_CHANGES_MAX {
            let over = run.changed.len() - FILE_CHANGES_MAX;
            run.changed.truncate(FILE_CHANGES_MAX);
            self.reporter.log(format!(
                "{over} changed files not told, past {FILE_CHANGES_MAX} at once"
            ));
        }
        if run.ready {
            self.send_changed(run)
        } else {
            Ok(())
        }
    }

    /// Sends the changes `run` keeps, in one notification, if there are any.
    pub(super) fn send_changed(&mut self, run: &mut Run) -> Result<(), String> {
        let changes: Vec<_> = std::mem::take(&mut run.changed)
            .into_iter()
            .filter_map(|change| {
                let uri = uri::from_path(&change.path)?;
                // Judged as the URI reads back, as a report's file is.
                let judged = uri::to_path(&uri).is_some_and(|path| self.judged(&path));
                judged.then(|| json!({"uri": uri, "type": kind(change.kind)}))
            })
            .collect();
        if changes.is_empty() {
            return Ok(());
        }
        run.send(&protocol::notification(
            "workspace/didChangeWatchedFiles",
            json!({"changes": changes}),
        ))
    }
}

/// `kind` as the protocol's `FileChangeType`.
fn kind(kind: FileChangeKind) -> u8 {
    match kind {
        FileChangeKind::Created => 1,
        FileChangeKind::Changed => 2,
        FileChangeKind::Deleted => 3,
    }
}
