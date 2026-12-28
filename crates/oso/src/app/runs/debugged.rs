//! The build of a program that is debugged after it (ADR 0371): a run as any other, which its start waits
//! for.
//!
//! Must not depend on: the debugger's sessions.

use std::path::Path;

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
}

impl App {
    /// Runs the build `asked` of a program to be debugged (ADR 0371), as [`Self::compile`] does.
    pub(in crate::app) fn compile_for_debugger(&mut self, asked: Asked) {
        self.compile(asked);
        self.step_held();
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
