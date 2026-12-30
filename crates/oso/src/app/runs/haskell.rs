//! The command that runs Haskell's tests (ADR 0361, step 7c; ADR 0375, step 5), by Stack or by Cabal.
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root alone, so
//! it is called off the UI thread.
//!
//! - It runs where the nearest `stack.yaml` or `cabal.project` is, no higher than the root, else where the
//!   nearest `.cabal` file is. With both, by Stack (the author, 2026-12-29).
//! - Neither tool runs one file: the suite that the file is of is found in the `.cabal` file, and all of it
//!   runs. Where that does not tell which suite, nothing does.
//! - A test at the cursor is asked for by its own name and those around it in the file. A test with the same
//!   ones below another group runs too: which group a module's tests stand in is written in another file.
//! - Cabal fills in names such as `$os` in what it hands on, so a test with one in its name is not asked for.

use std::path::{Path, PathBuf};

use oso_core::editor::NamedTest;

use super::named::is_name;
use super::offered::{bytes_of, inside};
use super::program::Program;
use super::python::{above, is_file};
use super::results::TestTool;
use super::test_command::{Not, TestCommand, Which, below};

mod package;

use package::{Package, Suite};

/// What `cabal` and `stack` get besides the variables of any command: where the person's compilers, packages
/// and settings are, as Haskell's server gets them.
const VARIABLES: [&str; 10] = [
    "GHCUP_INSTALL_BASE_PREFIX",
    "GHCUP_USE_XDG_DIRS",
    "CABAL_DIR",
    "CABAL_CONFIG",
    "STACK_ROOT",
    "STACK_XDG",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
];

/// The variables that `program` gets besides those of any command.
pub(in crate::app) fn variables(program: &Program) -> &'static [&'static str] {
    match program {
        Program::Named("cabal" | "stack") => &VARIABLES,
        _ => &[],
    }
}

/// The most entries of a directory that are looked through for a `.cabal` file or for packages.
const MAX_ENTRIES: usize = 1000;

/// The most packages of a project that are looked at.
const MAX_PACKAGES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    Stack,
    Cabal,
}

impl Tool {
    pub(super) fn program(self) -> &'static str {
        match self {
            Self::Stack => "stack",
            Self::Cabal => "cabal",
        }
    }

    /// The words of the build and of the tests of all the project.
    pub(super) fn of_all(self) -> [Vec<String>; 2] {
        let words: [&[&str]; 2] = match self {
            Self::Stack => [&["build"], &["test"]],
            Self::Cabal => [&["build", "all"], &["test", "all"]],
        };
        words.map(|words| words.iter().map(|word| (*word).to_owned()).collect())
    }
}

/// The file in `directory` that says which tool builds it, and the tool.
pub(super) fn here(directory: &Path, real: &Path) -> Option<(&'static str, Tool)> {
    if is_file(&directory.join("stack.yaml"), real) {
        Some(("stack.yaml", Tool::Stack))
    } else if is_file(&directory.join("cabal.project"), real) {
        Some(("cabal.project", Tool::Cabal))
    } else {
        cabal_file(directory, real).map(|_| (".cabal", Tool::Cabal))
    }
}

/// The directory above `file` that a tool runs in, no higher than `root`, and the tool.
pub(super) fn project<'a>(root: &Path, real: &Path, file: &'a Path) -> Option<(&'a Path, Tool)> {
    let mut of_package = None;
    for directory in above(root, file) {
        match here(directory, real) {
            Some((".cabal", tool)) => of_package = of_package.or(Some((directory, tool))),
            Some((_, tool)) => return Some((directory, tool)),
            None => {}
        }
    }
    of_package
}

/// The one `.cabal` file in `directory`. The tools refuse two, so there is none then.
fn cabal_file(directory: &Path, real: &Path) -> Option<PathBuf> {
    let mut found = None;
    for (seen, entry) in std::fs::read_dir(directory).ok()?.enumerate() {
        let path = entry.ok()?.path();
        if seen == MAX_ENTRIES {
            return None;
        }
        let named = path.extension().is_some_and(|end| end == "cabal");
        if named && is_file(&path, real) && found.replace(path).is_some() {
            return None;
        }
    }
    found
}

fn read(directory: &Path, real: &Path) -> Option<Package> {
    package::package(&bytes_of(&cabal_file(directory, real)?, real)?)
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
    let (directory, tool) = project(root, real, file).ok_or(Not::Package)?;
    let mut packages = packages(directory, real, tool);
    let words = if matches!(which, Which::All) {
        let words: &[&str] = match tool {
            Tool::Stack => &["test", "--keep-going"],
            Tool::Cabal => &["test", "--keep-going", "--test-show-details=direct", "all"],
        };
        words.iter().map(|word| (*word).to_owned()).collect()
    } else {
        let (at, package) = (above(directory, file))
            .find_map(|at| Some((at, read(at, real)?)))
            .ok_or_else(|| {
                Not::Said("no .cabal file above this file tells its test suite".into())
            })?;
        let suite = suite_of(&package, &below(file, at).ok_or(Not::Unclear)?)?;
        let target = format!("{}:test:{}", package.name, suite.name);
        let asked = match which {
            Which::One(test) => asked(suite, test)?.to_vec(),
            _ => Vec::new(),
        };
        let shown = at.display().to_string();
        if !packages.contains(&(package.name.clone(), shown.clone())) {
            packages.push((package.name.clone(), shown));
        }
        of_suite(tool, target, &asked)
    };
    let command = TestCommand {
        program: Program::Named(tool.program()),
        words,
        directory: directory.to_path_buf(),
    };
    let stack = tool == Tool::Stack;
    Ok((command, TestTool::Haskell { stack, packages }))
}

