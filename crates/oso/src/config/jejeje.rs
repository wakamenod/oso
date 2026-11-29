//! `[jejeje]`: the `je` jejeje runs, a test's time limit and the run table (ADR 0191). Only
//! the person's own configuration says this; nothing is looked at on disk here, and nothing in
//! a project names a program.
//!
//! Must not depend on: `app` or the file system.
//!
//! - `je` is an absolute path. Without it, the host looks for `je` on `PATH`, leaving out the
//!   current directory and the project.
//! - `[jejeje.run.<extension>]` gives `compile`, run first if given, and `run`, which `je
//!   test` runs on each sample, as argument arrays that no shell sees. `{file}`, `{dir}`,
//!   `{stem}` and `{out}` are the only placeholders. A table replaces oso's own command for
//!   its extension whole.
//! - `je` splits `run` on spaces, so no word of it holds one.

use std::path::{Path, PathBuf};
use std::time::Duration;

use toml::Spanned;
use toml::de::DeValue;

use super::paths::program_path;
use super::problems::{Found, cut, quoted};
use super::{table, type_name, unknown};

/// The longest path `je` takes, in bytes.
const MAX_PATH: usize = 4096;
/// The most tables `[jejeje.run]` takes.
pub(super) const MAX_RUNS: usize = 64;
/// The longest extension, in bytes.
const MAX_EXTENSION: usize = 16;
/// The most words in a command, and the longest word, in bytes.
const MAX_WORDS: usize = 64;
const MAX_WORD: usize = 4096;
/// A test's time limit unless `tle` says, in milliseconds: jejeje.el's.
const TLE_MS: u32 = 2000;
/// What `tle` takes, in milliseconds.
const TLE: std::ops::RangeInclusive<u32> = 100..=60_000;
/// The placeholders a word may hold.
const PLACEHOLDERS: [&str; 4] = ["{file}", "{dir}", "{stem}", "{out}"];

/// `[jejeje]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Jejeje {
    /// `je`: the `je` to run, by absolute path; else the one on `PATH`.
    pub je: Option<PathBuf>,
    /// `tle`: a test's time limit, from 0.1 to 60 seconds, in milliseconds.
    pub tle_ms: Option<u32>,
    /// `[jejeje.run.<extension>]`, in the file's order: each replaces oso's own command for
    /// its extension.
    pub run: Vec<(String, RunCommand)>,
}

/// How a solution of one extension is built and run: argument arrays, the program first, with
/// the placeholders [`PLACEHOLDERS`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCommand {
    /// Run once before the samples, if given: what builds `{out}`.
    pub compile: Option<Vec<String>>,
    /// What `je test` runs on each sample.
    pub run: Vec<String>,
}

impl Jejeje {
    /// A test's time limit.
    pub fn tle(&self) -> Duration {
        Duration::from_millis(u64::from(self.tle_ms.unwrap_or(TLE_MS)))
    }

    /// The command for files of `extension`, as written, lower case: the file's table, else
    /// oso's own, if it has one.
    pub fn run_for(&self, extension: &str) -> Option<RunCommand> {
        (self.run.iter())
            .find(|(known, _)| known == extension)
            .map(|(_, command)| command.clone())
            .or_else(|| builtin(extension))
    }
}

/// oso's own command for `extension`: C++, C, Python, Rust, Go, JavaScript and Ruby.
fn builtin(extension: &str) -> Option<RunCommand> {
    let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
    let compiled = |compile: &[&str]| RunCommand {
        compile: Some(words(compile)),
        run: words(&["{out}"]),
    };
    let interpreted = |program: &str| RunCommand {
        compile: None,
        run: words(&[program, "{file}"]),
    };
    Some(match extension {
        "cpp" | "cc" | "cxx" => compiled(&["g++", "-std=gnu++20", "-O2", "-o", "{out}", "{file}"]),
        "c" => compiled(&["gcc", "-std=gnu17", "-O2", "-o", "{out}", "{file}", "-lm"]),
        "rs" => compiled(&["rustc", "--edition=2021", "-O", "-o", "{out}", "{file}"]),
        "go" => compiled(&["go", "build", "-o", "{out}", "{file}"]),
        "py" => interpreted("python3"),
        "js" => interpreted("node"),
        "rb" => interpreted("ruby"),
        _ => return None,
    })
}

