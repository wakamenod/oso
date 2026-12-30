//! The commands that ran for a root before (ADR 0361), which `compile`'s prompt lists.
//!
//! Must not depend on: `command` or `keymap`, or files. They are in memory alone.
//!
//! - One that a secret was yanked into is never kept, and neither is one that a row cannot show
//!   whole: a long one, or one of several lines.
//! - Each is kept once, where it ran last.
//! - `oso-restart` hands them over, and where the last one ran ([`Editor::runs_to_carry`]).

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
    /// Where the first of them ran, if a restart handed it over as the last that ran, and none ran
    /// here since.
    carried: Option<PathBuf>,
}

/// What a restart hands over of a root's commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandsRun {
    pub root: PathBuf,
    /// Where the first of `commands` ran, if it was the last that ran for the root.
    pub directory: Option<PathBuf>,
    /// The newest first.
    pub commands: Vec<String>,
}

impl Editor {
    /// What a restart hands over of the commands that ran, the root that ran one last first. The last
    /// command of a root is not said as such if it is not kept, as one with a secret.
    pub fn runs_to_carry(&self) -> Vec<CommandsRun> {
        let of = |earlier: &Earlier| {
            let last = self.run_command(&earlier.root);
            let last = last.filter(|(_, last, secret)| {
                !secret && earlier.commands.first().is_some_and(|first| first == last)
            });
            CommandsRun {
                root: earlier.root.clone(),
                directory: last.map(|(directory, ..)| directory.to_path_buf()),
                commands: earlier.commands.clone(),
            }
        };
        self.runs.earlier.iter().rev().map(of).collect()
    }

    /// Takes over the commands that ran for roots in the oso before, as [`Editor::runs_to_carry`] gave
    /// them. A root that something ran for here keeps its own.
    pub fn carry_runs(&mut self, runs: Vec<CommandsRun>) {
        for run in runs {
            let mut commands: Vec<String> = Vec::new();
            for command in &run.commands {
                if commands.len() < MAX_COMMANDS && is_kept(command) && !commands.contains(command)
                {
                    commands.push(command.clone());
                }
            }
            let all = &mut self.runs.earlier;
            let known = all.iter().any(|earlier| earlier.root == run.root);
            if known || commands.is_empty() || all.len() >= MAX_RUNS {
                continue;
            }
            let carried = run
                .directory
                .filter(|_| commands.first() == run.commands.first());
            // Each ran something longer ago than those before it.
            let earlier = Earlier {
                root: run.root,
                commands,
                carried,
            };
            all.insert(0, earlier);
        }
    }

    /// The last command of `root` that a restart handed over, if none ran here since: as
    /// [`Editor::run_command`] tells it.
    pub(super) fn carried_command(&self, root: &Path) -> Option<(&Path, &str, bool)> {
        let earlier = self.runs.earlier.iter().find(|of| of.root == root)?;
        Some((
            earlier.carried.as_deref()?,
            earlier.commands.first()?,
            false,
        ))
    }

    /// The commands that ran for `root`, the newest first.
    pub fn run_commands(&self, root: &Path) -> &[String] {
        (self.runs.earlier.iter())
            .find(|earlier| earlier.root == root)
            .map_or(&[], |earlier| &earlier.commands)
    }

    /// Notes whether a prompt's answer is a row of its list, or the default that an empty one takes,
    /// and not the text typed there.
    pub(in crate::editor) fn note_run_row(&mut self, row: bool) {
        self.runs.from_row = row;
    }

    /// Whether the answer that a command runs for was a row of its prompt's list, or its default,
    /// told once.
    pub fn take_run_row(&mut self) -> bool {
        std::mem::take(&mut self.runs.from_row)
    }

    /// Notes that `command` runs for `root`; `secret` says that a secret was yanked into it.
    pub(super) fn note_run_command(&mut self, root: &Path, command: &str, secret: bool) {
        let all = &mut self.runs.earlier;
        // Whatever runs here now is the last one, also one that is not kept.
        if let Some(earlier) = all.iter_mut().find(|earlier| earlier.root == root) {
            earlier.carried = None;
        }
        if secret || !is_kept(command) {
            return;
        }
        let mut earlier = match all.iter().position(|earlier| earlier.root == root) {
            Some(at) => all.remove(at),
            None => Earlier {
                root: root.to_path_buf(),
                commands: Vec::new(),
                carried: None,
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

/// Whether a row can show `command` whole.
fn is_kept(command: &str) -> bool {
    command.len() <= MAX_BYTES && !command.contains(char::is_control)
}

#[cfg(test)]
mod tests;
