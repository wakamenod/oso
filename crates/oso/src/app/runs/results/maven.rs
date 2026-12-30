//! What `mvn test` wrote (ADR 0361, step 7e).
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - A test that failed has a line, `[ERROR] p.OneTest.adds -- Time elapsed: 0.001 s <<< FAILURE!`, and its reason
//!   and its calls below, up to Maven's next line. Those that passed are only counted.
//! - The counts are those of the line that ends each part of a build, or of the classes' lines if a run was
//!   stopped before it.
//! - The end alone does not tell how it went: with no such test in a class that is there, Maven ends with 0.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use regex::Regex;

use super::java::{Calls, Told};
use super::{Failure, Results, add_line, cut};

/// The line of a test that failed. Older versions of Maven's test plugin have no `--`.
const FAILED: &str = r"^\[ERROR\] +(\S.*?)(?: --)? +Time elapsed: .* <<< (?:FAILURE|ERROR)!$";
/// The line of the counts, of a class where more follows.
const COUNTS: &str = concat!(
    r"^\[(?:INFO|WARNING|ERROR)\] +Tests run: ([0-9]+), Failures: ([0-9]+), Errors: ([0-9]+), ",
    r"Skipped: ([0-9]+)(?:, Flakes: [0-9]+)?(, Time elapsed: .*)?$",
);

/// How many passed, failed and were skipped.
type Counts = [usize; 3];

#[derive(Debug)]
pub(in crate::app) struct Reader {
    failed: Option<Regex>,
    counts: Option<Regex>,
    calls: Calls,
    /// The failure whose words come.
    now: Option<Told>,
    /// Whether the next line names a class whose program ended early.
    ended: bool,
    of_classes: Counts,
    of_parts: Counts,
    results: Results,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            failed: Regex::new(FAILED).ok(),
            counts: Regex::new(COUNTS).ok(),
            calls: Calls::default(),
            now: None,
            ended: false,
            of_classes: [0; 3],
            of_parts: [0; 3],
            results: Results::default(),
        }
    }
}

impl Reader {
    pub(super) fn line(&mut self, line: &str) {
        let is_maven_s = ["[INFO]", "[ERROR]", "[WARNING]"]
            .iter()
            .any(|of| line.starts_with(of));
        if !is_maven_s {
            return self.words(line);
        }
        self.end_block();
        if std::mem::take(&mut self.ended) {
            self.ended_early(line.trim_start_matches("[ERROR]").trim());
        } else if let Some(found) = (self.counts.as_ref()).and_then(|of| of.captures(line)) {
            let count = |at: usize| found[at].parse::<usize>().unwrap_or(0);
            let (failed, skipped) = (count(2).saturating_add(count(3)), count(4));
            let passed = count(1).saturating_sub(failed).saturating_sub(skipped);
            let sums = match found.get(5) {
                Some(_) => &mut self.of_classes,
                None => &mut self.of_parts,
            };
            for (sum, count) in sums.iter_mut().zip([passed, failed, skipped]) {
                *sum = sum.saturating_add(count);
            }
        } else if let Some(found) = (self.failed.as_ref()).and_then(|of| of.captures(line)) {
            self.now = Some(Told::new(Failure {
                name: cut(&found[1]).to_owned(),
                line: cut(line).to_owned(),
                ..Failure::default()
            }));
        } else if line == "[ERROR] Crashed tests:" {
            self.ended = true;
        } else if line.starts_with("[ERROR] Failed to execute goal ")
            && ["No tests matching pattern ", "No tests were executed!"]
                .iter()
                .any(|why| line.contains(why))
        {
            self.results.none = Some(1);
        }
    }

    /// Adds `line` to the failure at hand: a call to its place, all else to its reason.
    fn words(&mut self, line: &str) {
        let Some(told) = &mut self.now else {
            return;
        };
        let words = line.trim();
        if words.starts_with("at ") {
            // The class with its package, as the failure's line has it; it does not name one within another.
            let is_own = |name: &str, class: &str| {
                (name.split_once(class)).is_some_and(|(_, rest)| rest.starts_with(['.', ')']))
            };
            self.calls.read(words, told, is_own);
        } else if !(words.is_empty() || words.starts_with("... ")) {
            add_line(&mut told.failure.message, words);
        }
    }

    /// The program of the tests of `class` ended before they did. Maven says it twice.
    fn ended_early(&mut self, class: &str) {
        let told = |of: &Failure| of.early && of.name == class;
        if class.is_empty() || self.results.failures.iter().any(told) {
            return;
        }
        self.results.early += 1;
        self.results.fail(Failure {
            name: cut(class).to_owned(),
            message: "Its program ended before its tests did\n".to_owned(),
            line: "[ERROR] Crashed tests:".to_owned(),
            early: true,
            ..Failure::default()
        });
    }

    fn end_block(&mut self) {
        if let Some(Told { mut failure, .. }) = self.now.take() {
            failure.message.truncate(failure.message.trim_end().len());
            self.results.fail(failure);
        }
    }

    pub(super) fn finish(mut self) -> Results {
        self.end_block();
        let told = self.results.failures.iter().filter(|of| !of.early).count();
        let [passed, failed, ignored] =
            [0, 1, 2].map(|at| self.of_classes[at].max(self.of_parts[at]));
        self.results.passed = passed;
        self.results.failed = failed.max(told);
        self.results.ignored = ignored;
        self.results
    }
}
