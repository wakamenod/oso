//! The places in files that a run's output names, and its errors' and warnings' words (ADR 0361):
//! the general rule, for any command.
//!
//! Must not depend on: the editor, the file system or threads; these are rules over text.
//!
//! - **A place** is `PATH:LINE` or `PATH:LINE:COLUMN`. The path has no blank, bracket or quote,
//!   and has a letter and a `.` or a `/`, or is a build file's name: a time, an address or a
//!   count is none. A path with blanks is read where it is alone: after rustc's `-->` and `:::`, or
//!   absolute, at the start of a line, with a colon after the numbers.
//! - **How bad it is** the line says: `PATH:LINE: warning: …`, or for rustc's `-->` the last line
//!   that began with `error`, `warning`, `note` or `help`. A place no word is told of is an error's, but
//!   where XCTest says that a test was skipped.
//! - Node's calls are places too, whatever signs their paths hold and also as a `file:` address, but none in
//!   Node itself; and so is where it says a test is, `test at PATH:LINE:COLUMN`. jest's and vitest's are read
//!   by the rules that the readers of their results go by ([`JEST_CALL`], [`vitest_call`]), and so are Dart's
//!   ([`DART_CALL`], [`DART_FRAME`]).
//! - A call of Java's or Kotlin's names a file with no directory; its class's package tells one ([`JAVA_CALL`]).
//!   Kotlin's compiler begins an error with `e: ` ([`KOTLIN`]). Maven's has `[4,31]` after the file ([`MAVEN`]). What
//!   Gradle and Maven say again of errors that were named before, as they end, is a note.
//! - What C's `assert` says on macOS is one too ([`ASSERTION`]).
//! - TypeScript's compiler has the numbers in parentheses, `a.ts(3,5): error TS2322` (`read/tsc.rs`).
//! - OCaml's compiler names a place and says below it how bad it is (`read/ocaml.rs`).
//! - Python's `File "PATH", line LINE` is a place too. The calls that led to one failure are told
//!   as one's (`read/trace.rs`), and with each place goes the directory its tool said it is in.
//! - Of a line, only its first [`MAX_LINE`] bytes are read. At most [`MAX_FOUND`] of each kind are
//!   given of one run, so a run that names places without end costs no more.

use std::ops::Range;
use std::sync::Arc;

use oso_core::editor::{RunPlace, RunSeverity, RunText};
use regex::Regex;

use trace::{Of, Told};

pub(super) mod ocaml;
mod trace;
mod tsc;

/// The most bytes read of a line.
const MAX_LINE: usize = 4 * 1024;
/// The most errors' places, other places, and words given of a run: as many as the editor keeps.
const MAX_FOUND: usize = 1000;
/// Files that a build names with no `.` in them.
const BUILD_FILES: [&str; 5] = [
    "Makefile",
    "makefile",
    "GNUmakefile",
    "Justfile",
    "justfile",
];

/// A call of Node's in a file: `at NAME (PATH:LINE:COLUMN)` or `at PATH:LINE:COLUMN`, whose path is
/// absolute or a `file:` address ([`file_of`]). Whatever reads its calls goes by this one.
pub(super) const NODE_CALL: &str = concat!(
    r"^\s*at (?:.*\()?",
    r"(file://[^:]*(?::[/\\][^:]*)?|(?:[A-Za-z]:)?[/\\][^:]*)",
    r":([0-9]{1,7}):([0-9]{1,7})\)?",
);

/// A call as jest writes it, in a file below the run's directory: `at NAME (a b/[id].test.js:5:13)`.
pub(super) const JEST_CALL: &str = concat!(
    r"^\s+at (?:(?:async )?|[^()]* \()",
    r"([^():]*[./][^():]*):([0-9]{1,7}):([0-9]{1,7})\)?$",
);

