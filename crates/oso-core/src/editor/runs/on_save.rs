//! The projects whose tests run again at each save of the person's (ADR 0361, step 9c): which they are, and
//! what their headers and the menu say.
//!
//! Must not depend on: `command` or `keymap`, or processes. The host turns it on, and runs the tests.
//!
//! - It is off in every project until the person turns it on, and is never handed over or read from a file.
//! - Trust taken back ends it, and trust given again does not bring it back.

use std::path::Path;

use crate::buffer::{BufferId, Start};
use crate::editor::Editor;

impl Editor {
    /// Turns the tests at each save on or off for the project at `root`. Off lets go of what an agent's saves left
    /// waiting for it there (ADR 0118).
    pub fn set_tests_on_save(&mut self, root: &Path, on: bool) {
        self.runs.on_save.retain(|of| of != root);
        if on {
            return self.runs.on_save.push(root.to_path_buf());
        }
        let waiting: Vec<BufferId> = (self.buffers())
            .filter(|(_, buffer)| buffer.save_waits().contains(Start::TestRun))
            .map(|(id, _)| id)
            .filter(|id| self.run_root(*id) == root)
            .collect();
        for id in waiting {
            if let Some(buffer) = self.buffer_mut(id) {
                let (open, save) = (buffer.open_waits(), buffer.save_waits());
                buffer.carry_waits(open, save.without(Start::TestRun));
            }
        }
    }

    /// Whether the tests of the project at `root` run at each save there.
    pub fn tests_on_save(&self, root: &Path) -> bool {
        self.runs.on_save.iter().any(|of| of == root)
    }

    /// Whether they do for the project of `buffer`.
    pub fn tests_on_save_for(&self, buffer: BufferId) -> bool {
        // Most of the time it is on nowhere, and this is asked for each frame.
        !self.runs.on_save.is_empty() && self.tests_on_save(&self.run_root(buffer))
    }

    /// Turns it off in each project that is not trusted now.
    pub(in crate::editor) fn drop_untrusted_on_save(&mut self) {
        let mut on = std::mem::take(&mut self.runs.on_save);
        on.retain(|root| self.is_trusted_root(root));
        self.runs.on_save = on;
    }
}

#[cfg(test)]
mod tests;
