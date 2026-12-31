//! What `compile` offers in a dune project (ADR 0361, step 10; ADR 0378), its build and its tests; and the command
//! that runs its tests, all of them or a file's.
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root alone, so it is
//! called off the UI thread.
//!
//! - **dune's root** is the outermost directory above the file with a `dune-workspace`, else with a
//!   `dune-project`, as dune has it, but no higher than the project's own root. dune itself goes on up from
//!   there: in a worktree inside its main repository it would build that one. So it is told its root, `--root .`.
//! - **Which dune:** the one of the switch in the project's root if anything is at `_opam`, else the one on `PATH`. A
//!   switch that fails a check is a reason why nothing runs, and no other dune runs in its place: another
//!   compiler's tests can say what is not so.
//! - **A file's tests** are asked for by its path, which dune takes since 3.22: the program that the file is of, or all
//!   the inline tests of its library. An older one would say that the path is no test, so where neither the switch
//!   nor `dune-project` tells that it is new enough, the file's directory runs.
//! - **One of alcotest's tests alone** is started by `dune exec`, where that is sure to be the one asked for (`alone`).
//! - **`--force`:** a test that passed does not run again by itself where nothing changed, and dune then says nothing.

use std::path::Path;

use super::named::is_name;
use super::offered::{bytes_of, inside};
use super::program::Program;
use super::results::TestTool;
use super::test_command::{Not, TestCommand, Which, below};
use crate::app::servers::has_switch;

pub(super) mod alone;

/// The most directories looked in above a file.
const MAX_ABOVE: usize = 64;

/// The words of its build and of its tests.
pub(super) const ALL: [&[&str]; 2] = [&["build", "--root", "."], &["test", "--root", "."]];

/// dune's root for a file in `from`, in the project at `root`, whose real path is `real`, and the file that says so.
pub(super) fn dune_root<'a>(
    root: &Path,
    real: &Path,
    from: &'a Path,
) -> Option<(&'a Path, &'static str)> {
    let above = || {
        let above = from.ancestors().take(MAX_ABOVE);
        above.take_while(|directory| directory.starts_with(root))
    };
    ["dune-workspace", "dune-project"]
        .into_iter()
        .find_map(|name| {
            let is_there = |directory: &&Path| {
                inside(&directory.join(name), real).is_some_and(|file| file.is_file())
            };
            above().filter(is_there).last().map(|found| (found, name))
        })
}

/// The dune of the project at `root`.
pub(super) fn dune(root: &Path) -> Program {
    if has_switch(root) {
        Program::Dune
    } else {
        Program::Named("dune")
    }
}

/// The first version of dune that takes a file's path for its tests.
const TAKES_A_FILE: (u32, u32) = (3, 22);

/// The most packages of a switch that are looked through for dune's.
const MAX_PACKAGES: usize = 10_000;

/// Whether `file` is OCaml's.
pub(super) fn is_ocaml(file: &Path) -> bool {
    let end = file.extension().and_then(|end| end.to_str());
    matches!(end, Some("ml" | "mli"))
}

/// Whether a dune project is around `file`, no higher than `root`.
pub(super) fn is_project(root: &Path, real: &Path, file: &Path) -> bool {
    (file.parent()).is_some_and(|from| dune_root(root, real, from).is_some())
}

/// The command for `which` tests of `file`, in the project at `root`, whose real path is `real`. One test runs alone if
/// `number` says which one of its group it is and its program can be started so; else its file runs.
pub(super) fn command(
    root: &Path,
    real: &Path,
    file: &Path,
    (which, number): (Which<'_>, Option<usize>),
) -> Result<(TestCommand, TestTool), Not> {
    let from = file.parent().ok_or(Not::Package)?;
    let Some((directory, _)) = dune_root(root, real, from) else {
        return Err(Not::Said(
            "no dune-project or dune-workspace is above this file in its project".to_owned(),
        ));
    };
    if let (Which::One(test), Some(number)) = (which, number)
        && let Some(words) = one(real, directory, file, (&test.modules[0], number))
    {
        let command = TestCommand {
            program: dune(root),
            words,
            directory: directory.to_path_buf(),
        };
        let name = format!("{} {}", test.modules[0], test.name);
        return Ok((command, TestTool::Alcotest(name)));
    }
    let mut words = ["test", "--root", ".", "--force"]
        .map(str::to_owned)
        .to_vec();
    if !matches!(which, Which::All) {
        let whole = takes_a_file(root, real, directory);
        let asked = below(if whole { file } else { from }, directory).ok_or(Not::Unclear)?;
        let asked = asked.join("/");
        words.push(match asked.as_str() {
            "" => ".".to_owned(),
            asked if is_name(asked) => asked.to_owned(),
            _ => return Err(Not::Unclear),
        });
    }
    let command = TestCommand {
        program: dune(root),
        words,
        directory: directory.to_path_buf(),
    };
    Ok((command, TestTool::Dune))
}

/// Whether the dune of the project at `root` surely takes a file's path: by its version in the switch there, else by the
/// least one that the `dune-project` in `directory` asks for.
fn takes_a_file(root: &Path, real: &Path, directory: &Path) -> bool {
    let packages = inside(&root.join("_opam/.opam-switch/packages"), real);
    let packages = packages.and_then(|at| std::fs::read_dir(at).ok());
    let installed = packages.and_then(|all| {
        (all.take(MAX_PACKAGES).flatten())
            .find_map(|entry| version(entry.file_name().to_str()?.strip_prefix("dune.")?))
    });
    let asked = || {
        let project = bytes_of(&directory.join("dune-project"), real)?;
        lang(&String::from_utf8_lossy(&project))
    };
    installed
        .or_else(asked)
        .is_some_and(|of| of >= TAKES_A_FILE)
}

/// The version in `(lang dune 3.22)`, which a `dune-project` begins with.
fn lang(project: &str) -> Option<(u32, u32)> {
    let mut words = project.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')'));
    let mut next = || words.find(|word| !word.is_empty());
    (next()? == "lang" && next()? == "dune").then_some(())?;
    version(next()?)
}

/// `3.22` of `3.22.1` or `3.22~beta`.
fn version(text: &str) -> Option<(u32, u32)> {
    let mut numbers = text.split(|c: char| !c.is_ascii_digit());
    Some((numbers.next()?.parse().ok()?, numbers.next()?.parse().ok()?))
}

/// The words that start the program of `file` alone, for the test `number` of `group`, in dune's root `directory`.
fn one(
    real: &Path,
    directory: &Path,
    file: &Path,
    (group, number): (&str, usize),
) -> Option<Vec<String>> {
    let stem = file.file_stem()?.to_str()?;
    let stanzas = bytes_of(&file.with_file_name("dune"), real)?;
    if !alone::is_plain_test(&String::from_utf8_lossy(&stanzas), stem) {
        return None;
    }
    let below = below(file.parent()?, directory)?.join("/");
    let program = if below.is_empty() {
        format!("./{stem}.exe")
    } else {
        format!("./{below}/{stem}.exe")
    };
    let pattern = alone::pattern(group).filter(|_| is_name(&program))?;
    let words = ["exec", "--root", ".", &program, "--", "test", &pattern];
    let words = words.into_iter().map(str::to_owned);
    Some(words.chain([number.to_string()]).collect())
}

#[cfg(all(test, unix))]
mod tests;
