//! What minitest and test-unit wrote (ADR 0361, step 5), by `ruby` or by `rake`.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - The counts are a line, `4 runs, 2 assertions, 1 failures, 1 errors, 1 skips`. `rake` may run several
//!   programs, so those of each add up.
//! - minitest's failure is a block that begins with `  1) Failure:` or `  2) Error:`, then the test's name
//!   and, of a failure, its place. An error's place is the call in the test itself, else the first.
//! - test-unit's is a block after a line of `=` that begins with `Failure: test_a(ATest)`.
//! - A run that began and told no counts ended early.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use super::{Failure, Results, add_line, count_of, cut, numbered, place_at};

/// What the lines are part of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Part {
    #[default]
    Other,
    /// The line with a test's name comes.
    Name,
    /// A failure's words, then the calls that led to it.
    Words,
    /// test-unit's, whose place and code come first.
    Unit,
}

#[derive(Debug, Default)]
pub(in crate::app) struct Reader {
    part: Part,
    now: Option<Failure>,
    /// The method whose failure it is.
    method: String,
    /// Whether its place is the call in the test itself.
    own: bool,
    /// Whether tests began whose counts did not come.
    running: bool,
    results: Results,
}

impl Reader {
    pub(super) fn line(&mut self, line: &str) {
        if self.count(line) {
            self.end_block();
            self.running = false;
        } else if line == "# Running:" || line == "Started" {
            self.running = true;
        } else if let Some(kind) = numbered(line).filter(|of| of.ends_with(':')) {
            self.end_block();
            if matches!(kind, "Failure:" | "Error:") {
                self.part = Part::Name;
            }
        } else if line.len() > 70 && line.chars().all(|c| c == '=') {
            self.end_block();
        } else if let Some(name) = of_unit(line).filter(|_| self.part == Part::Other) {
            self.begin(name, line, None);
            self.part = Part::Unit;
        } else {
            match self.part {
                Part::Other => {}
                Part::Name => self.name(line),
                Part::Words => self.words(line),
                Part::Unit => self.unit(line),
            }
        }
    }

    /// Reads `ATest#test_bad [test/a_test.rb:5]:`, or `ATest#test_error:`.
    fn name(&mut self, line: &str) {
        let told = line.strip_suffix(':').unwrap_or(line);
        let (name, place) = match told.rsplit_once(" [") {
            Some((name, place)) => (name, place.strip_suffix(']').and_then(place_at)),
            None => (told, None),
        };
        self.begin(name, line, place);
        self.part = Part::Words;
    }

    fn begin(&mut self, name: &str, line: &str, place: Option<super::Place>) {
        self.method = cut(name.rsplit('#').next().unwrap_or(name)).to_owned();
        self.own = place.is_some();
        self.now = Some(Failure {
            name: cut(name).to_owned(),
            line: cut(line).to_owned(),
            place,
            ..Failure::default()
        });
    }

    fn words(&mut self, line: &str) {
        let Some(failure) = &mut self.now else {
            return;
        };
        let call = line.strip_prefix("    ").filter(|of| of.contains(":in "));
        if let Some(place) = call.and_then(place_at) {
            let own = !self.method.is_empty() && line.contains(&self.method);
            if failure.place.is_none() || (own && !self.own) {
                failure.place = Some(place);
                self.own = own;
            }
        } else {
            add_line(&mut failure.message, line);
        }
    }

    fn unit(&mut self, line: &str) {
        let Some(failure) = &mut self.now else {
            return;
        };
        if failure.place.is_none() && line.contains(":in ") {
            failure.place = place_at(line);
        } else if !(line.starts_with("     ") || line.starts_with("  => ")) {
            add_line(&mut failure.message, line);
        }
    }

    fn count(&mut self, line: &str) -> bool {
        let mut counts = line.split(", ");
        let all = counts.next();
        let Some(all) = all.and_then(|of| count_of(of, "run").or_else(|| count_of(of, "test")))
        else {
            return false;
        };
        if counts
            .next()
            .and_then(|of| count_of(of, "assertion"))
            .is_none()
        {
            return false;
        }
        let (mut failed, mut ignored) = (0_usize, 0_usize);
        for of in counts {
            let sum = |words: &[&str]| {
                words
                    .iter()
                    .find_map(|word| count_of(of, word))
                    .unwrap_or(0)
            };
            failed = failed.saturating_add(sum(&["failure", "error"]));
            ignored = ignored.saturating_add(sum(&["skip", "pending", "omission"]));
        }
        let results = &mut self.results;
        results.failed = results.failed.saturating_add(failed);
        results.ignored = results.ignored.saturating_add(ignored);
        let passed = all.saturating_sub(failed).saturating_sub(ignored);
        results.passed = results.passed.saturating_add(passed);
        true
    }

    fn end_block(&mut self) {
        self.part = Part::Other;
        if let Some(mut failure) = self.now.take() {
            failure.message.truncate(failure.message.trim_end().len());
            self.results.fail(failure);
        }
    }

    pub(super) fn finish(mut self) -> Results {
        self.end_block();
        if self.running {
            self.results.early = 1;
            self.results.fail(Failure {
                name: "the test program".to_owned(),
                message: "it began the tests, and told no result".to_owned(),
                line: "# Running:".to_owned(),
                early: true,
                ..Failure::default()
            });
        }
        self.results
    }
}

/// The test that `Failure: test_a(ATest)` names, as `ATest#test_a`-like words are not told there.
fn of_unit(line: &str) -> Option<&str> {
    let name = (line.strip_prefix("Failure: ")).or_else(|| line.strip_prefix("Error: "))?;
    (name.contains('(') && name.ends_with(')')).then_some(name)
}