/// Whether `command` passes the checks a table's words do: for oso's own, in a test.
#[cfg(test)]
pub(super) fn holds(command: &RunCommand) -> bool {
    let compile = (command.compile.as_ref()).is_none_or(|words| refusal(words, false).is_none());
    compile && refusal(&command.run, true).is_none()
}

/// `[jejeje]`.
pub(super) fn jejeje(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Jejeje {
    const TABLE: &str = "[jejeje]";
    let mut jejeje = Jejeje::default();
    let Some(entries) = table(value, TABLE, found) else {
        return jejeje;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "je" => jejeje.je = program_path(value, "[jejeje] je", "je", MAX_PATH, found),
            "tle" => jejeje.tle_ms = tle(value, found),
            "run" => jejeje.run = runs(value, found),
            other => unknown(found, name.span().start, other, TABLE),
        }
    }
    jejeje
}

/// `tle`: seconds, a whole number or not, from 0.1 to 60, in milliseconds.
fn tle(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<u32> {
    let seconds = match value.get_ref() {
        DeValue::Float(number) => number.as_str().parse::<f64>().ok(),
        DeValue::Integer(number) => i64::from_str_radix(number.as_str(), number.radix())
            .ok()
            .map(|n| n as f64),
        _ => None,
    };
    let ms = seconds
        .filter(|seconds| seconds.is_finite())
        .map(|seconds| (seconds * 1000.0).round())
        .filter(|ms| (f64::from(*TLE.start())..=f64::from(*TLE.end())).contains(ms))
        // In range, so it fits.
        .map(|ms| ms as u32);
    if ms.is_none() {
        let what = match value.get_ref() {
            DeValue::Float(n) => cut(n.as_str()).to_string(),
            DeValue::Integer(n) => cut(n.as_str()).to_string(),
            other => type_name(other).to_owned(),
        };
        found.at(
            value.span().start,
            format_args!("[jejeje] tle takes a number of seconds from 0.1 to 60, not {what}"),
        );
    }
    ms
}

/// `[jejeje.run]`'s tables, in the file's order.
fn runs(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Vec<(String, RunCommand)> {
    let Some(entries) = table(value, "[jejeje.run]", found) else {
        return Vec::new();
    };
    if entries.len() > MAX_RUNS {
        found.at(
            value.span().start,
            format_args!("[jejeje.run] takes at most {MAX_RUNS} extensions"),
        );
        return Vec::new();
    }
    let mut kept = Vec::new();
    for (name, value) in entries {
        let extension = name.get_ref().as_ref();
        let plain = !extension.is_empty()
            && extension.len() <= MAX_EXTENSION
            && (extension.bytes()).all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if !plain {
            found.at(
                name.span().start,
                format_args!(
                    "an extension takes lower-case letters and digits, at most {MAX_EXTENSION}, \
                     not {}",
                    quoted(cut(extension))
                ),
            );
            continue;
        }
        if let Some(command) = run(extension, value, found) {
            kept.retain(|(known, _): &(String, RunCommand)| known != extension);
            kept.push((extension.to_owned(), command));
        }
    }
    kept
}

/// One `[jejeje.run.<extension>]`.
fn run(extension: &str, value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<RunCommand> {
    let label = format!("[jejeje.run.{extension}]");
    let entries = table(value, &label, found)?;
    let (mut compile, mut run) = (None, None);
    let mut wrong = false;
    for (key, value) in entries {
        match key.get_ref().as_ref() {
            "compile" => match command(value, &label, "compile", false, found) {
                Some(words) => compile = Some(words),
                None => wrong = true,
            },
            "run" => match command(value, &label, "run", true, found) {
                Some(words) => run = Some(words),
                None => wrong = true,
            },
            other => {
                unknown(found, key.span().start, other, &label);
                wrong = true;
            }
        }
    }
    if wrong {
        return None;
    }
    let Some(run) = run else {
        found.at(
            value.span().start,
            format_args!("{label} needs run, the command je test runs on each sample"),
        );
        return None;
    };
    Some(RunCommand { compile, run })
}

/// `compile` or `run` (`name`): a list of words, the program first. `split` says `je` splits
/// it on spaces.
fn command(
    value: &Spanned<DeValue<'_>>,
    label: &str,
    name: &str,
    split: bool,
    found: &mut Found,
) -> Option<Vec<String>> {
    let refuse = |found: &mut Found, what: &str| {
        found.at(
            value.span().start,
            format_args!("{label} {name} takes a list of words, the program first: {what}"),
        );
        None
    };
    let DeValue::Array(items) = value.get_ref() else {
        return refuse(found, type_name(value.get_ref()));
    };
    if items.is_empty() || items.len() > MAX_WORDS {
        return refuse(found, &format!("from 1 to {MAX_WORDS} words"));
    }
    let mut words = Vec::with_capacity(items.len());
    for item in items {
        match item.get_ref() {
            DeValue::String(text) if text.len() <= MAX_WORD => words.push(text.as_ref().to_owned()),
            _ => return refuse(found, &format!("words of at most {MAX_WORD} bytes")),
        }
    }
    if let Some(why) = refusal(&words, split) {
        found.at(value.span().start, format_args!("{label} {name} {why}"));
        return None;
    }
    Some(words)
}

/// A run command the person typed, as `C-u jejeje-test` reads it: its words split on
/// whitespace, as `je` splits them, then checked as a table's `run` is.
pub(crate) fn typed_run(typed: &str) -> Result<Vec<String>, String> {
    let words: Vec<String> = typed.split_whitespace().map(str::to_owned).collect();
    if words.is_empty() || words.len() > MAX_WORDS || words.iter().any(|w| w.len() > MAX_WORD) {
        return Err(format!(
            "The run command takes a list of words, the program first: from 1 to {MAX_WORDS} \
             words of at most {MAX_WORD} bytes"
        ));
    }
    match refusal(&words, true) {
        Some(why) => Err(format!("The run command {why}")),
        None => Ok(words),
    }
}

/// What is wrong with `words`, if anything: a control character, a space where `je` splits
/// (`split`), a brace that is not one of [`PLACEHOLDERS`], or a program that is not a plain
/// name, an absolute path or `{out}`.
fn refusal(words: &[String], split: bool) -> Option<&'static str> {
    // A tab is a space to `je` before it is a control character.
    if split
        && words
            .iter()
            .any(|word| word.chars().any(char::is_whitespace))
    {
        return Some("takes words with no space, as je splits it on spaces");
    }
    if words.iter().any(|word| word.chars().any(char::is_control)) {
        return Some("takes words with no control character");
    }
    if !words.iter().all(|word| placeholders_hold(word)) {
        return Some("takes only {file}, {dir}, {stem} and {out} in braces");
    }
    let program = words.first()?;
    let plain = !program.contains('{')
        && (Path::new(program).file_name() == Some(Path::new(program).as_os_str())
            || Path::new(program).is_absolute());
    if !(plain || program == "{out}") {
        return Some(
            "takes a program first: the program is a name on PATH, an absolute path or {out}",
        );
    }
    None
}

/// Whether every brace in `word` is part of one of [`PLACEHOLDERS`].
fn placeholders_hold(word: &str) -> bool {
    let mut rest = word;
    while let Some(at) = rest.find(['{', '}']) {
        let tail = &rest[at..];
        match PLACEHOLDERS.iter().find(|known| tail.starts_with(**known)) {
            Some(known) => rest = &tail[known.len()..],
            None => return false,
        }
    }
    true
}
