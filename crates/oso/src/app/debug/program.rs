//! The program that a person names to be debugged (ADR 0371): the line they type split into it and its
//! arguments, and a look at its file.
//!
//! Must not depend on: the editor's state or a process.
//!
//! - No shell reads the line.
//! - Only a regular file under the project's root that can be run is one, links followed.
//! - The look reads the disk, so it is made off the UI thread: before the build, after it, and just
//!   before the start.

use std::fs;
use std::path::{Path, PathBuf};

use oso_core::buffer::FileStamp;
use oso_platform::process::Executable;

use crate::app::flutter::split;
use crate::loader::stamp_of;

/// What is said of a program under no root.
pub(super) const OUTSIDE: &str = "is outside the project";

/// What a person named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Named {
    /// The program, as they wrote it.
    pub program: String,
    pub args: Vec<String>,
    /// Where it runs, from the root; empty for the root itself.
    pub below: String,
    /// What it is called for a person, if it runs tests: the one test, or cargo's name of the program.
    pub tests: Option<String>,
    /// The directory of its package, if cargo built it.
    pub package: Option<PathBuf>,
    /// What it is called for a person, if oso had it built in a place of its own.
    pub called: Option<String>,
}

impl Named {
    /// What `line` names.
    ///
    /// # Errors
    ///
    /// For a person, if it names nothing or cannot be split.
    pub(super) fn of(line: &str) -> Result<Self, &'static str> {
        let mut words = split(line)?.into_iter();
        match words.next() {
            Some(program) if !program.is_empty() => Ok(Self {
                program,
                args: words.collect(),
                below: String::new(),
                tests: None,
                package: None,
                called: None,
            }),
            _ => Err("No program was named"),
        }
    }
}

/// A program's file at a look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Program {
    /// Where it is, links followed.
    pub path: PathBuf,
    pub stamp: FileStamp,
}

/// Looks at `named` in the project at `root`, from which a relative one goes.
///
/// # Errors
///
/// For a person, if it is not one that may be debugged.
pub(super) fn look(root: &Path, named: &str) -> Result<Program, String> {
    let root = fs::canonicalize(root).map_err(|_| "The project is not there".to_owned())?;
    look_in(&root, named, OUTSIDE)
}

/// Looks at the program at `path`, which oso had built in its own directory `place`.
///
/// # Errors
///
/// As [`look`].
pub(super) fn look_at_built(place: &Path, path: &str) -> Result<Program, String> {
    let gone = |_| "The place that the program was built in is not there".to_owned();
    let place = fs::canonicalize(place).map_err(gone)?;
    if !Path::new(path).exists() {
        return Err("Go built no program of it: a package needs a main, or tests".to_owned());
    }
    look_in(&place, path, "is not where it was built")
}

/// Looks at `named` below `top`, whose links are followed already, or says `outside` of it.
fn look_in(top: &Path, named: &str, outside: &str) -> Result<Program, String> {
    let says = |why: &str| format!("{named} {why}");
    let path = fs::canonicalize(top.join(named)).map_err(|_| says("is not there"))?;
    if !path.starts_with(top) {
        return Err(says(outside));
    }
    let metadata = fs::metadata(&path).map_err(|_| says("cannot be read"))?;
    if !metadata.is_file() {
        return Err(says("is not a file"));
    }
    if Executable::absolute(&path).is_err() {
        return Err(says("is not a program that can be run"));
    }
    let stamp = stamp_of(&metadata).map_err(|_| says("cannot be read"))?;
    Ok(Program { path, stamp })
}

/// The directory `below` the project at `root`, links followed; for the root itself, `root`.
///
/// # Errors
///
/// For a person, if it is none under the root.
pub(super) fn directory(root: &Path, below: &str) -> Result<PathBuf, String> {
    if below.is_empty() {
        return Ok(root.to_owned());
    }
    let real = fs::canonicalize(root).map_err(|_| "The project is not there".to_owned())?;
    match fs::canonicalize(real.join(below)) {
        Ok(path) if !path.starts_with(&real) => Err(format!("{below} is outside the project")),
        Ok(path) if path.is_dir() => Ok(path),
        _ => Err(format!("{below} is not a directory")),
    }
}

#[cfg(all(test, unix))]
mod tests;
