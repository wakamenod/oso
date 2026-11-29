//! A test's plan (ADR 0191): the run command, from `[jejeje.run.<extension>]`, oso's own or
//! what the person typed, with its placeholders filled in and its programs found by oso.
//!
//! Must not depend on: the editor or the UI thread; the caller finds programs, as `je` is
//! found, on PATH without the project.
//!
//! - `compile` runs as an argument array, the program by absolute path; no shell sees it, so a
//!   space in a path is only a character.
//! - `run` goes to `je test --command` as one string, which `je` splits on spaces: each word
//!   with a space is refused, and its program is passed by absolute path, so `je`'s own `PATH`
//!   lookup chooses nothing.

use std::path::{Path, PathBuf};

use crate::config::RunCommand;

/// What a test runs.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Plan {
    /// The program that builds `{out}` and its arguments, if the command has a `compile`.
    pub(super) compile: Option<(PathBuf, Vec<String>)>,
    /// What `je test --command` is given.
    pub(super) command: String,
    /// Whether `{out}` is in it: its directory is made first.
    pub(super) uses_out: bool,
}

/// The plan of `command` for the solution `file`, an absolute path, with `{out}` at `out`.
/// `find` gives a program's absolute path, from an absolute path or a plain name.
pub(super) fn plan(
    command: &RunCommand,
    file: &Path,
    out: &Path,
    find: &dyn Fn(&str) -> Result<PathBuf, String>,
) -> Result<Plan, String> {
    let text = |path: &Path, what: &str| {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("The {what}'s path is not UTF-8: {}", path.display()))
    };
    let file_text = text(file, "solution")?;
    // A brace in the path would read as a placeholder to whoever fills it in after oso.
    if file_text.contains(['{', '}']) {
        return Err(format!(
            "The solution's path holds a brace, which oso does not fill in: {}",
            crate::git::printable(&file_text, 300)
        ));
    }
    let dir_text = text(file.parent().unwrap_or(file), "solution's directory")?;
    let stem = file
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    let out_text = text(out, "built program")?;
    let values = [
        ("{file}", file_text.as_str()),
        ("{dir}", dir_text.as_str()),
        ("{stem}", stem),
        ("{out}", out_text.as_str()),
    ];
    let fill = |word: &str| fill(word, &values);
    let program = |word: &str| -> Result<PathBuf, String> {
        if word == "{out}" {
            Ok(out.to_path_buf())
        } else {
            find(word)
        }
    };
    let uses_out = (command.compile.iter().flatten())
        .chain(&command.run)
        .any(|word| word.contains("{out}"));
    let compile = match &command.compile {
        Some(words) => {
            let (first, rest) = words.split_first().ok_or("compile names no program")?;
            Some((
                program(first)?,
                rest.iter().map(|word| fill(word)).collect(),
            ))
        }
        None => None,
    };
    let (first, rest) = command.run.split_first().ok_or("run names no program")?;
    let run_program = program(first)?;
    let mut run = vec![text(&run_program, "program")?];
    run.extend(rest.iter().map(|word| fill(word)));
    if let Some(spaced) = run
        .iter()
        .find(|word| word.chars().any(char::is_whitespace))
    {
        return Err(format!(
            "{} has a space, and je splits its command on spaces",
            crate::git::printable(spaced, 300)
        ));
    }
    Ok(Plan {
        compile,
        command: run.join(" "),
        uses_out,
    })
}

/// `word` with each placeholder of `values` in it filled in, in one pass over the word as
/// written, so that nothing filled in is read again.
fn fill(word: &str, values: &[(&str, &str)]) -> String {
    let mut filled = String::with_capacity(word.len());
    let mut rest = word;
    while let Some(at) = rest.find('{') {
        filled.push_str(&rest[..at]);
        let tail = &rest[at..];
        match values.iter().find(|(name, _)| tail.starts_with(name)) {
            Some((name, value)) => {
                filled.push_str(value);
                rest = &tail[name.len()..];
            }
            None => {
                filled.push('{');
                rest = &tail[1..];
            }
        }
    }
    filled.push_str(rest);
    filled
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
