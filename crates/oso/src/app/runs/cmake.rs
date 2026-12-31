//! The commands that build a CMake project and run its tests (ADR 0361, step 9): `cmake --build DIRECTORY`, and
//! if that went well `ctest`.
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root, so it is
//! called off the UI thread.
//!
//! - It runs in the nearest directory with a build (`cmake/builds.rs`), no higher than the root. oso sets no project
//!   up: with none there is a reason and no command.
//! - `ctest` alone would run the programs that were built last, also when the code no longer compiles.
//! - A build made for another directory, as one copied into a worktree is, is one of that one's code, so
//!   it runs nothing. One of several configurations runs nothing either: which is not known.
//! - The name of a test is only in CMake's files, so there is no command for one test or a file's.

use std::collections::HashMap;
use std::path::Path;

use oso_core::buffer::Mode;

use super::named::is_name;
use super::offered::{Row, Step};
use super::program::{Program, below};
use super::python::{above, is_file};
use super::results::TestTool;
use super::test_command::{Not, TestCommand, Which};

mod builds;
mod picks;

use builds::{Build, builds};
pub(super) use picks::Picks;

/// The directory that a project is built in, if its build has the usual name.
pub(super) const BUILD: &str = "build";

/// The words by which `cmake` makes `build`, a directory in the one it runs in.
pub(super) fn words(build: &str) -> Vec<String> {
    ["--build", build].map(str::to_owned).to_vec()
}

/// What runs the tests of `build`, a directory in the one it runs in, once they are built.
pub(super) fn tests_in(build: &str) -> Step {
    Step {
        program: "ctest",
        words: ["--test-dir", build, "--output-on-failure"]
            .map(str::to_owned)
            .to_vec(),
    }
}

/// The build whose tests `step` runs, if it is one of [`tests_in`]'s.
pub(super) fn build_of(step: &Step) -> Option<&str> {
    let build = step.words.get(1)?;
    (*step == tests_in(build)).then_some(build)
}

/// Whether `name` may be a build's: some directories below the one it is in, by names that a row says.
pub(super) fn is_build(name: &str) -> bool {
    !name.is_empty() && is_name(name) && below(name).is_some()
}

/// Whether a file of `mode` is one of C's or C++'s.
pub(super) fn is_c(mode: Mode) -> bool {
    matches!(mode, Mode::C | Mode::Cpp)
}

/// Whether `file` is below a directory with a `CMakeLists.txt`, no higher than `root`.
pub(super) fn is_project(root: &Path, real: &Path, file: &Path) -> bool {
    above(root, file).any(|directory| is_file(&directory.join("CMakeLists.txt"), real))
}

/// The rows that build and run `which` tests of the project that `file` is in, one for each of its builds, under
/// `root`, whose real path is `real`. The build of `picked`, by the project's directory below the root, goes first.
pub(super) fn rows(
    root: &Path,
    real: &Path,
    file: &Path,
    which: Which<'_>,
    picked: &HashMap<String, String>,
) -> Result<Vec<Row>, Not> {
    let said = |why: &str| Err(Not::Said(why.to_owned()));
    if !matches!(which, Which::All) {
        return said("a test's name is only in CMake's files; C-c c a runs all of them");
    }
    let first = |directory: &Path| {
        let below = directory.strip_prefix(root).ok()?.to_str()?;
        picked.get(below).map(String::as_str)
    };
    let Some(found) = builds(root, real, file, first) else {
        return said(
            "no build that CMake set up is above this file; cmake -B build makes one, where the project's CMakeLists.txt is",
        );
    };
    let Some(last) = found.good.len().checked_sub(1) else {
        return Err(found.bad.map_or(Not::Unclear, Not::Said));
    };
    let row = |(at, build): (usize, &Build)| {
        let command = TestCommand {
            program: Program::Named("cmake"),
            words: words(&build.name),
            directory: found.directory.clone(),
        };
        let row = Row::of_tests(root, command, TestTool::Ctest)?;
        let mut row = row.followed_by(tests_in(&build.name));
        if last > 0 {
            let kind = build.kind.as_deref().unwrap_or("no kind");
            let more = if found.more && at == last {
                "; more builds are not listed"
            } else {
                ""
            };
            row.file = format!("{kind}, may get packages{more}").into();
        }
        Some(row)
    };
    let rows: Option<Vec<Row>> = found.good.iter().enumerate().map(row).collect();
    rows.ok_or(Not::Unclear)
}

#[cfg(all(test, unix))]
mod tests;
