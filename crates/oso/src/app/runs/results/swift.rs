//! What `swift test` wrote (ADR 0361, step 7), or `xcodebuild test` (step 9): XCTest's lines, and those of Swift Testing
//! after them.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - Each library tells its own counts, and no line has both, so they add up. XCTest's are below the line of
//!   its outermost suite, and count failures, not the tests that failed: those are counted as they end.
//! - XCTest names a failure's file by its whole path. Swift Testing gives its name alone, and a crash its
//!   module's name before it; that is looked for in `Tests/` or `Sources/`, by its module's name.
//! - A test of XCTest that began and never ended, or a run of Swift Testing with no count at its end, is a
//!   program that ended early, also with 0.
//! - `xcodebuild` starts the tests again without one that crashed, and then counts those alone: the one that never ended is
//!   told all the same. It ends with 65 for whatever is wrong, and with 0 where no test has the name.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use std::sync::Arc;

use super::{Failure, Results, add_line, count_of, cut, place_at};

/// What a line of Swift Testing's says before where an issue is.
const ISSUE: &str = " recorded an issue";

#[derive(Debug)]
pub(in crate::app) struct Reader {
    /// The package's directory; `None` for an Xcode project, whose files lie where it says.
    at: Option<String>,
    /// The test of XCTest that began last, until it ends.
    begun: Option<String>,
    /// How many of XCTest's failed since its last counts.
    cases_failed: usize,
    /// Whether the counts of its outermost suite come.
    outermost: bool,
    /// Whether Swift Testing's run began, with those that failed and were skipped in it.
    testing: bool,
    failed: usize,
    skipped: usize,
    /// An issue of Swift Testing's, whose words may go on.
    issue: Option<Failure>,
    /// What told of a crash.
    crash: Option<Failure>,
    results: Results,
}

impl Reader {
    pub(super) fn new(at: Option<&str>) -> Self {
        Self {
            at: at.map(str::to_owned),
            begun: None,
            cases_failed: 0,
            outermost: false,
            testing: false,
            failed: 0,
            skipped: 0,
            issue: None,
            crash: None,
            results: Results::default(),
        }
    }

    pub(super) fn line(&mut self, line: &str, show: &mut dyn FnMut(&str, Option<&Arc<str>>)) {
        let from = self.read(line);
        show(&format!("{line}\n"), from.as_ref());
    }

    /// Reads `line`, and gives the directory that the path in it is from, if it tells of a crash.
    fn read(&mut self, line: &str) -> Option<Arc<str>> {
        let marked = marked(line);
        if let (Some(('↳', words)), Some(issue)) = (marked, &mut self.issue) {
            add_line(&mut issue.message, words);
            return None;
        }
        self.end_issue();
        if let Some((_, said)) = marked {
            self.testing(said, line);
        } else if let Some(case) = line.strip_prefix("Test Case '") {
            self.case(case);
        } else if let Some(suite) = line.strip_prefix("Test Suite '") {
            let outermost = ["All tests' ", "Selected tests' "];
            let end = (outermost.iter()).find_map(|name| suite.strip_prefix(name));
            self.outermost = end.is_some_and(|end| !end.starts_with("started"));
        } else if let Some(counts) = line.trim_start().strip_prefix("Executed ") {
            if std::mem::take(&mut self.outermost) {
                self.count(counts);
            }
        } else if line.starts_with("Restarting after unexpected exit") {
            self.ended_early();
        } else if let Some(failure) = of_case(line) {
            self.results.fail(failure);
        } else {
            return self.crashed(line);
        }
        None
    }

    /// Reads what follows `Test Case '`.
    fn case(&mut self, line: &str) {
        let Some((name, end)) = line.split_once("' ") else {
            return;
        };
        if end.starts_with("started") {
            self.begun = Some(cut(&case_name(name)).to_owned());
            return;
        }
        let ended = ["passed (", "failed (", "skipped ("];
        if ended.iter().any(|of| end.starts_with(of)) {
            self.begun = None;
            self.cases_failed += usize::from(end.starts_with(ended[1]));
        }
    }

