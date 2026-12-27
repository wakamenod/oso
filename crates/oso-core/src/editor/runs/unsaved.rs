//! The unsaved files of a run's root (ADR 0361): which there are, saving them before the run, and
//! how that went. A run reads the files as they are on disk.
//!
//! Must not depend on: `command` or `keymap`, or files. The host asks the person, and writes.
//!
//! - A root's files are those of its project, not those of a worktree or a submodule under it,
//!   which are projects of their own; for a directory in no project, those under it.
//! - They are saved as `C-x s` saves them: nothing is formatted, and none over a file that changed
//!   on disk.

use std::path::{Path, PathBuf};

use crate::buffer::{Buffer, BufferId};
use crate::editor::Editor;
use crate::editor::save::to_save;

/// The files of a root that differ from the disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunUnsaved {
    /// Whether one is being saved now: what is unsaved is known once that ended.
    pub saving: bool,
    /// The buffers of the others.
    pub files: Vec<BufferId>,
}

/// The saves started before a run.
#[derive(Debug)]
pub(super) struct Saving {
    root: PathBuf,
    left: Vec<BufferId>,
    failed: Vec<BufferId>,
}

impl Editor {
    /// The files of `root` with unsaved edits.
    pub fn run_unsaved(&self, root: &Path) -> RunUnsaved {
        let mut unsaved = RunUnsaved::default();
        for (id, buffer) in self.buffers() {
            if !self.is_of_root(buffer, root) {
                continue;
            }
            if buffer.is_saving() {
                unsaved.saving = true;
            } else if to_save(buffer) {
                unsaved.files.push(id);
            }
        }
        unsaved
    }

    fn is_of_root(&self, buffer: &Buffer, root: &Path) -> bool {
        let project = buffer.project().and_then(|id| self.project(id));
        match (project, buffer.path()) {
            (_, None) => false,
            (Some(project), _) => project.root() == root,
            (None, Some(path)) => path.starts_with(root),
        }
    }

    /// Saves the unsaved files of `root`. [`Editor::run_saved`] tells how it went.
    pub fn save_for_run(&mut self, root: &Path) {
        let mut saving = Saving {
            root: root.to_path_buf(),
            left: Vec::new(),
            failed: Vec::new(),
        };
        for id in self.run_unsaved(root).files {
            match self.start_save_of(id) {
                Ok(_) => saving.left.push(id),
                Err(_) => saving.failed.push(id),
            }
        }
        self.runs.saving.retain(|before| before.root != root);
        self.runs.saving.push(saving);
    }

    /// Those that [`Editor::save_for_run`] could not save for `root`, once each save ended, or
    /// `None` while one goes on. It tells that once.
    pub fn run_saved(&mut self, root: &Path) -> Option<Vec<BufferId>> {
        let at = (self.runs.saving.iter())
            .position(|saving| saving.root == root && saving.left.is_empty())?;
        Some(self.runs.saving.swap_remove(at).failed)
    }

    /// Notes how the save of `id` ended, for each run that waits for it.
    pub(in crate::editor) fn run_save_ended(&mut self, id: BufferId, saved: bool) {
        for saving in &mut self.runs.saving {
            if let Some(at) = saving.left.iter().position(|left| *left == id) {
                saving.left.swap_remove(at);
                if !saved {
                    saving.failed.push(id);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
