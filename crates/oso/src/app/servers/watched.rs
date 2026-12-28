//! Files changed on disk, told to the servers whose entry asks (ADR 0346): what the person
//! saves, and what the watcher sees change under an open buffer. An agent's save waits for the
//! person's, as `didSave` does (ADR 0118), and a buffer only the agent opened is not looked at.
//!
//! Must not depend on: the window system or the drawing; no file is looked at here, only what
//! the watcher and the saver found.

use std::collections::HashMap;
use std::path::Path;

use oso_core::buffer::{Buffer, BufferId, DiskState};
use oso_lsp::server::{FileChange, FileChangeKind};

use super::{App, Running};

/// What was last seen of each buffer's file, where that is no longer what the buffer read.
pub(in crate::app) type Seen = HashMap<BufferId, DiskState>;

/// Whether `running`'s server is told of a change to the file at `path`: its entry asks, and
/// the file is under its root. Its session judges the name.
fn asks(running: &Running, path: &Path) -> bool {
    running.entry.watches && !running.stopping && path.starts_with(&running.root)
}

/// Whether `buffer`'s file may be named to a server.
fn may_be_named(buffer: &Buffer) -> bool {
    !buffer.is_secret() && !buffer.is_internal() && !buffer.is_terminal()
}

/// What `now` is of a file last known as `before`: `None` when it is as it was, or cannot be
/// told.
fn change(before: DiskState, now: DiskState) -> Option<FileChangeKind> {
    match (before, now) {
        (DiskState::File(old), DiskState::File(new)) => {
            (!new.same_file(old)).then_some(FileChangeKind::Changed)
        }
        (DiskState::Gone, DiskState::File(_)) => Some(FileChangeKind::Created),
        (DiskState::File(_), DiskState::Gone) => Some(FileChangeKind::Deleted),
        _ => None,
    }
}

impl App {
    /// Starts Swift's and Objective-C's server again for the project at `root`, whose compile flags changed: the
    /// one that follows `asked`, else the one that runs there.
    pub(in crate::app) fn restart_xcode_server(&mut self, asked: BufferId, root: &Path) {
        let follows = (self.server_keys(asked))
            .is_some_and(|(_, _, entries)| entries.iter().any(|entry| entry.xcode));
        let id = follows.then_some(asked).or_else(|| {
            (self.servers.running.iter())
                .filter(|running| running.root == root && running.entry.xcode)
                .find_map(|running| running.documents.keys().next().copied())
        });
        if let Some(id) = id {
            self.lsp_start(id, true);
        }
    }

    /// Whether a server asks for changes to `id`'s file.
    pub(super) fn file_is_watched(&self, id: BufferId) -> bool {
        self.editor.buffer(id).is_some_and(|buffer| {
            may_be_named(buffer)
                && buffer.path().is_some_and(|path| {
                    let mut servers = self.servers.running.iter();
                    servers.any(|running| asks(running, path))
                })
        })
    }

    /// The person's save of `id` wrote its file, or one an agent wrote: told as made when the
    /// buffer had none, or `elsewhere`, when it went to another file.
    pub(in crate::app) fn tell_a_file_saved(&mut self, id: BufferId, elsewhere: bool) {
        let Some(buffer) = self.editor.buffer(id).filter(|b| may_be_named(b)) else {
            return;
        };
        let Some(path) = buffer.path() else {
            return;
        };
        let had_one = buffer.baseline().is_some_and(|b| b.file.is_some());
        let kind = if elsewhere || !had_one {
            FileChangeKind::Created
        } else {
            FileChangeKind::Changed
        };
        for running in &self.servers.running {
            if asks(running, path) {
                running.server.files_changed(vec![FileChange {
                    path: path.to_owned(),
                    kind,
                }]);
            }
        }
    }

    /// The watcher looked again: each file that changed under an open buffer since it was last
    /// seen or read is told, with the others a server is told of in one go. `seen` is what the
    /// look found.
    pub(in crate::app) fn tell_files_seen(&self, seen: &[(BufferId, DiskState)], known: &mut Seen) {
        if !self.servers.running.iter().any(|r| r.entry.watches) {
            known.clear();
            return;
        }
        known.retain(|id, _| self.editor.buffer(*id).is_some());
        let mut changes = Vec::new();
        for (id, now) in seen {
            let Some(buffer) = self.editor.buffer(*id) else {
                continue;
            };
            let (Some(path), Some(baseline)) = (buffer.path(), buffer.baseline()) else {
                continue;
            };
            if buffer.loading().is_some()
                || buffer.is_saving()
                || super::documents::the_agents(buffer)
                || !may_be_named(buffer)
            {
                continue;
            }
            let read = baseline.file.map_or(DiskState::Gone, DiskState::File);
            let before = known.get(id).copied().unwrap_or(read);
            if let Some(kind) = change(before, *now) {
                known.insert(*id, *now);
                changes.push((path, kind));
            }
        }
        for running in &self.servers.running {
            let told: Vec<FileChange> = changes
                .iter()
                .filter(|(path, _)| asks(running, path))
                .map(|(path, kind)| FileChange {
                    path: path.to_path_buf(),
                    kind: *kind,
                })
                .collect();
            if !told.is_empty() {
                running.server.files_changed(told);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use oso_core::buffer::FileStamp;

    use super::*;

    fn file(seconds: u64, inode: u64, mode: u32) -> DiskState {
        DiskState::File(FileStamp {
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
            len: 3,
            mode,
            identity: Some((1, inode)),
        })
    }

    #[test]
    fn a_file_is_told_as_changed_made_or_gone_once_it_is_not_as_known() {
        let known = file(1, 1, 0o644);
        assert_eq!(change(known, known), None);
        assert_eq!(
            change(known, file(1, 1, 0o600)),
            None,
            "chmod changes no text"
        );
        assert_eq!(
            change(known, file(2, 1, 0o644)),
            Some(FileChangeKind::Changed)
        );
        // Another file renamed in, of the same time and size.
        assert_eq!(
            change(known, file(1, 2, 0o644)),
            Some(FileChangeKind::Changed)
        );
        assert_eq!(
            change(known, DiskState::Gone),
            Some(FileChangeKind::Deleted)
        );
        assert_eq!(
            change(DiskState::Gone, known),
            Some(FileChangeKind::Created)
        );
        assert_eq!(change(DiskState::Gone, DiskState::Gone), None);
        // What cannot be told is no change.
        assert_eq!(change(known, DiskState::Unknown), None);
        assert_eq!(change(known, DiskState::NotAFile), None);
    }
}