/// A call as Dart's `test` writes it, `test/a_test.dart 5:7  main.<fn>`: none in a package or in Dart itself,
/// whose names have a colon. On Windows a path outside the package has its drive.
pub(super) const DART_CALL: &str =
    r"^\s*((?:[A-Za-z]:[/\\])?[^\s:][^:]*\.dart) ([0-9]{1,7}):([0-9]{1,7}) {2,}\S";

/// A call as Dart itself writes it: `#0      main.<anonymous closure> (file:///w/a_test.dart:5:7)`.
pub(super) const DART_FRAME: &str =
    r"^\s*#[0-9]+\s+\S.*? \((file://.*):([0-9]{1,7}):([0-9]{1,7})\)\s*$";

/// Where C's `assert` failed, as macOS writes it: `Assertion failed: (a == b), function main, file x.c, line 3.`
pub(super) const ASSERTION: &str = r"^Assertion failed: .*, file (.+), line ([0-9]{1,7})\.$";

/// A call as Java writes it, `at app//p.OneTest$Inner.deep(OneTest.java:20)`: the class, the file, which has no
/// directory, and the line. Kotlin's names may hold blanks. One in Java's own code has no other form.
pub(super) const JAVA_CALL: &str = concat!(
    r"^\s*at (?:[^\s()]*/)?([\w$.]+)\.[^.()]+",
    r"\(([^\s():/\\]+\.(?:java|kt|groovy|scala)):([0-9]{1,7})\)",
);

/// An error or a warning of Kotlin's compiler: `e: file:///w/A.kt:3:5 Unresolved reference`.
const KOTLIN: &str = r"^(?:(e)|w): (file://.*?|/[^:]*):([0-9]{1,7}):([0-9]{1,7})\b";

/// The same as Maven says it: `[ERROR] /w/BadTest.java:[4,31] incompatible types`, or a warning. Of Kotlin's
/// compiler it is `[ERROR] file:///w/BadTest.kt:5:14 Initializer type mismatch`.
const MAVEN: &str = concat!(
    r"^\[(?:(ERROR)|WARNING)\] (file://.*?|/[^:]*|[A-Za-z]:[^:]*)",
    r":\[?([0-9]{1,7})[,:]([0-9]{1,7})\b",
);

/// What a call of Java's names.
pub(super) struct JavaCall<'a> {
    /// With its package.
    pub(super) class: &'a str,
    pub(super) file: &'a str,
    pub(super) line: usize,
}

impl JavaCall<'_> {
    /// The directory of its package, which Java's files are in.
    fn directory(&self) -> Option<String> {
        let (package, _) = self.class.rsplit_once('.')?;
        Some(package.replace('.', "/"))
    }

    /// Its file, in that directory.
    pub(super) fn path(&self) -> String {
        match self.directory() {
            Some(directory) => format!("{directory}/{}", self.file),
            None => self.file.to_owned(),
        }
    }
}

/// The call that [`JAVA_CALL`] found.
pub(super) fn java_call<'a>(found: &regex::Captures<'a>) -> Option<JavaCall<'a>> {
    let line = found.get(3)?.as_str().parse().ok();
    Some(JavaCall {
        class: found.get(1)?.as_str(),
        file: found.get(2)?.as_str(),
        line: line.filter(|line| *line > 0)?,
    })
}

/// Where in `line` a call as vitest writes it, ` ❯ NAME PATH:5:13`, has its path, with the line and the
/// column. A path with blanks is known only if it is `file`, whose failure is told.
pub(super) fn vitest_call(line: &str, file: &str) -> Option<(Range<usize>, usize, usize)> {
    let mark = " ❯ ";
    let call = line.strip_prefix(mark)?;
    let number = |text: &str| {
        let digits = (1..=7).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| text.parse().ok()).flatten()
    };
    let (call, column) = call.rsplit_once(':')?;
    let (call, row) = call.rsplit_once(':')?;
    let own = (call.strip_suffix(file))
        .filter(|before| !file.is_empty() && (before.is_empty() || before.ends_with(' ')));
    let from = own.map_or_else(|| call.rfind(' ').map_or(0, |at| at + 1), str::len);
    let path = &call[from..];
    let place = (
        mark.len() + from..mark.len() + call.len(),
        number(row)?,
        number(column)?,
    );
    names_a_file(path).then_some(place)
}

