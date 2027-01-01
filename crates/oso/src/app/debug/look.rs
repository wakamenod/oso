//! What a start looks at on the disk (ADR 0371), off the UI thread: the program, the open files whose
//! texts were kept, and whether there is an adapter; the directory that an adapter runs in; and the files
//! of a stop's calls.
//!
//! Must not depend on: the editor's state or a process, but for the one that `rust` runs.

use std::fs;
use std::path::{Path, PathBuf};

use oso_core::buffer::DiskState;
use oso_core::editor::{BuiltFile, ClosedFile};
use oso_dap::answer::{Frame, Frames};
use oso_dap::ask::Launch;
use oso_dap::limits::FRAMES_MAX;
use oso_dap::session::{Calls, Found, Gate, Speaks};
use oso_platform::privacy::PrivateDir;
use oso_platform::process::Executable;

use super::chosen::{self, Chosen};
use super::find;
use super::made::Sources;
use super::place::{self, Place};
use super::program::{self, Named, Program};
use super::rust::{self, Formatters};
use super::settings;
use super::sources;
use super::stack::Call;
use crate::git::TrustedRoot;
use crate::loader::watch::state_of;

/// The variables of oso's environment that `lldb-dap` gets beyond the process module's.
const VARIABLES: [&str; 1] = ["DEVELOPER_DIR"];

/// Has Python write no file beside what the adapter loads, as in the toolchain. The program gets it too.
const NO_FILES: (&str, &str) = ("PYTHONDONTWRITEBYTECODE", "1");

/// How delve is told where oso listens for it.
const DELVE: Calls = Calls {
    argument: "--client-addr=unix:",
    dir: None,
};

/// Said of a program that cargo put where none is debugged.
const BUILT_OUTSIDE: &str = "Not debugged: cargo builds outside the project \
     (CARGO_TARGET_DIR or build.target-dir)";

/// A look, for the start of this number.
#[derive(Debug)]
pub struct Looked {
    pub(super) start: u64,
    /// The program, or why it cannot be debugged, for a person; `None` before cargo told which it is.
    pub(super) program: Option<Result<Program, String>>,
    /// Whether it can run where it is to, or why not, for a person.
    pub(super) directory: Result<(), String>,
    /// What is not used of the project's settings of cargo, a line each, for a person.
    pub(super) unused: Vec<String>,
    /// Each file whose text was kept, as it is on disk.
    pub(super) files: Vec<(BuiltFile, DiskState)>,
    /// Where the adapter is, or that there is none, for a person.
    pub(super) adapter: Result<PathBuf, String>,
    /// What the person's `[debug]` says for the project.
    pub(super) chosen: Chosen,
    /// What shows a Rust program's values, or why nothing does, for a person; `None` before the look that
    /// a start follows, and for another program.
    pub(super) rust: Option<Result<Formatters, String>>,
}

/// What a look is to look at.
pub(super) struct Wanted {
    /// The program, once it is known.
    pub program: Option<String>,
    /// Where it runs, from the root.
    pub below: String,
    /// Whether cargo builds it.
    pub by_cargo: bool,
    /// The directory of oso's that Go builds it in, if Go does.
    pub place: Option<PathBuf>,
    /// The person's `[debug]`.
    pub settings: chosen::Settings,
}

/// Looks at the program `wanted` of the project at `root`, reads the lines of `closed`, and looks at them and at
/// `files`, for the start `start`.
pub(super) fn look(
    start: u64,
    root: &Path,
    wanted: &Wanted,
    mut files: Vec<BuiltFile>,
    closed: Vec<ClosedFile>,
) -> Looked {
    files.extend(sources::read(root, closed));
    let mut directory = program::directory(root, &wanted.below);
    // Before the build: after it the program is known, and is there.
    if let Some(place) = wanted.place.as_deref().filter(|_| wanted.program.is_none())
        && let Err(why) = place::make(place)
    {
        directory = Err(why);
    }
    let unused = match &directory {
        Ok(directory) if wanted.by_cargo => settings::unused(root, directory),
        _ => Vec::new(),
    };
    Looked {
        start,
        program: (wanted.program.as_deref()).map(|named| {
            let looked = match &wanted.place {
                Some(place) => program::look_at_built(place, named),
                None => program::look(root, named),
            };
            looked.map_err(|why| {
                let of_cargo = wanted.by_cargo && why.ends_with(program::OUTSIDE);
                if of_cargo { BUILT_OUTSIDE.into() } else { why }
            })
        }),
        directory: directory.map(|_| ()),
        unused,
        files: (files.into_iter())
            .map(|file| {
                let state = state_of(fs::symlink_metadata(&file.location));
                (file, state)
            })
            .collect(),
        adapter: match wanted.place {
            Some(_) => find::delve(root, &wanted.settings.debug.dlv),
            None => find::adapter(root, &wanted.settings.debug.lldb_dap),
        }
        .map(|found| found.path().to_owned()),
        chosen: wanted.settings.of(root, wanted.place.is_some()),
        rust: None,
    }
}

impl Looked {
    /// Finds what shows the values of the program if it is a Rust one, for the project `trust` stands for.
    /// `env` names the variables that a build gets.
    pub(super) fn find_formatters(&mut self, trust: &TrustedRoot, wanted: &Wanted, env: &[String]) {
        let Some(Ok(program)) = &self.program else {
            return;
        };
        if wanted.place.is_some() {
            return;
        }
        let root = trust.path();
        let runs_in = (wanted.by_cargo)
            .then(|| program::directory(root, &wanted.below).ok())
            .flatten();
        self.rust = rust::place(root, runs_in.as_deref(), &program.path).map(|place| {
            let state = oso_platform::privacy::state_dir();
            rust::formatters(trust, &place, env, state.as_deref())
        });
    }
}

