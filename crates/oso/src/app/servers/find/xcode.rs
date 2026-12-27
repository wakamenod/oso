//! What sourcekit-lsp needs of Xcode (ADR 0346): whether the system's shim of it has a toolchain
//! to start one from, and whether an Xcode project is there with nothing that serves it.
//!
//! Must not depend on: the UI thread or the editor; this looks at names and metadata alone, and
//! runs nothing.

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use crate::git::printable;

/// The system's shim: it starts the server of the toolchain in use, and with none it could open an
/// installer's window.
const SHIM: &str = "/usr/bin/sourcekit-lsp";

/// Where `xcode-select` keeps the toolchain chosen.
const CHOSEN: &str = "/var/db/xcode_select_link";

/// The toolchains taken when none is chosen.
const DEFAULTS: [&str; 2] = [
    "/Applications/Xcode.app/Contents/Developer",
    "/Library/Developer/CommandLineTools",
];

/// The most names read of a directory.
const MAX_NAMES: usize = 10_000;
/// The most characters of a project's name said.
const MAX_NAME: usize = 100;

/// Why the program at `path` is not started, if it is the shim with no toolchain behind it.
pub(in crate::app::servers) fn no_toolchain(path: &Path) -> Option<String> {
    let is_shim = cfg!(target_os = "macos") && path == Path::new(SHIM);
    (is_shim
        && !toolchain(
            env::var_os("DEVELOPER_DIR").as_deref(),
            Path::new(CHOSEN),
            &DEFAULTS.map(Path::new),
        ))
    .then(|| {
        "sourcekit-lsp is not installed (neither Xcode nor the Command Line Tools is there)".into()
    })
}

/// The developer directory `simctl` takes, as the shims do: the one `DEVELOPER_DIR` names, else the
/// one chosen, else Xcode's usual one.
#[cfg(target_os = "macos")]
pub(in crate::app) fn developer_dir() -> Option<PathBuf> {
    chosen_dir(
        env::var_os("DEVELOPER_DIR").as_deref(),
        Path::new(CHOSEN),
        Path::new(DEFAULTS[0]),
    )
}

#[cfg(target_os = "macos")]
fn chosen_dir(named: Option<&OsStr>, chosen: &Path, default: &Path) -> Option<PathBuf> {
    let dir = match named.filter(|dir| !dir.is_empty()) {
        // It may name the app, as the shims allow.
        Some(named) => {
            let inside = Path::new(named).join("Contents/Developer");
            if inside.is_dir() {
                inside
            } else {
                named.into()
            }
        }
        None => fs::read_link(chosen).unwrap_or_else(|_| default.into()),
    };
    (dir.is_absolute() && dir.is_dir()).then_some(dir)
}

/// Whether the toolchain the shim would take is there: the one `developer_dir` names, else the
/// one `chosen` links to, and only with neither one of `defaults`.
pub(super) fn toolchain(developer_dir: Option<&OsStr>, chosen: &Path, defaults: &[&Path]) -> bool {
    if let Some(dir) = developer_dir.filter(|dir| !dir.is_empty()) {
        return Path::new(dir).is_dir();
    }
    if fs::symlink_metadata(chosen).is_ok() {
        return chosen.is_dir();
    }
    defaults.iter().any(|dir| dir.is_dir())
}

/// What a start says when the file in `from` is under an Xcode project that nothing serves: the
/// server reads no such project. Each directory from `from` up to `root` is looked at, as the
/// server does for what serves it, and the nearest project is named.
pub(in crate::app::servers) fn unserved(from: &Path, root: &Path) -> Option<String> {
    let from = if from.starts_with(root) { from } else { root };
    let mut project = None;
    for dir in from.ancestors().take_while(|dir| dir.starts_with(root)) {
        if serves(dir) {
            return None;
        }
        if project.is_none() {
            project = xcode_project(dir);
        }
    }
    let project = project?;
    let name = printable(&project.file_name()?.to_string_lossy(), MAX_NAME);
    Some(format!(
        "{name}: sourcekit-lsp reads no Xcode project without a buildServer.json: M-x swift-bind-xcode makes one"
    ))
}

/// Whether `dir` holds what tells the server a project's compile flags.
fn serves(dir: &Path) -> bool {
    ["buildServer.json", "Package.swift", "compile_commands.json"]
        .iter()
        .any(|file| dir.join(file).is_file())
        || first_name(&dir.join(".bsp"), "json").is_some()
}

/// The Xcode project in `dir`, the first by name, if there is one.
fn xcode_project(dir: &Path) -> Option<PathBuf> {
    first_name(dir, "xcodeproj").or_else(|| first_name(dir, "xcworkspace"))
}

/// The first by name of the entries of `dir` with `extension`.
fn first_name(dir: &Path, extension: &str) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .take(MAX_NAMES)
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|found| found == extension))
        .min()
}

#[cfg(test)]
mod tests;