/// The file whose failure a line of vitest's tells, ` FAIL  FILE > NAME`.
pub(super) fn vitest_file(line: &str) -> Option<&str> {
    let (file, _) = line.strip_prefix(" FAIL  ")?.split_once(" > ")?;
    Some(file)
}

/// The patterns, made once for a run on its thread; the tests build each.
#[derive(Debug)]
struct Patterns {
    /// A place anywhere in a line.
    place: Option<Regex>,
    /// A place that is all of its line, after rustc's arrow.
    arrow: Option<Regex>,
    /// An absolute one that its line begins with.
    absolute: Option<Regex>,
    /// One as Python names it.
    python: Option<Regex>,
    /// One as C's `assert` names it.
    assertion: Option<Regex>,
    ocaml: Option<Regex>,
    typescript: Option<Regex>,
    /// One as Node names a call, and where a test of its runner is made.
    call: Option<Regex>,
    made: Option<Regex>,
    /// One as jest names a call.
    jest: Option<Regex>,
    java: Option<Regex>,
    /// An error of a compiler, as Kotlin's says it, and as Maven does.
    compiler: [Option<Regex>; 2],
    /// The two forms of a call in Dart.
    dart: [Option<Regex>; 2],
    /// What a line that says how bad things are begins with, as rustc, cargo and `just` write it.
    head: Option<Regex>,
    /// What follows a place that says how bad it is.
    after: Option<Regex>,
}

impl Patterns {
    fn new() -> Self {
        let pattern = |pattern: &str| Regex::new(pattern).ok();
        Self {
            place: pattern(r#"([^\s:()\[\]{}<>"'`,;=|]+):([0-9]{1,7})\b(?::([0-9]{1,7})\b)?"#),
            arrow: pattern(r"^\s*(-->|:::)\s+(\S.*?):([0-9]{1,7})(?::([0-9]{1,7}))?\s*$"),
            absolute: pattern(r"^(/[^:]*):([0-9]{1,7})(?::([0-9]{1,7}))?:"),
            python: pattern(r#"^\s*File "([^"<]+)", line ([0-9]{1,7})\b"#),
            assertion: pattern(ASSERTION),
            ocaml: ocaml::pattern(),
            typescript: tsc::pattern(),
            call: pattern(NODE_CALL),
            made: pattern(r"^test at ([^:]+):([0-9]{1,7}):([0-9]{1,7})$"),
            jest: pattern(JEST_CALL),
            java: pattern(JAVA_CALL),
            compiler: [pattern(KOTLIN), pattern(MAVEN)],
            dart: [pattern(DART_CALL), pattern(DART_FRAME)],
            head: pattern(r"^(error|warning|note|help)(?:\[[^\]]*\])?:"),
            after: pattern(
                r"^[:,]?\s*(?i:(?:fatal )?(error)|(warning)|(note|info|help)|(?:-\[\S+ \S+\]|\S+) : Test (skipped))\b",
            ),
        }
    }
}

/// Reads a run's output as it comes, whole lines at a time.
#[derive(Debug)]
pub(in crate::app) struct Reader {
    patterns: Arc<Patterns>,
    /// How bad what the last line that said so is.
    last: RunSeverity,
    told: Told,
    /// The place of OCaml's whose word is still to come.
    open: ocaml::Open,
    /// The directory that the lines are from, where the tool's machine form tells it.
    at: Option<Arc<str>>,
    /// Whether Gradle or Maven says again what went wrong.
    again: bool,
    /// The file whose failure vitest tells.
    file: String,
    errors: usize,
    others: usize,
    words: usize,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            patterns: Arc::new(Patterns::new()),
            last: RunSeverity::Error,
            told: Told::default(),
            open: ocaml::Open::default(),
            at: None,
            again: false,
            file: String::new(),
            errors: 0,
            others: 0,
            words: 0,
        }
    }
}

