//! What a start looks at on the disk (ADR 0371), off the UI thread: the program, the open files whose
//! texts were kept, and whether there is an adapter; the directory that an adapter runs in; and the files
//! of a stop's calls.
//!
//! Must not depend on: the editor's state or a process, but for the one that `rust` runs.

use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use oso_core::buffer::BufferId;
use oso_core::buffer::DiskState;
use oso_core::editor::{BuiltFile, ClosedFile};
use oso_dap::answer::{Frame, Frames};
use oso_dap::ask::{Launch, NoSuchName, PythonTarget};
use oso_dap::limits::FRAMES_MAX;
use oso_dap::session::{Calls, Found, Gate, Speaks, Starts};
use oso_platform::privacy::PrivateDir;
use oso_platform::process::{self, Executable};

use super::chosen::{self, Chosen};
use super::find::{self, Adapter};
use super::links;
use super::made::Sources;
use super::place::{self, Place};
use super::program::{self, Named, Program};
use super::python::{PythonRun, Target};
use super::python_terminal::{self, InTerminal};
use super::rust::{self, Formatters};
use super::script;
use super::settings;
use super::sources;
use super::stack::Call;
use super::tool;
use crate::app::runs::TestsOf;
use crate::git::TrustedRoot;
use crate::loader::watch::state_of;

mod beside;
use beside::{Beside, beside};

/// The variables of oso's environment that `lldb-dap` gets beyond the process module's.
const VARIABLES: [&str; 1] = ["DEVELOPER_DIR"];

/// Has Python write no file beside what the adapter loads, as in the toolchain. The program gets it too.
const NO_FILES: (&str, &str) = ("PYTHONDONTWRITEBYTECODE", "1");

/// How delve is told where oso listens for it.
const DELVE: Calls = Calls {
    argument: "--client-addr=unix:",
    dir: None,
};

/// What only debugpy reads, as text. Without the first a value that takes over 3 s to open lets the program's other
/// threads run on while it seems to stand. The second breaks an expression off that a key asked for, after so many
/// seconds, where Python can be.
const DEBUGPY: [(&str, &str); 2] = [
    ("PYDEVD_UNBLOCK_THREADS_ON_VARIABLES_TIMEOUT", "-1"),
    ("PYDEVD_INTERRUPT_THREAD_TIMEOUT", "10"),
];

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
    /// Whether the Python file that is run has its own list of packages.
    pub(super) listed: bool,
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
    pub kind: Kind,
    /// The person's `[debug]`.
    pub settings: chosen::Settings,
}

/// What is known of a program before it is looked at.
pub(super) enum Kind {
    /// A file, which nothing else is known of.
    Program,
    /// Cargo builds it.
    Cargo,
    /// Go builds it, in this directory of oso's.
    Go(PathBuf),
    /// Python runs it: this one, if uv or Poetry said it, else the project's own.
    Python(PythonRun, Option<PathBuf>),
}

impl Kind {
    const fn adapter(&self) -> Adapter {
        match self {
            Self::Program | Self::Cargo => Adapter::Lldb,
            Self::Go(_) => Adapter::Delve,
            Self::Python(..) => Adapter::Debugpy,
        }
    }

    /// Looks at the program `named`, for a project at `root`, `trusted` being the roots that the person trusts now.
    fn look(&self, root: &Path, named: &str, trusted: &[PathBuf]) -> Result<Program, String> {
        match self {
            Self::Program => program::look(root, named),
            Self::Cargo => program::look(root, named).map_err(|why| {
                let outside = why.ends_with(program::OUTSIDE);
                if outside { BUILT_OUTSIDE.into() } else { why }
            }),
            Self::Go(place) => program::look_at_built(place, named),
            Self::Python(run, said) => {
                let python = python(root, trusted, said.as_deref());
                python.and_then(|python| look_at_python_s(root, run, &python))
            }
        }
    }

