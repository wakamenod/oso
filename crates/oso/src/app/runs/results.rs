//! What a run of tests did (ADR 0361, step 4): how many passed, and each failure with its words and
//! its place, from cargo's text, Go's and Dart's JSON, or what Python's, Ruby's, JavaScript's,
//! Swift's, Haskell's and OCaml's tools, `ctest`, Gradle and Maven write.
//!
//! Must not depend on: the editor, the file system, threads or processes; these are rules over
//! text.
//!
//! - **A test writes what it likes,** so what is read here is what the tool's output says and no
//!   proof. A caller goes by how the program ended first: a run that failed is never shown as passed.
//! - Every list has a bound, and a line costs what it holds, whatever came before it.
//! - Go's and Dart's JSON holds text whose control characters are escaped, which the cleaning of the
//!   run's output passes by: it is cleaned after it is read (`results/go.rs`, `results/dart.rs`).

use std::sync::Arc;

mod cargo;
mod ctest;
mod dart;
mod go;
mod gradle;
mod haskell;
mod java;
mod jest;
mod maven;
mod minitest;
mod node;
mod ocaml;
mod pytest;
mod rspec;
mod swift;
mod unittest;
mod vitest;

/// The tool whose tests a command runs, by what tells its output from another's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) enum TestTool {
    Cargo,
    /// Go's, in the directory `at`, whose `go.mod` is of the module `module`.
    Go {
        at: String,
        module: String,
    },
    /// Python's `unittest`, run with `-v`.
    Unittest,
    Pytest,
    Rspec,
    /// Ruby's minitest, or test-unit.
    Minitest,
    /// Node's own runner, of the one `file`, from the run's directory, or of all.
    Node {
        file: Option<String>,
    },
    /// vitest, for `one` file or for all.
    Vitest {
        one: bool,
    },
    Jest,
    /// Dart's, of the package in the directory `at`.
    Dart {
        at: String,
    },
    /// Swift's, of the package in the directory `at`.
    Swift {
        at: String,
    },
    /// `xcodebuild test`'s, of an Xcode project.
    Xcodebuild,
    /// CMake's `ctest`, after the build.
    Ctest,
    /// hspec's, tasty's or HUnit's, run by Stack or by Cabal, with the project's packages by their names,
    /// each with its directory.
    Haskell {
        stack: bool,
        packages: Vec<(String, String)>,
    },
    /// Gradle's, with oso's own script.
    Gradle,
    Maven,
    /// dune's, with what alcotest, OUnit2 or a library of inline tests writes.
    Dune,
    /// The one test of alcotest's that has this name, its group's before it.
    Alcotest(String),
}

impl TestTool {
    /// What reads the output of a run of it.
    pub(in crate::app) fn reader(&self) -> Reader {
        match self {
            Self::Cargo => Reader::Cargo(Box::default()),
            Self::Unittest => Reader::Unittest(Box::default()),
            Self::Pytest => Reader::Pytest(Box::default()),
            Self::Rspec => Reader::Rspec(Box::default()),
            Self::Minitest => Reader::Minitest(Box::default()),
            Self::Node { file } => Reader::Node(Box::new(node::Reader::new(file.as_deref()))),
            Self::Vitest { one } => Reader::Vitest(Box::new(vitest::Reader::new(*one))),
            Self::Jest => Reader::Jest(Box::default()),
            Self::Ctest => Reader::Ctest(Box::default()),
            Self::Gradle => Reader::Gradle(Box::default()),
            Self::Maven => Reader::Maven(Box::default()),
            Self::Dune => Reader::Dune(Box::default()),
            Self::Alcotest(name) => Reader::Dune(Box::new(ocaml::Reader::of_one(name))),
            Self::Dart { at } => Reader::Dart(Box::new(dart::Reader::new(at))),
            Self::Swift { at } => Reader::Swift(Box::new(swift::Reader::new(Some(at)))),
            Self::Xcodebuild => Reader::Swift(Box::new(swift::Reader::new(None))),
            Self::Haskell { stack, packages } => {
                Reader::Haskell(Box::new(haskell::Reader::new(*stack, packages)))
            }
            Self::Go { at, module } => Reader::Go(Box::new(go::Reader::new(at, module))),
        }
    }

    /// The variables that a run of it gets with a value.
    pub(in crate::app) fn variables(&self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Dune | Self::Alcotest(_) => &TO_ALCOTEST,
            _ => &[],
        }
    }
}

/// What alcotest is told by variables, as `dune test` gives a test program no words: to show each failure's own, not the
/// first's alone, and to cut no name at the 80 columns of no terminal.
const TO_ALCOTEST: [(&str, &str); 2] = [
    ("ALCOTEST_SHOW_ERRORS", "true"),
    ("ALCOTEST_COLUMNS", "120"),
];

/// The most failures kept.
const MAX_FAILURES: usize = 1000;

/// The most bytes kept of a failure's words.
const MAX_MESSAGE: usize = 4 * 1024;

/// The most bytes of a name: one longer is cut, as it is only shown.
const MAX_NAME: usize = 1024;