impl Reader {
    /// Adds `text` as [`Self::read`] does, whose paths are from the directory `at`, if one is told.
    pub(in crate::app) fn read_in(&mut self, text: &str, at: Option<&Arc<str>>, out: &mut RunText) {
        self.at = at.cloned();
        self.read(text, out);
    }

    /// Adds `text`, whole lines, to `out`, with what they name.
    pub(in crate::app) fn read(&mut self, text: &str, out: &mut RunText) {
        let mut start = out.text.len();
        out.text.push_str(text);
        for whole in text.split_inclusive('\n') {
            let line = whole.trim_end_matches('\n');
            let line = &line[..line.floor_char_boundary(MAX_LINE.min(line.len()))];
            self.line(line, start, out);
            start += whole.len();
        }
    }

    fn line(&mut self, line: &str, start: usize, out: &mut RunText) {
        let of = self.told.line(line);
        if self.ocaml_s(line, of, start, out) || self.typescript_s(line, of, start, out) {
            return;
        }
        if let Some(head) = self
            .patterns
            .head
            .as_ref()
            .and_then(|head| head.captures(line))
            && let Some(word) = head.get(1)
        {
            self.last = severity(word.as_str());
            self.word(word.range(), self.last, start, out);
        } else if let Some(at) = line.find("FAILED") {
            self.word(at..at + "FAILED".len(), RunSeverity::Error, start, out);
        }
        let patterns = [&self.patterns.python, &self.patterns.assertion];
        let alone = (patterns.into_iter().flatten()).find_map(|form| form.captures(line));
        if let Some(found) = alone {
            self.place(&found, 1, (RunSeverity::Error, of), start, out);
            return;
        }
        if self.java_s(line, of, start, out) {
            return;
        }
        if let Some(file) = vitest_file(line) {
            file.clone_into(&mut self.file);
        }
        // Most lines name none.
        if !line.contains(':') {
            return;
        }
        if let Some(arrow) = self
            .patterns
            .arrow
            .as_ref()
            .and_then(|arrow| arrow.captures(line))
        {
            let bad = if &arrow[1] == "-->" {
                self.last
            } else {
                RunSeverity::Note
            };
            self.place(&arrow, 2, (bad, Of::Alone), start, out);
            return;
        }
        if self.script_s(line, of, start, out) {
            return;
        }
        let mut from = 0;
        if let Some(absolute) = self
            .patterns
            .absolute
            .as_ref()
            .and_then(|of| of.captures(line))
        {
            from = self.found(line, &absolute, of, start, out);
        }
        let patterns = Arc::clone(&self.patterns);
        let Some(place) = patterns.place.as_ref() else {
            return;
        };
        for found in place.captures_iter(&line[from..]) {
            if names_a_file(&found[1]) {
                self.found(&line[from..], &found, of, start + from, out);
            }
        }
    }

    /// Adds the place that `line` names if a compiler wrote it as [`KOTLIN`] or [`MAVEN`] say, or if it is a call of Java's, in the
    /// directory of its package; and says whether it is one. Notes where Gradle says errors again.
    fn java_s(&mut self, line: &str, of: Of, start: usize, out: &mut RunText) -> bool {
        match line {
            "* What went wrong:" => self.again = self.errors > 0,
            "* Try:" => self.again = false,
            _ if line.starts_with("[ERROR] Failed to execute goal ") => {
                self.again = self.errors > 0;
            }
            // Maven's own calls, and its list of the tests that failed, `[ERROR]   OneTest.adds:11 WHY`: no files.
            _ if line.starts_with("[ERROR] \tat ") || is_maven_s_list(line) => return true,
            _ => {}
        }
        let patterns = Arc::clone(&self.patterns);
        let compiler = (patterns.compiler.iter().flatten()).find_map(|form| form.captures(line));
        if let Some(found) = compiler {
            let bad = match found.get(1) {
                Some(_) => RunSeverity::Error,
                None => RunSeverity::Warning,
            };
            self.place(&found, 2, (bad, of), start, out);
            return true;
        }
        let Some(found) = (patterns.java.as_ref()).and_then(|form| form.captures(line)) else {
            return false;
        };
        let (Some(call), Some(file), Some(line)) = (java_call(&found), found.get(2), found.get(3))
        else {
            return false;
        };
        let (name, at) = (
            call.file.to_owned(),
            start + file.start()..start + line.end(),
        );
        let before = out.places.len();
        self.put(name, at, (call.line, None), (RunSeverity::Error, of), out);
        if let Some(place) = out.places.get_mut(before) {
            place.directory = call.directory().map(Into::into);
        }
        true
    }

