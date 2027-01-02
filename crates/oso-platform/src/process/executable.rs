//! A program to start: an absolute path, or a name found on `PATH` without the current directory
//! and the project; and whether its own directory comes first in the `PATH` it gets (ADR 0378).
//!
//! Must not depend on: how a process is started; this looks at the file system only.

mod replace;

use std::env;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use super::{find_in, is_executable, search_dirs};

/// An executable found by the rules above.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Executable {
    path: PathBuf,
    /// Its own directory comes first in the `PATH` it is started with.
    directory_first: bool,
}

impl Executable {
    fn at(path: PathBuf) -> Self {
        Self {
            path,
            directory_first: false,
        }
    }

    /// The executable at `path`, which must be absolute.
    pub fn absolute(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} is not an absolute path", path.display()),
            ));
        }
        if !is_executable(&path) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} is not an executable file", path.display()),
            ));
        }
        Ok(Self::at(path))
    }

    /// The executable called `name` on `PATH`, leaving out the current
    /// directory, `project` and everything under it, and entries that are
    /// relative or do not exist.
    pub fn from_path(name: &str, project: Option<&Path>) -> io::Result<Self> {
        let not_found = || {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{name} is not on PATH, leaving out the current directory and the project"),
            )
        };
        if Path::new(name).file_name() != Some(OsStr::new(name)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{name} is not a plain program name"),
            ));
        }
        let path = env::var_os("PATH").ok_or_else(not_found)?;
        let current = env::current_dir().ok();
        search_dirs(&path, current.as_deref(), project)
            .iter()
            .find_map(|dir| find_in(dir, name))
            .map(Self::at)
            .ok_or_else(not_found)
    }

    /// Where the executable is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// This program, with its own directory first in the `PATH` it is started with, though that is in
    /// the project: for a trusted project's own OCaml server alone, which finds `dune` beside itself
    /// (ADR 0378).
    #[must_use]
    pub fn with_its_directory_first(self) -> Self {
        Self {
            directory_first: true,
            ..self
        }
    }

    /// The directory that comes first in this program's `PATH`, if any.
    pub(super) fn first_directory(&self) -> Option<&Path> {
        self.path.parent().filter(|_| self.directory_first)
    }
}
