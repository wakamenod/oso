//! The tests in a buffer (ADR 0361, step 4), each by its name and the modules around it.
//!
//! Must not depend on: `command` or `keymap`, files, or what a tool calls a test. The file's own
//! place in its package, and so a test's whole name, is the host's to know.
//!
//! - A test is the function that a mark of the worker's report is on or before, or a call that is one
//!   by itself, as `it("adds", …)`: nothing is parsed here, and a buffer that may hold secrets has none.
//! - One inside a function or an `impl` is no test, as no harness runs it; one in a Swift extension is, and one of
//!   Java's or Kotlin's is only in a class. One under a `cfg` is, on or off: whether it is built is the tool's to know.
//! - A name of Kotlin's in backquotes is what stands between them, as its tools say it.
//! - A name too long, or in too many modules, is left out, never cut: a part of a name is another
//!   test's. A call whose name is made as it runs, or is too long, is one with an empty name: left out,
//!   the test above it would run in its place.

use std::iter::Peekable;
use std::ops::Range;

use crate::buffer::{BufferId, Mode};
use crate::editor::Editor;
use crate::rope::Rope;
use crate::syntax::{Defun, DefunKind, Defuns};

/// The most tests of a file.
const MAX_TESTS: usize = 10_000;

/// The most modules around a test.
const MAX_MODULES: usize = 32;

/// How far before a function its `@Test` is looked for, in bytes.
const MAX_ATTRIBUTE: usize = 1000;

/// The longest name, of a test or of a module, in bytes.
const MAX_NAME: usize = 255;

/// A test in a buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedTest {
    /// Its function's name, or what its call says; empty where a call's is not known by reading.
    pub name: String,
    /// The modules and classes around its function in the file, or the calls around its call that
    /// hold tests, the outermost first; one is empty as a name is.
    pub modules: Vec<String>,
    /// From the attribute that says so, if one does, to its function's end; or its call.
    pub range: Range<usize>,
    /// Whether it is a call, not a function.
    pub call: bool,
    /// Of Swift's newer library, one with `@Test`: whether it takes arguments. `None` for any other test.
    pub arguments: Option<bool>,
}

impl Editor {
    /// The tests in `buffer`, by where they start, as its grammar found them last; `None` where
    /// that is not known: before the first report, and in a buffer that may hold secrets.
    pub fn named_tests(&self, buffer: BufferId) -> Option<Vec<NamedTest>> {
        let buffer = self.buffer(buffer)?;
        Some(tests_of(buffer.text(), buffer.defuns()?, buffer.mode()))
    }
}

/// The tests that `defuns` marks in `text`.
fn tests_of(text: &Rope, defuns: &Defuns, mode: Mode) -> Vec<NamedTest> {
    let mut functions = Functions {
        text,
        mode,
        coming: defuns.iter().peekable(),
        around: Vec::new(),
        last: None,
    };
    // The calls that hold the mark at hand, the outermost first.
    let mut suites: Vec<&Defun> = Vec::new();
    let mut tests: Vec<NamedTest> = Vec::new();
    for mark in defuns.marks() {
        if tests.len() == MAX_TESTS {
            break;
        }
        match mark.kind {
            DefunKind::Test => tests.extend(functions.test(mark)),
            DefunKind::Case | DefunKind::Suite => {
                suites.retain(|outer| mark.range.start < outer.range.end);
                if mark.kind == DefunKind::Suite {
                    suites.push(mark);
                } else if suites.len() <= MAX_MODULES {
                    let said = |mark: &Defun| said(text, &mark.name, mode).unwrap_or_default();
                    tests.push(NamedTest {
                        name: said(mark),
                        modules: suites.iter().map(|outer| said(outer)).collect(),
                        range: mark.range.clone(),
                        call: true,
                        arguments: None,
                    });
                }
            }
            _ => {}
        }
    }
    tests
}

/// Finds the functions that marks say are tests, for one mark after the other.
struct Functions<'a, I: Iterator<Item = &'a Defun>> {
    text: &'a Rope,
    /// The language: an extension holds tests in Swift's, and an `impl` none in Rust's.
    mode: Mode,
    coming: Peekable<I>,
    /// What the mark at hand is in, the outermost first.
    around: Vec<&'a Defun>,
    /// The function of the last test: one with two such attributes has two marks.
    last: Option<usize>,
}

