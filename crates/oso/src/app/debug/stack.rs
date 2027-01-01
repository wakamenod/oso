//! What `*debug: NAME*` says (ADR 0371): how the program does, and the calls that led to where it stands,
//! a row each, those outside the project in one until it is opened.
//!
//! Must not depend on: the editor's state, a debugger or the disk.
//!
//! - What an adapter named comes here bounded and on one line, as `oso-dap` reads it.
//! - The call looked at is always in a row of its own.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::PathBuf;

use oso_core::syntax::Highlight;
use oso_dap::ask::Expression;

use super::names::readable;

/// The most calls that are kept of one stop.
pub(super) const MAX_CALLS: usize = 2000;
/// The widest names after which the places still stand in one column.
const NAME_CELLS: usize = 24;
/// How delve begins the name of the goroutine that it looks at.
pub(super) const MARK: &str = "* ";
/// The most bytes shown of a condition.
const MAX_CONDITION: usize = 200;

/// A call on the stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Call {
    /// As the debugger told it: a row shows it by [`readable`].
    pub name: String,
    /// The debugger's number for it, at this stop.
    pub frame: i64,
    /// Its file and the row in it, in the text built from: links followed if it is of the project, else as
    /// the adapter names it.
    pub place: Option<(PathBuf, usize)>,
    /// That file as the adapter names it, which is how it names a variable's too.
    pub source: Option<PathBuf>,
    /// Whether its file is one of the project's.
    pub inside: bool,
}

/// How the program does, as the first row says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Head {
    #[default]
    Starts,
    Runs,
    /// It stands, and why.
    Stands(Reason),
    /// It is over, and how.
    Over(String),
}

/// Why a program stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Reason {
    /// In a word, which is empty for another thread than the one that stopped.
    Word(&'static str),
    /// At a breakpoint with this condition, which holds, or which could not be worked out.
    Condition(Expression),
    /// At a breakpoint whose condition could not be worked out.
    WrongCondition,
    /// At a failure, and what the program says of it.
    Failure(&'static str, String),
}

impl From<&'static str> for Reason {
    fn from(word: &'static str) -> Self {
        Self::Word(word)
    }
}

impl Reason {
    pub(super) fn is_none(&self) -> bool {
        *self == Self::Word("")
    }

    /// As a message says it.
    pub(super) fn text(&self) -> String {
        match self {
            Self::Word(word) => (*word).into(),
            Self::Condition(condition) => format!("breakpoint {}", condition_shown(condition)),
            Self::WrongCondition => "the condition could not be worked out".into(),
            Self::Failure(word, said) => format!("{word}: {said}"),
        }
    }

    /// Adds it to the row that says that the program stands.
    fn say(&self, shown: &mut Shown) {
        match self {
            Self::Word("") => {}
            Self::Word(word) => shown.word(&format!("  {word}"), None),
            Self::Condition(condition) => {
                shown.word("  breakpoint  ", None);
                let condition = condition_shown(condition);
                shown.word(&condition, Some(Highlight::SessionQuiet));
            }
            Self::Failure(word, _) => shown.word(&format!("  {word}"), None),
            Self::WrongCondition => {
                shown.word("  ", None);
                shown.word(&self.text(), Some(Highlight::ListedError));
            }
        }
    }
}

/// `condition` as a row or a message shows it.
fn condition_shown(condition: &Expression) -> String {
    let condition = oso_dap::limits::shown(condition.as_str(), MAX_CONDITION);
    format!("if {condition}")
}

/// What a row of the window is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// Words alone.
    Words,
    /// The call of this number.
    Call(usize),
    /// The calls outside the project from this number on, in one row.
    Outside(usize),
    /// There are more calls than were asked for.
    More,
    /// The variable, the part of one or the scope of this number.
    Value(usize),
    /// There are more parts of the value of this number than were asked for.
    MoreValues(usize),
    /// The value of the second number, of what a key asked for with the first.
    Asked(usize, usize),
    /// There are more parts of it than were asked for.
    MoreAsked(usize, usize),
    /// The thread of this place among them.
    Thread(usize),
}

