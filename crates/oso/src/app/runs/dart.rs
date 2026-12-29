//! The command that runs the tests of a plain Dart package (ADR 0361, step 6).
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root and for the
//! SDK, so it is called off the UI thread.
//!
//! - It runs where the nearest `pubspec.yaml` is, no higher than the root, by the `dart` program of the SDK
//!   that Dart's server is of. A Flutter package's tests need `flutter`, which oso does not run for them yet.
//! - `dart test` reads a file's path as an address, in which `?`, `#` and `%` mean something else. So only
//!   the signs in [`path`] are given to it.
//! - What is said here of `dart test` was read in its source, and not tried.

use std::path::{Path, PathBuf};

use super::named::MAX_BYTES;
use super::node::pattern;
use super::offered::bytes_of;
use super::program::{Dart, Program};
use super::python::above;
use super::results::TestTool;
use super::test_command::{Not, TestCommand, Which, below, is_plain};

/// The directory of the tests that build an app and start it on a device.
const ON_DEVICE: &str = "integration_test";

/// Whether `file` is one of Dart's.
pub(super) fn is_dart(file: &Path) -> bool {
    file.extension().is_some_and(|end| end == "dart")
}

/// The nearest directory above `file`, no higher than `root`, with a `pubspec.yaml`, whatever it is.
pub(super) fn project<'a>(root: &Path, file: &'a Path) -> Option<&'a Path> {
    above(root, file).find(|directory| {
        let path = directory.join("pubspec.yaml");
        path.symlink_metadata().is_ok()
    })
}

/// The command for `which` tests of `file` under `root`, whose real path is `real`, and what reads its
/// output. `sdk` is `[flutter] sdk`, and `trusted` the roots that the person trusts.
pub(super) fn command(
    root: &Path,
    real: &Path,
    file: &Path,
    which: Which<'_>,
    (sdk, trusted): (Option<&str>, &[PathBuf]),
) -> Result<(TestCommand, TestTool), Not> {
    let said = |why: &str| Err(Not::Said(why.to_owned()));
    if matches!(which, Which::File([])) {
        return Err(Not::Tests);
    }
    let directory = project(root, file).ok_or(Not::Package)?;
    let mut words = ["test", "--reporter=json"].map(str::to_owned).to_vec();
    if let Which::One(test) = which {
        let names = test.modules.iter().chain([&test.name]);
        let names: Vec<&str> = names.map(String::as_str).collect();
        words.push(format!("--name={}", pattern(&names, " ")?));
    }
    if !matches!(which, Which::All) {
        let parts = below(file, directory).ok_or(Not::Unclear)?;
        if parts.first() == Some(&ON_DEVICE) {
            return said("files in integration_test/ run on a device; C-c c c runs a command");
        }
        words.push(path(&parts)?);
    }
    let pubspec = bytes_of(&directory.join("pubspec.yaml"), real)
        .filter(|bytes| bytes.len() <= MAX_BYTES)
        .and_then(|bytes| String::from_utf8(bytes).ok());
    let Some(pubspec) = pubspec else {
        return said("pubspec.yaml cannot be read, or is over 1 MiB");
    };
    if is_flutter(&pubspec) {
        return said("oso does not run a Flutter package's tests yet; C-c c c runs a command");
    }
    let dart = Dart::of(real, directory, sdk, trusted).map_err(Not::Said)?;
    let at = directory.canonicalize().map_err(|_| Not::Package)?;
    let command = TestCommand {
        program: Program::Dart(dart),
        words,
        directory: directory.to_path_buf(),
    };
    let at = at.display().to_string();
    Ok((command, TestTool::Dart { at }))
}

/// Whether the package that `pubspec` is of takes anything from Flutter's SDK: `sdk: flutter`, on a line
/// of its own or in braces, not in a comment.
fn is_flutter(pubspec: &str) -> bool {
    pubspec.lines().any(|line| {
        let line = line.split('#').next().unwrap_or_default();
        let bare = |c: &char| !c.is_whitespace() && !matches!(c, '"' | '\'');
        let bare: String = line.chars().filter(bare).collect();
        let ends = |rest: &str| rest.is_empty() || rest.starts_with([',', '}']);
        bare.match_indices("sdk:flutter").any(|(at, found)| {
            let begins = at == 0 || bare[..at].ends_with(['{', ',']);
            begins && ends(&bare[at + found.len()..])
        })
    })
}

/// The path of `parts` as `dart test` takes it. Below `./`, one that begins with `-` is no option.
fn path(parts: &[&str]) -> Result<String, Not> {
    let known = |c: char| " @,=()".contains(c) || is_plain(c.encode_utf8(&mut [0; 4]));
    if parts.is_empty() || !parts.iter().all(|part| part.chars().all(known)) {
        let why = "this file's path has a sign that dart may not take as it is";
        return Err(Not::Said(why.into()));
    }
    let path = parts.join("/");
    Ok(if path.starts_with('-') {
        format!("./{path}")
    } else {
        path
    })
}

#[cfg(all(test, unix))]
mod tests;
