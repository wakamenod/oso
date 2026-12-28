//! What Python's `unittest` wrote (ADR 0361, step 5), run with `-v`.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - The last lines give the counts: `Ran 7 tests in 0.004s`, then `FAILED (failures=4, errors=1)`.
//! - A failure is a block after a line of `=`. Its words are those of the last exception told, and its
//!   place is the call in the test itself, else the last one: a helper's line does not tell which test.
//! - A run whose tests began and that has no `Ran` ended early, also with 0, as after `os._exit(0)`.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use std::collections::HashSet;

use super::{Failure, MAX_FAILURES, Results, add_line, cut, place_at};

/// What the lines are part of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Part {
    /// Each test as it ends.
    #[default]
    Running,
    /// What a failure's block is of.
    Head,
    /// The calls that led to it.
    Calls,
    /// The exception's words.
    Words,
    /// The counts.
    End,
    /// After the counts: what the program writes as it exits is none of the tests'.
    Done,
}

#[derive(Debug, Default)]
pub(in crate::app) struct Reader {
    part: Part,
    /// Whether the line before was one of `-`.
    ruled: bool,
    now: Option<Failure>,
    /// Whether its place is the call in the test itself.
    own: bool,
    /// The function whose failure it is.
    function: String,
    /// The last test that began, as its line says.
    begun: Option<String>,
    ran: Option<usize>,
    /// The tests that failed, at most [`MAX_FAILURES`] names, and how many did: one of several cases
    /// is one test, and its errors stand apart from its failures.
    failed: HashSet<String>,
    tests_failed: usize,
    results: Results,
}

impl Reader {
    pub(super) fn line(&mut self, line: &str) {
        if self.part == Part::Done {
            return;
        }
        let ruled = std::mem::replace(&mut self.ruled, is_rule(line, '-'));
        if is_rule(line, '=') {
            self.end_block();
            self.part = Part::Head;
        } else if let Some(count) = ran(line).filter(|_| ruled) {
            self.end_block();
            self.ran = Some(count);
            self.part = Part::End;
        } else {
            match self.part {
                Part::Running => {
                    if let Some(name) = test_of(line) {
                        self.begun = Some(name.0);
                    }
                }
                Part::Head => self.head(line),
                Part::Calls | Part::Words => self.block(line),
                Part::End => self.count(line),
                Part::Done => {}
            }
        }
    }

    /// Reads a line above a failure's own rule: `FAIL: test_a (t.A.test_a) (i=0)`, or its text.
    fn head(&mut self, line: &str) {
        if self.ruled {
            self.part = Part::Calls;
            return;
        }
        let kinds = ["FAIL: ", "ERROR: ", "UNEXPECTED SUCCESS: "];
        let Some(told) = kinds.iter().find_map(|kind| line.strip_prefix(kind)) else {
            return;
        };
        let (name, function) = test_of(told).unwrap_or_else(|| (told.to_owned(), String::new()));
        // A class's or a module's own set-up is no test.
        let of_test = !function.is_empty();
        if of_test && !self.failed.contains(&function) {
            self.tests_failed = self.tests_failed.saturating_add(1);
            if self.failed.len() < MAX_FAILURES {
                self.failed.insert(function.clone());
            }
        }
        let case = told.split_once(") ").map(|(_, case)| case);
        let name = match case {
            Some(case) => format!("{name} {case}"),
            None => name,
        };
        let mut failure = Failure {
            name: cut(&name).to_owned(),
            line: cut(line).to_owned(),
            ..Failure::default()
        };
        if line.starts_with(kinds[2]) {
            add_line(&mut failure.message, "it was expected to fail, and passed");
        }
        self.function = function.rsplit('.').next().unwrap_or_default().to_owned();
        self.own = false;
        self.now = Some(failure);
    }

    /// Reads a line of a failure's block.
    fn block(&mut self, line: &str) {
        let Some(failure) = &mut self.now else {
            return;
        };
        if let Some((place, function)) = call(line) {
            let own = !self.function.is_empty() && function == self.function;
            if own || !self.own {
                failure.place = Some(place);
                self.own = own;
            }
            failure.message.clear();
            self.part = Part::Calls;
        } else if self.part == Part::Calls && line.starts_with(' ') && failure.place.is_some() {
            // The line of code, and what marks the part of it that failed.
        } else if line != "Traceback (most recent call last):" {
            self.part = Part::Words;
            if !(line.is_empty() && failure.message.is_empty()) {
                add_line(&mut failure.message, line);
            }
        }
    }

