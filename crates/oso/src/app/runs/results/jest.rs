//! What jest wrote (ADR 0361, step 5), in the form it has by itself.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - The counts are a line, `Tests:       3 failed, 1 skipped, 2 passed, 6 total`.
//! - A failure begins with `  ● OUTER › NAME`, below the `FAIL FILE` of its file. Its place is the first
//!   call told in that file, else the first. After many files jest tells them all once more, which is
//!   not read.
//! - A file that was not loaded is a failure too, though no test of it is counted.
//! - **A test that calls `process.exit(0)`** ends jest with 0 and no counts: that is an early end.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use regex::Regex;

use super::super::read::{JEST_CALL, NODE_CALL, file_of};
use super::{Failure, Results, add_line, cut, is_of_others};

#[derive(Debug)]
pub(in crate::app) struct Reader {
    /// What a call looks like, in a file below the run's directory and in another.
    patterns: [Option<Regex>; 2],
    file: String,
    now: Option<Failure>,
    calls: bool,
    own: bool,
    unloaded: usize,
    /// Whether the failures are told again.
    again: bool,
    counted: bool,
    exited: bool,
    results: Results,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            patterns: [NODE_CALL, JEST_CALL].map(|of| Regex::new(of).ok()),
            file: String::new(),
            now: None,
            calls: false,
            own: false,
            unloaded: 0,
            again: false,
            counted: false,
            exited: false,
            results: Results::default(),
        }
    }
}

impl Reader {
    pub(super) fn line(&mut self, line: &str) {
        if let Some(counts) = line.strip_prefix("Tests: ") {
            self.end_block();
            let of = |what: &str| of(counts, what);
            self.results.failed = of("failed");
            self.results.passed = of("passed");
            self.results.ignored = of("skipped").saturating_add(of("todo"));
            self.counted = true;
        } else if line.starts_with("Test Suites: ") {
            self.end_block();
        } else if line == "Summary of all failing tests" {
            self.end_block();
            self.again = true;
        } else if self.again {
            // Told before.
        } else if let Some(file) = line
            .strip_prefix("FAIL ")
            .or_else(|| line.strip_prefix("PASS "))
        {
            self.end_block();
            // `FAIL ./a.test.js (5.2 s)`
            let file = file.strip_prefix("./").unwrap_or(file);
            let file = match file.rsplit_once(" (") {
                Some((file, time)) if time.ends_with(" s)") => file,
                _ => file,
            };
            self.file = cut(file).to_owned();
        } else if let Some(name) = line.strip_prefix("  ● ") {
            self.failure(name, line);
        } else {
            self.reason(line);
        }
    }

    fn failure(&mut self, name: &str, line: &str) {
        self.end_block();
        let mut name = name.trim_start();
        let mut message = String::new();
        if name.starts_with("process.exit called with ") {
            self.exited = true;
            add_line(&mut message, name);
            name = "the test program";
        }
        if name == "Test suite failed to run" {
            self.unloaded = self.unloaded.saturating_add(1);
            name = if self.file.is_empty() {
                name
            } else {
                &self.file
            };
        }
        self.now = Some(Failure {
            name: cut(name).to_owned(),
            message,
            line: cut(line.trim_start()).to_owned(),
            ..Failure::default()
        });
    }

    fn reason(&mut self, line: &str) {
        let Some(failure) = &mut self.now else {
            return;
        };
        if line.trim_start_matches(' ').starts_with("at ") {
            self.calls = true;
            let call = (self.patterns.iter().flatten()).find_map(|of| of.captures(line));
            let place = call.and_then(|call| {
                let number = |at: usize| call[at].parse().ok().filter(|of: &usize| *of > 0);
                Some((file_of(&call[1])?, number(2)?, number(3)))
            });
            let Some((path, row, column)) = place.filter(|(path, ..)| !is_of_others(path)) else {
                return;
            };
            // The whole path of one is told where jest does not shorten it.
            let own = (path.strip_suffix(self.file.as_str()))
                .is_some_and(|before| before.is_empty() || before.ends_with(['/', '\\']));
            if !self.own && (own || failure.place.is_none()) {
                self.own = own;
                let shown = if own { &self.file } else { &path };
                failure.place = Some((shown.clone(), row, column));
                failure.written = Some(path);
            }
        } else if !self.calls {
            let line = line.strip_prefix("    ").unwrap_or(line);
            if !(line.is_empty() && failure.message.is_empty()) {
                add_line(&mut failure.message, line);
            }
        }
    }

    fn end_block(&mut self) {
        (self.calls, self.own) = (false, false);
        if let Some(mut failure) = self.now.take() {
            failure.message.truncate(failure.message.trim_end().len());
            failure.early = self.exited && !self.counted;
            self.results.fail(failure);
        }
    }

    pub(super) fn finish(mut self) -> Results {
        self.end_block();
        self.results.failed = self.results.failed.saturating_add(self.unloaded);
        if self.exited && !self.counted {
            self.results.early = 1;
        }
        self.results
    }
}

/// How many `counts`, as `3 failed, 6 total`, says of `what`.
fn of(counts: &str, what: &str) -> usize {
    (counts.trim_start().split(", "))
        .filter_map(|of| of.split_once(' '))
        .find(|(_, said)| *said == what)
        .and_then(|(count, _)| count.parse().ok())
        .unwrap_or(0)
}
