//! Which adapter a debugging session starts (ADR 0371): the `lldb-dap` that the person's `[debug]` names, else the
//! first there is of the developer directory chosen, the Command Line Tools and `PATH`. For Go the `dlv` that
//! it names, else that of `PATH`, else that of Go's directory for programs. For Python `debugpy-adapter` in the same
//! way, the last place being `~/.local/bin`.
//!
//! Must not depend on: the editor's state, or a process: nothing is run to find one.
//!
//! - `PATH` is read without the project and the current directory, so no file of a project is one.
//! - One that `[debug]` names lies outside the project, links followed. If it cannot be taken, no other is.
//! - An end-to-end flow's stand-in, in a dev build, is the only one looked at: no flow comes to a real one.

use std::path::{Path, PathBuf};

use oso_platform::process::Executable;

use crate::app::runs::program::{PYTHON, Python};
use crate::app::servers::go_bin;
use crate::config::{DebugSettings, OwnAdapter, expand};

/// The adapter's name, in a directory of programs.
const NAME: &str = "lldb-dap";
const DELVE: &str = "dlv";
const DEBUGPY: &str = "debugpy-adapter";

/// The adapters that oso knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Adapter {
    Lldb,
    Delve,
    Debugpy,
}

impl Adapter {
    /// Its name in `[debug]`.
    pub(super) const fn setting(self) -> &'static str {
        match self {
            Self::Lldb => NAME,
            Self::Delve => DELVE,
            Self::Debugpy => "debugpy",
        }
    }

    /// What `debug`, the person's `[debug]`, says of it.
    pub(super) const fn own(self, debug: &DebugSettings) -> &OwnAdapter {
        match self {
            Self::Lldb => &debug.lldb_dap,
            Self::Delve => &debug.dlv,
            Self::Debugpy => &debug.debugpy,
        }
    }

    /// The one for a project at `root`.
    ///
    /// # Errors
    ///
    /// For a person, if there is none.
    pub(super) fn find(self, root: &Path, debug: &DebugSettings) -> Result<Executable, String> {
        let find = match self {
            Self::Lldb => adapter,
            Self::Delve => delve,
            Self::Debugpy => debugpy,
        };
        find(root, self.own(debug))
    }
}

/// The adapter for a project at `root`, `own` being what `[debug]` says.
///
/// # Errors
///
/// For a person, if there is none.
pub(super) fn adapter(root: &Path, own: &OwnAdapter) -> Result<Executable, String> {
    if let Some(own) = own_adapter(root, own, NAME)? {
        return Ok(own);
    }
    let on_path = || Executable::from_path(NAME, Some(root)).ok();
    find(stand_in(Adapter::Lldb).as_deref(), &places(), on_path).ok_or_else(none)
}

/// Delve for a project at `root`, `own` being what `[debug]` says.
///
/// # Errors
///
/// For a person, if there is none.
pub(super) fn delve(root: &Path, own: &OwnAdapter) -> Result<Executable, String> {
    if let Some(own) = own_adapter(root, own, DELVE)? {
        return Ok(own);
    }
    installed(root, (Adapter::Delve, DELVE), go_bin()).ok_or_else(|| {
        "There is no dlv, Go's debugger: go install github.com/go-delve/delve/cmd/dlv@latest".into()
    })
}

/// Python's adapter for a project at `root`, `own` being what `[debug]` says. One that the project's own
/// environment has is not taken, as no adapter is a file of a project.
///
/// # Errors
///
/// For a person, if there is none.
pub(super) fn debugpy(root: &Path, own: &OwnAdapter) -> Result<Executable, String> {
    if let Some(own) = own_adapter(root, own, Adapter::Debugpy.setting())? {
        return Ok(own);
    }
    let place = oso_platform::privacy::home().map(|home| home.join(".local/bin"));
    installed(root, (Adapter::Debugpy, DEBUGPY), place).ok_or_else(|| {
        "There is no debugpy-adapter, Python's debugger: pipx install debugpy, or uv tool install debugpy"
            .into()
    })
}

/// The Python that runs the programs of the project at `root`, `trusted` being the roots that the person trusts now:
/// the project's own as for its tests, else `python3` on `PATH`.
///
/// # Errors
///
/// For a person, if there is none, or the project's own may not run.
pub(super) fn python(root: &Path, trusted: &[PathBuf]) -> Result<Executable, String> {
    match Python::of(root, trusted)?.executable(root, trusted)? {
        Some(own) => Ok(own),
        None => Executable::from_path(PYTHON, Some(root)).map_err(|error| error.to_string()),
    }
}

