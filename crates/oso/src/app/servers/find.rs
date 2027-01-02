//! Finding a language server's program (ADR 0138, Which servers, A server inside the project and
//! Windows), on the server's thread before each start, after the trust check: first the program a
//! file under the root picks, when it is there, and nothing else (ADR 0138, as amended 2026-12-22);
//! else the programs inside the project the entry names, each judged by its metadata alone; then an
//! absolute path as it is, or a name on `PATH` without the project; then Cargo's or Go's `bin`
//! directory, or `~/.local/bin`, found from oso's own environment and home, never from the project. A command whose
//! package, as its metadata tells, holds the same file gives way to the program the file picks, on
//! `PATH`. On Windows only an `.exe` starts. Then the programs the server runs itself, found on
//! `PATH` the same way and named in its settings, and whether a file it takes its flags from is
//! under the root (ADR 0192). The system's shim of Xcode's server is no program without a toolchain
//! (ADR 0346).
//!
//! Must not depend on: the UI thread or the editor; this looks at the file system, reading no
//! file's contents.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use oso_platform::privacy::Writers;
use oso_platform::process::Executable;
use serde_json::{Map, Value};

use crate::config::{AlsoIn, Helper, InProject, WhenThere};

mod dune;
mod switch;
mod venv;
mod xcode;

pub(super) use dune::dune_root;
pub(in crate::app) use switch::{has_switch, of_switch};
pub(super) use venv::main_venv;
pub(in crate::app) use venv::{has_venv, interpreter, of_package};
#[cfg(target_os = "macos")]
pub(in crate::app) use xcode::developer_dir;
pub(super) use xcode::unserved;

/// What an entry says of where its program is.
#[derive(Debug, Clone)]
pub(super) struct Where {
    pub(super) in_project: Vec<InProject>,
    pub(super) when_there: Option<WhenThere>,
    /// The program and its arguments, after those inside the project.
    pub(super) command: Vec<String>,
    pub(super) also_in: AlsoIn,
    /// The program may be the system's shim of Xcode's (ADR 0346).
    pub(super) xcode: bool,
}

/// The program `how` names for the project at `root`, with its arguments, or why there is
/// none, for a person. Each program inside the project passed over says why in `passed`.
pub(super) fn program(
    how: &Where,
    root: &Path,
    passed: &mut Vec<String>,
) -> Result<(Executable, Vec<OsString>), String> {
    if let Some(there) = &how.when_there
        && fs::symlink_metadata(root.join(there.file)).is_ok()
    {
        return picked(there, root, passed);
    }
    for choice in &how.in_project {
        match in_project(choice, root) {
            Ok(executable) => {
                let args = choice.args.iter().map(OsString::from).collect();
                return Ok((executable, args));
            }
            Err(why) => passed.push(why),
        }
    }
    let Some((name, args)) = how.command.split_first() else {
        return Err("no command".into());
    };
    let found = if Path::new(name).is_absolute() {
        Executable::absolute(name).map_err(|error| error.to_string())
    } else {
        Executable::from_path(name, Some(root)).or_else(|_| also_in(name, how.also_in, root))
    }?;
    only_exe(&found)?;
    if how.xcode
        && let Some(why) = xcode::no_toolchain(found.path())
    {
        return Err(why);
    }
    if let Some(there) = &how.when_there
        && in_package(found.path(), there.in_package)
    {
        return instead(there, &found, root);
    }
    Ok((found, args.iter().map(OsString::from).collect()))
}

/// Whether the program at `path`, its links followed, is `<package>/bin/<name>` with
/// `<package>/<file>` there: an npm package's program, as npm and Homebrew install one. A
/// program laid out otherwise, such as a version manager's shim, is not told.
fn in_package(path: &Path, file: &str) -> bool {
    let Ok(real) = fs::canonicalize(path) else {
        return false;
    };
    real.parent()
        .filter(|bin| bin.file_name().is_some_and(|name| name == "bin"))
        .and_then(Path::parent)
        .is_some_and(|package| fs::symlink_metadata(package.join(file)).is_ok())
}

