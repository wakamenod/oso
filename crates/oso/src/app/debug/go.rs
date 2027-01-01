//! A line that begins with `go run`, typed to debug a Go program (ADR 0371): the command of Go's that builds the
//! program, and the program's own arguments.
//!
//! Must not depend on: the editor's state, the file system or a process.
//!
//! - No shell reads the line. `cd DIRECTORY &&` before it is read as words, as for cargo.
//! - Go's own order holds: flags, then one package or its files, then the program's arguments.
//! - A flag that is not known is refused, never dropped: `-exec` and `-toolexec` name programs to run, and
//!   `-overlay` and `-modfile` other files than those that the person sees.
//! - Only a package below the directory is one: any other would be fetched.

use std::path::{Component, Path};

use super::cargo::is_below;
use crate::app::flutter::split;

/// What has the program built for a debugger, as delve builds one itself: nothing is optimized away. And no git is
/// started in the project for a stamp of its version, as `go run` starts none but `go build` does.
const FOR_DEBUGGING: [&str; 2] = ["-gcflags=all=-N -l", "-buildvcs=false"];
/// What `-mod` takes.
const MODES: [&str; 3] = ["mod", "readonly", "vendor"];
/// The name of a program whose directory has none.
const NO_NAME: &str = "program";

/// What a line that begins with `go run` asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct GoRun {
    /// Where Go runs, and then the program, from the root; empty for the root itself.
    pub below: String,
    /// The flags that the person gave.
    flags: Vec<String>,
    /// The package, or its files.
    package: Vec<String>,
    /// The program's arguments.
    pub args: Vec<String>,
}

impl GoRun {
    /// What `line` asks for, or `None` if it does not begin so.
    ///
    /// # Errors
    ///
    /// For a person, if Go would do more for it than build one program of the project.
    pub(super) fn of(line: &str) -> Result<Option<Self>, String> {
        // One that cannot be split is refused as a program's line is.
        let Ok(words) = split(line) else {
            return Ok(None);
        };
        let mut words = words.as_slice();
        let mut below = String::new();
        if let [cd, directory, and, rest @ ..] = words
            && cd == "cd"
            && and == "&&"
        {
            directory.clone_into(&mut below);
            words = rest;
        }
        let [go, run, words @ ..] = words else {
            return Ok(None);
        };
        if go != "go" || run != "run" {
            return Ok(None);
        }
        if !below.is_empty() && !is_below(&below) {
            return Err(format!(
                "{below} is not a directory below the project's root"
            ));
        }
        let (flags, words) = flags(words)?;
        let files = (words.iter())
            .take_while(|word| word.ends_with(".go"))
            .count();
        let (package, args) = words.split_at(files.max(1).min(words.len()));
        if files > 0 {
            are_of_one_directory(package)?;
        } else {
            is_package(package)?;
        }
        Ok(Some(Self {
            below,
            flags,
            package: package.to_vec(),
            args: args.to_vec(),
        }))
    }

    /// What the program is called, in the project at `root`: by its directory, or by its first file.
    pub(super) fn name(&self, root: &Path) -> String {
        let place = root.join(&self.below).join(&self.package[0]);
        let named = if self.package[0].ends_with(".go") {
            place.file_stem()
        } else {
            place.components().rev().find_map(|part| match part {
                Component::Normal(name) => Some(name),
                _ => None,
            })
        };
        named.map_or_else(|| NO_NAME.to_owned(), |name| name.to_string_lossy().into())
    }

    /// The words of `go` that build it into the file `to`.
    pub(super) fn build(&self, to: &str) -> Vec<String> {
        ["build", "-o", to]
            .into_iter()
            .chain(FOR_DEBUGGING)
            .map(str::to_owned)
            .chain(self.flags.iter().cloned())
            .chain(self.package.iter().cloned())
            .collect()
    }
}

/// The flags that `words` begin with, each in one word, so that no value is taken for another, and the rest.
fn flags(mut words: &[String]) -> Result<(Vec<String>, &[String]), String> {
    let mut flags = Vec::new();
    while let [word, rest @ ..] = words
        && word.starts_with('-')
    {
        words = rest;
        // Go takes two dashes for one.
        let flag = word.strip_prefix("--").or(word.strip_prefix('-'));
        let flag = flag.unwrap_or_default();
        let (name, joined) = match flag.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (flag, None),
        };
        if name == "race" && joined.is_none() {
            flags.push("-race".to_owned());
            continue;
        }
        if name != "tags" && name != "mod" {
            return Err(format!(
                "{word} is not understood here: build it with a command, and name the program"
            ));
        }
        let value = match (joined, words) {
            (Some(value), _) => value,
            (None, [value, rest @ ..]) => {
                words = rest;
                value
            }
            (None, []) => "",
        };
        let good = if name == "mod" {
            MODES.contains(&value)
        } else {
            is_tags(value)
        };
        if !good {
            return Err(format!("-{name} does not take {value:?} here"));
        }
        flags.push(format!("-{name}={value}"));
    }
    Ok((flags, words))
}

/// Whether `value` is a list of build tags: words of letters, digits, `_` and `.`, with commas between them.
fn is_tags(value: &str) -> bool {
    let is_tag = |tag: &str| {
        !tag.is_empty() && (tag.chars()).all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
    };
    value.split(',').all(is_tag)
}

/// Whether `package` is one directory of the project's, `.` or one that begins with `./`.
fn is_package(package: &[String]) -> Result<(), String> {
    let Some(package) = package.first() else {
        return Err("Name the package after go run, as in: go run ./cmd/shop".to_owned());
    };
    let here = package == "." || package.starts_with("./");
    if here && is_plain(package) {
        Ok(())
    } else {
        Err(format!(
            "{package} is no package of the project: name its directory, as in ./cmd/shop"
        ))
    }
}

/// Whether `files` are of one directory below, and none begins as a flag does.
fn are_of_one_directory(files: &[String]) -> Result<(), String> {
    let directory = |file: &str| Path::new(file).parent().map(Path::to_owned);
    for file in files {
        if file.starts_with('-') || !is_plain(file) {
            return Err(format!("{file} is no file below the project's root"));
        }
        if directory(file) != directory(&files[0]) {
            return Err("The files after go run are to be of one directory".to_owned());
        }
    }
    Ok(())
}

/// Whether `path` goes down from where it stands, and has only what is itself to Go: `...` is a pattern of its,
/// `@` begins a version.
fn is_plain(path: &str) -> bool {
    let plain = |c: char| c.is_alphanumeric() || "_-.~+/".contains(c);
    is_below(path) && path.chars().all(plain) && !path.contains("...")
}

#[cfg(test)]
mod tests;
