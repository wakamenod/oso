//! The commands that build a CMake project and run its tests (ADR 0361, step 9): `cmake --build build`, and
//! if that went well `ctest`.
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root, so it is
//! called off the UI thread.
//!
//! - It runs where the nearest `build/CMakeCache.txt` is, no higher than the root. oso sets no project up:
//!   with none there is a reason and no command.
//! - `ctest` alone would run the programs that were built last, also when the code no longer compiles.
//! - A build made for another directory, as one copied into a worktree is, would build that one's code, so
//!   it runs nothing. One of several configurations runs nothing either: which is not known.
//! - The name of a test is only in CMake's files, so there is no command for one test or a file's.

use std::path::Path;

use oso_core::buffer::Mode;

use super::offered::{Step, bytes_of};
use super::program::Program;
use super::python::{above, is_file};
use super::results::TestTool;
use super::test_command::{Not, TestCommand, Which};

/// The directory that a project is built in.
const BUILD: &str = "build";

/// What runs the tests once they are built.
pub(super) const TESTS: &Step = &("ctest", &["--test-dir", BUILD, "--output-on-failure"]);

/// Whether a file of `mode` is one of C's or C++'s.
pub(super) fn is_c(mode: Mode) -> bool {
    matches!(mode, Mode::C | Mode::Cpp)
}

/// Whether `file` is below a directory with a `CMakeLists.txt`, no higher than `root`.
pub(super) fn is_project(root: &Path, real: &Path, file: &Path) -> bool {
    above(root, file).any(|directory| is_file(&directory.join("CMakeLists.txt"), real))
}

/// The build before `which` tests of the project that `file` is in, under `root`, whose real path is `real`,
/// and what reads the output. [`TESTS`] runs after it.
pub(super) fn command(
    root: &Path,
    real: &Path,
    file: &Path,
    which: Which<'_>,
) -> Result<(TestCommand, TestTool), Not> {
    let said = |why: &str| Err(Not::Said(why.to_owned()));
    if !matches!(which, Which::All) {
        return said("a test's name is only in CMake's files; C-c c a runs all of them");
    }
    let cache = |directory: &Path| directory.join(BUILD).join("CMakeCache.txt");
    let Some(directory) = above(root, file).find(|directory| is_file(&cache(directory), real))
    else {
        return said(
            "no build/ that CMake set up is above this file; cmake -B build makes one, where the project's CMakeLists.txt is",
        );
    };
    let bytes = bytes_of(&cache(directory), real).ok_or(Not::Unclear)?;
    let text = String::from_utf8_lossy(&bytes);
    let entry = |name: &str| {
        (text.lines()).find_map(|line| {
            let (_, value) = line
                .strip_prefix(name)?
                .strip_prefix(':')?
                .split_once('=')?;
            Some(value.trim_end())
        })
    };
    let own = (entry("CMAKE_HOME_DIRECTORY"))
        .and_then(|of| Path::new(of).canonicalize().ok())
        .zip(directory.canonicalize().ok())
        .is_some_and(|(of, directory)| of.starts_with(directory));
    if !own {
        return said(
            "build/ was not set up for this directory; remove it, and cmake -B build makes it again",
        );
    }
    let several = ["Multi-Config", "Xcode", "Visual Studio"];
    if entry("CMAKE_GENERATOR").is_none_or(|of| several.iter().any(|kind| of.contains(kind))) {
        return said(
            "build/ has several configurations, and oso does not know which; C-c c c runs a command",
        );
    }
    let command = TestCommand {
        program: Program::Named("cmake"),
        words: ["--build", BUILD].map(str::to_owned).to_vec(),
        directory: directory.to_path_buf(),
    };
    Ok((command, TestTool::Ctest))
}

#[cfg(all(test, unix))]
mod tests;