/// The program `there` picks on `PATH` in place of `command`, whose package holds the file
/// that says it cannot serve; or why there is none (ADR 0138, as amended 2026-12-22).
fn instead(
    there: &WhenThere,
    command: &Executable,
    root: &Path,
) -> Result<(Executable, Vec<OsString>), String> {
    let program = there.program;
    let found = Executable::from_path(program, Some(root)).map_err(|_| {
        format!(
            "{} ({}), and {program} is not installed (looked on PATH)",
            there.means_in_package,
            command.path().display()
        )
    })?;
    only_exe(&found)?;
    Ok((found, there.args.iter().map(OsString::from).collect()))
}

/// The program `there` picks, its file being there: the project's, else the one on `PATH`, once
/// the file passes the checks, as the program will read it; or why there is none, saying what
/// the file means (ADR 0138, as amended 2026-12-22).
fn picked(
    there: &WhenThere,
    root: &Path,
    passed: &mut Vec<String>,
) -> Result<(Executable, Vec<OsString>), String> {
    let (file, means) = (there.file, there.means);
    let args = || there.args.iter().map(OsString::from).collect();
    if cfg!(not(unix)) {
        return Err(format!(
            "{means}: no server is run for it on this system yet"
        ));
    }
    fs::canonicalize(root)
        .map_err(|_| "the root cannot be read".to_owned())
        .and_then(|root| judge(&root, file, Kind::File))
        .map_err(|why| format!("{means}, and its {file} is not used: {why}"))?;
    let choice = InProject {
        dir: "node_modules/.bin",
        program: there.program,
        args: there.args,
        dir_first: false,
    };
    match in_project(&choice, root) {
        Ok(executable) => return Ok((executable, args())),
        Err(why) => passed.push(why),
    }
    let program = there.program;
    let found = Executable::from_path(program, Some(root)).map_err(|_| {
        format!("{means}, and {program} is not installed (looked in node_modules/.bin and on PATH)")
    })?;
    only_exe(&found)?;
    Ok((found, args()))
}

/// `name` in the directory `also` names, or that it is not installed, saying where it looked.
fn also_in(name: &str, also: AlsoIn, root: &Path) -> Result<Executable, String> {
    let dir = match also {
        AlsoIn::Nowhere => None,
        AlsoIn::CargoBin => cargo_bin(),
        AlsoIn::GoBin => go_bin(),
        AlsoIn::LocalBin => local_bin(),
        AlsoIn::DotnetTools => dotnet_tools(),
    };
    // Never the project's own, nor the current directory's, as `PATH` leaves them out: a
    // shell started there may set `GOBIN` or `CARGO_HOME` to one.
    let dir = dir.filter(|dir| {
        !inside(dir, root) && !env::current_dir().is_ok_and(|current| inside(dir, &current))
    });
    match dir {
        Some(dir) => Executable::absolute(dir.join(exe(name))).map_err(|_| {
            format!(
                "{name} is not installed (looked on PATH and in {})",
                dir.display()
            )
        }),
        None => Err(format!("{name} is not installed (looked on PATH)")),
    }
}

/// The program `choice` names in its directory of the project, if it may run: a link is followed, and where it leads is a regular file under the root, owned by this user, that no one
/// else can change, nor any directory or link on the way. Never on Windows yet, where no owner or
/// access list is read: npm's programs there are `.cmd` files anyway (ADR 0138, Windows).
fn in_project(choice: &InProject, root: &Path) -> Result<Executable, String> {
    let named = format!("{}/{}", choice.dir, choice.program);
    let not = |why: &str| format!("the project's {named} is not used: {why}");
    if cfg!(not(unix)) {
        return Err(not(
            "a program inside the project is not run on this system yet",
        ));
    }
    let root = fs::canonicalize(root).map_err(|_| not("the root cannot be read"))?;
    if choice.dir_first {
        return switch::server(choice, &root).map_err(|why| not(&why));
    }
    let target = judge(&root, &named, Kind::File).map_err(|why| not(&why))?;
    let found = Executable::absolute(&target).map_err(|error| not(&error.to_string()))?;
    only_exe(&found).map_err(|why| not(&why))?;
    Ok(found)
}

/// What is looked for in a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    File,
    Directory,
}

