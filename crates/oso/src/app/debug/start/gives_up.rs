//! When a start that waits is given up (ADR 0371): its question was left, its build was let go, its project is trusted no
//! more, or the person ended it.
//!
//! Must not depend on: processes or the file system.

use std::path::Path;

use super::Stage;
use crate::app::App;

impl App {
    /// Gives a start up whose question was left with `C-g`, whose build was let go, or whose project is
    /// trusted no more.
    pub(in crate::app::debug) fn give_up_start(&mut self) {
        let Some(starting) = &self.debugger.starting else {
            return;
        };
        let asked = match &starting.stage {
            Stage::Replace(prompt) | Stage::Build(prompt) | Stage::Made(prompt, _) => Some(*prompt),
            Stage::Ending
            | Stage::Before
            | Stage::Looking(_)
            | Stage::Running(_)
            | Stage::After(_) => None,
        };
        let builds = matches!(starting.stage, Stage::Before | Stage::Running(_));
        let left = asked.is_some_and(|prompt| !self.is_open(prompt))
            || (builds && !self.build_goes_on(starting.number));
        if left || !starting.trust.project_trusted(&self.editor) {
            self.debugger.starting = None;
        }
    }

    /// Gives up the start that waits for `root`; whether there was one.
    pub(in crate::app::debug) fn no_start(&mut self, root: &Path) -> bool {
        (self.debugger.starting)
            .take_if(|starting| starting.trust.path() == root)
            .is_some()
    }
}