/// The words that run the suite `target`, which gets the words `asked`.
fn of_suite(tool: Tool, target: String, asked: &[String]) -> Vec<String> {
    let mut words = vec!["test".to_owned()];
    match tool {
        Tool::Stack => {
            words.push(target);
            if !asked.is_empty() {
                // One word, which Stack takes apart as a shell does.
                let quoted = |word: &String| {
                    let escaped = word.replace('\\', r"\\").replace('"', "\\\"");
                    format!("\"{escaped}\"")
                };
                let asked: Vec<String> = asked.iter().map(quoted).collect();
                words.push(format!("--test-arguments={}", asked.join(" ")));
            }
        }
        Tool::Cabal => {
            words.extend(["--test-show-details=direct".to_owned(), target]);
            for word in asked {
                words.push(format!("--test-option={word}"));
            }
        }
    }
    words
}

/// The suite of `package` that the file at `parts`, below the package's directory, is of.
fn suite_of<'a>(package: &'a Package, parts: &[&str]) -> Result<&'a Suite, Not> {
    let path = parts.join("/");
    // The path below the suite's directory, the deepest that holds it.
    let within = |suite: &Suite| {
        (suite.directories.iter())
            .filter_map(|directory| match directory.as_str() {
                "" => Some(path.as_str()),
                directory => path.strip_prefix(directory)?.strip_prefix('/'),
            })
            .min_by_key(|rest| rest.len())
            .map(str::to_owned)
    };
    let mut held: Vec<(&Suite, String)> = (package.suites.iter())
        .filter_map(|suite| Some((suite, within(suite)?)))
        .collect();
    let deepest = held.iter().map(|(_, rest)| rest.len()).min();
    held.retain(|(_, rest)| Some(rest.len()) == deepest);
    if held.len() > 1 {
        // Several share the directory: the one that names the file.
        held.retain(|(suite, rest)| {
            let name = (rest.strip_suffix(".hs")).or_else(|| rest.strip_suffix(".lhs"));
            let module = name.unwrap_or(rest).replace('/', ".");
            suite.main.contains(rest) || suite.modules.contains(&module)
        });
    }
    match held.as_slice() {
        [(suite, _)] => Ok(suite),
        [] => Err(Not::Said(format!(
            "{}.cabal does not tell which test suite this file is in; C-c c a runs them all",
            package.name
        ))),
        _ => Err(Not::Said(format!(
            "this file is in several test suites of {}.cabal; C-c c a runs them all",
            package.name
        ))),
    }
}

/// The words that ask the program of `suite` for `test` alone.
fn asked(suite: &Suite, test: &NamedTest) -> Result<[String; 2], Not> {
    let names: Vec<&str> = (test.modules.iter().chain([&test.name]))
        .map(String::as_str)
        .collect();
    if names.iter().any(|name| name.chars().any(char::is_control)) {
        return Err(Not::Unnamed);
    }
    // Cabal's, but a row says the same for both tools.
    let filled_in = |name: &&str| {
        (name.split('$').skip(1)).any(|after| after.starts_with(|c: char| c.is_ascii_alphabetic()))
    };
    if names.iter().any(filled_in) {
        let why =
            "a name with a $ before a letter cannot be asked for alone; C-c c f runs the file";
        return Err(Not::Said(why.into()));
    }
    let uses = |library: &str| {
        let of = |name: &String| name == library || name.starts_with(&format!("{library}-"));
        suite.uses.iter().any(of)
    };
    match (uses("hspec"), uses("tasty")) {
        (true, false) => Ok(["--match".to_owned(), format!("/{}/", names.join("/"))]),
        (false, true) => {
            let quoted = |name: &str| name.replace('\\', r"\\").replace('"', "\\\"");
            let of = |(up, name): (usize, &&str)| match up {
                0 => format!("$NF == \"{}\"", quoted(name)),
                up => format!("$(NF-{up}) == \"{}\"", quoted(name)),
            };
            let parts: Vec<String> = names.iter().rev().enumerate().map(of).collect();
            Ok(["-p".to_owned(), parts.join(" && ")])
        }
        _ => Err(Not::Said(format!(
            "test suite {} is not of hspec alone nor of tasty alone, so one test cannot be asked for; C-c c f runs the file",
            suite.name
        ))),
    }
}

/// The names of the packages of the project in `directory`, each with its directory.
fn packages(directory: &Path, real: &Path, tool: Tool) -> Vec<(String, String)> {
    let text = |name: &str| {
        let bytes = bytes_of(&directory.join(name), real).unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let entries = match tool {
        Tool::Stack => package::of_stack(&text("stack.yaml")),
        Tool::Cabal => package::of_project(&text("cabal.project")),
    };
    let mut found = Vec::new();
    let mut add = |at: PathBuf| {
        if found.len() < MAX_PACKAGES
            && inside(&at, real).is_some()
            && let Some(package) = read(&at, real)
        {
            found.push((package.name, at.display().to_string()));
        }
    };
    if entries.is_empty() {
        add(directory.to_path_buf());
    }
    for entry in entries {
        let (before, each) = match entry.strip_suffix('*') {
            Some(before) => (before.trim_end_matches('/'), true),
            None => (entry.as_str(), false),
        };
        if !(before.is_empty() || is_name(before)) || before.split('/').any(|part| part == "..") {
            continue;
        }
        // As a path in the output is told: with no `.` in it.
        let at = if before.is_empty() {
            directory.to_path_buf()
        } else {
            directory.join(before)
        };
        if each {
            let below = std::fs::read_dir(&at)
                .into_iter()
                .flatten()
                .take(MAX_ENTRIES);
            below.flatten().for_each(|entry| add(entry.path()));
        } else {
            add(at);
        }
    }
    found
}

#[cfg(all(test, unix))]
mod tests;