/// Where `relative`, under the canonical `root`, leads, if it may be used: links followed, a
/// regular file or a directory, as `kind` says, under the root, this user's, that no one else can
/// change, nor any directory or link on the way to it (ADR 0108's check); what a check finds
/// otherwise, for a person.
fn judge(root: &Path, relative: &str, kind: Kind) -> Result<PathBuf, String> {
    let path = root.join(relative);
    let target = fs::canonicalize(&path).map_err(|_| "it is not there".to_owned())?;
    if !target.starts_with(root) {
        return Err("it leads outside the project".into());
    }
    // Through the links, so that each directory on the way is judged.
    let judged =
        oso_platform::privacy::who_can_change(&path).map_err(|_| "it cannot be read".to_owned())?;
    match kind {
        Kind::File if !judged.metadata.is_file() => {
            return Err("it is not a regular file".into());
        }
        Kind::Directory if !judged.metadata.is_dir() => {
            return Err("it is not a directory".into());
        }
        Kind::File | Kind::Directory => {}
    }
    if !oso_platform::privacy::is_this_users(&judged.metadata) {
        return Err("another user owns it".into());
    }
    if judged.file != Writers::Nobody || judged.way != Writers::Nobody {
        return Err("others can change it, or the way to it".into());
    }
    Ok(target)
}

/// Cargo's `bin` directory: `$CARGO_HOME/bin`, else `~/.cargo/bin`, from oso's own
/// environment.
fn cargo_bin() -> Option<PathBuf> {
    if let Some(home) = env::var_os("CARGO_HOME").map(PathBuf::from)
        && home.is_absolute()
    {
        return Some(home.join("bin"));
    }
    oso_platform::privacy::home().map(|home| home.join(".cargo").join("bin"))
}

/// `~/.local/bin`, from oso's own home.
fn local_bin() -> Option<PathBuf> {
    oso_platform::privacy::home().map(|home| home.join(".local").join("bin"))
}

/// `~/.dotnet/tools`, from oso's own home.
fn dotnet_tools() -> Option<PathBuf> {
    oso_platform::privacy::home().map(|home| home.join(".dotnet").join("tools"))
}

/// Go's `bin` directory: `$GOBIN`, else the first `$GOPATH` entry's `bin`, else `~/go/bin`,
/// from oso's own environment.
pub(in crate::app) fn go_bin() -> Option<PathBuf> {
    go_bin_of(
        env::var_os("GOBIN"),
        env::var_os("GOPATH"),
        oso_platform::privacy::home(),
    )
}

fn go_bin_of(
    gobin: Option<OsString>,
    gopath: Option<OsString>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(gobin) = gobin.map(PathBuf::from).filter(|dir| dir.is_absolute()) {
        return Some(gobin);
    }
    if let Some(first) = gopath
        .as_deref()
        .and_then(|paths| env::split_paths(paths).next())
        .filter(|dir| dir.is_absolute())
    {
        return Some(first.join("bin"));
    }
    home.map(|home| home.join("go").join("bin"))
}

/// Whether `dir` is `base` or under it, as both resolve.
fn inside(dir: &Path, base: &Path) -> bool {
    let resolved = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    resolved(dir).starts_with(resolved(base))
}

