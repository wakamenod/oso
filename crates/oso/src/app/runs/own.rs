//! The person's own commands of `[run]` (ADR 0361, step 8): which one is for a project or a language, and
//! its row.
//!
//! Must not depend on: how the configuration is read, or how a process starts. It looks at the disk for a
//! worktree's main repository, so it is called off the UI thread.
//!
//! - A project's command goes before a language's, and that before oso's own. A worktree has those of its
//!   main repository, if the person trusts that and it records the worktree back.
//! - A command runs at the project's root, with no shell. What stands for `{file}` and `{test}` is put in
//!   once and never read again.
//! - A path or a name that would begin a word as an option does, or as a file of options, is not one: the
//!   path gets `./` before it, and with such a name nothing runs.

use std::path::{Path, PathBuf};

use oso_core::buffer::Mode;
use oso_core::editor::NamedTest;

use super::offered::Row;
use super::results::TestTool;
use super::test_command::{Not, Which, below, is_identifier};
use crate::config::{OwnCommand, OwnProject, OwnTests, Part, Reads, RunSettings, expand};
use crate::project::detect_root;

/// What a word that begins so may mean to a tool: an option, or a file to read options from.
const MEANT: [char; 3] = ['-', '@', '+'];

/// The entry of the project at `root`, `trusted` being the roots that the person trusts now.
pub(super) fn project<'a>(
    run: &'a RunSettings,
    root: &Path,
    trusted: &[PathBuf],
) -> Option<&'a OwnProject> {
    entry(&run.projects, |project| &project.root, root, trusted)
}

/// The one of `entries`, tables by the roots of projects as `named` says, that is for the project at `root`:
/// its own, or its main repository's. `trusted` are the roots that the person trusts now.
pub(in crate::app) fn entry<'a, T>(
    entries: &'a [T],
    named: impl Fn(&T) -> &str,
    root: &Path,
    trusted: &[PathBuf],
) -> Option<&'a T> {
    if entries.is_empty() {
        return None;
    }
    let home = oso_platform::privacy::home().and_then(|home| home.canonicalize().ok());
    let of = |root: &Path| {
        let root = root.canonicalize().ok()?;
        (entries.iter()).find(|entry| {
            let named = expand(named(entry), home.as_deref());
            named.and_then(|named| named.canonicalize().ok()).as_ref() == Some(&root)
        })
    };
    of(root).or_else(|| {
        of(&detect_root(root, home.as_deref(), trusted)?
            .checked_main?
            .path)
    })
}

/// The row of the person's own command for `which` tests of `file`, a file of `mode`, under `root`.
/// `None` where they have none.
pub(super) fn row(
    run: &RunSettings,
    (root, file, mode): (&Path, &Path, Mode),
    which: Which<'_>,
    trusted: &[PathBuf],
) -> Option<Result<Row, Not>> {
    let of = |tests: &OwnTests| match which {
        Which::One(_) => tests.at_point.clone(),
        Which::File(_) => tests.file.clone(),
        Which::All => tests.all.clone(),
    };
    let of_project = project(run, root, trusted).map(|project| &project.tests);
    let of_language = (run.tests.iter())
        .find(|(of, _)| *of == mode)
        .map(|(_, tests)| tests);
    let (command, reads) = [of_project, of_language]
        .into_iter()
        .flatten()
        .find_map(|tests| Some((of(tests)?, tests.reads)))?;
    let tool = reads.map(|reads| match reads {
        Reads::Cargo => TestTool::Cargo,
        Reads::Unittest => TestTool::Unittest,
        Reads::Pytest => TestTool::Pytest,
        Reads::Rspec => TestTool::Rspec,
        Reads::Minitest => TestTool::Minitest,
        Reads::Xcodebuild => TestTool::Xcodebuild,
    });
    let test = match which {
        Which::One(test) if reads == Some(Reads::Xcodebuild) => match xcode_name(test) {
            Ok(name) => Some(name),
            Err(why) => return Some(Err(why)),
        },
        Which::One(test) => Some(whole_name(test, mode)),
        Which::File(_) | Which::All => None,
    };
    let words = filled(&command, root, file, test.as_deref());
    Some(words.map(|words| Row::of_own(command, words, tool)))
}

/// The name of `test` with what is around it in the file, as a tool of `mode`'s language says it.
fn whole_name(test: &NamedTest, mode: Mode) -> String {
    // As their tools say a class in another, and its method.
    if matches!(mode, Mode::Java | Mode::Kotlin) {
        return format!("{}.{}", test.modules.join("$"), test.name);
    }
    let between = match mode {
        Mode::Rust | Mode::Python => "::",
        Mode::Ruby if !test.call => "#",
        Mode::Swift => "/",
        _ => " ",
    };
    let names: Vec<&str> = (test.modules.iter().chain([&test.name]))
        .map(String::as_str)
        .collect();
    names.join(between)
}

/// The name of `test`, of Swift, as `-only-testing` takes it after the target. One of the newer library's goes with its
/// brackets: without them none runs, and `xcodebuild` ends with 0. What it is with arguments or in backquotes is not known, so it runs nothing.
fn xcode_name(test: &NamedTest) -> Result<String, Not> {
    let name = whole_name(test, Mode::Swift);
    if !test
        .modules
        .iter()
        .chain([&test.name])
        .all(|name| is_identifier(name))
    {
        let why = "oso does not know how Xcode names one in backquotes; C-c c a runs them all";
        return Err(Not::Said(why.into()));
    }
    match test.arguments {
        None => Ok(name),
        Some(false) => Ok(name + "()"),
        Some(true) => Err(Not::Said(
            "oso does not know how Xcode names a test with arguments; C-c c a runs them all".into(),
        )),
    }
}

/// The words of `command` for `file` under `root`, and for the test `test`.
fn filled(
    command: &OwnCommand,
    root: &Path,
    file: &Path,
    test: Option<&str>,
) -> Result<Vec<String>, Not> {
    let said = |why: &str| Not::Said(why.to_owned());
    let path = || {
        let parts = below(file, root).filter(|parts| !parts.is_empty());
        let path = parts.map(|parts| parts.join("/"));
        path.filter(|path| !path.contains(char::is_control))
            .ok_or_else(|| said("this file's path is none that a command can be given"))
    };
    let of_word = |parts: &Vec<Part>| {
        let mut word = String::new();
        for part in parts {
            match part {
                Part::Text(text) => word.push_str(text),
                Part::File => {
                    let path = path()?;
                    if word.is_empty() && path.starts_with(MEANT) {
                        word.push_str("./");
                    }
                    word.push_str(&path);
                }
                Part::Test => {
                    let test = test.filter(|test| !test.is_empty()).ok_or(Not::Unnamed)?;
                    if test.contains(char::is_control) {
                        return Err(said(
                            "this test's name has a line break or another control character",
                        ));
                    }
                    if word.is_empty() && test.starts_with(MEANT) {
                        return Err(said(
                            "this test's name begins as an option does; put {test} after something in its word",
                        ));
                    }
                    word.push_str(test);
                }
            }
        }
        Ok(word)
    };
    command.words.iter().map(of_word).collect()
}

#[cfg(all(test, unix))]
mod tests;
