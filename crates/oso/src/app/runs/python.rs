//! The command that runs Python's tests (ADR 0361, step 5): by `pytest` where the environment has it,
//! else by `unittest`.
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root and in the
//! environment, so it is called off the UI thread.
//!
//! - It runs in the nearest directory with a file that begins a Python project, else in the root.
//! - Nothing is run to find out what is installed. Where the project's files name pytest and the
//!   environment has none, there is a reason and no command: `unittest` would find other tests.
//! - Every name is an identifier and every path of plain letters, and none stands where an option could.

use std::path::{Path, PathBuf};

use super::offered::{bytes_of, inside};
use super::program::{Program, Python};
use super::results::TestTool;
use super::test_command::{Not, TestCommand, Which, below, is_identifier, is_plain};

/// The files that begin a Python project.
const PROJECTS: [&str; 6] = [
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "pytest.ini",
    "pytest.toml",
    "tox.ini",
];

/// The files that only pytest reads.
const OF_PYTEST: [&str; 3] = ["pytest.ini", "pytest.toml", "conftest.py"];

/// The most directories looked in above a file, and in an environment's `lib`.
const MAX_LOOKED: usize = 32;

/// Whether `file` is below a directory that begins a Python project.
pub(super) fn is_project(root: &Path, real: &Path, file: &Path) -> bool {
    project(root, real, file).is_some()
}

/// The nearest directory above `file` with a file that begins a Python project.
fn project<'a>(root: &Path, real: &Path, file: &'a Path) -> Option<&'a Path> {
    above(root, file)
        .find(|directory| (PROJECTS.iter()).any(|name| is_file(&directory.join(name), real)))
}

pub(super) fn above<'a>(root: &Path, file: &'a Path) -> impl Iterator<Item = &'a Path> {
    let directories = file.parent().into_iter().flat_map(Path::ancestors);
    let root = root.to_path_buf();
    directories
        .take(MAX_LOOKED)
        .take_while(move |directory| directory.starts_with(&root))
}

pub(super) fn is_file(path: &Path, real: &Path) -> bool {
    inside(path, real).is_some_and(|path| path.is_file())
}

/// The command for `which` tests of `file`, a file of Python's or of its project, under `root`, whose real path is `real`, and what reads
/// its output. `trusted` are the roots that the person trusts now.
pub(super) fn command(
    root: &Path,
    real: &Path,
    file: &Path,
    which: Which<'_>,
    trusted: &[PathBuf],
) -> Result<(TestCommand, TestTool), Not> {
    if matches!(which, Which::File([])) {
        return Err(Not::Tests);
    }
    let directory = project(root, real, file).unwrap_or(root);
    let python = Python::of(root, trusted).map_err(Not::Said)?;
    let environment = python.environment(root);
    let pytest = environment.as_deref().is_some_and(has_pytest);
    if !pytest && names_pytest(root, real, file, directory) {
        return Err(Not::Said(match environment {
            Some(at) => format!("this project uses pytest, and {} has none", at.display()),
            None => "this project uses pytest, and it has no .venv to run it from".into(),
        }));
    }
    let (words, tool) = if pytest {
        (by_pytest(directory, file, which)?, TestTool::Pytest)
    } else {
        (by_unittest(directory, file, which)?, TestTool::Unittest)
    };
    let command = TestCommand {
        program: Program::Python(python),
        words,
        directory: directory.to_path_buf(),
    };
    Ok((command, tool))
}

/// Whether the environment at `at` has pytest.
fn has_pytest(at: &Path) -> bool {
    let entries = std::fs::read_dir(at.join("lib")).into_iter().flatten();
    entries
        .take(MAX_LOOKED)
        .flatten()
        .any(|python| (python.path().join("site-packages/pytest/__init__.py")).is_file())
}

/// Whether the files above `file` name pytest.
fn names_pytest(root: &Path, real: &Path, file: &Path, directory: &Path) -> bool {
    let of_pytest = |at: &Path| (OF_PYTEST.iter()).any(|name| is_file(&at.join(name), real));
    let settings = || {
        let bytes = bytes_of(&directory.join("pyproject.toml"), real).unwrap_or_default();
        String::from_utf8_lossy(&bytes)
            .lines()
            .any(|line| line.trim_start().starts_with("[tool.pytest"))
    };
    above(root, file).any(of_pytest) || settings()
}

/// The parts of `file`'s path below `directory`, which no tool takes for more than a path.
pub(super) fn parts<'a>(directory: &Path, file: &'a Path) -> Result<Vec<&'a str>, Not> {
    let parts = below(file, directory).ok_or(Not::Unclear)?;
    let first = parts.first().is_some_and(|first| !first.starts_with('-'));
    (first && parts.iter().all(|part| is_plain(part)))
        .then_some(parts)
        .ok_or(Not::Unclear)
}

/// The classes around the test of `which`, and its name.
fn names<'a>(which: Which<'a>) -> Result<Vec<&'a str>, Not> {
    let Which::One(test) = which else {
        return Ok(Vec::new());
    };
    let names: Vec<&str> = (test.modules.iter().chain([&test.name]))
        .map(String::as_str)
        .collect();
    (names.iter().all(|name| is_identifier(name)))
        .then_some(names)
        .ok_or(Not::Unclear)
}

fn by_pytest(directory: &Path, file: &Path, which: Which<'_>) -> Result<Vec<String>, Not> {
    let mut words = vec!["-m".to_owned(), "pytest".to_owned()];
    if !matches!(which, Which::All) {
        let mut named = vec![parts(directory, file)?.join("/")];
        named.extend(names(which)?.into_iter().map(str::to_owned));
        words.push(named.join("::"));
    }
    Ok(words)
}

fn by_unittest(directory: &Path, file: &Path, which: Which<'_>) -> Result<Vec<String>, Not> {
    let mut words = ["-m", "unittest", "-v"].map(str::to_owned).to_vec();
    if matches!(which, Which::All) {
        return Ok(words);
    }
    if matches!(which, Which::One(test) if test.modules.is_empty()) {
        return Err(Not::Function);
    }
    let mut modules = parts(directory, file)?;
    let own = (modules.pop())
        .and_then(|name| name.strip_suffix(".py"))
        .ok_or(Not::Unclear)?;
    if own != "__init__" {
        modules.push(own);
    }
    modules.extend(names(which)?);
    if modules.is_empty() || !modules.iter().all(|name| is_identifier(name)) {
        return Err(Not::Unclear);
    }
    words.push(modules.join("."));
    Ok(words)
}

#[cfg(all(test, unix))]
mod tests;
