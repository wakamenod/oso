//! The places that OCaml's compiler and dune name (ADR 0361, step 10; ADR 0378), and how bad each is.
//!
//! Must not depend on: the editor, the file system or threads; these are rules over text.
//!
//! - **A place** is `File "a.ml", line 3, characters 8-13:`, or `lines 3-5`, whose first line counts. Its column is
//!   from 0, and one from 1 is given.
//! - **How bad it is** comes on a line after it, below the lines of code it shows: `Error: …`, `Warning 32 […]: …`
//!   or `Alert deprecated: …`. So a place is an error's until such a line. One whose text was handed on before that
//!   line came stays an error's; the compiler writes both at once.
//! - **A place in a file named `dune` with no such word** says which rule ran a program that failed, as a test: what the
//!   program wrote follows. It is a note.
//! - What follows a place on its own line belongs to another error, as `Expected declaration` does, or is an
//!   error of its own, as a test's is.

use std::ops::Range;
use std::sync::Arc;

use oso_core::editor::{RunSeverity, RunText};
use regex::Regex;

use super::Reader;
use super::trace::Of;

/// The most lines between a place and the word that says how bad it is.
const MAX_BETWEEN: usize = 40;

const PLACE: &str = concat!(
    r#"^\s*(File "([^"<]+)", lines? ([0-9]{1,7})(?:-[0-9]{1,7})?,"#,
    r" characters? ([0-9]{1,7})(?:-[0-9]{1,7})?):(.*)$",
);

pub(super) fn pattern() -> Option<Regex> {
    Regex::new(PLACE).ok()
}

/// A place in a line.
#[derive(Debug, PartialEq, Eq)]
struct Named {
    path: String,
    /// From the path to the last number.
    at: Range<usize>,
    line: usize,
    column: usize,
    severity: RunSeverity,
    /// Whether a later line says how bad it is.
    open: bool,
}

fn place(pattern: &Regex, line: &str) -> Option<Named> {
    let found = pattern.captures(line)?;
    let (path, all) = (found.get(2)?, found.get(1)?);
    let number = |at: usize| found.get(at).and_then(|of| of.as_str().parse().ok());
    let rest = found.get(5)?.as_str().trim();
    let of_another = [
        "Expected declaration",
        "Actual declaration",
        "Definition of ",
    ];
    let severity = if of_another.iter().any(|words| rest.starts_with(words)) {
        RunSeverity::Note
    } else {
        RunSeverity::Error
    };
    Some(Named {
        path: path.as_str().to_owned(),
        at: path.start()..all.end(),
        line: number(3).filter(|line| *line > 0)?,
        column: number(4)?.saturating_add(1),
        severity,
        open: rest.is_empty(),
    })
}

/// The word that `line` begins with, if it says how bad the place before it is.
fn word(line: &str) -> Option<(&'static str, RunSeverity)> {
    let after = |word: &str| line.strip_prefix(word).and_then(|rest| rest.chars().next());
    if matches!(after("Error"), Some(':' | ' ')) {
        Some(("Error", RunSeverity::Error))
    } else if matches!(after("Warning"), Some(':' | ' ')) {
        Some(("Warning", RunSeverity::Warning))
    } else if after("Alert") == Some(' ') {
        Some(("Alert", RunSeverity::Warning))
    } else {
        None
    }
}

/// Whether `line` is code that is shown below a place, `3 | let x = 1`, or the marks below it.
fn is_shown_code(line: &str) -> bool {
    let line = line.trim_start();
    let code = (line.split_once('|')).is_some_and(|(number, _)| {
        let number = number.trim_end();
        !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
    });
    code || (!line.is_empty() && line.bytes().all(|b| matches!(b, b'^' | b'.' | b' ')))
}

/// What a line below a place is.
#[derive(Debug, PartialEq, Eq)]
enum Below {
    /// Code that the place shows: no other place is in it.
    Code,
    /// The word, as long as this, that says how bad the place is.
    Word(usize, RunSeverity),
    /// Anything else.
    Other,
}

/// The last place that waits for its word.
#[derive(Debug, Default)]
pub(super) struct Open(Option<(usize, usize, usize)>);

impl Open {
    /// Waits for the word of the place that `out` had last.
    fn wait(&mut self, out: &RunText) {
        let last = out.places.len().checked_sub(1);
        self.0 = last.and_then(|last| Some((last, out.places[last].range.as_ref()?.start, 0)));
    }

    fn done(&mut self) {
        self.0 = None;
    }

    /// Reads `line`, which follows the one read last.
    fn line(&mut self, line: &str) -> Below {
        let Some((_, _, lines)) = &mut self.0 else {
            return Below::Other;
        };
        if let Some((word, severity)) = word(line) {
            return Below::Word(word.len(), severity);
        }
        *lines += 1;
        if *lines > MAX_BETWEEN {
            self.0 = None;
        }
        if is_shown_code(line) {
            Below::Code
        } else {
            Below::Other
        }
    }

    /// Whether the place that waits is in a `dune` file.
    fn is_a_rule_s(&self, out: &RunText) -> bool {
        let place = self.0.and_then(|(at, _, _)| out.places.get(at));
        place.is_some_and(|place| place.path.rsplit(['/', '\\']).next() == Some("dune"))
    }

    /// Makes the place in `out` as bad as `severity`, if it is still there and was an error's; whether it did.
    fn say(&mut self, severity: RunSeverity, out: &mut RunText) -> bool {
        let Some((at, start, _)) = self.0.take() else {
            return false;
        };
        let place = out.places.get_mut(at).filter(|place| {
            place
                .range
                .as_ref()
                .is_some_and(|range| range.start == start)
                && place.severity == RunSeverity::Error
        });
        place.is_some_and(|place| {
            place.severity = severity;
            true
        })
    }
}

impl Reader {
    /// Adds the place that `line` names if OCaml's compiler or dune wrote it, or says how bad the one before is; and
    /// whether nothing else is to be read in it.
    pub(super) fn ocaml_s(&mut self, line: &str, of: Of, start: usize, out: &mut RunText) -> bool {
        match self.open.line(line) {
            Below::Code => return true,
            Below::Word(length, bad) => {
                self.word(0..length, bad, start, out);
                if self.open.say(bad, out) && bad != RunSeverity::Error {
                    self.errors -= 1;
                    self.others += 1;
                }
            }
            Below::Other => {
                if self.open.is_a_rule_s(out) && self.open.say(RunSeverity::Note, out) {
                    self.errors -= 1;
                    self.others += 1;
                }
            }
        }
        let patterns = Arc::clone(&self.patterns);
        let form = patterns.ocaml.as_ref();
        let Some(named) = form.and_then(|form| place(form, line)) else {
            return false;
        };
        let at = start + named.at.start..start + named.at.end;
        let (before, numbers) = (out.places.len(), (named.line, Some(named.column)));
        self.put(named.path, at, numbers, (named.severity, of), out);
        self.open.done();
        if named.open && out.places.len() > before {
            self.open.wait(out);
        }
        true
    }
}

#[cfg(test)]
#[path = "ocaml_tests.rs"]
mod tests;
