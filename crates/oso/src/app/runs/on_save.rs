//! Running a project's last tests again at each save of the person's (ADR 0361, step 9c).
//!
//! Must not depend on: how a save is written, or how a process starts.
//!
//! - Only the person turns it on, for a trusted project where a test command ran in this instance. The editor keeps
//!   where it is on, and ends it as trust is taken back.
//! - An agent's save never comes here: it waits in its buffer, as all that a save starts does (ADR 0118).
//! - Several saves at once are one run, which waits for the last of them.
//! - It takes the place of a run of tests alone, never of another command or of a build for the debugger.
//! - It asks nothing, as a question would take the keys that the person is typing.

use std::path::Path;

use oso_core::buffer::BufferId;
use oso_core::display_map::text_clusters;
use oso_core::editor::Editor;

use super::unsaved::{Held, place};
use super::{App, Asked, Compiling, NOT_TRUSTED};

/// Why it is not turned on where no tests ran.
const NONE_RAN: &str = "No tests ran in this project yet: run some first, as with C-c c t";
/// Why a save runs nothing beside another command.
const BUSY: &str = "Tests not run: another run goes on here";

/// Why a save ran no tests, as the echo area says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct NotTested {
    whole: String,
    /// With a file's name alone, where there is less room.
    short: String,
}

impl NotTested {
    pub(in crate::app) fn new(whole: impl Into<String>, short: impl Into<String>) -> Self {
        Self {
            whole: whole.into(),
            short: short.into(),
        }
    }

    /// After `said`, the first of the two that `columns` have room for, if one has.
    pub(in crate::app) fn after(&self, said: &str, columns: usize) -> Option<String> {
        let end = if said.ends_with(['.', '!', '?']) {
            ""
        } else {
            "."
        };
        [&self.whole, &self.short]
            .map(|why| format!("{said}{end} {why}"))
            .into_iter()
            .find(|line| cells(line) <= columns)
    }

    /// By itself: whole, or short where `columns` have no room for that.
    pub(in crate::app) fn alone(&self, columns: usize) -> &str {
        if cells(&self.whole) <= columns {
            &self.whole
        } else {
            &self.short
        }
    }
}

impl App {
    /// `run-on-save-mode`: turns it on or off for the project of `buffer`.
    pub(super) fn turn_on_save(&mut self, buffer: BufferId, on: bool) {
        let root = self.editor.run_root(buffer);
        if on && self.run_trust(&root).is_none() {
            return self.editor.echo(NOT_TRUSTED);
        }
        if on && !self.runs.testing.here.contains(&root) {
            return self.editor.echo(NONE_RAN);
        }
        self.editor.set_tests_on_save(&root, on);
        self.editor.echo(if on {
            "Each save in this project now runs its last tests again"
        } else {
            "A save in this project runs no tests"
        });
    }

    /// Whether a save of `id` would run its project's tests. One on the way out does not.
    pub(in crate::app) fn would_test_a_save(&self, id: BufferId) -> bool {
        !self.leaving.is_under_way() && self.editor.tests_on_save_for(id)
    }

    /// The person saved `id`: its project's last tests run once every save there has ended.
    pub(in crate::app) fn test_a_save(&mut self, id: BufferId) {
        let root = self.editor.run_root(id);
        // What waits already runs with this save too, or asks the person.
        if self.runs.held.iter().any(|held| held.asked.root == root) {
            return;
        }
        let Some(row) = self.runs.testing.last.get(&root).cloned() else {
            return;
        };
        let asked = Asked::of_row(root, row);
        self.runs.held.push(Held::on_save(asked));
    }

    /// The saves that `asked` waited for ended, with `unsaved` files left: runs it, or says why not.
    pub(super) fn saves_ended(&mut self, asked: Asked, unsaved: &[BufferId]) {
        // Turned off meanwhile.
        if !self.editor.tests_on_save(&asked.root) {
            return;
        }
        self.request_redraw();
        if !unsaved.is_empty() {
            let why = not_saved(&self.editor, &asked.root, unsaved);
            return self.say_not_tested(&asked.root, why);
        }
        let busy = (self.run_of(&asked.root))
            .and_then(|run| run.compiling.as_ref())
            .is_some_and(|of| !gives_way(of));
        if busy {
            return self.say_not_tested(&asked.root, NotTested::new(BUSY, BUSY));
        }
        self.tests_beside_reload(&asked.root, None);
        self.replace_run(asked);
    }

    /// Says why no tests ran at a save in `root`, also after the reload of an app that the save asked for.
    fn say_not_tested(&mut self, root: &Path, why: NotTested) {
        let columns = self.editor.frame().echo.columns;
        self.editor.echo(why.alone(columns));
        self.tests_beside_reload(root, Some(why));
    }
}

/// Whether a save's run may take the place of `of`, and of what runs after it.
fn gives_way(of: &Compiling) -> bool {
    of.asked.is_tests() && of.then.as_ref().is_none_or(Asked::is_tests)
}

/// Why nothing ran: `files`, of which there is one at least, have unsaved edits.
fn not_saved(editor: &Editor, root: &Path, files: &[BufferId]) -> NotTested {
    let say = |named: &str| match files.len() {
        0 | 1 => format!("Tests not run: {named} is not saved"),
        2 => format!("Tests not run: {named} and 1 more file are not saved"),
        files => format!(
            "Tests not run: {named} and {} more files are not saved",
            files - 1
        ),
    };
    let named = (files.first()).map_or_else(String::new, |id| place(editor, root, *id));
    let file = named.rsplit(std::path::is_separator).next();
    NotTested::new(say(&named), say(file.unwrap_or(&named)))
}

/// The cells `text` takes.
fn cells(text: &str) -> usize {
    text_clusters(text, 0).map(|cluster| cluster.cells).sum()
}

#[cfg(test)]
mod tests;
