//! What Node's own test runner wrote (ADR 0361, step 5), run with `--test-reporter=spec`.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - The counts are lines, `ℹ pass 2`, and the failures come after them, below `✖ failing tests:`.
//! - A suite is told as failed when a test in it did. Only what is below that line is read, where the
//!   tests alone stand.
//! - A failure's place is the first call told in the test's own file, else where the test is made.
//! - **A file with no test that ran is told as a test that passed,** by the file's name. It is none here;
//!   so too a file whose test ended the program with 0, which looks the same.
//! - `ℹ tests 5` begins the counts, and what a test wrote before it, failures too, is dropped: the
//!   runner sets a failure's own words in from the edge, so that line is never one of them.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use regex::Regex;

use super::super::read::{NODE_CALL, file_of};
use super::{Failure, Place, Results, add_line, cut, place_at};

#[derive(Debug, Default)]
pub(in crate::app) struct Reader {
    /// Whether the failures have begun.
    failing: bool,
    /// Where the test whose name comes next is made.
    made: Option<Place>,
    now: Option<Failure>,
    /// Whether the calls of the failure have begun, after its words.
    calls: bool,
    /// Whether its place is a call.
    called: bool,
    /// The one file that runs, from the run's directory; with none, any name of a file is one.
    file: Option<String>,
    /// What a call of the runner's looks like.
    pattern: Option<Regex>,
    /// How many files are told as tests that passed.
    files: usize,
    passed: usize,
    results: Results,
}

impl Reader {
    pub(super) fn new(file: Option<&str>) -> Self {
        Self {
            file: file.map(str::to_owned),
            pattern: Regex::new(NODE_CALL).ok(),
            ..Self::default()
        }
    }

    pub(super) fn line(&mut self, line: &str) {
        if count(line, "tests").is_some() {
            self.failing = false;
            (self.made, self.now, self.calls, self.called) = (None, None, false, false);
            (self.passed, self.results) = (0, Results::default());
        } else if self.failing {
            self.failure(line);
        } else if line == "✖ failing tests:" {
            self.failing = true;
        } else if let Some(name) = line.strip_prefix("✔ ") {
            let name = without_time(name);
            // On Windows the runner tells it with its own separator.
            let same = |file: &str| name == file || name.replace('\\', "/") == file;
            if (self.file.as_deref()).map_or_else(|| is_file(name), same) {
                self.files = self.files.saturating_add(1);
            }
        } else if let Some(count) = count(line, "pass") {
            self.passed = count;
        } else if let Some(count) = count(line, "fail").or_else(|| count(line, "cancelled")) {
            self.results.failed = self.results.failed.saturating_add(count);
        } else if let Some(count) = count(line, "skipped").or_else(|| count(line, "todo")) {
            self.results.ignored = self.results.ignored.saturating_add(count);
        }
    }

    fn failure(&mut self, line: &str) {
        if let Some(place) = line.strip_prefix("test at ") {
            self.end_block();
            self.made = place_at(place);
        } else if let Some(name) = line.strip_prefix("✖ ").filter(|_| self.now.is_none()) {
            self.now = Some(Failure {
                name: cut(without_time(name)).to_owned(),
                line: cut(line).to_owned(),
                place: self.made.take(),
                ..Failure::default()
            });
        } else if line.trim_start_matches(' ').starts_with("at ") {
            self.calls = true;
            self.call(line);
        } else if let Some(failure) = self.now.as_mut().filter(|_| !self.calls) {
            let line = line.strip_prefix("  ").unwrap_or(line);
            if !(line.is_empty() && failure.message.is_empty()) {
                add_line(&mut failure.message, line);
            }
        }
    }

    /// Reads a call, by the rule of the output's other reader: a failure is gone to by the place that
    /// one finds, which must be the same.
    fn call(&mut self, line: &str) {
        let Some(failure) = self.now.as_mut().filter(|_| !self.called) else {
            return;
        };
        let call = self.pattern.as_ref().and_then(|of| of.captures(line));
        let place = call.and_then(|call| {
            let number = |at: usize| call[at].parse().ok().filter(|of: &usize| *of > 0);
            Some((file_of(&call[1])?, number(2)?, number(3)))
        });
        let (Some((path, line, column)), Some(made)) = (place, &failure.place) else {
            return;
        };
        let own = (path.strip_suffix(made.0.as_str()))
            .is_some_and(|before| before.is_empty() || before.ends_with(['/', '\\']));
        if own {
            // Said by the runner's own name of the file, as it is from the run's directory.
            failure.place = Some((made.0.clone(), line, column));
            failure.written = Some(path);
            self.called = true;
        }
    }

    fn end_block(&mut self) {
        (self.calls, self.called) = (false, false);
        if let Some(mut failure) = self.now.take() {
            failure.message.truncate(failure.message.trim_end().len());
            self.results.fail(failure);
        }
    }

    pub(super) fn finish(mut self) -> Results {
        self.end_block();
        self.results.passed = self.passed.saturating_sub(self.files);
        self.results
    }
}

/// The count of `ℹ WHAT 5`.
fn count(line: &str, what: &str) -> Option<usize> {
    let count = line
        .strip_prefix("ℹ ")?
        .strip_prefix(what)?
        .strip_prefix(' ')?;
    count.parse().ok()
}

/// `NAME (0.62ms)` without its time.
fn without_time(name: &str) -> &str {
    match name.rsplit_once(" (") {
        Some((name, time)) if time.ends_with("ms)") => name,
        _ => name,
    }
}

/// Whether a test's name is a file's, as the runner names a file that told no test.
fn is_file(name: &str) -> bool {
    let ends = [".js", ".cjs", ".mjs", ".ts", ".cts", ".mts"];
    !name.contains(' ') && ends.iter().any(|end| name.ends_with(end))
}
