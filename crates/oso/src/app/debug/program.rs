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

/// What a person named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Named {
    /// The program, as they wrote it.
    pub program: String,
    pub args: Vec<String>,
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
    let says = |why: &str| format!("{named} {why}");
    let root = fs::canonicalize(root).map_err(|_| "The project is not there".to_owned())?;
    let path = fs::canonicalize(root.join(named)).map_err(|_| says("is not there"))?;
    if !path.starts_with(&root) {
        return Err(says("is outside the project"));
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

#[cfg(all(test, unix))]
mod tests;
