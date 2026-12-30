//! What `gradle test` wrote with oso's own script (ADR 0361, step 7d).
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - Each test has a line at the left edge, `OneTest > Inner > deep() FAILED`, and one that failed has its reason
//!   and its calls below, four blanks in. What a test itself wrote is as far in, below a line that says so.
//! - oso's script says the counts of each part of a build, `oso: 13 tests, 5 passed, 7 failed, 1 skipped`. A build
//!   may turn lines off that oso's script asks for, so the larger of the two counts is taken.
//! - The end alone does not tell how it went: a test that ends its program is `SKIPPED`, as one that is switched off,
//!   and Gradle ends with 0. oso's script says `oso: ended early: p.EndsTest` then. A failure
//!   just before the end may be missing from what Gradle says, and that line is then the only sign of it.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use super::java::{Calls, Told};
use super::{Failure, Results, add_line, cut};

/// What is told of a test program that ended early, in lines short enough for a small window.
const ENDED_EARLY: &str =
    "Its program ended before its tests did.\nResults may be missing, failures too.";

#[derive(Debug, Default)]
pub(in crate::app) struct Reader {
    calls: Calls,
    /// The failure whose words come.
    now: Option<Told>,
    results: Results,
    /// What oso's script counted: passed, failed and skipped.
    counted: [usize; 3],
}

impl Reader {
    pub(super) fn line(&mut self, line: &str) {
        if let Some(words) = line.strip_prefix("    ") {
            return self.words(words);
        }
        if line.is_empty() {
            return;
        }
        self.end_block();
        if let Some(counts) = counts(line) {
            for (sum, count) in self.counted.iter_mut().zip(counts) {
                *sum = sum.saturating_add(count);
            }
        } else if let Some(class) = line.strip_prefix("oso: ended early: ") {
            self.results.early += 1;
            self.results.fail(Failure {
                name: cut(class).to_owned(),
                message: ENDED_EARLY.to_owned(),
                line: cut(line).to_owned(),
                early: true,
                ..Failure::default()
            });
        } else if line.starts_with("> No tests found for given includes") {
            self.results.none = Some(1);
        } else if let Some((name, how)) = line.rsplit_once(' ')
            && name.contains(" > ")
        {
            match how {
                "PASSED" => self.results.passed += 1,
                "SKIPPED" => self.results.ignored += 1,
                "FAILED" => {
                    self.results.failed += 1;
                    let failure = Failure {
                        name: cut(name).to_owned(),
                        line: cut(line).to_owned(),
                        ..Failure::default()
                    };
                    self.now = Some(Told::new(failure));
                }
                _ => {}
            }
        }
    }

    /// Adds `words` to the failure at hand: a call to its place, all else to its reason.
    fn words(&mut self, words: &str) {
        let Some(told) = &mut self.now else {
            return;
        };
        let words = words.trim();
        if words.starts_with("at ") {
            // The class's own name, as the tests' lines begin with it.
            let is_own = |name: &str, class: &str| {
                name.split(" > ").next() == Some(class.rsplit('.').next().unwrap_or_default())
            };
            self.calls.read(words, told, is_own);
        } else if !words.is_empty() {
            add_line(&mut told.failure.message, words);
        }
    }

    fn end_block(&mut self) {
        if let Some(Told { mut failure, .. }) = self.now.take() {
            failure.message.truncate(failure.message.trim_end().len());
            self.results.fail(failure);
        }
    }

    pub(super) fn finish(mut self) -> Results {
        self.end_block();
        let results = &mut self.results;
        let read = [
            &mut results.passed,
            &mut results.failed,
            &mut results.ignored,
        ];
        for (read, counted) in read.into_iter().zip(self.counted) {
            *read = counted.max(*read);
        }
        self.results
    }
}

/// How many tests passed, failed and were skipped, as the line of oso's script says.
fn counts(line: &str) -> Option<[usize; 3]> {
    let (_, said) = line.strip_prefix("oso: ")?.split_once(" tests, ")?;
    let mut said = said.split(", ");
    let mut count = |what: &str| {
        let (count, of) = said.next()?.split_once(' ')?;
        (of == what).then(|| count.parse().ok()).flatten()
    };
    Some([count("passed")?, count("failed")?, count("skipped")?])
}