/// The `adapter`, called `name`, that the person installed: a flow's stand-in if there is one, else the one of
/// `PATH` without the project at `root`, else the one in `place` if that lies outside the project.
fn installed(
    root: &Path,
    (adapter, name): (Adapter, &str),
    place: Option<PathBuf>,
) -> Option<Executable> {
    if let Some(only) = stand_in(adapter) {
        return Executable::absolute(only).ok();
    }
    let in_place = || {
        let program = place?.join(name);
        lies_outside(&program, root).then(|| Executable::absolute(program).ok())?
    };
    (Executable::from_path(name, Some(root)).ok()).or_else(in_place)
}

/// The adapter `name` that the person's `[debug]` names, if it names one.
fn own_adapter(root: &Path, own: &OwnAdapter, name: &str) -> Result<Option<Executable>, String> {
    match own {
        OwnAdapter::Found => Ok(None),
        OwnAdapter::At(named) => {
            let home = oso_platform::privacy::home();
            let path = expand(named, home.as_deref())
                .ok_or_else(|| format!("There is no home directory for [debug] {name}"))?;
            persons(path, root, name).map(Some)
        }
        OwnAdapter::Mistake => Err(format!(
            "Nothing is debugged: [debug] {name} in config.toml has a mistake"
        )),
    }
}

/// The person's own adapter `name` at `path`, for a project at `root`.
///
/// # Errors
///
/// For a person, if it is no file that can be run, or lies in the project.
pub(super) fn persons(path: PathBuf, root: &Path, name: &str) -> Result<Executable, String> {
    let said = |why: &str| {
        let path = oso_dap::limits::shown(&path.display().to_string(), 1024);
        format!("[debug] {name} {why}: {path}")
    };
    path.canonicalize().map_err(|_| said("is not there"))?;
    if !lies_outside(&path, root) {
        return Err(said("lies in the project, and oso starts none from there"));
    }
    Executable::absolute(&path).map_err(|_| said("is no file that can be run"))
}

/// Whether the program at `path` lies outside the project at `root`, and so does the directory that names it: a
/// link in the project can be written by what runs there, wherever it leads now.
fn lies_outside(path: &Path, root: &Path) -> bool {
    let (Ok(place), Ok(root)) = (path.canonicalize(), root.canonicalize()) else {
        return false;
    };
    let link = path.parent().and_then(|parent| parent.canonicalize().ok());
    !place.starts_with(&root) && link.is_some_and(|link| !link.starts_with(&root))
}

/// The adapter: `only` if it is given, else the first of `places`, else the one `on_path`.
fn find(
    only: Option<&Path>,
    places: &[PathBuf],
    on_path: impl FnOnce() -> Option<Executable>,
) -> Option<Executable> {
    match only {
        Some(only) => Executable::absolute(only).ok(),
        None => first(places).or_else(on_path),
    }
}

/// A flow's stand-in for `adapter`, which a variable names on every system, as an instance cannot be given a
/// `PATH`. The names stand here alone, so that no release has them.
#[cfg(feature = "dev")]
fn stand_in(adapter: Adapter) -> Option<PathBuf> {
    let variable = match adapter {
        Adapter::Lldb => "OSO_DEV_LLDB_DAP",
        Adapter::Delve => "OSO_DEV_DLV",
        Adapter::Debugpy => "OSO_DEV_DEBUGPY",
    };
    std::env::var_os(variable).map(PathBuf::from)
}

#[cfg(not(feature = "dev"))]
fn stand_in(_: Adapter) -> Option<PathBuf> {
    None
}

/// Where the system keeps one, the likelier first.
#[cfg(target_os = "macos")]
fn places() -> Vec<PathBuf> {
    const TOOLS: &str = "/Library/Developer/CommandLineTools";
    (crate::app::servers::developer_dir().into_iter())
        .chain([PathBuf::from(TOOLS)])
        .map(|dir| dir.join("usr/bin").join(NAME))
        .collect()
}

#[cfg(not(target_os = "macos"))]
fn places() -> Vec<PathBuf> {
    Vec::new()
}

/// The first of `places` that can be run.
fn first(places: &[PathBuf]) -> Option<Executable> {
    (places.iter()).find_map(|place| Executable::absolute(place).ok())
}

fn none() -> String {
    let how = if cfg!(target_os = "macos") {
        "install Xcode or its Command Line Tools"
    } else {
        "install LLDB"
    };
    format!("There is no {NAME}: {how}")
}

#[cfg(all(test, unix))]
mod tests;
