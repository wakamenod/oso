//! `run-test-at-point` in a justfile or a makefile (ADR 0361, step 11): the recipe or the target at the
//! cursor, as the row that `compile`'s prompt lists for it.
//!
//! Must not depend on: how a file's names are read (`runs/named.rs`), or how a process starts.
//!
//! - Only what that list has runs, from the file that `just` or `make` itself takes in its directory, in a
//!   trusted project alone. What stands at the cursor is read from the buffer, on a thread.
//! - Each shows its command before it runs the first time, as a recipe can do anything. That is kept for
//!   this instance alone: after a restart each shows again.
//! - Between two of them nothing runs, so that none runs by a cursor that is only near it.

use std::path::Path;

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::editor::TestsAsked;

use super::named::{Reads, Unlisted, at};
use super::offered::{Row, inside, recipe_row};
use super::testing::TestFound;
use super::{App, NOT_TRUSTED, UserEvent};

/// How a buffer of `mode` is read for what stands at its cursor, if it is.
fn reads_of(mode: Mode) -> Option<Reads> {
    match mode {
        Mode::Just => Some(Reads::Justfile),
        Mode::Makefile => Some(Reads::Makefile),
        _ => None,
    }
}

impl App {
    /// Finds what `which` asks for from `buffer`: a justfile's recipe or a makefile's target, else tests.
    pub(super) fn find_what_runs(&mut self, buffer: BufferId, which: TestsAsked, show: bool) {
        if !self.find_recipe(buffer, which, show) {
            self.find_tests(buffer, which, (show, false));
        }
    }

    /// Finds the recipe or the target at the cursor of `buffer`, if `which` asks for what is there and the
    /// buffer is a justfile or a makefile. `false` if it is neither, and nothing was done.
    fn find_recipe(&mut self, buffer: BufferId, which: TestsAsked, show: bool) -> bool {
        let shown = self.editor.buffer(buffer);
        let reads = shown.map(Buffer::mode).and_then(reads_of);
        let (Some(shown), Some(reads), TestsAsked::AtPoint) = (shown, reads, which) else {
            return false;
        };
        let (text, path) = (shown.text().clone(), shown.path().map(Path::to_path_buf));
        let cursor = self.editor.window().selections.primary().cursor;
        let root = self.editor.run_root(buffer);
        let Some(trust) = self.run_trust(&root) else {
            self.editor.echo(NOT_TRUSTED);
            return true;
        };
        self.look_on_thread(move |_, _| {
            let found = match trust.check() {
                Ok(()) => {
                    let text: String = text.chunks_in_range(0..text.len()).collect();
                    let at = at(reads, &text, cursor, std::env::consts::OS);
                    row(&root, path.as_deref(), reads, at).map_err(str::to_owned)
                }
                Err(_) => Err(NOT_TRUSTED.to_owned()),
            };
            let found = found.map(|row| vec![row]);
            UserEvent::RunTests(Box::new(TestFound::of_rows(root, buffer, show, found)))
        });
        true
    }
}

/// The row that runs what was found `at` the cursor of the file `path` under `root`, or why nothing runs.
fn row(
    root: &Path,
    path: Option<&Path>,
    reads: Reads,
    at: Option<Result<String, Unlisted>>,
) -> Result<Row, &'static str> {
    let is_just = reads == Reads::Justfile;
    let name = match at {
        Some(Ok(name)) => name,
        Some(Err(why)) => {
            return Err(match why {
                Unlisted::Argument => {
                    "Not run: this recipe needs an argument; C-c c c runs a command that you type"
                }
                Unlisted::Private => "Not run: this recipe is private",
                Unlisted::System => "Not run: this recipe is for another system",
                Unlisted::Name => "Not run: oso runs no name such as this one",
            });
        }
        None if is_just => return Err("No recipe is at the cursor"),
        None => return Err("No target is at the cursor"),
    };
    let other = if is_just {
        "Not run: just takes another file here"
    } else {
        "Not run: make takes another file here"
    };
    let path = path.ok_or(other)?;
    let real = root.canonicalize().map_err(|_| other)?;
    if !inside(path, &real).is_some_and(|path| path.is_file()) {
        return Err(other);
    }
    recipe_row(root, path, reads, name).ok_or(other)
}

#[cfg(all(test, unix))]
mod tests;