/// The calls of a program, and what is shown of them.
#[derive(Debug, Default)]
pub(super) struct Stack {
    pub head: Head,
    /// The threads, each with the debugger's number and its name.
    pub threads: Vec<(i64, String)>,
    /// The one whose calls these are.
    pub thread: Option<i64>,
    /// Whether the threads have a row each.
    pub listed: bool,
    pub calls: Vec<Call>,
    /// Whether the debugger has more calls.
    pub more: bool,
    /// Where the program stands: its innermost call in the project, or else the innermost.
    pub stands: usize,
    /// The call looked at.
    pub chosen: usize,
    /// The first call of each group outside the project that is open.
    pub open: BTreeSet<usize>,
}

/// The window's text.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Shown {
    pub text: String,
    pub marks: Vec<(Range<usize>, Highlight)>,
    pub rows: Vec<Row>,
    /// The row of the call looked at.
    pub chosen: Option<usize>,
}

impl Stack {
    /// Takes the first `calls` of another stop.
    pub(super) fn stopped(&mut self, why: impl Into<Reason>, calls: Vec<Call>, more: bool) {
        let stands = calls.iter().position(|call| call.inside).unwrap_or(0);
        *self = Self {
            head: Head::Stands(why.into()),
            threads: std::mem::take(&mut self.threads),
            thread: self.thread,
            listed: false,
            calls,
            more,
            stands,
            chosen: stands,
            open: BTreeSet::new(),
        };
    }

    /// Adds the `calls` from `from` on of the same stop, at most [`MAX_CALLS`] in all. Only the part after
    /// those there is taken, as one asked for twice comes twice.
    pub(super) fn add(&mut self, from: usize, calls: Vec<Call>, more: bool) {
        if from != self.calls.len() {
            return;
        }
        let room = MAX_CALLS.saturating_sub(self.calls.len());
        self.more = more && calls.len() < room;
        self.calls.extend(calls.into_iter().take(room));
    }

    /// The groups the rows are made of: calls of the project one by one, neighbours outside it together.
    fn groups(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        let mut from = 0;
        std::iter::from_fn(move || {
            let first = self.calls.get(from)?;
            let rest = &self.calls[from..];
            let len = if first.inside {
                1
            } else {
                rest.iter().take_while(|call| !call.inside).count()
            };
            let group = from..from + len;
            from = group.end;
            Some(group)
        })
    }

    /// Whether the calls of `group` have a row each.
    fn is_open(&self, group: &Range<usize>) -> bool {
        self.calls[group.start].inside || self.open.contains(&group.start)
    }

    /// The caller of the call looked at that has a row, or with `up` false the one it calls.
    pub(super) fn beside(&self, up: bool) -> Option<usize> {
        let mut shown = (self.groups())
            .filter(|group| self.is_open(group))
            .flatten();
        if up {
            shown.find(|call| *call > self.chosen)
        } else {
            shown.take_while(|call| *call < self.chosen).last()
        }
    }

    /// Opens the calls outside the project from `first` on, or closes them.
    pub(super) fn turn(&mut self, first: usize) {
        if !self.open.remove(&first) {
            self.open.insert(first);
            return;
        }
        // The call looked at keeps a row.
        let group = self.groups().find(|group| group.start == first);
        if group.is_some_and(|group| group.contains(&self.chosen)) {
            self.chosen = self.stands;
        }
    }

