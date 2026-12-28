//! What `go test -json` wrote (ADR 0361, step 4): an event a line, with the text of the tests in
//! them.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - What is shown is the text in the events, never the events. It is cleaned here: a control
//!   character is escaped in the JSON, so the run's own cleaning did not see it.
//! - A test with tests of its own is counted by those: neither it nor its end is another one,
//!   unless it failed and none of them did.
//! - A package that failed with no test that did ended early, as by `os.Exit`: it is the failure.
//! - A failure's text names its file with no directory. The package's path tells it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde_json::Value;

use super::{Failure, Place, Results, add_line, cut, place_at};
use crate::vcs::commit::{log_lines, log_rest};

/// The most tests whose words are kept at once, and the most names kept of tests with others in
/// them; past them a test counts, and has no words.
const MAX_TESTS: usize = 10_000;

/// The most bytes of words kept at once, of all the tests that go on.
const MAX_WORDS: usize = 8 * 1024 * 1024;

/// A test's package and name; the name is empty for the package's own words.
type Key = (String, String);

#[derive(Debug, Default)]
pub(in crate::app) struct Reader {
    /// The module's directory and its path in imports.
    at: String,
    module: String,
    /// What the tests that go on wrote, and how many bytes that is in all.
    words: HashMap<Key, String>,
    kept: usize,
    /// The tests with others in them, and those of which one failed.
    outer: HashSet<Key>,
    failed: HashSet<Key>,
    /// The packages of which a test failed.
    packages: HashSet<String>,
    ran: usize,
    last: String,
    results: Results,
    /// The package shown last, and its directory.
    directory: Option<(String, Arc<str>)>,
    /// A line shown that has not ended.
    partial: Vec<u8>,
}

impl Reader {
    pub(super) fn new(at: &str, module: &str) -> Self {
        Self {
            at: at.trim_end_matches('/').to_owned(),
            module: module.to_owned(),
            ..Self::default()
        }
    }

    /// Reads `line`, and gives `show` what to show of it, with the directory of its package.
    pub(super) fn line(&mut self, line: &str, show: &mut dyn FnMut(&str, Option<&Arc<str>>)) {
        let event: Option<Value> = (line.starts_with('{'))
            .then(|| serde_json::from_str(line).ok())
            .flatten();
        let Some(event) = event.filter(|event| event["Action"].is_string()) else {
            // Go's own words, as of a flag that it does not know.
            let rest = log_rest(&mut self.partial);
            return show(&format!("{rest}{line}\n"), None);
        };
        let field = |name: &str| event[name].as_str().unwrap_or_default();
        let (package, test) = (cut(field("Package")), cut(field("Test")));
        let key = (package.to_owned(), test.to_owned());
        match field("Action") {
            "output" | "build-output" => {
                let output = field("Output");
                let shown = log_lines(output.as_bytes(), &mut self.partial);
                if !shown.is_empty() {
                    self.enter(package);
                    show(&shown, self.directory.as_ref().map(|(_, at)| at));
                }
                if !package.is_empty() && !is_frame(output) {
                    self.add(key, output);
                }
            }
            "run" => {
                if let Some((outer, _)) = test.rsplit_once('/')
                    && self.outer.len() < MAX_TESTS
                {
                    self.outer.insert((key.0, outer.to_owned()));
                }
            }
            "fail" => self.fail(key, event["FailedBuild"].is_string()),
            "pass" if !test.is_empty() => {
                self.forget(&key);
                if !self.outer.remove(&key) {
                    self.results.passed += 1;
                    self.ended(test);
                }
            }
            "skip" if !test.is_empty() => {
                self.forget(&key);
                self.results.ignored += 1;
            }
            // The package's end: its words were of no failure.
            "pass" | "skip" => {
                self.forget(&key);
            }
            _ => {}
        }
    }