/// `name` as the file it is on this system.
fn exe(name: &str) -> String {
    if cfg!(windows) && !name.to_ascii_lowercase().ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

/// On Windows, refuses a program that is not an `.exe`: a `.bat` or `.cmd` runs through
/// `cmd.exe`, whose quoting has let arguments run commands (CVE-2024-24576).
fn only_exe(found: &Executable) -> Result<(), String> {
    if cfg!(windows) && !is_exe(found.path()) {
        return Err(format!(
            "{} is not an .exe: oso starts no .bat or .cmd as a server",
            found.path().display()
        ));
    }
    Ok(())
}

/// Whether `path` names an `.exe`, ignoring case.
fn is_exe(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
}

/// `options` merged over each of `helpers`' paths the person's name none of, found by `find`,
/// or `""` for one not installed, which turns it off; and a line for the person of each not
/// installed. `None` for an entry with no helpers: its start's settings stand.
pub(super) fn helpers(
    helpers: &[Helper],
    options: Option<&Value>,
    find: impl Fn(&str) -> Option<PathBuf>,
) -> (Option<Value>, Vec<String>) {
    if helpers.is_empty() {
        return (None, Vec::new());
    }
    let mut settings = Value::Object(Map::new());
    let mut missing = Vec::new();
    for helper in helpers {
        if options.is_some_and(|options| named(options, helper.setting)) {
            continue;
        }
        // A path JSON cannot hold is no use to the server either.
        let path = match find(helper.program).as_deref().and_then(Path::to_str) {
            Some(path) => path.to_owned(),
            None => {
                missing.push(format!(
                    "{} is not installed: no {}",
                    helper.program, helper.without
                ));
                String::new()
            }
        };
        fill(&mut settings, helper.setting, path);
    }
    // The person's settings win, merged as ever (ADR 0138, Q3).
    if let Some(options) = options {
        oso_lsp::protocol::merge(&mut settings, options);
    }
    (Some(settings), missing)
}

/// Whether the person's settings name the value at `pointer`, or hold a value that is no table
/// on the way to it, which is theirs too.
fn named(settings: &Value, pointer: &str) -> bool {
    let mut at = settings;
    for key in pointer.split('/').skip(1) {
        let Value::Object(fields) = at else {
            return true;
        };
        match fields.get(key) {
            Some(value) => at = value,
            None => return false,
        }
    }
    true
}

/// Sets the string at `pointer` in `settings`, a table of found paths, making the tables on
/// the way.
fn fill(settings: &mut Value, pointer: &str, text: String) {
    let mut keys: Vec<&str> = pointer.split('/').skip(1).collect();
    let Some(last) = keys.pop() else {
        return;
    };
    let mut at = settings;
    for key in keys {
        let Value::Object(fields) = at else {
            return;
        };
        at = fields
            .entry(key)
            .or_insert_with(|| Value::Object(Map::new()));
    }
    if let Value::Object(fields) = at {
        fields.insert(last.to_owned(), Value::String(text));
    }
}

/// A helper's absolute path on `PATH`, leaving out the project at `root`, the current directory
/// and relative entries, as for every program; on Windows only an `.exe`.
pub(super) fn on_path(name: &str, root: &Path) -> Option<PathBuf> {
    let found = Executable::from_path(&exe(name), Some(root)).ok()?;
    only_exe(&found).ok()?;
    Some(found.path().to_owned())
}

/// Whether the program at `path`, its links followed, is an npm package's, which is a script that
/// Node runs: without `node` on `PATH` it ends at once, and would read as a crash.
pub(super) fn is_npms(path: &Path) -> bool {
    fs::canonicalize(path)
        .is_ok_and(|real| (real.components()).any(|part| part.as_os_str() == "node_modules"))
}

/// What the program at `path` is, if it only stands in for the server it is named after, as a version manager's does: a
/// script, or a link to a program of another name. Such a one may start the server with a `PATH` of its own making, as
/// mise's does for the configured tools, so what oso keeps from the server would reach it (ADR 0387).
pub(super) fn stand_in(path: &Path) -> Option<String> {
    let real = fs::canonicalize(path).ok()?;
    let (named, leads_to) = (path.file_stem()?, real.file_name()?);
    if !(leads_to.to_string_lossy()).contains(&*named.to_string_lossy()) {
        return Some(format!("leads to {}", real.display()));
    }
    let mut start = [0; 2];
    let read = fs::File::open(&real).and_then(|mut file| file.read_exact(&mut start));
    (read.is_ok() && start == *b"#!").then(|| "is a script".to_owned())
}

/// What a start says when none of `files`, under `root`, is a file, as their metadata says
/// through links: the server then guesses its compile flags (ADR 0192, Q7).
pub(super) fn no_flags(files: &[&str], root: &Path) -> Option<String> {
    let first = files.first()?;
    let found = files
        .iter()
        .any(|file| fs::metadata(root.join(file)).is_ok_and(|metadata| metadata.is_file()));
    (!found).then(|| format!("no {first} under {}; it guesses the flags", root.display()))
}

#[cfg(test)]
mod tests;
