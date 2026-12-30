//! The command that runs the tests of a Maven project, in Java or Kotlin (ADR 0361, step 7e): `mvnw test`.
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root, so it is
//! called off the UI thread.
//!
//! - The program is the project's own `mvnw`, the nearest above, no higher than the root; `mvn` from `PATH` only
//!   where there is none.
//! - It runs from the top of the build that the file's part is in, and says which part: from the part's own
//!   directory Maven takes the other parts as they were installed last. The top is found by what each `pom.xml`
//!   names as its parts, read as text.
//! - A test is asked for by `-Dtest=PACKAGE.CLASS#NAME`, one word. `#`, `,`, `+`, `*` and others have a meaning in it, so a name with
//!   another sign than Java's has no command. A Kotlin name may have blanks within it.
//! - Only a file in `src/test/` is asked for, as that is where Maven has them.

use std::path::{Path, PathBuf};

use super::jvm::{class_of, classes_of, is_jvm, is_name, package_of};
use super::offered::bytes_of;
use super::program::{Program, Wrapper};
use super::python::{above, is_file};
use super::results::TestTool;
use super::test_command::{Not, TestCommand, Which, below};

const POM: &str = "pom.xml";
/// The most classes in one command; a file with more runs all of its part's.
const MAX_CLASSES: usize = 200;
/// The parts that are built before the one asked for do not have the test, and are not to fail for that.
const OTHERS: &str = "-Dsurefire.failIfNoSpecifiedTests=false";

/// The nearest directory above `file`, no higher than `root`, that Maven builds.
pub(super) fn project<'a>(root: &Path, real: &Path, file: &'a Path) -> Option<&'a Path> {
    above(root, file).find(|directory| is_file(&directory.join(POM), real))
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
    let top = top_of(root, real, part);
    let mut words = vec!["-B".to_owned(), "test".to_owned()];
    match which {
        Which::All => words.push("--fail-at-end".to_owned()),
        Which::One(_) | Which::File(_) => {
            words.extend(filter(real, part, file, which)?);
            let parts = below(part, &top).ok_or(Not::Unclear)?;
            if !parts.is_empty() {
                // Maven reads a list there, and signs before a name.
                if !parts.iter().all(|name| is_directory(name)) {
                    return Err(Not::Unclear);
                }
                let own = ["-pl", &parts.join("/"), "-am", OTHERS].map(str::to_owned);
                words.extend(own);
            }
        }
    }
    let command = TestCommand {
        program: Wrapper::of(root, &top, "mvnw").map_or(Program::Named("mvn"), Program::Wrapper),
        words,
        directory: top,
    };
    Ok((command, TestTool::Maven))
}

/// The top of the build that `part` is in, no higher than `root`: itself, if no `pom.xml` above names it.
fn top_of(root: &Path, real: &Path, part: &Path) -> PathBuf {
    let mut top = part;
    while let Some(above) = (top.ancestors().skip(1))
        .take_while(|at| at.starts_with(root))
        .find(|at| has_part(at, real, top))
    {
        top = above;
    }
    top.to_path_buf()
}

/// Whether the `pom.xml` in `directory` names `part`, below it, as one of its parts.
fn has_part(directory: &Path, real: &Path, part: &Path) -> bool {
    let (Some(bytes), Some(wanted)) =
        (bytes_of(&directory.join(POM), real), below(part, directory))
    else {
        return false;
    };
    let text = String::from_utf8_lossy(&bytes);
    // `subproject` is Maven 4's name for it.
    ["module", "subproject"].iter().any(|tag| {
        (text.split(&format!("<{tag}>")).skip(1))
            .filter_map(|rest| rest.split('<').next())
            .any(|named| {
                let named = named.trim().trim_end_matches(POM).split('/');
                let named = named.filter(|name| !name.is_empty() && *name != ".");
                named.eq(wanted.iter().copied())
            })
    })
}

/// Whether `name` can be a directory's in a list of Maven's parts.
fn is_directory(name: &str) -> bool {
    let word = |c: char| c == '_' || c.is_alphanumeric();
    name.starts_with(word) && name.chars().all(|c| word(c) || c == '-' || c == '.')
}

/// Whether `name` can be a test's that Maven is asked for: one of Java's, with plain blanks within it or none.
fn is_test_name(name: &str) -> bool {
    !name.starts_with(' ') && !name.ends_with(' ') && is_name(&name.replace(' ', ""))
}

/// The word that asks for `which` tests of `file`, of the `part`; none for all of the part's.
fn filter(real: &Path, part: &Path, file: &Path, which: Which<'_>) -> Result<Option<String>, Not> {
    let said = |why: &str| Not::Said(why.to_owned());
    if !is_jvm(file) {
        return Err(Not::Language);
    }
    let parts = below(file, part).ok_or(Not::Unclear)?;
    if !matches!(parts[..], ["src", "test", _, ..]) {
        return Err(said(
            "this file is not in src/test/, where Maven has tests; C-c c c runs a command",
        ));
    }
    let bytes = bytes_of(file, real).ok_or(Not::Unclear)?;
    let package = package_of(&String::from_utf8_lossy(&bytes))
        .ok_or_else(|| said("this file's package is not clear; C-c c c runs a command"))?;
    let strange = || said("a class here has a name in backquotes; C-c c c runs a command");
    let names = match which {
        Which::All => return Ok(None),
        Which::One(test) => {
            if !is_test_name(&test.name) {
                return Err(said(
                    "this test's name has signs that Maven reads as others; C-c c f runs the file",
                ));
            }
            let class = class_of(&package, test).ok_or_else(strange)?;
            format!("{class}#{}", test.name)
        }
        Which::File(tests) => {
            let classes = classes_of(&package, tests).ok_or_else(strange)?;
            if classes.len() > MAX_CLASSES {
                return Ok(None);
            }
            classes.join(",")
        }
    };
    Ok(Some(format!("-Dtest={names}")))
}

#[cfg(all(test, unix))]
mod tests;