    /// Reads `11 tests, with 1 test skipped and 6 failures (1 unexpected) in 0.216 (0.218) seconds`.
    fn count(&mut self, line: &str) {
        let Some((all, rest)) = line.split_once(", with ") else {
            return;
        };
        let Some(all) = count_of(all, "test") else {
            return;
        };
        let (skipped, rest) = match rest.split_once(" skipped and ") {
            Some((skipped, rest)) => (count_of(skipped, "test").unwrap_or(0), rest),
            None => (0, rest),
        };
        let failures = rest.split(" (").next();
        let failures = failures.and_then(|of| count_of(of, "failure")).unwrap_or(0);
        // One in a class's own set-up is of no test.
        let failed = std::mem::take(&mut self.cases_failed).max(usize::from(failures > 0));
        self.add(all, failed, skipped);
    }

    fn add(&mut self, all: usize, failed: usize, skipped: usize) {
        let results = &mut self.results;
        results.failed = results.failed.saturating_add(failed);
        results.ignored = results.ignored.saturating_add(skipped);
        let passed = all.saturating_sub(failed).saturating_sub(skipped);
        results.passed = results.passed.saturating_add(passed);
    }

    /// Reads what a line of Swift Testing's says after its sign.
    fn testing(&mut self, said: &str, line: &str) {
        if said == "Test run started." {
            self.testing = true;
        } else if let Some(all) = run_ended(said) {
            self.testing = false;
            let (failed, skipped) = (self.failed, self.skipped);
            (self.failed, self.skipped) = (0, 0);
            self.add(all, failed, skipped);
        } else if let Some(test) = said.strip_prefix("Test ") {
            if let Some((name, rest)) = test.split_once(ISSUE) {
                self.issue = Some(issue(name, rest, line));
            } else if test.contains(" failed after ") {
                self.failed += 1;
            } else if test.contains(" skipped") && !test.contains(" after ") {
                self.skipped += 1;
            }
        }
    }

    /// Reads `PTests/OldTests.swift:21: Fatal error: ends here`, and that a signal ended the program.
    fn crashed(&mut self, line: &str) -> Option<Arc<str>> {
        let running = self.testing || self.begun.is_some();
        if running && line.contains("xited with unexpected signal code") {
            let crash = self.crash.get_or_insert_default();
            if crash.message.is_empty() {
                add_line(&mut crash.message, line);
                crash.line = cut(line).to_owned();
            }
            return None;
        }
        let (at, words) = line.split_once(": ")?;
        let fatal = ["Fatal error", "Assertion failed", "Precondition failed"];
        if !(running && fatal.iter().any(|of| words.starts_with(of))) {
            return None;
        }
        // Told twice, the second time with the clock before it.
        if self
            .crash
            .as_ref()
            .is_some_and(|crash| crash.place.is_some())
        {
            return None;
        }
        let place = place_at(at).filter(|(path, ..)| path.ends_with(".swift"));
        let (module, _) = at.split_once('/')?;
        let mut crash = Failure {
            line: cut(line).to_owned(),
            ..Failure::default()
        };
        add_line(&mut crash.message, words);
        // Swift's own library is no file of the project's.
        let place = place.filter(|_| !module.is_empty() && module != "Swift");
        let tests = if module.ends_with("Tests") {
            "Tests"
        } else {
            "Sources"
        };
        let from = (self.at.as_ref().filter(|_| place.is_some())).map(|at| format!("{at}/{tests}"));
        crash.written =
            (place.as_ref().zip(from.as_ref())).map(|((path, ..), from)| format!("{from}/{path}"));
        crash.place = place;
        self.crash = Some(crash);
        from.map(Arc::from)
    }

    fn end_issue(&mut self) {
        if let Some(mut issue) = self.issue.take() {
            issue.message.truncate(issue.message.trim_end().len());
            self.results.fail(issue);
        }
    }

    pub(super) fn finish(mut self) -> Results {
        self.end_issue();
        self.ended_early();
        self.results
    }

