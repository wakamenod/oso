//! What vitest wrote (ADR 0361, step 5), in the form it has by itself.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - The counts are the last lines, ` Test Files  1 failed | 2 passed (3)` and `      Tests  …`.
//! - A failure begins with ` FAIL  FILE > OUTER > NAME`. Several such lines, one after another, have the
//!   one reason below them. Its place is the first call told in its own file, else the first.
//! - A file is run by a part of its path, so others may run with the one asked for: how many did is told.
//! - A file that was not loaded is a failure too, though no test of it is counted.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use super::super::read::{vitest_call, vitest_file};
use super::{Failure, Results, add_line, cut, is_of_others};

#[derive(Debug, Default)]
pub(in crate::app) struct Reader {
    /// The failures that the reason at hand is of, and the file of the first.
    now: Vec<Failure>,
    file: String,
    /// Whether one file was asked for.
    one: bool,
    /// Whether their reason has begun, and whether its words are over.
    reason: bool,
    calls: bool,
    own: bool,
    /// How many files were not loaded.
    unloaded: usize,
    /// How many files ran.
    files: usize,
    results: Results,
}

impl Reader {
    pub(super) fn new(one: bool) -> Self {
        Self {
            one,
            ..Self::default()
        }
    }

    pub(super) fn line(&mut self, line: &str) {
        if let Some(told) = line.strip_prefix(" FAIL  ") {
            self.failure(told, line);
        } else if line.starts_with("⎯⎯⎯") {
            self.end_block();
        } else if let Some(counts) = line.strip_prefix(" Test Files  ") {
            self.end_block();
            self.files = of(counts, "failed").saturating_add(of(counts, "passed"));
        } else if let Some(counts) = line.strip_prefix("      Tests  ") {
            self.results.failed = of(counts, "failed");
            self.results.passed = of(counts, "passed");
            self.results.ignored = of(counts, "skipped").saturating_add(of(counts, "todo"));
        } else if let Some(counts) = line.strip_prefix("     Errors  ") {
            self.unloaded = self.unloaded.saturating_add(of(counts, "error"));
        } else if !self.now.is_empty() {
            self.reason(line);
        }
    }

    fn failure(&mut self, told: &str, line: &str) {
        if self.reason {
            self.end_block();
        }
        let (file, name) = match vitest_file(line) {
            Some(file) => (file, &told[file.len() + " > ".len()..]),
            // `bad.test.js [ bad.test.js ]`
            None => {
                self.unloaded = self.unloaded.saturating_add(1);
                let file = told.split_once(" [ ").map_or(told, |(file, _)| file);
                (file, file)
            }
        };
        if self.now.is_empty() {
            file.clone_into(&mut self.file);
        }
        if self.now.len() < super::MAX_FAILURES {
            self.now.push(Failure {
                name: cut(name).to_owned(),
                line: cut(line.trim_start()).to_owned(),
                ..Failure::default()
            });
        }
    }

    fn reason(&mut self, line: &str) {
        self.reason = true;
        if line.starts_with(" ❯ ") {
            self.calls = true;
            let Some((path, row, column)) = vitest_call(line, &self.file) else {
                return;
            };
            let path = &line[path];
            let own = path == self.file;
            if self.own || is_of_others(path) || !(own || self.now[0].place.is_none()) {
                return;
            }
            self.own = own;
            for failure in &mut self.now {
                failure.place = Some((path.to_owned(), row, Some(column)));
            }
        } else if !self.calls {
            // Blank lines before the words are none of them.
            if line.is_empty() && self.now[0].message.is_empty() {
                return;
            }
            for failure in &mut self.now {
                add_line(&mut failure.message, line);
            }
        }
    }

    fn end_block(&mut self) {
        (self.reason, self.calls, self.own) = (false, false, false);
        for mut failure in self.now.drain(..) {
            failure.message.truncate(failure.message.trim_end().len());
            self.results.fail(failure);
        }
    }

    pub(super) fn finish(mut self) -> Results {
        self.end_block();
        self.results.failed = self.results.failed.saturating_add(self.unloaded);
        if self.one && self.files > 1 {
            self.results.files = self.files;
        }
        self.results
    }
}

/// How many `counts`, as `1 failed | 2 passed (3)`, says of `what`.
fn of(counts: &str, what: &str) -> usize {
    let counts = counts.split_once(" (").map_or(counts, |(counts, _)| counts);
    (counts.split(" | "))
        .filter_map(|of| of.split_once(' '))
        .find(|(_, said)| said.trim_end_matches('s') == what)
        .and_then(|(count, _)| count.parse().ok())
        .unwrap_or(0)
}