    /// Adds the place that `line` names if Node, jest, vitest or Dart wrote it so, and says whether it is
    /// read: one of Node's own code names none.
    fn script_s(&mut self, line: &str, of: Of, start: usize, out: &mut RunText) -> bool {
        let patterns = Arc::clone(&self.patterns);
        for form in [&patterns.call, &patterns.made, &patterns.jest]
            .into_iter()
            .chain(&patterns.dart)
            .flatten()
        {
            if let Some(call) = form.captures(line) {
                self.place(&call, 1, (RunSeverity::Error, of), start, out);
                return true;
            }
        }
        if is_in_node(line) || is_in_dart(line) {
            return true;
        }
        if let Some((path, row, column)) = vitest_call(line, &self.file) {
            let end = path.end + format!(":{row}:{column}").len();
            let named = line[path.clone()].to_owned();
            let at = start + path.start..start + end.min(line.len());
            self.put(
                named,
                at,
                (row, Some(column)),
                (RunSeverity::Error, of),
                out,
            );
            return true;
        }
        false
    }

    /// Adds the place `found` in `line`, as bad as what follows it says; where it ends.
    fn found(
        &mut self,
        line: &str,
        found: &regex::Captures<'_>,
        of: Of,
        start: usize,
        out: &mut RunText,
    ) -> usize {
        let end = found.get(3).or(found.get(2)).map_or(0, |last| last.end());
        let after = self
            .patterns
            .after
            .as_ref()
            .and_then(|after| after.captures(&line[end..]));
        let word = after.and_then(|after| after.iter().skip(1).flatten().next());
        let bad = word.map_or(RunSeverity::Error, |word| severity(word.as_str()));
        self.place(found, 1, (bad, of), start, out);
        if let Some(word) = word {
            self.word(end + word.start()..end + word.end(), bad, start, out);
        }
        end
    }

    /// Adds the place whose path, line and column are `found`'s groups from `first`.
    fn place(
        &mut self,
        found: &regex::Captures<'_>,
        first: usize,
        (severity, of): (RunSeverity, Of),
        start: usize,
        out: &mut RunText,
    ) {
        let number = |at: usize| {
            (found.get(at))
                .and_then(|of| of.as_str().parse().ok())
                .filter(|of: &usize| *of > 0)
        };
        let (Some(path), Some(line)) = (found.get(first), number(first + 1)) else {
            return;
        };
        let Some(named) = file_of(path.as_str()) else {
            return;
        };
        let end = (found.get(first + 2).or(found.get(first + 1))).map_or(path.end(), |of| of.end());
        let at = start + path.start()..start + end;
        self.put(named, at, (line, number(first + 2)), (severity, of), out);
    }