    /// Reads `FAILED (failures=4, errors=1, skipped=1, expected failures=1)` or `OK (skipped=1)`.
    fn count(&mut self, line: &str) {
        let Some(ran) = self
            .ran
            .filter(|_| line == "OK" || line.starts_with("OK (") || line.starts_with("FAILED ("))
        else {
            return;
        };
        let inner = line
            .split_once(" (")
            .and_then(|(_, of)| of.strip_suffix(')'));
        for (what, count) in inner
            .into_iter()
            .flat_map(|of| of.split(", "))
            .filter_map(|of| of.split_once('='))
        {
            let count = count.parse().unwrap_or(0);
            match what {
                "failures" | "errors" | "unexpected successes" => {
                    self.results.failed = self.results.failed.saturating_add(count);
                }
                "skipped" => self.results.ignored = count,
                _ => {}
            }
        }
        self.results.passed = ran
            .saturating_sub(self.tests_failed)
            .saturating_sub(self.results.ignored);
        if ran == 1 {
            self.results.only = self.begun.take();
        }
        self.part = Part::Done;
    }

    fn end_block(&mut self) {
        if let Some(mut failure) = self.now.take() {
            // The rule above the counts is none of the words.
            let words = failure.message.trim_end();
            let words = match words.rsplit_once('\n') {
                Some((before, last)) if is_rule(last, '-') => before.trim_end(),
                _ => words,
            };
            failure.message.truncate(words.len());
            self.results.fail(failure);
        }
    }

    pub(super) fn finish(mut self) -> Results {
        self.end_block();
        if let (None, Some(begun)) = (self.ran, self.begun) {
            self.results.early = 1;
            self.results.fail(Failure {
                name: "the test program".to_owned(),
                message: format!("it ended in {begun}, and told no result"),
                line: begun.rsplit('.').next().unwrap_or_default().to_owned(),
                early: true,
                ..Failure::default()
            });
        }
        self.results
    }
}

/// Whether `line` is one that `unittest` draws of `mark`.
fn is_rule(line: &str, mark: char) -> bool {
    line.len() == 70 && line.chars().all(|c| c == mark)
}

/// How many tests `Ran 7 tests in 0.004s` says.
fn ran(line: &str) -> Option<usize> {
    let (count, rest) = line.strip_prefix("Ran ")?.split_once(" test")?;
    (rest.starts_with(" in ") || rest.starts_with("s in ")).then_some(())?;
    count.parse().ok()
}

/// The test that `test_a (t.test_x.A.test_a)…` begins with, whole, once as it is said and once to
/// tell it from another; Python before 3.11 leaves the function out of the parentheses.
fn test_of(text: &str) -> Option<(String, String)> {
    let (function, rest) = text.split_once(" (")?;
    let (class, _) = rest.split_once(')')?;
    let word = |of: &str| {
        !of.is_empty()
            && of
                .chars()
                .all(|c| c == '_' || c == '.' || c.is_alphanumeric())
    };
    let set_up = [
        "setUpClass",
        "tearDownClass",
        "setUpModule",
        "tearDownModule",
    ];
    if !word(function) || !word(class) || function.contains('.') || set_up.contains(&function) {
        return None;
    }
    let whole = match class.rsplit('.').next() {
        Some(last) if last == function => class.to_owned(),
        _ => format!("{class}.{function}"),
    };
    // A file that was not loaded stands as a test of the loader's own.
    let said = whole
        .strip_prefix("unittest.loader._FailedTest.")
        .unwrap_or(&whole);
    Some((cut(said).to_owned(), cut(&whole).to_owned()))
}

/// The place and the function of `  File "PATH", line 14, in test_error`.
fn call(line: &str) -> Option<(super::Place, &str)> {
    let (path, rest) = line.strip_prefix("  File \"")?.split_once("\", line ")?;
    let (number, function) = rest.split_once(", in ").unwrap_or((rest, ""));
    Some((place_at(&format!("{path}:{number}"))?, function))
}
