//! The build of a program that is debugged after it (ADR 0371): a run as any other, which its start waits
//! for.
//!
//! Must not depend on: the debugger's sessions.

use std::path::Path;

use super::offered::Row;
use super::{App, Asked};

impl Asked {
    /// The build `command` of the debugging session that starts as `start`, at `root`.
    pub(in crate::app) fn build(root: &Path, command: &str, start: u64) -> Self {
        Self {
            root: root.to_owned(),
            directory: root.to_owned(),
            command: command.to_owned(),
            secret: false,
            row: None,
            debug: Some(start),
        }
    }

    /// The build of cargo's with `words`, run `below` `root` with `variable` set, of the debugging session
    /// that starts as `start`: with no shell, and only while the project is trusted.
    pub(in crate::app) fn build_by_cargo(
        root: &Path,
        (below, words, variable): (&str, &[String], &str),
        start: u64,
    ) -> Self {
        let row = Row::of_build(below, words, variable);
        Self {
            directory: row.directory(root),
            command: row.text.clone(),
            row: Some(row),
            ..Self::build(root, "", start)
        }
    }
}

impl App {
    /// Runs the build `asked` of a program to be debugged (ADR 0371), as [`Self::compile`] does.
    pub(in crate::app) fn compile_for_debugger(&mut self, asked: Asked) {
        self.compile(asked);
        self.step_held();
    }

    /// Whether the command that ran last for `root` is a build that a debugging session made of a
    /// `cargo run`: none that a person would run for a program they name.
    pub(in crate::app) fn last_was_cargo_s(&self, root: &Path) -> bool {
        (self.editor.run_command(root))
            .and_then(|(_, command, _)| self.runs.ran.of(root, command))
            .is_some_and(|row| row.builds.is_some())
    }

    /// Whether the build of the debugging session that starts as `start` runs or waits to.
    pub(in crate::app) fn build_goes_on(&self, start: u64) -> bool {
        let of = |asked: &Asked| asked.debug == Some(start);
        self.runs
            .waiting
            .as_ref()
            .is_some_and(|(asked, _)| of(asked))
            || self.runs.held.iter().any(|held| of(&held.asked))
            || (self
                .shells
                .runs
                .iter()
                .filter_map(|run| run.compiling.as_ref()))
            .any(|run| of(&run.asked) || run.then.as_ref().is_some_and(of))
    }
}