    /// Notes the directory of `package`, where its tests' words are from.
    fn enter(&mut self, package: &str) {
        if self.directory.as_ref().is_some_and(|(of, _)| of == package) {
            return;
        }
        self.directory = (self.directory_of(package)).map(|at| (package.to_owned(), at.into()));
    }

    /// The directory of `package`, if it is one of the module's.
    fn directory_of(&self, package: &str) -> Option<String> {
        let below = package.strip_prefix(&*self.module)?;
        let whole = below.is_empty() || below.starts_with('/');
        (whole && !package.is_empty()).then(|| format!("{}{below}", self.at))
    }

    fn ended(&mut self, test: &str) {
        self.ran += 1;
        test.clone_into(&mut self.last);
    }

    /// Keeps `output` of the test or the package `key`.
    fn add(&mut self, key: Key, output: &str) {
        let full = self.words.len() >= MAX_TESTS && !self.words.contains_key(&key);
        if full || self.kept >= MAX_WORDS {
            return;
        }
        let mut rest = Vec::new();
        let mut clean = log_lines(output.as_bytes(), &mut rest);
        clean.push_str(&log_rest(&mut rest));
        let words = self.words.entry(key).or_default();
        let before = words.len();
        clean.lines().for_each(|line| add_line(words, line));
        self.kept += words.len() - before;
    }

    /// Lets go of the words of `key`, and gives them.
    fn forget(&mut self, key: &Key) -> String {
        let words = self.words.remove(key).unwrap_or_default();
        self.kept -= words.len();
        words
    }

    /// The test or the package `key` failed; not `built`, its errors tell why.
    fn fail(&mut self, key: Key, not_built: bool) {
        let words = self.forget(&key);
        self.outer.remove(&key);
        // Whether what failed in it is told already.
        let told = if key.1.is_empty() {
            not_built || self.packages.contains(&key.0)
        } else {
            if let Some((outer, _)) = key.1.rsplit_once('/')
                && self.failed.len() < MAX_TESTS
            {
                self.failed.insert((key.0.clone(), outer.to_owned()));
            }
            if self.packages.len() < MAX_TESTS {
                self.packages.insert(key.0.clone());
            }
            self.failed.remove(&key)
        };
        if not_built && key.1.is_empty() {
            self.results.unbuilt += 1;
        }
        if told {
            return;
        }
        let place = self.place(&key.0, &words);
        let early = key.1.is_empty();
        let line = if early {
            format!("FAIL\t{}", key.0)
        } else {
            format!("--- FAIL: {} ", key.1)
        };
        let (of, name) = if early {
            self.results.early += 1;
            (String::new(), key.0)
        } else {
            self.results.failed += 1;
            self.ended(&key.1);
            key
        };
        self.results.fail(Failure {
            of,
            name,
            message: words.trim_end().to_owned(),
            place,
            line,
            early,
            written: None,
        });
    }

    /// The first place in `words` that is in the directory of `package`: `s_test.go:6: …`, by its
    /// name alone, or a panic's call, by the whole path.
    fn place(&self, package: &str, words: &str) -> Option<Place> {
        let directory = self.directory_of(package)? + "/";
        words.lines().find_map(|line| {
            let (path, line, column) = place_at(line.trim_start())?;
            let name = path.strip_prefix(&*directory).unwrap_or(&path);
            (name
                .strip_suffix(".go")
                .is_some_and(|name| !name.contains(['/', ' '])))
            .then(|| (format!("{directory}{name}"), line, column))
        })
    }

    pub(super) fn finish(mut self) -> (Results, String) {
        if self.ran == 1 {
            self.results.only = Some(self.last);
        }
        (self.results, log_rest(&mut self.partial))
    }
}

/// Whether `output` is a line of the harness itself, not of a test's.
fn is_frame(output: &str) -> bool {
    let line = output.trim_start();
    let frames = ["=== ", "--- FAIL: ", "--- PASS: ", "--- SKIP: ", "FAIL\t"];
    frames.iter().any(|frame| line.starts_with(frame)) || matches!(line.trim_end(), "FAIL" | "PASS")
}
