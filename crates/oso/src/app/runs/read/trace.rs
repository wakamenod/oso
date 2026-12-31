//! Which of a run's lines tell the calls that led to a failure, and in what directory a tool said
//! it is (ADR 0361, step 2): state over a run's lines, one at a time.
//!
//! Must not depend on: the editor, the file system or threads; these are rules over text.
//!
//! - **A trace** is told by its first line, or by the form of its calls, and ends at the first line
//!   that is none of it. Each call's place is one of the same failure's.
//! - Python tells the call that failed last; Node, Java, Ruby, Go and Dart tell it first. A Rust
//!   backtrace's calls are notes, as the panic's own line has named its place.
//! - Of one trace, the first [`MAX_CALLS`] calls count, but all of Python's, whose last counts
//!   most.
//! - **A directory** is what `make`, `ninja` or dune said it enters, until it leaves it.

use std::sync::Arc;

use oso_core::editor::RunTrace;

/// The most calls of one failure that count; the others are notes.
const MAX_CALLS: usize = 100;
/// The most directories entered one in another that are kept.
const MAX_DIRECTORIES: usize = 64;

/// How a trace's lines look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Python's, whose first line begins at this column.
    Python(usize),
    /// `at NAME (PATH:LINE:COLUMN)`, as Node and Java write calls.
    At,
    /// `PATH:LINE:in 'NAME'`, as Ruby does.
    Ruby,
    /// A goroutine's, up to an empty line; one that did not fail is not `running`.
    Go { running: bool },
    /// Dart's, as itself or its `test` package writes them.
    Dart,
    /// A Rust backtrace.
    Rust,
}

/// What the places of a line are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Of {
    /// Each its own.
    Alone,
    /// Calls of one failure.
    Call(RunTrace),
    /// Notes, whatever else the line says.
    Notes,
}

/// The trace the lines are in, and the directories entered.
#[derive(Debug, Default)]
pub(super) struct Told {
    now: Option<Kind>,
    /// How many traces were told, and how many calls of the last.
    traces: usize,
    calls: usize,
    directories: Vec<Arc<str>>,
}

impl Told {
    /// The directory that the tool is in, as it said.
    pub(super) fn directory(&self) -> Option<Arc<str>> {
        self.directories.last().cloned()
    }

    /// Reads `line`, which follows the one read last: what its places are.
    pub(super) fn line(&mut self, line: &str) -> Of {
        let words = line.trim_start();
        let column = line.len() - words.len();
        self.moves(words);
        if !self.now.is_some_and(|kind| goes_on(kind, words, column)) {
            self.now = begins(words, column);
            if self.now.is_some() {
                self.traces += 1;
                self.calls = 0;
            }
        }
        let Some(kind) = self.now else {
            // What C's compilers say before an error in a file that another includes.
            let includes =
                words.starts_with("In file included from ") || words.starts_with("from ");
            return if includes { Of::Notes } else { Of::Alone };
        };
        let last = matches!(kind, Kind::Python(_));
        self.calls += usize::from(line.contains(':'));
        if matches!(kind, Kind::Rust | Kind::Go { running: false })
            || (!last && self.calls > MAX_CALLS)
        {
            return Of::Notes;
        }
        Of::Call(RunTrace {
            number: self.traces,
            last,
        })
    }

    /// Notes a directory that `make`, `ninja` or dune says it enters or leaves.
    fn moves(&mut self, words: &str) {
        // dune says no name of its own before it.
        if words.starts_with("Entering directory '") || words.starts_with("Leaving directory '") {
            self.moved(words);
            return;
        }
        let Some((tool, said)) = words.split_once(": ") else {
            return;
        };
        let tool = tool.split('[').next().unwrap_or(tool);
        if tool.ends_with("make") || tool == "ninja" {
            self.moved(said);
        }
    }

    fn moved(&mut self, said: &str) {
        if let Some(named) = said.strip_prefix("Entering directory ") {
            let named = named.trim_matches(['`', '\'', '"', '‘', '’', '\r']);
            if self.directories.len() < MAX_DIRECTORIES {
                self.directories.push(named.into());
            }
        } else if said.starts_with("Leaving directory ") {
            self.directories.pop();
        }
    }
}

/// The trace that a line of `words` at `column` begins, if it begins one.
fn begins(words: &str, column: usize) -> Option<Kind> {
    if words.starts_with("Traceback (most recent call last)") {
        Some(Kind::Python(column))
    } else if words.starts_with("goroutine ") && words.trim_end().ends_with("]:") {
        let running = words.contains("[running");
        Some(Kind::Go { running })
    } else if words.trim_end() == "stack backtrace:" {
        Some(Kind::Rust)
    } else if is_at(words) {
        Some(Kind::At)
    } else if is_ruby(words) {
        Some(Kind::Ruby)
    } else if is_dart(words) {
        Some(Kind::Dart)
    } else {
        None
    }
}

/// Whether a line of `words` at `column` is of the trace of `kind` before it.
fn goes_on(kind: Kind, words: &str, column: usize) -> bool {
    match kind {
        Kind::Python(head) => !words.trim_end().is_empty() && column > head,
        // Java names no line of its own code that is not Java.
        Kind::At => {
            is_at(words)
                || (words.starts_with("at ") && words.trim_end().ends_with(')'))
                || words.starts_with("Caused by: ")
                || words.starts_with("... ")
        }
        Kind::Ruby => is_ruby(words),
        Kind::Dart => {
            is_dart(words)
                || words.contains("asynchronous gap")
                || words.starts_with("<asynchronous suspension>")
        }
        Kind::Go { .. } => !words.trim_end().is_empty() && !words.starts_with("goroutine "),
        Kind::Rust => {
            words.starts_with("at ")
                || (words.split_once(": "))
                    .is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        }
    }
}

/// Whether `words` are a call as Node and Java write it.
fn is_at(words: &str) -> bool {
    words.starts_with("at ") && words.contains(':')
}

/// Whether `words` are a call as Ruby writes it.
fn is_ruby(words: &str) -> bool {
    words.contains(":in '") || words.contains(":in `")
}

/// Whether `words` are a call as Dart or its `test` package writes it: `#0  NAME (ADDRESS:LINE:COLUMN)`,
/// `PATH LINE:COLUMN  NAME`, or with no line for calls in a package that are told as one.
fn is_dart(words: &str) -> bool {
    let of_others = ["package:", "dart:"];
    if words.starts_with('#') {
        return words.contains(".dart:") || words.contains("(dart:");
    }
    let Some((file, _)) = words.split_once("  ") else {
        return false;
    };
    let numbers = |text: &str| text.bytes().all(|b| b.is_ascii_digit() || b == b':');
    match file.rsplit_once(".dart ") {
        Some((_, place)) => place.contains(':') && numbers(place),
        None => !file.contains(' ') && of_others.iter().any(|of| file.starts_with(of)),
    }
}

#[cfg(test)]
#[path = "trace_tests.rs"]
mod tests;
