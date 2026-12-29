//! What `ctest --output-on-failure` wrote (ADR 0361, step 9), after the build before it.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - It begins at `Test project DIRECTORY`; what stands before is the build's, and tells no test.
//! - Each test has a line, `2/4 Test #2: bad one ....***Failed    0.39 sec`, and one that failed has what it
//!   wrote below. Why a program did not run stands above its line.
//! - ctest knows no place. A failure's is the first that the test's program wrote itself, if it did.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use regex::Regex;

use super::{Failure, Place, Results, add_line, cut, place_at};
use crate::app::runs::read::{ASSERTION, names_a_file};

/// The line of a test that ended: its name, and how, after `Passed` or `***`.
const ENDED: &str =
    r"^ *[0-9]+/[0-9]+ Test +#[0-9]+: (.+?) \.{3,}(?: +(Passed) |([^*]*)\*\*\*(.*?)) *[0-9.]+ sec$";

#[derive(Debug)]
pub(in crate::app) struct Reader {
    ended: Option<Regex>,
    assertion: Option<Regex>,
    /// Whether the build is over and the tests run.
    began: bool,
    /// The failure whose output comes.
    now: Option<Failure>,
    /// The first line since a test began.
    before: Option<String>,
    results: Results,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            ended: Regex::new(ENDED).ok(),
            assertion: Regex::new(ASSERTION).ok(),
            began: false,
            now: None,
            before: None,
            results: Results::default(),
        }
    }
}

impl Reader {
    pub(super) fn line(&mut self, line: &str) {
        if !self.began {
            self.began = line.starts_with("Test project ");
        } else if let Some((name, how)) = self.ended(line) {
            self.end_block();
            match how {
                None => self.results.passed += 1,
                Some(how)
                    if how.starts_with("Skipped") || how.starts_with("Not Run (Disabled)") =>
                {
                    self.results.ignored += 1;
                }
                Some(how) => self.failed(name, &how, line),
            }
            self.before = None;
        } else if is_start(line) {
            self.end_block();
            self.before = None;
        } else if let Some(failed) = failed_in_all(line) {
            self.end_block();
            // The line of one whose reason has a line break is not read above.
            self.results.failed = self.results.failed.max(failed);
        } else if let Some(failure) = &mut self.now {
            if failure.place.is_none() {
                failure.place = place_in(line, self.assertion.as_ref());
            }
            add_line(&mut failure.message, line);
        } else if self.before.is_none() {
            self.before = Some(cut(line).to_owned());
        }
    }

    /// The test that `line` tells the end of, and how it ended if it did not pass.
    fn ended(&self, line: &str) -> Option<(String, Option<String>)> {
        if !line.ends_with(" sec") {
            return None;
        }
        let told = self.ended.as_ref()?.captures(line)?;
        let name = cut(&told[1]).to_owned();
        let how = told.get(2).is_none().then(|| {
            // `Subprocess aborted***Exception: ` says it before, `***Exception: SegFault` after.
            let [before, after] = [3, 4].map(|at| told.get(at).map_or("", |of| of.as_str().trim()));
            if before.is_empty() { after } else { before }.to_owned()
        });
        Some((name, how))
    }

    fn failed(&mut self, name: String, how: &str, line: &str) {
        self.results.failed += 1;
        let mut failure = Failure {
            name,
            line: cut(line).to_owned(),
            ..Failure::default()
        };
        // That it failed is said already.
        if how != "Failed" {
            add_line(
                &mut failure.message,
                how.trim_start_matches("Failed").trim(),
            );
        }
        if how.starts_with("Not Run")
            && let Some(why) = self.before.take()
        {
            add_line(&mut failure.message, &why);
        }
        self.now = Some(failure);
    }

    fn end_block(&mut self) {
        if let Some(mut failure) = self.now.take() {
            failure.message.truncate(failure.message.trim_end().len());
            self.results.fail(failure);
        }
    }

    pub(super) fn finish(mut self) -> Results {
        self.end_block();
        self.results
    }
}

/// How many tests failed, as `25% tests passed, 3 tests failed out of 4` says.
fn failed_in_all(line: &str) -> Option<usize> {
    let (_, told) = line.split_once("% tests passed, ")?;
    let (failed, rest) = told.split_once(' ')?;
    rest.contains("failed out of ")
        .then(|| failed.parse().ok())
        .flatten()
}

/// Whether `line` says that a test begins: `    Start 12: NAME`.
fn is_start(line: &str) -> bool {
    let number = |rest: &str| rest.split_once(": ").map(|(number, _)| number.to_owned());
    (line.strip_prefix("  "))
        .and_then(|line| line.trim_start().strip_prefix("Start "))
        .and_then(|rest| number(rest.trim_start()))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// The first place that `line` of a test's program names: at its start, after the program's name as glibc's
/// `assert` writes it, or as macOS's does.
fn place_in(line: &str, assertion: Option<&Regex>) -> Option<Place> {
    let is_one = |(path, ..): &Place| names_a_file(path) && !path.contains(char::is_whitespace);
    let after = line.split_once(": ").map(|(_, rest)| rest);
    let at_start = [Some(line), after]
        .into_iter()
        .flatten()
        .filter_map(place_at);
    at_start.into_iter().find(is_one).or_else(|| {
        let told = assertion?.captures(line)?;
        Some((told[1].to_owned(), told[2].parse().ok()?, None))
    })
}