/// The files of a look, as [`super::made`] compares them.
pub(super) fn sources(files: &[(BuiltFile, DiskState)]) -> Sources {
    (files.iter())
        .map(|(file, state)| {
            let stamp = match state {
                DiskState::File(stamp) => Some(*stamp),
                DiskState::Gone | DiskState::NotAFile | DiskState::Unknown => None,
            };
            (file.location.clone(), stamp)
        })
        .collect()
}

/// The empty private directory under `state`, oso's own, that an adapter runs in: made if it is not
/// there, and refused if it is a link, another's or holds anything. Nothing in it is ever deleted.
///
/// # Errors
///
/// Why it cannot be used, for a person.
pub(super) fn directory(state: &Path) -> Result<PathBuf, String> {
    let dir = PrivateDir::open(state.join("debug").join("empty"))
        .map_err(|error| format!("The debugger's directory cannot be used: {error}"))?;
    let path = dir.path().to_path_buf();
    match fs::read_dir(&path).map(|mut entries| entries.next().is_none()) {
        Ok(true) => Ok(path),
        _ => Err(format!("{} should be empty and is not", path.display())),
    }
}

/// Which adapter starts a program, and what goes with it.
pub(super) enum By {
    Lldb {
        /// What shows a Rust program's values.
        rust: Option<Formatters>,
        is_rust: bool,
    },
    /// Go's, with the place that the program was built in.
    Delve(Place),
}

/// What is looked at just before the adapter starts, on the session's thread. `by` says which adapter it is and
/// what goes with it, and `chosen` is what the person's `[debug]` says.
pub(super) fn gate(
    trust: TrustedRoot,
    named: Named,
    built: Program,
    (adapter, by): (PathBuf, By),
    chosen: Chosen,
) -> Gate {
    let (rust, place) = match by {
        By::Lldb { rust, .. } => (rust, None),
        By::Delve(place) => (None, Some(place)),
    };
    Box::new(move || {
        let root = trust.path().to_owned();
        let state = oso_platform::privacy::state_dir()
            .ok_or("oso has no directory of its own for the debugger to run in")?;
        let cwd = directory(&state)?;
        let adapter = if chosen.own_adapter {
            find::persons(
                adapter,
                &root,
                if place.is_some() { "dlv" } else { "lldb-dap" },
            )?
        } else {
            Executable::absolute(adapter).map_err(|e| e.to_string())?
        };
        let program = match &place {
            Some(place) => program::look_at_built(place.path(), &named.program)?,
            None => program::look(&root, &named.program)?,
        };
        if program != built {
            return Err(format!(
                "{} was written since it was looked at",
                named.program
            ));
        }
        let runs_in = program::directory(&root, &named.below)?;
        let start = if place.is_some() {
            Launch::delve
        } else {
            Launch::lldb
        };
        let mut launch = start(&program.path, &named.args, &runs_in)
            .map_err(|_| "The program's path is not UTF-8".to_owned())?;
        // Cargo gives it to what it runs, and tests often look for their files by it.
        const PACKAGE: &str = "CARGO_MANIFEST_DIR";
        let package = named.package.as_ref().and_then(|package| package.to_str());
        launch = chosen.applied(launch, package.map(|_| PACKAGE), |name| {
            std::env::var_os(name)
        });
        if let Some(package) = package {
            launch = launch.with_variable(PACKAGE, package);
        }
        let mut set = Vec::new();
        if let Some(rust) = rust {
            // Looked at again, as without oso's own a wrong variant could be shown.
            let enums = rust::enums(&state)?;
            launch = (launch.with_rust(&rust.etc, &enums))
                .map_err(|_| "The debugger cannot be told the formatters' path".to_owned())?;
            set.push(NO_FILES);
        }
        let (args, speaks) = match place {
            Some(_) => (vec!["dap".into()], Speaks::Calls(DELVE)),
            None => (Vec::new(), Speaks::Streams),
        };
        // Last, as near to the start as can be.
        trust.check()?;
        Ok(Found {
            adapter,
            args,
            cwd,
            root,
            inherit: VARIABLES.map(str::to_owned).into(),
            set,
            speaks,
            launch,
            after: place.map(|place| -> Box<dyn FnOnce() + Send> { Box::new(|| place.remove()) }),
        })
    })
}

/// The call that `frame` is, for the project at `root`. It looks at the disk.
pub(super) fn call(root: &Path, frame: Frame) -> Call {
    let place = frame.path.zip(frame.row);
    let inside = (place.as_ref()).and_then(|(path, row)| Some((within(root, path)?, *row)));
    let is_inside = inside.is_some();
    let source = place.as_ref().map(|(path, _)| path.clone());
    Call {
        source,
        name: frame.name,
        frame: frame.id,
        place: inside.or(place).map(|(path, row)| (path, row as usize)),
        inside: is_inside,
    }
}

/// Whether there are calls after `of`, which are those from `from` on: what the debugger says, or that as
/// many came as are asked for at once.
pub(super) fn has_more(from: u32, of: &Frames) -> bool {
    match of.total {
        Some(total) => from as usize + of.frames.len() < total as usize && !of.frames.is_empty(),
        None => of.frames.len() >= FRAMES_MAX,
    }
}

/// Where the regular file `path` is, links followed, if it is under `root`. It looks at the disk.
fn within(root: &Path, path: &Path) -> Option<PathBuf> {
    let root = fs::canonicalize(root).ok()?;
    let path = fs::canonicalize(path).ok()?;
    (path.starts_with(&root) && path.is_file()).then_some(path)
}

#[cfg(all(test, unix))]
mod tests;
