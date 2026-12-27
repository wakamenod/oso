//! The commands that ran for a root before (ADR 0361), which `compile`'s prompt lists.
//!
//! Must not depend on: `command` or `keymap`, or files. They are in memory alone.
//!
//! - One that a secret was yanked into is never kept, and neither is one that a row cannot show
//!   whole: a long one, or one of several lines.
//! - Each is kept once, where it ran last.

use std::path::{Path, PathBuf};

use super::MAX_RUNS;
use crate::editor::Editor;

/// The most commands kept for a root.
const MAX_COMMANDS: usize = 20;
/// The most bytes of a command that is kept.
const MAX_BYTES: usize = 1024;

/// The commands of a root, the newest first.
#[derive(Debug)]
pub(super) struct Earlier {
    root: PathBuf,
    commands: Vec<String>,
}

impl Editor {
    /// The commands that ran for `root`, the newest first.
    pub fn run_commands(&self, root: &Path) -> &[String] {
        (self.runs.earlier.iter())
            .find(|earlier| earlier.root == root)
            .map_or(&[], |earlier| &earlier.commands)
    }

    /// Notes that `command` runs for `root`; `secret` says that a secret was yanked into it.
    pub(super) fn note_run_command(&mut self, root: &Path, command: &str, secret: bool) {
        if secret || command.len() > MAX_BYTES || command.contains(char::is_control) {
            return;
        }
        let all = &mut self.runs.earlier;
        let mut earlier = match all.iter().position(|earlier| earlier.root == root) {
            Some(at) => all.remove(at),
            None => Earlier {
                root: root.to_path_buf(),
                commands: Vec::new(),
            },
        };
        earlier.commands.retain(|before| before != command);
        earlier.commands.insert(0, command.to_owned());
        earlier.commands.truncate(MAX_COMMANDS);
        // The root that ran something longest ago goes first.
        if all.len() >= MAX_RUNS {
            all.remove(0);
        }
        all.push(earlier);
    }
}

#[cfg(test)]
mod tests;
