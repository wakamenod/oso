//! A line that begins with `cargo run` or `cargo test`, typed to debug a Rust program or a test (ADR 0371):
//! the command of cargo's that makes that program, and the program's own arguments.
//!
//! Must not depend on: the editor's state, the file system or a process.
//!
//! - No shell reads the line. `cd DIRECTORY &&` before it is read as words, as a row of `compile`'s says it.
//! - A word that is not known is refused, never dropped: the program would not be the one asked for, and
//!   `--config` can name another program to run.

use std::path::{Component, Path};

use crate::app::flutter::split;
use crate::app::runs::Built;

/// The most programs named where one has to be chosen.
const MAX_SAID: usize = 5;

/// The words of cargo's that take no value, and those that take one, each in its long form.
const ALONE: &[(&str, &str)] = &[
    ("--all-features", "--all-features"),
    ("--no-default-features", "--no-default-features"),
    ("--release", "--release"),
    ("-r", "--release"),
    ("--locked", "--locked"),
    ("--offline", "--offline"),
    ("--frozen", "--frozen"),
];
const VALUED: &[(&str, &str)] = &[
    ("--bin", "--bin"),
    ("--example", "--example"),
    ("--package", "--package"),
    ("-p", "--package"),
    ("--features", "--features"),
    ("-F", "--features"),
    ("--profile", "--profile"),
];

/// The same of `cargo test` alone: which program of tests.
const ALONE_OF_TESTS: &[(&str, &str)] = &[("--lib", "--lib"), ("--bins", "--bins")];
const VALUED_OF_TESTS: &[(&str, &str)] = &[("--test", "--test"), ("--bench", "--bench")];

/// What a line that begins with `cargo run` or `cargo test` asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CargoRun {
    /// Where cargo runs, from the root; empty for the root itself.
    pub below: String,
    /// The words of `cargo` that build the program.
    pub build: Vec<String>,
    /// The variable that asks for full debug information in the profile it builds with.
    pub variable: String,
    /// The program's arguments.
    pub args: Vec<String>,
    /// Whether it is `cargo test`, and so a program of tests.
    pub tests: bool,
}

impl CargoRun {
    /// What `line` asks for, or `None` if it begins with neither.
    ///
    /// # Errors
    ///
    /// For a person, if a word is not known or lacks its value.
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
        let [cargo, what, words @ ..] = words else {
            return Ok(None);
        };
        let tests = match what.as_str() {
            _ if cargo != "cargo" => return Ok(None),
            "run" | "r" => false,
            "test" | "t" => true,
            _ => return Ok(None),
        };
        if !below.is_empty() && !is_below(&below) {
            return Err(format!(
                "{below} is not a directory below the project's root"
            ));
        }
        let end = words.iter().position(|word| word == "--");
        let (own, args) = words.split_at(end.unwrap_or(words.len()));
        let (build, profile, name) = build_words(own, tests)?;
        let mut args: Vec<String> = (name.into_iter())
            .chain(args.iter().skip(1).cloned())
            .collect();
        if tests {
            for_debugging(&mut args);
        }
        Ok(Some(Self {
            below,
            build,
            variable: variable(&profile),
            args,
            tests,
        }))
    }

    /// The one test that is run by its whole name, if one is.
    pub(super) fn one(&self) -> Option<&str> {
        let whole = self.tests && self.args.iter().any(|word| word == "--exact");
        let mut names = self.args.iter().filter(|word| !word.starts_with('-'));
        let name = names.next().filter(|_| whole && names.next().is_none());
        name.map(String::as_str)
    }
}

/// Has the harness of the tests run one at a time, and leave what they print as it comes, unless `args` say
/// how it is to do that.
fn for_debugging(args: &mut Vec<String>) {
    let says = |of: &str| args.iter().any(|word| word.starts_with(of));
    let shows = says("--nocapture") || says("--no-capture") || says("--show-output");
    let threads = says("--test-threads");
    if !shows {
        args.push("--nocapture".to_owned());
    }
    if !threads {
        args.push("--test-threads=1".to_owned());
    }
}

