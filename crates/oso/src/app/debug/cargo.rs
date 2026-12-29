//! A line that begins with `cargo run`, typed to debug a Rust program (ADR 0371): the `cargo build` that
//! makes that program, and the program's own arguments.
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

/// What a line that begins with `cargo run` asks for.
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
}

impl CargoRun {
    /// What `line` asks for, or `None` if it does not begin with `cargo run`.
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
        let [cargo, run, words @ ..] = words else {
            return Ok(None);
        };
        if cargo != "cargo" || !matches!(run.as_str(), "run" | "r") {
            return Ok(None);
        }
        if !below.is_empty() && !is_below(&below) {
            return Err(format!(
                "{below} is not a directory below the project's root"
            ));
        }
        let end = words.iter().position(|word| word == "--");
        let (own, args) = words.split_at(end.unwrap_or(words.len()));
        let (build, profile) = build_words(own)?;
        Ok(Some(Self {
            below,
            build,
            variable: variable(&profile),
            args: args.iter().skip(1).cloned().collect(),
        }))
    }
}

/// The one program that cargo told of, with whether this build compiled it.
///
/// # Errors
///
/// For a person, if there is none, or more than one.
pub(super) fn only(built: &[Built]) -> Result<&Built, String> {
    match built {
        [one] => Ok(one),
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
            Err(format!(
                "Not debugged: name one with --bin of {names}{more}"
            ))
        }
    }
}

/// The words that build what `own`, the words of `cargo run`, would run, and the profile.
fn build_words(own: &[String]) -> Result<(Vec<String>, String), String> {
    let mut build = vec![
        "build".to_owned(),
        // The errors stay text, and what was built is told in lines of JSON.
        "--message-format=json-render-diagnostics".to_owned(),
    ];
    let mut profile = None;
    let mut words = own.iter();
    while let Some(word) = words.next() {
        if let Some((_, long)) = ALONE.iter().find(|(known, _)| known == word) {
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
        let Some((_, long)) = VALUED.iter().find(|(known, _)| *known == name) else {
            return Err(if word.starts_with('-') {
                format!(
                    "{word} is not understood here: build it with a command, and name the program"
                )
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
    Ok((build, profile.unwrap_or_else(|| "dev".to_owned())))
}

/// `CARGO_PROFILE_DEV_DEBUG`, for the profile named `profile`, as cargo makes it of a name.
fn variable(profile: &str) -> String {
    let name = profile.replace('-', "_").to_uppercase();
    format!("CARGO_PROFILE_{name}_DEBUG")
}

/// Whether `directory` goes down from where it stands, and nowhere else.
fn is_below(directory: &str) -> bool {
    (Path::new(directory).components())
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

#[cfg(test)]
mod tests;