    /// The text, as the program does now.
    pub(super) fn shown(&self) -> Shown {
        let mut shown = Shown::default();
        let old = matches!(self.head, Head::Runs);
        match &self.head {
            Head::Starts => shown.word("starting", Some(Highlight::SessionQuiet)),
            Head::Runs => shown.word("running", Some(Highlight::SessionWorking)),
            Head::Stands(why) => {
                shown.word("stopped", Some(Highlight::SessionAlert));
                why.say(&mut shown);
                let at = (self.threads.iter()).position(|(id, _)| Some(*id) == self.thread);
                if let Some(at) = at.filter(|_| self.threads.len() > 1) {
                    let threads = format!("   thread {} of {}", at + 1, self.threads.len());
                    shown.word(&threads, Some(Highlight::SessionQuiet));
                }
            }
            Head::Over(how) => shown.word(how, None),
        }
        shown.end(Row::Words);
        // Below, as it can be long.
        if let Head::Stands(Reason::Failure(_, said)) = &self.head {
            shown.word(&format!("  {said}"), None);
            shown.end(Row::Words);
        }
        if self.listed && !old {
            shown.word("Threads", Some(Highlight::Heading));
            shown.end(Row::Words);
            for (at, (id, name)) in self.threads.iter().enumerate() {
                shown.arrow(Some(*id) == self.thread);
                shown.word(&format!("{}  {name}", at + 1), None);
                shown.end(Row::Thread(at));
            }
        }
        if self.calls.is_empty() {
            return shown;
        }
        shown.word("Stack", Some(Highlight::Heading));
        shown.end(Row::Words);
        let names = (self.groups().filter(|group| self.is_open(group)).flatten())
            .map(|call| readable(&self.calls[call].name).chars().count())
            .filter(|cells| *cells <= NAME_CELLS)
            .max()
            .unwrap_or(0);
        for group in self.groups() {
            let open = self.is_open(&group);
            if !self.calls[group.start].inside {
                let stands = !open && !old && group.contains(&self.stands);
                shown.arrow(stands);
                let sign = if open { "\u{25be} " } else { "" };
                let (count, s) = (group.len(), if group.len() == 1 { "" } else { "s" });
                let words = if group.start == 0 {
                    format!("{sign}{count} call{s} outside the project")
                } else {
                    format!("{sign}{count} more, outside the project")
                };
                shown.word(&words, Some(Highlight::SessionQuiet));
                if !open && group.contains(&self.chosen) {
                    shown.chosen = Some(shown.rows.len());
                }
                shown.end(Row::Outside(group.start));
            }
            if open {
                for call in group {
                    self.call(&mut shown, call, names, old);
                }
            }
        }
        if self.more {
            shown.word("  more calls\u{2026}", Some(Highlight::SessionQuiet));
            shown.end(Row::More);
        }
        shown
    }

    /// The row of the call `at`, its place after `names` cells; dimmed if it is `old`.
    fn call(&self, shown: &mut Shown, at: usize, names: usize, old: bool) {
        let call = &self.calls[at];
        shown.arrow(at == self.stands && !old);
        let dim = (old || !call.inside).then_some(Highlight::SessionQuiet);
        let name = if call.name.is_empty() {
            "(no name)".into()
        } else {
            readable(&call.name)
        };
        shown.word(&name, dim);
        if let Some((path, row)) = &call.place {
            let gap = names.saturating_sub(name.chars().count()) + 2;
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            let file = oso_dap::limits::shown(&file, 256);
            shown.word(&" ".repeat(gap), None);
            shown.word(
                &format!("{file}:{}", row + 1),
                Some(Highlight::SessionQuiet),
            );
        }
        if at == self.chosen && !old {
            shown.chosen = Some(shown.rows.len());
        }
        shown.end(Row::Call(at));
    }
}

impl Shown {
    pub(super) fn word(&mut self, word: &str, face: Option<Highlight>) {
        let start = self.text.len();
        self.text += word;
        if let Some(face) = face {
            self.marks.push((start..self.text.len(), face));
        }
    }

    /// The start of a row, with the arrow where the program stands.
    fn arrow(&mut self, stands: bool) {
        if stands {
            self.word("\u{25b6} ", Some(Highlight::SessionAlert));
        } else {
            self.word("  ", None);
        }
    }

    pub(super) fn end(&mut self, row: Row) {
        self.text.push('\n');
        self.rows.push(row);
    }
}

#[cfg(test)]
mod tests;
