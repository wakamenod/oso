//! The program of a row, and which Python, vitest, jest, Dart or Flutter runs a project's tests (ADR 0361,
//! steps 5 and 6).
//!
//! Must not depend on: the editor, or how a process starts. It looks at the disk, so it is called off
//! the UI thread.
//!
//! - A program is one of a few names that `PATH` finds, never one in the project, but for Python, whose
//!   tests the project's own `.venv` runs, or for a worktree with none its main repository's; and for
//!   vitest and jest, which are the project's own in `node_modules/.bin`. A project's own `gradlew` or `mvnw` goes before the
//!   `gradle` or `mvn` of `PATH`. Dart's and Flutter's are of the
//!   SDK which Dart's server is of (`flutter/find.rs`). OCaml's `dune` is that of the project's own switch, if it has one.
//! - The person's own command of `[run]` names its program, on `PATH` or by an absolute path, and never one in
//!   the project.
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
use crate::config::Flutter;
use crate::project::detect_root;

mod carried;

pub(super) use carried::below;

/// What a row runs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) enum Program {
    /// One of oso's own few names, on `PATH`.
    Named(&'static str),
    /// The person's own of `[run]`: a name on `PATH`, or an absolute path.
    Own(String),
    Python(Python),
    Package(Package),
    Wrapper(Wrapper),
    Dart(Dart),
    /// The `dune` of the project's own switch, `_opam`, which gets that switch's programs first in its `PATH`
    /// (ADR 0378).
    Dune,
}

/// Which program of an SDK runs a package's tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) enum SdkTool {
    Dart,
    /// `flutter`, a script. After an upgrade of the SDK it builds its own tool first, over the network.
    Flutter,
}

/// The `dart` or `flutter` program of the SDK for a package.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) struct Dart {
    path: PathBuf,
    /// The package's directory, from which the SDK is looked for.
    package: PathBuf,
    tool: SdkTool,
    /// `[flutter] sdk` and `env`, as they were then.
    sdk: Option<String>,
    env: Vec<String>,
}

/// A program of a package that the project has installed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) struct Package {
    /// The directory, below the root, whose `node_modules` has it.
    at: PathBuf,
    name: &'static str,
}