    /// The program ended: notes the test that began last, if it never did.
    fn ended_early(&mut self) {
        if !self.testing && self.begun.is_none() {
            return;
        }
        // The tests that ended before it, whose counts never came.
        let failed = std::mem::take(&mut self.cases_failed) + std::mem::take(&mut self.failed);
        self.results.failed += failed;
        self.results.early += 1;
        (self.testing, self.skipped) = (false, 0);
        let mut crash = self.crash.take().unwrap_or_default();
        let begun = self.begun.as_deref().unwrap_or("Test run started.");
        if crash.message.is_empty() {
            crash.message = "it began the tests, and told no result".to_owned();
        }
        if crash.line.is_empty() {
            crash.line = begun.rsplit('/').next().unwrap_or(begun).to_owned();
        }
        crash.name = (self.begun.take()).unwrap_or_else(|| "the test program".to_owned());
        crash.early = true;
        self.results.fail(crash);
    }
}

/// The sign that a line of Swift Testing's begins with, and what follows it.
fn marked(line: &str) -> Option<(char, &str)> {
    // `xcodebuild` has a sign of no width before some.
    let mut chars = line.trim_start_matches('\u{200b}').chars();
    let sign = chars
        .next()
        .filter(|c| !c.is_ascii() && !c.is_alphanumeric())?;
    Some((sign, chars.as_str().strip_prefix(' ')?))
}

/// How many tests `Test run with 9 tests in 2 suites failed after 0.001 seconds with 6 issues.` says.
fn run_ended(said: &str) -> Option<usize> {
    let rest = said.strip_prefix("Test run with ")?;
    let ended = rest.contains(" passed after ") || rest.contains(" failed after ");
    let (count, what) = rest.split_once(' ')?;
    let count = count.parse().ok()?;
    (ended && what.starts_with("test")).then_some(count)
}

/// The failure that `Test NAME recorded an issueREST` tells, REST being ` at a.swift:12:13: WORDS`, or that
/// after ` with 1 argument n → 2`.
fn issue(name: &str, rest: &str, line: &str) -> Failure {
    let found = (rest.match_indices(" at ").take(8)).find_map(|(at, mark)| {
        let told = &rest[at + mark.len()..];
        let place = place_at(told).filter(|(path, ..)| path.ends_with(".swift"))?;
        Some((at, told, place))
    });
    let (with, words, place) = match found {
        Some((at, told, place)) => {
            let words = told.split_once(": ").map_or("", |(_, words)| words);
            (&rest[..at], words, Some(place))
        }
        None => {
            let (with, words) = rest.split_once(": ").unwrap_or((rest, ""));
            (with, words, None)
        }
    };
    let mut failure = Failure {
        name: cut(&format!("{name}{with}")).to_owned(),
        line: cut(line).to_owned(),
        place,
        ..Failure::default()
    };
    if !words.is_empty() {
        add_line(&mut failure.message, words);
    }
    failure
}

/// The failure that `/w/a.swift:9: error: -[PTests.OldTests testAdds] : WORDS` tells.
fn of_case(line: &str) -> Option<Failure> {
    let (at, rest) = line.split_once(": error: ")?;
    let (name, words) = rest.split_once(" : ")?;
    let of_one = name.starts_with("-[") && name.ends_with(']');
    let plain = |c: char| c == '_' || c == '.' || c.is_alphanumeric();
    if !(of_one || (name.contains('.') && name.chars().all(plain))) {
        return None;
    }
    let mut failure = Failure {
        name: cut(&case_name(name)).to_owned(),
        line: cut(line).to_owned(),
        // The whole of it, as a path may have a blank or a colon.
        place: place_at(at),
        ..Failure::default()
    };
    add_line(&mut failure.message, words);
    Some(failure)
}

/// `OldTests/testAdds` of `-[PTests.OldTests testAdds]`, or of `OldTests.testAdds` as it is told on Linux.
fn case_name(told: &str) -> String {
    let of_one = told.strip_prefix("-[").and_then(|of| of.strip_suffix(']'));
    match of_one.and_then(|of| of.split_once(' ')) {
        Some((class, test)) => {
            let class = class.split_once('.').map_or(class, |(_, class)| class);
            format!("{class}/{test}")
        }
        None => told.replace('.', "/"),
    }
}