    /// Adds the place in the file `path`, which the output names at `at`.
    fn put(
        &mut self,
        path: String,
        at: Range<usize>,
        (line, column): (usize, Option<usize>),
        (severity, of): (RunSeverity, Of),
        out: &mut RunText,
    ) {
        let (severity, trace) = match of {
            Of::Alone if self.again => (RunSeverity::Note, None),
            Of::Alone => (severity, None),
            Of::Notes => (RunSeverity::Note, None),
            Of::Call(trace) => (severity, Some(trace)),
        };
        let count = match severity {
            RunSeverity::Error => &mut self.errors,
            RunSeverity::Warning | RunSeverity::Note => &mut self.others,
        };
        if *count >= MAX_FOUND {
            return;
        }
        *count += 1;
        out.places.push(RunPlace {
            range: Some(at),
            severity,
            path,
            directory: self.told.directory().or_else(|| self.at.clone()),
            trace,
            line,
            column,
        });
    }

    fn word(&mut self, at: Range<usize>, bad: RunSeverity, start: usize, out: &mut RunText) {
        if self.words < MAX_FOUND && bad != RunSeverity::Note {
            self.words += 1;
            out.words.push((start + at.start..start + at.end, bad));
        }
    }
}

fn severity(word: &str) -> RunSeverity {
    match word.to_ascii_lowercase().as_str() {
        "error" => RunSeverity::Error,
        "warning" => RunSeverity::Warning,
        _ => RunSeverity::Note,
    }
}

/// Whether `path`, what a number follows, may be a file: not a time, a count, a word or an
/// address, whose `//` follows the scheme's colon.
pub(super) fn names_a_file(path: &str) -> bool {
    !path.starts_with("//")
        && path.contains(char::is_alphabetic)
        && (path.contains(['.', '/']) || BUILD_FILES.contains(&path))
}

/// The path that `text` names: itself, or that of a `file:` address, its `%5B` read as `[`. `None` for
/// an address with a host, of another computer, or with what no path has.
pub(super) fn file_of(text: &str) -> Option<String> {
    if !text.starts_with("file://") {
        // jest writes `/w/(g)/a.js` as `/w/(g)../../a.js`, with as many as the run's directory is deep.
        if let Some((before, after)) = text.rsplit_once(")../") {
            let after = after.trim_start_matches("../");
            return Some(format!("{before})/{after}"));
        }
        return Some(text.to_owned());
    }
    let path = Some(text).filter(|text| text.starts_with("file:///"))?;
    let path = oso_lsp::uri::to_path(path)?.into_os_string();
    let path = path.into_string().ok()?;
    (!path.contains(char::is_control)).then_some(path)
}

/// Whether `line` is of the list of tests that Maven ends with, whose `OneTest.adds:11` is a test and its line.
fn is_maven_s_list(line: &str) -> bool {
    (line.strip_prefix("[ERROR]   "))
        .and_then(|rest| rest.split(':').next())
        .is_some_and(|test| !test.starts_with(char::is_whitespace) && !test.contains(['/', '\\']))
}

/// Whether `line` is a call in Node's own code, which is no file.
fn is_in_node(line: &str) -> bool {
    (line.trim_start().strip_prefix("at "))
        .is_some_and(|call| call.starts_with("node:") || call.contains(" (node:"))
}

/// Whether `line` is a call as Dart itself writes it, in a package or in Dart's own code: no file from here.
fn is_in_dart(line: &str) -> bool {
    line.trim_start().starts_with('#')
        && [" (package:", " (dart:"].iter().any(|of| line.contains(of))
}

/// Takes what lies before `at`, a line's start, out of `text`, with its places.
pub(in crate::app) fn split_front(text: &mut RunText, at: usize) -> RunText {
    let rest = text.text.split_off(at);
    let places = text
        .places
        .partition_point(|place| (place.range.as_ref()).is_some_and(|range| range.start < at));
    let words = text.words.partition_point(|(range, _)| range.start < at);
    let mut later = RunText {
        text: rest,
        places: text.places.split_off(places),
        words: text.words.split_off(words),
    };
    for place in &mut later.places {
        place.range = place.range.take().map(|r| r.start - at..r.end - at);
    }
    for (range, _) in &mut later.words {
        *range = range.start - at..range.end - at;
    }
    std::mem::replace(text, later)
}

#[cfg(test)]
#[path = "read_tests.rs"]
mod tests;