/// A file, as far as the tool tells it, with the line and the column, from 1.
pub(crate) type Place = (String, usize, Option<usize>);

/// A test that failed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Failure {
    /// The test program or the package it is in, as the tool names it, if it does.
    pub(super) of: String,
    pub(super) name: String,
    /// What it wrote, whole lines, at most [`MAX_MESSAGE`] bytes.
    pub(super) message: String,
    pub(super) place: Option<Place>,
    /// That file as the output's line of it writes it, where `place` tells it shorter.
    pub(super) written: Option<String>,
    /// What the line of the output that tells it holds, for that line to be found.
    pub(super) line: String,
    /// Whether it is a test program that ended early, not a test.
    pub(super) early: bool,
}

/// How a run of tests went, as far as it was read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Results {
    pub(super) passed: usize,
    pub(super) failed: usize,
    pub(super) ignored: usize,
    /// How many test programs ended before their tests did, with none that failed as far as told.
    pub(super) early: usize,
    /// How many packages were not built, whose errors tell why.
    pub(super) unbuilt: usize,
    /// How many files ran, if one was asked for and the tool took others with it.
    pub(super) files: usize,
    /// The first of those that failed.
    pub(super) failures: Vec<Failure>,
    /// The test that ran, if it was one alone, whether it passed or failed.
    pub(super) only: Option<String>,
    /// The code that the tool ends with when no test ran, if it has one for that.
    pub(super) none: Option<i32>,
    /// Whether the tool itself said last that the run did not go well.
    pub(super) no_good: bool,
    /// Whether the tool may say nothing of tests that passed.
    pub(super) quiet: bool,
    /// The test that ran in place of the one asked for, if it is another.
    pub(super) instead: Option<String>,
}

impl Results {
    /// How many tests failed.
    #[cfg(all(test, unix))]
    pub(in crate::app) fn failed(&self) -> usize {
        self.failed
    }

    /// Whether no test ran, though the program may have ended well. A program that ended early is
    /// a failure, though no test of it failed.
    pub(super) fn none_ran(&self) -> bool {
        self.passed == 0 && self.failed == 0 && self.early == 0
    }

    /// These, with `one`, the test asked for, as the one that ran, if one alone did and the tool does not
    /// tell its name.
    pub(super) fn of_one(mut self, one: Option<&str>) -> Self {
        let alone = self.passed + self.failed == 1 && self.early + self.unbuilt + self.files == 0;
        if self.only.is_none() && alone {
            self.only = one.map(str::to_owned);
        }
        self
    }

    fn fail(&mut self, failure: Failure) {
        if self.failures.len() < MAX_FAILURES {
            self.failures.push(failure);
        }
    }
}

/// Reads the output of a run of tests, whole lines at a time.
#[derive(Debug)]
pub(in crate::app) enum Reader {
    Cargo(Box<cargo::Reader>),
    Go(Box<go::Reader>),
    Unittest(Box<unittest::Reader>),
    Pytest(Box<pytest::Reader>),
    Rspec(Box<rspec::Reader>),
    Minitest(Box<minitest::Reader>),
    Node(Box<node::Reader>),
    Vitest(Box<vitest::Reader>),
    Jest(Box<jest::Reader>),
    Ctest(Box<ctest::Reader>),
    Gradle(Box<gradle::Reader>),
    Maven(Box<maven::Reader>),
    Dart(Box<dart::Reader>),
    Swift(Box<swift::Reader>),
    Haskell(Box<haskell::Reader>),
    Dune(Box<ocaml::Reader>),
}

impl Reader {
    /// Reads `text`, whole cleaned lines, and gives `show` what to show of it, each piece with the
    /// directory that the paths in it are from, if the tool tells it.
    pub(in crate::app) fn read(
        &mut self,
        text: &str,
        show: &mut dyn FnMut(&str, Option<&Arc<str>>),
    ) {
        match self {
            Self::Cargo(cargo) => {
                text.lines().for_each(|line| cargo.line(line));
                show(text, None);
            }
            Self::Unittest(python) => {
                text.lines().for_each(|line| python.line(line));
                show(text, None);
            }
            Self::Pytest(python) => {
                text.lines().for_each(|line| python.line(line));
                show(text, None);
            }
            Self::Rspec(ruby) => {
                text.lines().for_each(|line| ruby.line(line));
                show(text, None);
            }
            Self::Minitest(ruby) => {
                text.lines().for_each(|line| ruby.line(line));
                show(text, None);
            }
            Self::Node(node) => {
                text.lines().for_each(|line| node.line(line));
                show(text, None);
            }
            Self::Vitest(vitest) => {
                text.lines().for_each(|line| vitest.line(line));
                show(text, None);
            }
            Self::Jest(jest) => {
                text.lines().for_each(|line| jest.line(line));
                show(text, None);
            }
            Self::Ctest(ctest) => {
                text.lines().for_each(|line| ctest.line(line));
                show(text, None);
            }
            Self::Gradle(gradle) => {
                text.lines().for_each(|line| gradle.line(line));
                show(text, None);
            }
            Self::Maven(maven) => {
                text.lines().for_each(|line| maven.line(line));
                show(text, None);
            }
            Self::Dune(dune) => {
                text.lines().for_each(|line| dune.line(line));
                show(text, None);
            }
            Self::Dart(dart) => text.lines().for_each(|line| dart.line(line, show)),
            Self::Swift(swift) => text.lines().for_each(|line| swift.line(line, show)),
            Self::Haskell(haskell) => text.lines().for_each(|line| haskell.line(line, show)),
            Self::Go(go) => text.lines().for_each(|line| go.line(line, show)),
        }
    }