    /// Whether the Python file that is run in the project at `root` has its own list of packages.
    fn is_listed(&self, root: &Path) -> bool {
        let Self::Python(run, _) = self else {
            return false;
        };
        let Target::File(file) = &run.target else {
            return false;
        };
        let text = program::look_at_file(root, &run.below, file)
            .ok()
            .and_then(|file| {
                let mut text = Vec::new();
                let file = fs::File::open(file.path).ok()?;
                file.take(tool::LIST_BYTES as u64)
                    .read_to_end(&mut text)
                    .ok()?;
                Some(text)
            });
        text.is_some_and(|text| tool::is_listed(&text))
    }
}

/// The Python that runs a program of the project at `root`: the one `said` by a tool, if it is given, else the
/// project's own.
fn python(root: &Path, trusted: &[PathBuf], said: Option<&Path>) -> Result<Executable, String> {
    match said {
        Some(said) => Executable::absolute(said)
            .map_err(|error| format!("The Python that was named cannot be run: {error}")),
        None => find::python(root, trusted),
    }
}

/// Looks at the file that `python` runs by `run` in the project at `root`. Which files a module is, Python alone knows,
/// so for one it is Python itself that is looked at.
fn look_at_python_s(root: &Path, run: &PythonRun, python: &Executable) -> Result<Program, String> {
    match &run.target {
        Target::File(file) => program::look_at_file(root, &run.below, file),
        Target::Module(_) => program::look_at_interpreter(python.path()),
    }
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
    if let (Kind::Go(place), None) = (&wanted.kind, &wanted.program)
        && let Err(why) = place::make(place)
    {
        directory = Err(why);
    }
    let unused = match &directory {
        Ok(directory) if matches!(wanted.kind, Kind::Cargo) => settings::unused(root, directory),
        _ => Vec::new(),
    };
    let by = wanted.kind.adapter();
    Looked {
        start,
        program: (wanted.program.as_deref())
            .map(|named| wanted.kind.look(root, named, &wanted.settings.trusted)),
        directory: directory.map(|_| ()),
        unused,
        listed: wanted.kind.is_listed(root),
        files: (files.into_iter())
            .map(|file| {
                let state = state_of(fs::symlink_metadata(&file.location));
                (file, state)
            })
            .collect(),
        adapter: (by.find(root, &wanted.settings.debug)).map(|found| found.path().to_owned()),
        chosen: wanted.settings.of(root, by),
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
        if wanted.kind.adapter() != Adapter::Lldb {
            return;
        }
        let root = trust.path();
        let runs_in = matches!(wanted.kind, Kind::Cargo)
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
        /// The terminal of oso's that its program is to run in, if it is, and what starts it there.
        terminal: Option<(BufferId, Starts)>,
    },
    /// Go's, with the place that the program was built in.
    Delve(Place),
    /// Python's, with what was typed, the roots that the person trusted then, the Python if a tool said it, and the terminal
    /// that its program is to have, if it is.
    Debugpy(PythonRun, Vec<PathBuf>, Option<PathBuf>, Option<InTerminal>),
}

/// What a program is written in, as far as oso does something else for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Language {
    Rust,
    Go,
    Python,
    Other,
}

impl By {
    pub(super) const fn language(&self) -> Language {
        match self {
            Self::Lldb { is_rust: true, .. } => Language::Rust,
            Self::Lldb { .. } => Language::Other,
            Self::Delve(_) => Language::Go,
            Self::Debugpy(..) => Language::Python,
        }
    }

    /// The terminal that the program is to run in, if it is.
    pub(super) fn terminal(&self) -> Option<BufferId> {
        match self {
            Self::Lldb { terminal, .. } => terminal.as_ref().map(|(terminal, _)| *terminal),
            Self::Debugpy(.., terminal) => terminal.as_ref().map(|terminal| terminal.buffer),
            Self::Delve(_) => None,
        }
    }