impl<'a, I: Iterator<Item = &'a Defun>> Functions<'a, I> {
    fn test(&mut self, mark: &Defun) -> Option<NamedTest> {
        let at = mark.range.start;
        let around = &mut self.around;
        while let Some(defun) = self.coming.next_if(|defun| defun.range.start < at) {
            around.retain(|outer| defun.range.start < outer.range.end);
            around.push(defun);
        }
        around.retain(|outer| at < outer.range.end);
        // The first definition at the mark or after it, in the same module.
        let own = self.coming.peek().filter(|own| {
            let inside = |outer: &&Defun| own.range.end <= outer.range.end;
            matches!(own.kind, DefunKind::Function | DefunKind::Method)
                && around.last().is_none_or(inside)
        })?;
        let extensions = self.mode == Mode::Swift;
        let in_class = matches!(self.mode, Mode::Java | Mode::Kotlin);
        let holds = |outer: &&Defun| match outer.kind {
            DefunKind::Module | DefunKind::Type => true,
            DefunKind::Implementation => extensions,
            _ => false,
        };
        if self.last.replace(own.range.start) == Some(own.range.start)
            || around.len() > MAX_MODULES
            || !around.iter().all(holds)
            || (in_class && around.is_empty())
        {
            return None;
        }
        let name = |range: &Range<usize>| {
            let fits = !range.is_empty() && range.len() <= MAX_NAME;
            let name = fits.then(|| self.text.slice(range.clone()).to_string())?;
            let said = name
                .strip_prefix('`')
                .and_then(|name| name.strip_suffix('`'));
            Some(match said.filter(|_| self.mode == Mode::Kotlin) {
                Some(said) => said.to_owned(),
                None => name,
            })
        };
        let modules: Option<Vec<String>> = around.iter().map(|outer| name(&outer.name)).collect();
        // An extension of a type in another names both.
        let modules = modules.map(|names| match extensions {
            true => (names.iter().flat_map(|name| name.split('.')))
                .map(|name| name.trim().to_owned())
                .collect(),
            false => names,
        });
        let attribute = (extensions.then(|| attribute(self.text, at))).flatten();
        Some(NamedTest {
            name: name(&own.name)?,
            modules: modules?,
            range: attribute.unwrap_or(at)..own.range.end,
            call: false,
            // XCTest's have no attribute.
            arguments: attribute.map(|_| {
                let after = own.name.end..own.name.end + 2;
                self.text.slice(after).to_string() != "()"
            }),
        })
    }
}

/// Where the `@Test` is that the function of Swift's which starts at `at`, after its attributes, has, if it has one.
fn attribute(text: &Rope, at: usize) -> Option<usize> {
    let before = text.slice(at.saturating_sub(MAX_ATTRIBUTE)..at).to_string();
    let found = before.rfind("@Test")?;
    // One of the function before this has that one's `func` after it.
    (!before[found..].contains("func ")).then(|| at - (before.len() - found))
}

/// What the name at `range` says as the code runs: a literal's text, or that of several side by side,
/// or the name of a constant. `None` where only running tells it.
fn said(text: &Rope, range: &Range<usize>, mode: Mode) -> Option<String> {
    if range.is_empty() || range.len() > MAX_NAME {
        return None;
    }
    let name = text.slice(range.clone()).to_string();
    if mode == Mode::Haskell {
        return haskell_literal(&name);
    }
    // OCaml's `{|adds|}` and `{x|adds|x}`, with no escape in them.
    if mode == Mode::Ocaml && name.starts_with('{') {
        let (_, inner) = name.split_once('|')?;
        let (inner, _) = inner.rsplit_once('|')?;
        return Some(inner.to_owned()).filter(|said| !said.is_empty());
    }
    if !name.strip_prefix('r').unwrap_or(&name).starts_with(QUOTES) {
        return Some(name);
    }
    let mut said = String::new();
    let mut rest = name.as_str();
    while !rest.is_empty() {
        rest = literal(rest, &mut said)?.trim_start();
    }
    (!said.is_empty()).then_some(said)
}

/// What Haskell's literal `text` says, with no escape in it but `\"` and `\\`: `\&` is nothing, and `\^A` a
/// sign that no name has.
fn haskell_literal(text: &str) -> Option<String> {
    let inner = text.strip_prefix('"')?.strip_suffix('"')?;
    let mut said = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        said.push(match c {
            '\\' => chars.next().filter(|c| matches!(c, '"' | '\\'))?,
            '"' | '\n' | '\r' => return None,
            c => c,
        });
    }
    (!said.is_empty()).then_some(said)
}

const QUOTES: [char; 3] = ['"', '\'', '`'];

/// Puts what the literal that `text` starts with says in `said`, and gives what stands after it. With
/// an `r` before it, or in three quotes, it is Dart's.
fn literal<'a>(text: &'a str, said: &mut String) -> Option<&'a str> {
    let raw = text.strip_prefix('r');
    let text = raw.unwrap_or(text);
    let quote = text.chars().next().filter(|c| QUOTES.contains(c))?;
    let three = quote.to_string().repeat(3);
    let close = if text.starts_with(&three) {
        &three
    } else {
        &three[..1]
    };
    let mut rest = text.strip_prefix(close)?;
    loop {
        if let Some(after) = rest.strip_prefix(close) {
            return Some(after);
        }
        let mut chars = rest.chars();
        match chars.next()? {
            // `\'` is the quote; what a letter after it stands for differs by language.
            '\\' if raw.is_none() => said.push(chars.next().filter(char::is_ascii_punctuation)?),
            // `${…}` and `#{…}` are filled in as it runs. A Dart string with code in it has no name.
            '$' | '#' if raw.is_none() && quote != '\'' && chars.as_str().starts_with('{') => {
                return None;
            }
            // Dart leaves out a first line that is blank.
            '\n' | '\r' if close.len() == 3 => return None,
            c => said.push(c),
        }
        rest = chars.as_str();
    }
}

#[cfg(test)]
mod tests;