/// The one program that cargo told of, with whether this build compiled it: one of `tests`, or none of them.
/// With `from` only the one that begins in this file of its package is taken.
///
/// # Errors
///
/// For a person, if there is none, or more than one.
pub(super) fn only<'a>(
    built: &'a [Built],
    tests: bool,
    from: Option<&str>,
) -> Result<&'a Built, String> {
    let is_from = |of: &Built| {
        from.is_none_or(|file| of.from.strip_prefix(&of.package) == Ok(Path::new(file)))
    };
    let built: Vec<&Built> = (built.iter())
        .filter(|of| of.tests == tests && is_from(of))
        .collect();
    match built.as_slice() {
        [one] => Ok(one),
        [] if tests => Err("Not debugged: cargo built no tests here".to_owned()),
        [] => Err("Not debugged: cargo built no program here".to_owned()),
        many => {
            let names: Vec<String> = (many.iter().take(MAX_SAID))
                .map(|built| oso_dap::limits::shown(&built.name, 40))
                .collect();
            let more = if many.len() > MAX_SAID {
                " and more"
            } else {
                ""
            };
            let names = names.join(", ");
            let by = if tests {
                "--lib, --bin or --test"
            } else {
                "--bin"
            };
            Err(format!("Not debugged: name one with {by} of {names}{more}"))
        }
    }
}

/// The words that build what `own`, the words of `cargo run`, or of `cargo test` for `tests`, would run, the
/// profile, and the name of tests given among them.
fn build_words(
    own: &[String],
    tests: bool,
) -> Result<(Vec<String>, String, Option<String>), String> {
    let (alone, valued) = if tests {
        (ALONE_OF_TESTS, VALUED_OF_TESTS)
    } else {
        (&[][..], &[][..])
    };
    let verb: &[&str] = if tests {
        &["test", "--no-run"]
    } else {
        &["build"]
    };
    let mut build: Vec<String> = verb.iter().map(|word| (*word).to_owned()).collect();
    build.push(
        // The errors stay text, and what was built is told in lines of JSON.
        "--message-format=json-render-diagnostics".to_owned(),
    );
    let mut profile = None;
    let mut only = None;
    let mut words = own.iter();
    while let Some(word) = words.next() {
        if let Some((_, long)) = (ALONE.iter().chain(alone)).find(|(known, _)| known == word) {
            if *long == "--release" {
                profile = Some("release".to_owned());
            }
            build.push((*long).to_owned());
            continue;
        }
        let (name, joined) = match word.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value)),
            _ => (word.as_str(), None),
        };
        let Some((_, long)) = (VALUED.iter().chain(valued)).find(|(known, _)| *known == name)
        else {
            // `cargo test NAME`: the name goes to the harness, as cargo gives it on.
            if tests && !word.starts_with('-') && only.is_none() {
                only = Some(word.clone());
                continue;
            }
            return Err(if word.starts_with('-') {
                format!(
                    "{word} is not understood here: build it with a command, and name the program"
                )
            } else if tests {
                format!("One name of tests goes before --: cargo test -- {word}")
            } else {
                format!("The program's arguments go after --: cargo run -- {word}")
            });
        };
        let value = joined.or_else(|| words.next().map(String::as_str));
        let value = value
            .filter(|value| !value.is_empty() && !value.starts_with('-'))
            .ok_or_else(|| format!("{name} needs a value"))?;
        if *long == "--profile" {
            if !(value.bytes()).all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
                return Err(format!("{value} is not the name of a profile"));
            }
            profile = Some(value.to_owned());
        }
        // One word, so that a value is never taken for another.
        build.push(format!("{long}={value}"));
    }
    let usual = if tests { "test" } else { "dev" };
    Ok((build, profile.unwrap_or_else(|| usual.to_owned()), only))
}

/// `CARGO_PROFILE_DEV_DEBUG`, for the profile named `profile`, as cargo makes it of a name.
fn variable(profile: &str) -> String {
    let name = profile.replace('-', "_").to_uppercase();
    format!("CARGO_PROFILE_{name}_DEBUG")
}

/// Whether `directory` goes down from where it stands, and nowhere else.
pub(super) fn is_below(directory: &str) -> bool {
    (Path::new(directory).components())
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

#[cfg(test)]
mod tests;
