//! What `rspec` wrote (ADR 0361, step 5), in the form it has by itself.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - The counts are a line, `7 examples, 3 failures, 2 pending`, and nothing after it is read.
//! - A failure is a block below `Failures:` that begins with `  1) NAME`. Its place is the first call
//!   told in a file of examples, else the first: a helper's line does not tell which example.
//! - A file that was not loaded is a failure too, before all others.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use super::{Failure, Results, add_line, count_of, cut, numbered, place_at};

#[derive(Debug, Default)]
pub(in crate::app) struct Reader {
    /// Whether the blocks below `Failures:` have begun.
    failures: bool,
    now: Option<Failure>,
    /// Whether its place is in a file of examples.
    own: bool,
    done: bool,
    results: Results,
}

impl Reader {
    pub(super) fn line(&mut self, line: &str) {
        if self.done {
            return;
        }
        let loading = "An error occurred while loading ";
        if let Some(file) = line.strip_prefix(loading) {
            self.begin(file.trim_end_matches('.'), line);
        } else if line == "Failures:" {
            self.end_block();
            self.failures = true;
        } else if line.starts_with("Finished in ") || line == "No examples found." {
            self.end_block();
            self.failures = false;
        } else if let Some(name) = numbered(line).filter(|_| self.failures) {
            self.begin(name, line);
        } else if line.contains(" example") && self.count(line) {
            self.end_block();
            self.done = true;
        } else {
            self.block(line);
        }
    }

    fn begin(&mut self, name: &str, line: &str) {
        self.end_block();
        self.own = false;
        self.now = Some(Failure {
            name: cut(name).to_owned(),
            line: cut(line.trim_start()).to_owned(),
            ..Failure::default()
        });
    }

    fn block(&mut self, line: &str) {
        let Some(failure) = &mut self.now else {
            return;
        };
        // An example's block stands in by five.
        let line = line.strip_prefix("     ").unwrap_or(line);
        if let Some(place) = line.strip_prefix("# ").and_then(place_at) {
            let own = place.0.ends_with("_spec.rb");
            if failure.place.is_none() || (own && !self.own) {
                failure.place = Some(place);
                self.own = own;
            }
        } else if failure.place.is_none() && !(line.is_empty() && failure.message.is_empty()) {
            add_line(&mut failure.message, line);
        }
    }

    /// Reads `7 examples, 3 failures, 2 pending, 1 error occurred outside of examples`.
    fn count(&mut self, line: &str) -> bool {
        let mut counts = line.split(", ");
        let Some(all) = counts.next().and_then(|of| count_of(of, "example")) else {
            return false;
        };
        let (mut failed, mut pending, mut outside) = (0, 0, 0);
        for of in counts {
            if let Some(count) = count_of(of, "failure") {
                failed = count;
            } else if let Some(count) = of.strip_suffix(" pending").and_then(|of| of.parse().ok()) {
                pending = count;
            } else if let Some((count, _)) = of.split_once(" error") {
                outside = count.parse().unwrap_or(0);
            }
        }
        self.results.passed = all.saturating_sub(failed).saturating_sub(pending);
        self.results.ignored = pending;
        self.results.failed = failed.saturating_add(outside);
        true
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