    /// What was read, once the program ended, and the last of what to show.
    pub(in crate::app) fn finish(self) -> (Results, String) {
        match self {
            Self::Cargo(cargo) => (cargo.finish(), String::new()),
            Self::Unittest(python) => (python.finish(), String::new()),
            Self::Pytest(python) => (python.finish(), String::new()),
            Self::Rspec(ruby) => (ruby.finish(), String::new()),
            Self::Minitest(ruby) => (ruby.finish(), String::new()),
            Self::Node(node) => (node.finish(), String::new()),
            Self::Vitest(vitest) => (vitest.finish(), String::new()),
            Self::Jest(jest) => (jest.finish(), String::new()),
            Self::Ctest(ctest) => (ctest.finish(), String::new()),
            Self::Gradle(gradle) => (gradle.finish(), String::new()),
            Self::Maven(maven) => (maven.finish(), String::new()),
            Self::Dune(dune) => (dune.finish(), String::new()),
            Self::Dart(dart) => dart.finish(),
            Self::Swift(swift) => (swift.finish(), String::new()),
            Self::Haskell(haskell) => (haskell.finish(), String::new()),
            Self::Go(go) => go.finish(),
        }
    }
}

/// Adds `line` and a line break to `message` as far as [`MAX_MESSAGE`] allows.
fn add_line(message: &mut String, line: &str) {
    let room = MAX_MESSAGE.saturating_sub(message.len() + 1);
    if room > 0 {
        message.push_str(&line[..line.floor_char_boundary(room.min(line.len()))]);
        message.push('\n');
    }
}

/// `name`, cut at [`MAX_NAME`] bytes.
fn cut(name: &str) -> &str {
    &name[..name.floor_char_boundary(MAX_NAME.min(name.len()))]
}

/// Whether `path` is of a package that the project uses: no place of a failure.
fn is_of_others(path: &str) -> bool {
    path.split(['/', '\\']).any(|part| part == "node_modules")
}

/// Whether a tool wrote `path` from the top: `/w/a.py`, or on Windows `C:\w\a.py`, `C:/w/a.py` or `\\host\w\a.py`. It is
/// told by the text on every system, as the path is never opened by it.
pub(super) fn is_from_the_top(path: &str) -> bool {
    match path.as_bytes() {
        [b'/' | b'\\', ..] => true,
        [drive, b':', b'/' | b'\\', ..] => drive.is_ascii_alphabetic(),
        _ => false,
    }
}

/// How many `text` says of `what`, as `1 example` or `7 examples` does.
fn count_of(text: &str, what: &str) -> Option<usize> {
    let (count, said) = text.split_once(' ')?;
    let one = said.strip_suffix('s').unwrap_or(said);
    (one == what).then(|| count.parse().ok()).flatten()
}

/// What `  1) TEXT` says after its number.
fn numbered(line: &str) -> Option<&str> {
    let (number, text) = line
        .strip_prefix("  ")?
        .trim_start_matches(' ')
        .split_once(") ")?;
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then_some(text)
}

/// The place that `text` begins with, as `PATH:LINE` or `PATH:LINE:COLUMN`.
fn place_at(text: &str) -> Option<Place> {
    let number = |text: &str| {
        let end = text
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(text.len());
        let number = text[..end].parse().ok().filter(|of: &usize| *of > 0)?;
        Some((number, end))
    };
    // The first colon that a number follows: a path may hold others.
    let (at, line, end) = (text.match_indices(':').take(8))
        .find_map(|(at, _)| number(&text[at + 1..]).map(|(line, end)| (at, line, at + 1 + end)))
        .filter(|(at, ..)| (1..=MAX_NAME).contains(at))?;
    let column = text[end..].strip_prefix(':').and_then(number);
    Some((
        text[..at].to_owned(),
        line,
        column.map(|(column, _)| column),
    ))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod ctest_tests;
#[cfg(test)]
mod dart_tests;
#[cfg(test)]
mod gradle_tests;
#[cfg(test)]
mod haskell_tests;
#[cfg(test)]
mod maven_tests;
#[cfg(test)]
mod node_tests;
#[cfg(test)]
mod ocaml_tests;
#[cfg(test)]
mod python_tests;
#[cfg(test)]
mod ruby_tests;
#[cfg(test)]
mod script_tests;
#[cfg(test)]
mod swift_tests;
#[cfg(test)]
mod xcode_tests;