    /// Whose tests the program runs, if it runs some.
    pub(super) fn tests(&self) -> TestsOf {
        match self {
            Self::Lldb { .. } => TestsOf::Cargo,
            Self::Delve(_) => TestsOf::Go,
            Self::Debugpy(run, ..) => run.tests().unwrap_or(TestsOf::Pytest),
        }
    }

    const fn adapter(&self) -> Adapter {
        match self {
            Self::Lldb { .. } => Adapter::Lldb,
            Self::Delve(_) => Adapter::Delve,
            Self::Debugpy(..) => Adapter::Debugpy,
        }
    }
}

/// What an adapter is started with for a program.
struct Start {
    launch: Launch,
    args: Vec<OsString>,
    inherit: Vec<String>,
    set: Vec<(&'static str, OsString)>,
    speaks: Speaks,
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
    Box::new(move || {
        let root = trust.path().to_owned();
        let state = oso_platform::privacy::state_dir()
            .ok_or("oso has no directory of its own for the debugger to run in")?;
        let cwd = directory(&state)?;
        let adapter = if chosen.own_adapter {
            find::persons(adapter, &root, by.adapter().setting())?
        } else {
            Executable::absolute(adapter).map_err(|e| e.to_string())?
        };
        let runs_in = program::directory(&root, &named.below)?;
        let as_it_was = |now: &Program| {
            let same = *now == built;
            let why = || format!("{} was written since it was looked at", named.program);
            same.then_some(()).ok_or_else(why)
        };
        let mut runs_by = None;
        let mut start = match &by {
            By::Lldb { rust, is_rust, .. } => {
                let program = program::look(&root, &named.program)?;
                as_it_was(&program)?;
                let start = by_lldb(&program, &named, &runs_in, (rust.as_ref(), &state), &chosen)?;
                // It starts LLDB's Python, which a program with no such lists is not to wait for; and no Rust
                // program says that a value is one.
                if cfg!(target_os = "macos") && !is_rust && links::uses_objc(&program.path) {
                    with_objc_items(start, &state)
                } else {
                    start
                }
            }
            By::Delve(place) => {
                let program = program::look_at_built(place.path(), &named.program)?;
                as_it_was(&program)?;
                let launch = Launch::delve(&program.path, &named.args, &runs_in);
                Start {
                    launch: with_chosen(launch.map_err(no_name)?, &named, &chosen),
                    args: vec!["dap".into()],
                    inherit: inherited(),
                    set: Vec::new(),
                    speaks: Speaks::Calls(DELVE),
                }
            }
            By::Debugpy(run, trusted, said, _) => {
                let python = python(&root, trusted, said.as_deref())?;
                let program = look_at_python_s(&root, run, &python)?;
                as_it_was(&program)?;
                let start = by_debugpy(&program, run, (&python, &runs_in), &chosen)?;
                runs_by = Some(python.path().to_owned());
                match said {
                    Some(python) => in_environment(start, python, &root),
                    None => start,
                }
            }
        };
        let Beside {
            place,
            starts,
            script,
        } = beside(by, &mut start, runs_by, &state)?;
        // Last, as near to the start as can be.
        trust.check()?;
        script
            .as_deref()
            .map_or(Ok(()), python_terminal::unchanged)?;
        Ok(Found {
            adapter,
            args: start.args,
            cwd,
            root,
            inherit: start.inherit,
            set: start.set,
            speaks: start.speaks,
            launch: start.launch,
            starts,
            begun: script.map(|script| -> Box<dyn FnOnce() + Send> {
                Box::new(move || python_terminal::read_by_now(&script))
            }),
            after: place.map(|place| -> Box<dyn FnOnce() + Send> { Box::new(|| place.remove()) }),
        })
    })
}

fn inherited() -> Vec<String> {
    VARIABLES.map(str::to_owned).into()
}

fn no_name(_: NoSuchName) -> String {
    "The program's path is not UTF-8".to_owned()
}

/// `launch` with the variables that the program `named` gets by it.
fn with_chosen(launch: Launch, named: &Named, chosen: &Chosen) -> Launch {
    // Cargo gives it to what it runs, and tests often look for their files by it.
    const PACKAGE: &str = "CARGO_MANIFEST_DIR";
    let package = named.package.as_ref().and_then(|package| package.to_str());
    let launch = chosen.applied(launch, package.map(|_| PACKAGE), |name| {
        std::env::var_os(name)
    });
    match package {
        Some(package) => launch.with_variable(PACKAGE, package),
        None => launch,
    }
}

/// The start of `program` by `lldb-dap`, `rust` being what shows its values, with oso's own directory `state`.
fn by_lldb(
    program: &Program,
    named: &Named,
    runs_in: &Path,
    (rust, state): (Option<&Formatters>, &Path),
    chosen: &Chosen,
) -> Result<Start, String> {
    let launch = Launch::lldb(&program.path, &named.args, runs_in).map_err(no_name)?;
    let mut launch = with_chosen(launch, named, chosen);
    let mut set = Vec::new();
    if let Some(rust) = rust {
        // Looked at again, as without oso's own a wrong variant could be shown.
        let enums = rust::enums(state)?;
        launch = (launch.with_rust(&rust.etc, &enums))
            .map_err(|_| "The debugger cannot be told the formatters' path".to_owned())?;
        set.push((NO_FILES.0, NO_FILES.1.into()));
    }
    Ok(Start {
        launch,
        args: Vec::new(),
        inherit: inherited(),
        set,
        speaks: Speaks::Streams,
    })
}

/// `start`, in which LLDB gives the items of Objective-C's lists their text. Without that they show as addresses, and the
/// program is debugged all the same.
fn with_objc_items(mut start: Start, state: &Path) -> Start {
    let items = script::objc_items(state);
    let launch = items.and_then(|items| {
        let named = start.launch.clone().with_objc_items(&items);
        named.map_err(|_| "LLDB cannot be told its path".to_owned())
    });
    match launch {
        Ok(launch) => {
            start.launch = launch;
            start.set.push((NO_FILES.0, NO_FILES.1.into()));
        }
        Err(why) => log::warn!("the formatter for Objective-C's lists is not used: {why}"),
    }
    start
}

/// The start of what `run` says by debugpy, `program` being its file, with the project's `python`. The variables that
/// the person named go to the adapter, whose environment the program gets.
fn by_debugpy(
    program: &Program,
    run: &PythonRun,
    (python, runs_in): (&Executable, &Path),
    chosen: &Chosen,
) -> Result<Start, String> {
    let target = match &run.target {
        Target::File(_) => PythonTarget::File(&program.path),
        Target::Module(name) => PythonTarget::Module(name),
    };
    let launch = Launch::debugpy((python.path(), &run.flags), target, &run.args, runs_in);
    Ok(Start {
        launch: launch.map_err(no_name)?,
        args: Vec::new(),
        inherit: chosen.inherited(|name| std::env::var_os(name)),
        set: DEBUGPY.map(|(name, value)| (name, value.into())).into(),
        speaks: Speaks::Streams,
    })
}

/// `start`, whose program gets what uv and Poetry give a program, `python` being the one that they said.
fn in_environment(start: Start, python: &Path, root: &Path) -> Start {
    let Some((environment, path)) = environment_of(python, root) else {
        return start;
    };
    let launch = (start.launch)
        .with_variable("VIRTUAL_ENV", &environment)
        .with_variable("PATH", &path);
    Start { launch, ..start }
}

/// The environment that `python` is in, and the `PATH` with that one's programs first, for the project at `root`.
/// `None` for a Python that is in none.
fn environment_of(python: &Path, root: &Path) -> Option<(String, String)> {
    let bin = python.parent()?;
    let environment = bin
        .parent()
        .filter(|dir| dir.join("pyvenv.cfg").is_file())?;
    let path = process::path_from(bin, Some(root)).ok()?;
    Some((environment.to_str()?.to_owned(), path.into_string().ok()?))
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
