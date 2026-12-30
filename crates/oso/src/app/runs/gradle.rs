//! The command that runs the tests of a Gradle project, in Java or Kotlin (ADR 0361, step 7d): `gradlew test`.
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root, so it is
//! called off the UI thread.
//!
//! - The program is the project's own `gradlew`, the nearest above, no higher than the root; `gradle` from `PATH`
//!   only where there is none.
//! - It runs in the directory of the part that the file is in, as from the top Gradle ends at the first part
//!   without the test asked for. All of the tests run from the nearest settings file, on after a part that fails.
//! - A test is asked for by `--tests PACKAGE.CLASS.NAME`, a word of its own; a file by its classes.
//! - Only a file in `src/test/` is asked for: which task runs others is in the build's code alone.
//! - oso's own script ([`script`]) has Gradle say how each test ended. Without it Gradle tells neither why one
//!   failed nor how many passed.

use std::path::Path;

use super::jvm::{class_of, classes_of, is_jvm, package_of};
use super::offered::bytes_of;
use super::program::{Program, Wrapper};
use super::python::{above, is_file};
use super::results::TestTool;
use super::test_command::{Not, TestCommand, Which, below};

mod script;

pub(in crate::app) use script::put as put_script;

const BUILDS: [&str; 2] = ["build.gradle", "build.gradle.kts"];
const SETTINGS: [&str; 2] = ["settings.gradle", "settings.gradle.kts"];
/// The most classes in one command; a file with more runs all of its part's.
const MAX_CLASSES: usize = 200;
/// Ends Gradle's background process after 10 minutes with nothing to do, if this run starts it.
const IDLE: &str = "-Dorg.gradle.daemon.idletimeout=600000";

/// The nearest directory above `file`, no higher than `root`, that Gradle builds.
pub(super) fn project<'a>(root: &Path, real: &Path, file: &'a Path) -> Option<&'a Path> {
    let is_built = |directory: &&Path| {
        (BUILDS.iter().chain(&SETTINGS)).any(|name| is_file(&directory.join(name), real))
    };
    above(root, file).find(is_built)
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
    let part = project(root, real, file).ok_or(Not::Package)?;
    let (directory, asked) = match which {
        Which::All => {
            let has = |directory: &&Path| {
                (SETTINGS.iter()).any(|name| is_file(&directory.join(name), real))
            };
            let mut above = part.ancestors().take_while(|at| at.starts_with(root));
            let all = vec!["--continue".to_owned()];
            (above.find(has).unwrap_or(part), all)
        }
        Which::One(_) | Which::File(_) => (part, filters(real, part, file, which)?),
    };
    let script = script::path()
        .and_then(|path| path.to_str().map(str::to_owned))
        .ok_or(Not::Unclear)?;
    let words = ["test", "--rerun"].map(str::to_owned).into_iter();
    let own = [IDLE.to_owned(), "--init-script".to_owned(), script];
    let command = TestCommand {
        program: Wrapper::of(root, directory, "gradlew")
            .map_or(Program::Named("gradle"), Program::Wrapper),
        words: words.chain(asked).chain(own).collect(),
        directory: directory.to_path_buf(),
    };
    Ok((command, TestTool::Gradle))
}

/// The words that ask for `which` tests of `file`, of the `part`.
fn filters(real: &Path, part: &Path, file: &Path, which: Which<'_>) -> Result<Vec<String>, Not> {
    let said = |why: &str| Not::Said(why.to_owned());
    if !is_jvm(file) {
        return Err(Not::Language);
    }
    let parts = below(file, part).ok_or(Not::Unclear)?;
    if !matches!(parts[..], ["src", "test", _, ..]) {
        return Err(said(
            "this file is not in src/test/, and only the build tells which task runs it; C-c c c runs a command",
        ));
    }
    let bytes = bytes_of(file, real).ok_or(Not::Unclear)?;
    let package = package_of(&String::from_utf8_lossy(&bytes))
        .ok_or_else(|| said("this file's package is not clear; C-c c c runs a command"))?;
    let strange = || said("a class here has a name in backquotes; C-c c c runs a command");
    let names = match which {
        Which::All => Vec::new(),
        Which::One(test) => {
            // A `*` would take other tests with it.
            if test.name.is_empty()
                || test.name.contains('*')
                || test.name.contains(char::is_control)
            {
                return Err(said(
                    "this test's name has a sign that Gradle reads as another",
                ));
            }
            let class = class_of(&package, test).ok_or_else(strange)?;
            vec![format!("{class}.{}", test.name)]
        }
        Which::File(tests) => {
            let classes = classes_of(&package, tests).ok_or_else(strange)?;
            if classes.len() > MAX_CLASSES {
                return Ok(Vec::new());
            }
            classes
        }
    };
    let asked = names
        .into_iter()
        .flat_map(|name| ["--tests".to_owned(), name]);
    Ok(asked.collect())
}

#[cfg(all(test, unix))]
mod tests;
