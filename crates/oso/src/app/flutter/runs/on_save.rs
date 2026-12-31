//! The person's saves reload the app that runs (ADR 0343, step 8): which saves count, how many are one
//! reload, and when it is asked for.
//!
//! Must not depend on: how a save is written, or the tool's protocol, which `run` speaks.
//!
//! - A save counts that wrote a `.dart` file under the directory of the app's package, by where its
//!   path leads, in the project the app runs for, while the app runs or is on its way in debug mode.
//!   A change on disk does not.
//! - An agent's save never comes here: it waits in its buffer (ADR 0118).
//! - One reload is asked for once no save of the project goes on, the app runs and no other reload does.
//!   Saves meanwhile are one more after it.
//! - Where the tests that a save asks for too did not run (ADR 0361), the reload's end says why after its own words, as they
//!   take the place of what said it.
//! - A save's reload that fails shows the log only if the one before it did not fail, so that a window
//!   the person closed does not come back at each save of code that is not done yet.

use std::path::Path;

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;

use super::super::super::App;
use super::super::super::runs::NotTested;
use super::{Reload, Run};
use crate::config::Flutter;

/// What a run keeps of the saves that ask for its reload.
#[derive(Debug, Default)]
pub(super) struct OnSave {
    /// The app takes no reload at a save: its device or its mode takes none.
    never: bool,
    /// A save waits for its reload.
    waits: bool,
    /// The last reload or restart failed.
    failed: bool,
    /// Why the tests of the last save did not run, until the reload that has the save says it.
    not_tested: Option<NotTested>,
}

impl OnSave {
    /// The app is on its way, and takes a save's reload if `takes`.
    pub(super) fn begun(&mut self, takes: bool) {
        self.never = !takes;
        self.waits &= takes;
    }

    /// The person saved a file of the app.
    fn saved(&mut self) {
        self.waits = !self.never;
        self.not_tested = None;
    }

    /// The tests of the last save did not run for `why`, or run. It is kept only for a reload that is still to end.
    fn tested(&mut self, why: Option<NotTested>, reloading: bool) {
        self.not_tested = why.filter(|_| reloading || self.waits);
    }

    /// What a reload that ends now says of the tests: again after the next, if a save waits for that.
    pub(super) fn not_tested(&mut self) -> Option<NotTested> {
        if self.waits {
            self.not_tested.clone()
        } else {
            self.not_tested.take()
        }
    }

    /// `what` is asked for now, with every save so far. Whether an error the app logs from now on
    /// leaves the log's window as it is: after a failure, only by the person's command is it shown.
    pub(super) fn sent(&mut self, what: Reload) -> bool {
        self.waits = false;
        what == Reload::Saved && self.failed
    }

    /// The reload asked for is done if `done`, else it failed. Whether the one before it had failed.
    pub(super) fn answered(&mut self, done: bool) -> bool {
        std::mem::replace(&mut self.failed, !done)
    }
}

impl App {
    /// Whether a save of `id` would reload an app. One on the way out does not.
    pub(in crate::app) fn would_reload_a_save(&self, id: BufferId) -> bool {
        !self.leaving.is_under_way()
            && self.editor.flutter_reload_on_save()
            && self.app_of_file(id).is_some()
    }

    /// The person saved `id`: its app reloads once it can.
    pub(in crate::app) fn reload_a_save(&mut self, id: BufferId) {
        if let Some(at) = self.app_of_file(id) {
            self.flutter.runs.runs[at].saves.saved();
        }
    }

    /// The tests that a save in the project at `root` asked for did not run for `why`, or run.
    pub(in crate::app) fn tests_beside_reload(&mut self, root: &Path, why: Option<NotTested>) {
        let runs = &mut self.flutter.runs.runs;
        if let Some(run) = runs.iter_mut().find(|run| run.trust.path() == root) {
            run.saves.tested(why, run.reloading);
        }
    }

    /// Which run has the file of `id` in its package, and takes a save's reload.
    fn app_of_file(&self, id: BufferId) -> Option<usize> {
        self.flutter.runs.runs.iter().position(|run| {
            !run.stopping
                && !run.saves.never
                && is_of_app(&self.editor, id, (run.trust.path(), &run.directory))
        })
    }

    /// After an event: asks for the reloads that saves wait for, where nothing holds them.
    pub(super) fn reload_saved_apps(&mut self) {
        let on = self.editor.flutter_reload_on_save();
        for at in 0..self.flutter.runs.runs.len() {
            let run = &mut self.flutter.runs.runs[at];
            // Turned off meanwhile, a save waits for nothing.
            run.saves.waits &= on;
            if is_due(run) && !self.editor.run_unsaved(run.trust.path()).saving {
                self.send_reload(at, Reload::Saved);
            }
        }
    }

    /// Takes `[flutter] reload-on-save` where the file changed it: what the command set stays until then.
    pub(in crate::app) fn apply_reload_on_save(&mut self, now: &Flutter) {
        let on = now.reloads_on_save();
        if on != self.configuration.flutter().reloads_on_save() {
            self.editor.set_flutter_reload_on_save(on);
        }
    }
}

/// What the echo area, of `columns`, says at a reload's end: `said`, and after it why the tests did not run. Where there is no
/// room for both, a failure's own words stay, and a reload that is done gives its place to why.
pub(super) fn with_tests(
    said: String,
    done: bool,
    tests: Option<&NotTested>,
    columns: usize,
) -> String {
    let Some(tests) = tests else {
        return said;
    };
    match tests.after(&said, columns) {
        Some(both) => both,
        None if done => tests.alone(columns).to_owned(),
        None => said,
    }
}

/// Whether `id` visits a Dart file of the package at `directory`, in the project at `root` itself: a
/// worktree under it is a project of its own.
fn is_of_app(editor: &Editor, id: BufferId, (root, directory): (&Path, &Path)) -> bool {
    let project = editor.buffer(id).and_then(|buffer| buffer.project());
    project
        .and_then(|project| editor.project(project))
        .is_some_and(|project| project.root() == root)
        && editor.is_dart_file_in(id, directory)
}

fn is_due(run: &Run) -> bool {
    run.saves.waits && run.busy().is_none()
}

#[cfg(test)]
mod tests;
