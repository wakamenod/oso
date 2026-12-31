//! The command that runs the tests of a Swift package (ADR 0361, step 7): `swift test`.
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root, so it is
//! called off the UI thread.
//!
//! - It runs where the nearest `Package.swift` is, no higher than the root, by `swift` from `PATH`.
//! - A test is asked for by a pattern over its whole name, `TARGET.SUITE/NAME`. The target is the directory
//!   below `Tests/`, as SwiftPM has it unless the manifest says another, which is not read: such a test
//!   matches nothing, and the end says that no test ran.
//! - One pattern is for both libraries: an XCTest's name ends after the function's, and that of one of Swift
//!   Testing goes on with `(`.
//! - An Xcode project's tests run by the person's own command alone, which has the scheme and the device (the author,
//!   2026-12-31); without one oso says where it goes.
//! - A name in backquotes is asked for by no pattern: how the library writes it there is not known.

use std::collections::BTreeSet;
use std::path::Path;

use oso_core::editor::NamedTest;

use super::program::Program;
use super::python::{above, is_file};
use super::results::TestTool;
use crate::app::xcode::look::look;

use super::test_command::{Not, TestCommand, Which, below, is_identifier};

/// The most names in one pattern; a file with more runs its whole target.
const MAX_NAMES: usize = 200;

/// Whether `file` is one of Swift's.
pub(super) fn is_swift(file: &Path) -> bool {
    file.extension().is_some_and(|end| end == "swift")
}

/// The nearest directory above `file`, no higher than `root`, with a `Package.swift`.
pub(super) fn project<'a>(root: &Path, real: &Path, file: &'a Path) -> Option<&'a Path> {
    above(root, file).find(|directory| is_file(&directory.join("Package.swift"), real))
}

/// The command for `which` tests of `file` under `root`, whose real path is `real`, and what reads its output.
pub(super) fn command(
    root: &Path,
    real: &Path,
    file: &Path,
    which: Which<'_>,
) -> Result<(TestCommand, TestTool), Not> {
    if matches!(which, Which::File([])) {
        return Err(Not::Tests);
    }
    let directory = project(root, real, file).ok_or_else(|| match is_xcode(root, file) {
        true => xcode(),
        false => Not::Package,
    })?;
    let filter = match which {
        Which::All => None,
        Which::One(test) => {
            if !names(test).all(is_identifier) {
                let why = "a name in backquotes cannot be asked for alone; C-c c f runs the file";
                return Err(Not::Said(why.into()));
            }
            let name: Vec<&str> = names(test).collect();
            let target = target(directory, file)?;
            Some(format!(r"^{target}\.{}(\(|$)", name.join("/")))
        }
        Which::File(tests) => Some(of_file(&target(directory, file)?, tests)),
    };
    let filter = filter.map(|filter| ["--filter".to_owned(), filter]);
    let words = ["test".to_owned()].into_iter();
    let command = TestCommand {
        program: Program::Named("swift"),
        words: words.chain(filter.into_iter().flatten()).collect(),
        directory: directory.to_path_buf(),
    };
    let at = directory.display().to_string();
    Ok((command, TestTool::Swift { at }))
}

/// Whether an Xcode project or workspace is above `file`, no higher than `root`.
pub(super) fn is_xcode(root: &Path, file: &Path) -> bool {
    file.parent().is_some_and(|from| look(from, root).is_ok())
}

/// Why nothing runs for an Xcode project with no command of the person's.
pub(super) fn xcode() -> Not {
    Not::Said("Xcode's tests need a command of yours, [run.projects] in config.toml".into())
}

/// The types around `test`, and its name.
fn names(test: &NamedTest) -> impl Iterator<Item = &str> {
    (test.modules.iter().chain([&test.name])).map(String::as_str)
}

/// The module of the target that `file`, of the package in `directory`, is in.
fn target(directory: &Path, file: &Path) -> Result<String, Not> {
    let parts = below(file, directory).ok_or(Not::Unclear)?;
    let ["Tests", target, _, ..] = parts[..] else {
        let why =
            "this file is not in Tests/TARGET/, which tells its target; C-c c c runs a command";
        return Err(Not::Said(why.into()));
    };
    // As SwiftPM names the module.
    let module = target.replace('-', "_");
    is_identifier(&module).then_some(module).ok_or(Not::Unclear)
}

/// The pattern for `tests`, those of a file of `target`: whole types, as a class has the tests of the one that
/// it is of too, and free functions.
fn of_file(target: &str, tests: &[NamedTest]) -> String {
    let named: Option<BTreeSet<String>> = (tests.iter())
        .map(|test| {
            let (first, end) = match test.modules.first() {
                Some(of) => (of, "/"),
                None => (&test.name, r"\("),
            };
            is_identifier(first).then(|| format!("{first}{end}"))
        })
        .collect();
    match named {
        Some(named) if named.len() <= MAX_NAMES => {
            let named: Vec<String> = named.into_iter().collect();
            format!(r"^{target}\.({})", named.join("|"))
        }
        _ => format!(r"^{target}\."),
    }
}

#[cfg(all(test, unix))]
mod tests;