/// The script by which a project brings its own build tool: `gradlew` or `mvnw`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) struct Wrapper {
    /// The directory, below the root, that has it.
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
    pub(in crate::app) fn of(root: &Path, trusted: &[PathBuf]) -> Result<Self, String> {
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

impl Wrapper {
    /// The nearest one named `name` in `directory` or above it, no higher than `root`. `None` where nothing
    /// is at its place.
    pub(super) fn of(root: &Path, directory: &Path, name: &'static str) -> Option<Self> {
        let at = above(root, &directory.join(name))
            .find(|at| at.join(name).symlink_metadata().is_ok())?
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
        self.at.join(self.name).display().to_string()
    }
}

impl Dart {
    /// The one for the package in `package`, of the project whose real path is `root`; or why there is
    /// none, for a person. `flutter` is `[flutter]`, and `trusted` the roots that the person trusts now.
    pub(super) fn of(
        root: &Path,
        package: &Path,
        tool: SdkTool,
        (flutter, trusted): (&Flutter, &[PathBuf]),
    ) -> Result<Self, String> {
        let found = Self::found(root, package, tool, (flutter.sdk.as_deref(), trusted))?;
        Ok(Self {
            path: found.path().to_path_buf(),
            package: package.to_path_buf(),
            tool,
            sdk: flutter.sdk.clone(),
            env: flutter.env.clone(),
        })
    }

    fn found(
        root: &Path,
        package: &Path,
        tool: SdkTool,
        (sdk, trusted): (Option<&str>, &[PathBuf]),
    ) -> Result<Executable, String> {
        if cfg!(not(unix)) {
            return Err("the SDK is not started for tests on this system yet".into());
        }
        let wanted = match tool {
            SdkTool::Dart => find::dart,
            SdkTool::Flutter => find::flutter,
        };
        let mut passed = Vec::new();
        let found = Near::at(package, trusted).sdk(sdk, root, &mut passed, wanted);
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
        let sdk = self.sdk.as_deref();
        let now = Self::found(&root, &self.package, self.tool, (sdk, trusted))?;
        if now.path() != self.path {
            return Err("the project's SDK is another one now; ask for the tests again".into());
        }
        Ok(now)
    }

    /// The variables that it gets besides those of any command: where packages are kept, and come from.
    /// `flutter` also gets where its SDK's parts come from, and those that `[flutter] env` names.
    fn variables(&self) -> Vec<String> {
        let mut names = ["PUB_CACHE", "PUB_HOSTED_URL"].map(str::to_owned).to_vec();
        if self.tool == SdkTool::Flutter {
            names.push("FLUTTER_STORAGE_BASE_URL".to_owned());
            names.extend(self.env.iter().cloned());
        }
        names
    }
}

/// The programs that are also looked for in `~/.local/bin`, where their own installers put them. uv's tells only
/// `.zshrc` of that place, which no shell reads for an app that the Dock starts.
const IN_HOME: [&str; 2] = ["uv", "poetry"];

/// The program `name` on `PATH`, else for a few in `~/.local/bin`, never one in the project at `root`.
pub(in crate::app) fn installed(name: &str, root: &Path) -> Result<Executable, String> {
    let home = oso_platform::privacy::home();
    match Executable::from_path(name, Some(root)) {
        Err(_) if IN_HOME.contains(&name) => in_home(name, root, home.as_deref()),
        found => found.map_err(|error| error.to_string()),
    }
}

/// The program `name` in `~/.local/bin` of `home`.
fn in_home(name: &str, root: &Path, home: Option<&Path>) -> Result<Executable, String> {
    let there = home.map(|home| home.join(".local/bin").join(name));
    (there.and_then(|path| Executable::absolute(path).ok()))
        .and_then(|program| outside(program, root).ok())
        .ok_or_else(|| {
            format!("{name} is not on PATH, leaving out the project, nor in ~/.local/bin")
        })
}

/// `program`, which the person's configuration names, unless it is in the project at `root`, by its path or
/// by where a link leads.
pub(in crate::app) fn outside(program: Executable, root: &Path) -> Result<Executable, String> {
    let real = |path: &Path| path.canonicalize().map_err(|error| error.to_string());
    let (at, root_at) = (real(program.path())?, real(root)?);
    if program.path().starts_with(root) || at.starts_with(root_at) {
        return Err(format!(
            "{} is in the project; [run] takes one outside it",
            program.path().display()
        ));
    }
    Ok(program)
}

impl Program {
    /// As a person would type it in a directory `depth` below the root.
    pub(super) fn typed(&self, depth: usize) -> String {
        match self {
            Self::Python(Python::Own) | Self::Dune => format!("{}{self}", "../".repeat(depth)),
            Self::Package(Package { at, name }) => {
                let up = depth.saturating_sub(at.components().count());
                format!("{}{BIN}/{name}", "../".repeat(up))
            }
            Self::Wrapper(Wrapper { at, name }) => {
                match depth.saturating_sub(at.components().count()) {
                    0 => format!("./{name}"),
                    up => format!("{}{name}", "../".repeat(up)),
                }
            }
            _ => self.to_string(),
        }
    }

    /// The variables that it gets besides those of any command, by name.
    pub(in crate::app) fn variables(&self) -> Vec<String> {
        match self {
            Self::Dart(dart) => dart.variables(),
            // Which Java runs it, and where it keeps what it gets.
            Self::Wrapper(Wrapper {
                name: "gradlew", ..
            })
            | Self::Named("gradle") => ["JAVA_HOME", "GRADLE_USER_HOME"]
                .map(str::to_owned)
                .to_vec(),
            Self::Wrapper(Wrapper { name: "mvnw", .. }) | Self::Named("mvn") => {
                ["JAVA_HOME", "MAVEN_USER_HOME"].map(str::to_owned).to_vec()
            }
            // Where uv keeps what it fetched, its Pythons and a project's environment.
            Self::Named("uv") => [
                "UV_CACHE_DIR",
                "UV_PYTHON_INSTALL_DIR",
                "UV_PROJECT_ENVIRONMENT",
                "XDG_CACHE_HOME",
                "XDG_CONFIG_HOME",
                "XDG_DATA_HOME",
            ]
            .map(str::to_owned)
            .to_vec(),
            Self::Named("poetry") => [
                "POETRY_CACHE_DIR",
                "POETRY_CONFIG_DIR",
                "POETRY_DATA_DIR",
                "POETRY_VIRTUALENVS_IN_PROJECT",
                "POETRY_VIRTUALENVS_PATH",
                "XDG_CACHE_HOME",
                "XDG_CONFIG_HOME",
                "XDG_DATA_HOME",
            ]
            .map(str::to_owned)
            .to_vec(),
            // Where dune keeps what it built before, and the person's own settings of it.
            Self::Dune | Self::Named("dune") => ["XDG_CACHE_HOME", "XDG_CONFIG_HOME"]
                .map(str::to_owned)
                .to_vec(),
            _ => Vec::new(),
        }
    }
}

impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => f.write_str(name),
            Self::Own(program) => f.write_str(program),
            Self::Python(Python::Own) => f.write_str(".venv/bin/python"),
            Self::Python(Python::Main(main)) => {
                write!(f, "{}", main.join(".venv/bin/python").display())
            }
            Self::Python(Python::OnPath) => f.write_str(PYTHON),
            Self::Package(package) => f.write_str(&package.path()),
            Self::Wrapper(wrapper) => f.write_str(&wrapper.path()),
            Self::Dart(dart) => write!(f, "{}", dart.path.display()),
            Self::Dune => f.write_str("_opam/bin/dune"),
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
