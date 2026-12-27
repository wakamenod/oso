//! The tests in a buffer (ADR 0361, step 4), each by its name and the modules around it.
//!
//! Must not depend on: `command` or `keymap`, files, or what a tool calls a test. The file's own
//! place in its package, and so a test's whole name, is the host's to know.
//!
//! - A test is the function that a mark of the worker's report is on or before: nothing is parsed here, and a buffer that
//!   may hold secrets has none.
//! - One inside a function or an `impl` is no test, as Rust's harness never runs it. One under a
//!   `cfg` is, on or off: whether it is built is the tool's to know.
//! - A name too long, or in too many modules, is left out, never cut: a part of a name is another
//!   test's.

use std::ops::Range;

use crate::buffer::BufferId;
use crate::editor::Editor;
use crate::rope::Rope;
use crate::syntax::{Defun, DefunKind, Defuns};

/// The most tests of a file.
const MAX_TESTS: usize = 10_000;

/// The most modules around a test.
const MAX_MODULES: usize = 32;

/// The longest name, of a test or of a module, in bytes.
const MAX_NAME: usize = 255;

/// A test in a buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedTest {
    /// Its function's name.
    pub name: String,
    /// The modules around it in the file, the outermost first.
    pub modules: Vec<String>,
    /// From the attribute that says so, if one does, to its function's end.
    pub range: Range<usize>,
}

impl Editor {
    /// The tests in `buffer`, by where they start, as its grammar found them last; `None` where
    /// that is not known: before the first report, and in a buffer that may hold secrets.
    pub fn named_tests(&self, buffer: BufferId) -> Option<Vec<NamedTest>> {
        let buffer = self.buffer(buffer)?;
        Some(tests_of(buffer.text(), buffer.defuns()?))
    }
}

/// The tests that `defuns` marks in `text`.
fn tests_of(text: &Rope, defuns: &Defuns) -> Vec<NamedTest> {
    let name = |range: &Range<usize>| {
        let fits = !range.is_empty() && range.len() <= MAX_NAME;
        fits.then(|| text.slice(range.clone()).to_string())
    };
    let mut coming = defuns.iter().peekable();
    // What the mark at hand is in, the outermost first.
    let mut around: Vec<&Defun> = Vec::new();
    let mut tests: Vec<NamedTest> = Vec::new();
    // The function of the last test: one with two such attributes has two marks.
    let mut last = None;
    for mark in defuns.marks().filter(|mark| mark.kind == DefunKind::Test) {
        let at = mark.range.start;
        while let Some(defun) = coming.next_if(|defun| defun.range.start < at) {
            around.retain(|outer| defun.range.start < outer.range.end);
            around.push(defun);
        }
        around.retain(|outer| at < outer.range.end);
        if tests.len() == MAX_TESTS {
            break;
        }
        // The first definition at the mark or after it, in the same module.
        let Some(own) = coming.peek().filter(|own| {
            let inside = |outer: &&Defun| own.range.end <= outer.range.end;
            own.kind == DefunKind::Function && around.last().is_none_or(inside)
        }) else {
            continue;
        };
        if last.replace(own.range.start) == Some(own.range.start)
            || around.len() > MAX_MODULES
            || around.iter().any(|outer| outer.kind != DefunKind::Module)
        {
            continue;
        }
        let modules: Option<Vec<String>> = around.iter().map(|outer| name(&outer.name)).collect();
        if let Some((name, modules)) = name(&own.name).zip(modules) {
            tests.push(NamedTest {
                name,
                modules,
                range: at..own.range.end,
            });
        }
    }
    tests
}

#[cfg(test)]
mod tests;
