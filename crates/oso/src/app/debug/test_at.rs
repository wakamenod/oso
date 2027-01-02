//! The test at the cursor under the debugger (ADR 0371, step 3): from the line that `runs` found for it to
//! a start, with the prompt that shows the line the first time in a project.
//!
//! Must not depend on: how a test or its program is found (`runs/testing.rs`, `runs/debugged.rs`), the file
//! system or a process.
//!
//! - The line is one that a person could type at `debug`'s prompt. Only what oso knows beyond it, which of the
//!   package's programs has the test, is kept beside it, for that line alone.
//! - It is shown as a test's command is (ADR 0361): once for each project, for both together.
//! - The person agrees to the line, so it shows whole there, however long it is.
//! - With no test at the cursor or above it, the one debugged last in the project starts again.

use std::path::Path;
use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::editor::DebugPlace;
use oso_core::editor::TestsAsked;

use crate::app::App;
use crate::app::runs::TestLine;
use crate::commands::debug::DEBUG;

impl App {
    /// `debug-test-at-point`: finds the test at the cursor of `buffer`, and debugs it. With `show` its line
    /// shows first.
    pub(super) fn debug_test(&mut self, buffer: BufferId, show: bool) {
        if cfg!(windows) {
            return self.editor.echo("oso does not debug on Windows yet");
        }
        self.find_tests(buffer, TestsAsked::AtPoint, (show, true));
    }

    /// The line for the test at the cursor of `buffer` was found: debugs it if it was `agreed` to in this
    /// project, or shows it first.
    pub(in crate::app) fn debug_test_found(
        &mut self,
        buffer: BufferId,
        test: TestLine,
        agreed: bool,
    ) {
        if agreed {
            return self.debug_line(buffer, (&test.line.clone(), DebugPlace::Output), Some(test));
        }
        // The person went on: a prompt now would take keys meant for something else.
        if self.editor.window().buffer() != buffer || self.editor.prompt().is_some() {
            return (self.editor).echo("Not debugged, as you went on; ask again");
        }
        let Some(prompt) = self.open_host_prompt(DEBUG) else {
            return;
        };
        if (self.editor).list_under_text(prompt, listed(&test.line, test.by.1), true) {
            self.debugger.shown = Some((prompt, test));
        }
    }

    /// Debugs again the test that was debugged last in the project at `root`, for `buffer`.
    pub(in crate::app) fn debug_last_test(&mut self, buffer: BufferId, root: &Path) {
        match self.debugger.last_tests.get(root).cloned() {
            Some(test) => {
                self.debug_line(buffer, (&test.line.clone(), DebugPlace::Output), Some(test))
            }
            None => (self.editor)
                .echo("No test is at the cursor or above it, and none was debugged here yet"),
        }
    }

    /// What is known of `line`, just answered, beyond it: if it is the one that the prompt showed.
    pub(super) fn shown_test(&mut self, line: &str) -> Option<TestLine> {
        let (_, test) = self.debugger.shown.take()?;
        (test.line == line).then_some(test)
    }

    /// Notes that `test` is debugged in the project at `root`.
    pub(super) fn test_begins(&mut self, root: &Path, test: TestLine) {
        self.agree_to_tests_of(test.by.0.clone(), root);
        self.debugger.last_tests.insert(root.to_owned(), test);
    }

    /// Forgets the line that a prompt showed, once that prompt is closed.
    pub(super) fn drop_shown_test(&mut self) {
        let shown = self.debugger.shown.as_ref().map(|(prompt, _)| *prompt);
        if shown.is_some_and(|prompt| !self.is_open(prompt)) {
            self.debugger.shown = None;
        }
    }
}

/// The list of the prompt that shows `line`, which comes of `file`, the first time.
fn listed(line: &str, file: &'static str) -> Arc<[Candidate]> {
    [Candidate::new(line, "", file).whole_when_selected()].into()
}

#[cfg(all(test, unix))]
mod tests {
    use super::listed;
    use crate::app::draw::float::is_drawn_whole;

    #[test]
    fn the_first_prompt_draws_the_whole_line() {
        let deep = "cart::tests::".repeat(12);
        for line in [
            "cargo test --lib -- cart::tests::adds --exact --include-ignored".to_owned(),
            format!(
                "cd crates/shop && cargo test -p shop --lib -- {deep}adds --exact --include-ignored"
            ),
        ] {
            is_drawn_whole(&listed(&line, "Cargo.toml"), (&line, "Cargo.toml"));
        }
    }
}
