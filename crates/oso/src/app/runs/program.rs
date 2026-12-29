//! The program of a row, and which Python, vitest, jest or Dart runs a project's tests (ADR 0361, steps
//! 5 and 6).
//!
//! Must not depend on: the editor, or how a process starts. It looks at the disk, so it is called off
//! the UI thread.
//!
//! - A program is one of a few names that `PATH` finds, never one in the project, but for Python, whose
//!   tests the project's own `.venv` runs, or for a worktree with none its main repository's; and for
//!   vitest and jest, which are the project's own in `node_modules/.bin`. Dart's is that of the SDK which
//!   its server is of (`flutter/find.rs`).
//! - Nothing is passed over in silence. A `.venv` that fails a check, or a main repository that is not
//!   trusted or does not record the worktree back, is a reason, and no other Python runs in its place.
//! - Which one it is, is found again by the run's thread right before the start ([`Python::executable`],
//!   [`Dart::executable`]).

use std::fmt;
use std::path::{Path, PathBuf};

use oso_platform::process::Executable;

use super::python::above;
use crate::app::flutter::find;
use crate::app::flutter::near::Near;
use crate::app::servers::{has_venv, interpreter, of_package};
use crate::project::detect_root;

/// What a row runs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) enum Program {
    /// One of oso's own few names, on `PATH`.
    Named(&'static str),
    Python(Python),
    Package(Package),
    Dart(Dart),
}

/// The `dart` program of the SDK for a package.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) struct Dart {
    path: PathBuf,
    /// The package's directory, from which the SDK is looked for.
    package: PathBuf,
    /// `[flutter] sdk`, as it was then.
    sdk: Option<String>,
}

/// A program of a package that the project has installed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) struct Package {
    /// The directory, below the root, whose `node_modules` has it.
    at: PathBuf,
    name: &'static str,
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

/// Where a project's packages put their programs.
const BIN: &str = "node_modules/.bin";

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

impl Package {
    /// The nearest one named `name` for a file in `directory`, no higher than `root`, as a script of a
    /// package finds it. `None` where nothing is at its place.
    pub(super) fn of(root: &Path, directory: &Path, name: &'static str) -> Option<Self> {
        let below = Path::new(BIN).join(name);
        let at = above(root, &directory.join("package.json"))
            .find(|at| at.join(&below).symlink_metadata().is_ok())?
            .strip_prefix(root)
            .ok()?
            .to_path_buf();
        Some(Self { at, name })
    }

    /// The program itself for the project at `root`, checked now.
    pub(in crate::app) fn executable(&self, root: &Path) -> Result<Executable, String> {
        of_package(root, &self.path()).map_err(|why| format!("{} is not used: {why}", self.path()))
    }

    /// Its path from the root.
    fn path(&self) -> String {
        let path = self.at.join(BIN).join(self.name);
        path.display().to_string()
    }
}

impl Dart {
    /// The one for the package in `package`, of the project whose real path is `root`; or why there is
    /// none, for a person. `sdk` is `[flutter] sdk`, and `trusted` the roots that the person trusts now.
    pub(super) fn of(
        root: &Path,
        package: &Path,
        sdk: Option<&str>,
        trusted: &[PathBuf],
    ) -> Result<Self, String> {
        let found = Self::found(root, package, sdk, trusted)?;
        Ok(Self {
            path: found.path().to_path_buf(),
            package: package.to_path_buf(),
            sdk: sdk.map(str::to_owned),
        })
    }

    fn found(
        root: &Path,
        package: &Path,
        sdk: Option<&str>,
        trusted: &[PathBuf],
    ) -> Result<Executable, String> {
        if cfg!(not(unix)) {
            return Err("dart is not started for tests on this system yet".into());
        }
        let mut passed = Vec::new();
        let found = Near::at(package, trusted).sdk(sdk, root, &mut passed, find::dart);
        let found = found.map_err(|why| [vec![why], passed].concat().join("; "))?;
        Ok(found.executable)
    }

    /// The program itself for the project at `root`, looked for now, if it is still at the path
    /// that `self` has.
    pub(in crate::app) fn executable(
        &self,
        root: &Path,
        trusted: &[PathBuf],
    ) -> Result<Executable, String> {
        let root = root.canonicalize().map_err(|error| error.to_string())?;
        let now = Self::found(&root, &self.package, self.sdk.as_deref(), trusted)?;
        if now.path() != self.path {
            return Err("the project's Dart is another one now; ask for the tests again".into());
        }
        Ok(now)
    }
}

impl Program {
    /// As a person would type it in a directory `depth` below the root.
    pub(super) fn typed(&self, depth: usize) -> String {
        match self {
            Self::Python(Python::Own) => format!("{}{self}", "../".repeat(depth)),
            Self::Package(Package { at, name }) => {
                let up = depth.saturating_sub(at.components().count());
                format!("{}{BIN}/{name}", "../".repeat(up))
            }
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
            Self::Package(package) => f.write_str(&package.path()),
            Self::Dart(dart) => write!(f, "{}", dart.path.display()),
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
