//! The program of a row, and which Python runs a project's tests (ADR 0361, step 5).
//!
//! Must not depend on: the editor, or how a process starts. It looks at the disk, so it is called off
//! the UI thread.
//!
//! - A program is one of a few names that `PATH` finds, never one in the project, but for Python: the
//!   project's own `.venv` runs its tests, or for a worktree with none its main repository's.
//! - Nothing is passed over in silence. A `.venv` that fails a check, or a main repository that is not
//!   trusted or does not record the worktree back, is a reason, and no other Python runs in its place.
//! - Which one it is, is found again by the run's thread right before the start ([`Python::executable`]).

use std::fmt;
use std::path::{Path, PathBuf};

use oso_platform::process::Executable;

use crate::app::servers::{has_venv, interpreter};
use crate::project::detect_root;

/// What a row runs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) enum Program {
    /// One of oso's own few names, on `PATH`.
    Named(&'static str),
    Python(Python),
}

/// The Python that runs a project's tests.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) enum Python {
    /// The one of the `.venv` in the root.
    Own,
    /// The one of the `.venv` in the main repository, at this path.
    Main(PathBuf),
    /// `python3` on `PATH`, as there is no environment.
    OnPath,
}

/// Python's name on `PATH`.
pub(in crate::app) const PYTHON: &str = "python3";

impl Python {
    /// The one for the project at `root`, `trusted` being the roots that the person trusts now; or
    /// why none may run, for a person.
    pub(super) fn of(root: &Path, trusted: &[PathBuf]) -> Result<Self, String> {
        Self::found(root, trusted).map(|(python, _)| python)
    }

    fn found(root: &Path, trusted: &[PathBuf]) -> Result<(Self, Option<Executable>), String> {
        if has_venv(root) {
            let own = interpreter(root, "the project's")?;
            return Ok((Self::Own, Some(own)));
        }
        let home = oso_platform::privacy::home().and_then(|home| home.canonicalize().ok());
        let found = detect_root(root, home.as_deref(), trusted);
        let Some((claim, checked)) =
            found.and_then(|found| Some((found.worktree_of?, found.checked_main)))
        else {
            return Ok((Self::OnPath, None));
        };
        let Some(main) = checked.map(|main| main.path) else {
            // The way out first, as a long path may not fit.
            return Err(format!(
                "trust the main repository, or make a .venv here: {} is not trusted, or does not \
                 record this worktree",
                claim.display()
            ));
        };
        if !has_venv(&main) {
            return Ok((Self::OnPath, None));
        }
        let python = interpreter(&main, "the main repository's")?;
        Ok((Self::Main(main), Some(python)))
    }

    /// The program itself for the project at `root`, checked now, if it is still the one that `self`
    /// is; `None` for the one that `PATH` finds.
    pub(in crate::app) fn executable(
        &self,
        root: &Path,
        trusted: &[PathBuf],
    ) -> Result<Option<Executable>, String> {
        let (now, executable) = Self::found(root, trusted)?;
        if now != *self {
            return Err("the project's Python is another one now; ask for the tests again".into());
        }
        Ok(executable)
    }

    /// The directory of its environment, for the project at `root`.
    pub(super) fn environment(&self, root: &Path) -> Option<PathBuf> {
        match self {
            Self::Own => Some(root.join(".venv")),
            Self::Main(main) => Some(main.join(".venv")),
            Self::OnPath => None,
        }
    }
}

impl Program {
    /// As a person would type it in a directory `depth` below the root.
    pub(super) fn typed(&self, depth: usize) -> String {
        match self {
            Self::Python(Python::Own) => format!("{}{self}", "../".repeat(depth)),
            _ => self.to_string(),
        }
    }
}

impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => f.write_str(name),
            Self::Python(Python::Own) => f.write_str(".venv/bin/python"),
            Self::Python(Python::Main(main)) => {
                write!(f, "{}", main.join(".venv/bin/python").display())
            }
            Self::Python(Python::OnPath) => f.write_str(PYTHON),
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
