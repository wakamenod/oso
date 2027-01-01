//! What a program stops at besides its breakpoints (ADR 0371): a panic of Rust, a failure of Go, an exception
//! where it is thrown, and one of Python's that nothing catches. What an adapter is asked for, and which stop is by one of them.
//!
//! Must not depend on: threads, pipes or processes.
//!
//! - An exception is asked for by a filter that the adapter offers, and by no other.
//! - A panic is a breakpoint on a function of Rust's library, so its stop comes as any breakpoint's: it is told
//!   by the numbers that the adapter gave those breakpoints.
//! - Nothing is asked for as long as nothing is wanted. What is wanted no more is taken back.
//! - A test of Python's that is skipped, or expected to fail, says so by an exception. debugpy cannot leave these out, so
//!   the program goes on at once (the author, 2027-01-01), and nobody is told that it stood.
//! - Delve stops at a failure of Go's unless it is told not to, so it is always told what is wanted.

use std::time::Instant;

use serde_json::Value;

use super::{Asked, Course};
use crate::answer::{self, Able, GoFailure, PYTHON_ESCAPES, PYTHON_UNCAUGHT, Stopped, Throw, Why};
use crate::ask::Ask;
use crate::session::{News, Order, State, StopsAt};

/// The functions of Rust's library that every panic goes through, one that is caught too, once its message is
/// printed. They are there for a debugger's breakpoint.
const PANICS: &[&str] = &["rust_panic"];

/// Said of what an adapter cannot do.
const NO_PANIC: &str = "this debugger cannot stop at a panic";
const NO_THROW: &str = "this debugger cannot stop at such an exception";

/// The exceptions by which a test says that it is skipped or expected to fail: pytest's two and unittest's. debugpy gives
/// a class's name alone, so one of the project's own with such a name is taken for it.
const NO_FAILURES: &[&str] = &["Skipped", "XFailed", "SkipTest"];

/// What was wanted, what the adapter was asked for, and the numbers of its breakpoints for a panic.
#[derive(Debug, Default)]
pub(super) struct Halts {
    wanted: StopsAt,
    functions: Vec<&'static str>,
    /// `None` before the adapter was told any.
    filters: Option<Vec<&'static str>>,
    /// Whether the adapter says of a stop that it is a failure of Go's.
    go: bool,
    /// Whether an exception that it says a stop is by is one of Python's.
    python: bool,
    panics: Vec<i64>,
}

impl Halts {
    /// What to ask an adapter that is `able`, and what it cannot do.
    fn asks(&mut self, able: Able) -> (Vec<(Ask, Asked)>, Vec<&'static str>) {
        let (mut asks, mut cannot) = (Vec::new(), Vec::new());
        let functions = if self.wanted.rust_panics { PANICS } else { &[] };
        if functions != self.functions {
            if able.functions {
                self.functions = functions.to_vec();
                asks.push((Ask::SetFunctions(self.functions.clone()), Asked::Panics));
            } else {
                cannot.push(NO_PANIC);
            }
        }
        let offered = |throw: &&Throw| able.throws[**throw as usize];
        let throws = &self.wanted.throws;
        let mut filters: Vec<_> = (throws.iter().filter(offered))
            .map(|of| of.filter())
            .collect();
        if filters.len() < throws.len() {
            cannot.push(NO_THROW);
        }
        self.go = able.go_failures;
        if self.wanted.go_failures && able.go_failures {
            filters.extend(GoFailure::ALL.map(GoFailure::filter));
        } else if self.wanted.go_failures {
            cannot.push(NO_PANIC);
        }
        self.python = able.python_uncaught;
        for (wanted, able, filter) in [
            (
                self.wanted.python_uncaught,
                able.python_uncaught,
                PYTHON_UNCAUGHT,
            ),
            (
                self.wanted.python_escapes,
                able.python_escapes,
                PYTHON_ESCAPES,
            ),
        ] {
            if wanted && able {
                filters.push(filter);
            } else if wanted {
                cannot.push(NO_THROW);
            }
        }
        let told = self.filters.as_deref();
        let same = told.map_or(filters.is_empty() && !able.go_failures, |told| {
            told == filters
        });
        if !same {
            self.filters = Some(filters.clone());
            asks.push((Ask::SetExceptions(filters), Asked::Throws));
        }
        (asks, cannot)
    }

    /// The adapter gave the breakpoints for a panic these numbers.
    fn placed(&mut self, body: &Value) {
        let placed = answer::placed(body, self.functions.len()).unwrap_or_default();
        self.panics = placed.into_iter().filter_map(|placed| placed.id).collect();
    }

    /// Why the program stands, by what was asked for: a panic, an exception, or what the adapter says.
    pub(super) fn why(&self, stopped: &Stopped) -> Why {
        let by_panic = |hit: &i64| self.panics.contains(hit);
        let is = |of: GoFailure| stopped.kind.as_deref() == Some(of.said());
        let thrown = |words: &str| Throw::ALL.iter().any(|throw| throw.label() == words);
        match stopped.why {
            Why::Breakpoint if !stopped.hit.is_empty() && stopped.hit.iter().all(by_panic) => {
                Why::Panic
            }
            Why::Exception if stopped.words.as_deref().is_some_and(thrown) => Why::Thrown,
            Why::Exception if self.go && is(GoFailure::Panic) => Why::Panic,
            Why::Exception if self.go && is(GoFailure::Fatal) => Why::Fatal,
            Why::Exception if self.python => Why::Uncaught,
            why => why,
        }
    }

    /// Whether a program of tests stands only because one is skipped or expected to fail.
    fn is_no_failure(&self, stopped: &Stopped) -> bool {
        self.wanted.python_escapes
            && stopped.why == Why::Uncaught
            && stopped.hit.is_empty()
            && (stopped.words.as_deref()).is_some_and(|class| NO_FAILURES.contains(&class))
    }
}

impl Course {
    /// What the program is to stop at besides its breakpoints, in place of what was given before. Before the
    /// adapter takes breakpoints it is kept for then.
    pub(in crate::session) fn stops_at(&mut self, wanted: StopsAt, now: Instant) {
        if self.ending() || self.halts.wanted == wanted {
            return;
        }
        self.halts.wanted = wanted;
        if self.placed {
            self.ask_for_halts(now);
        }
    }

    pub(super) fn ask_for_halts(&mut self, now: Instant) {
        let (asks, cannot) = self.halts.asks(self.able);
        for (ask, asked) in asks {
            self.ask(&ask, asked, now);
        }
        for why in cannot {
            self.tell(News::NoStop(why.into()));
        }
    }

    /// Lets the program go on if it stands where no test failed, as if the person had said so. If that is refused it
    /// stands there again. One that the person just asked to pause stays.
    pub(super) fn pass_by(&mut self, now: Instant) {
        let State::Standing(stand) = &self.state else {
            return;
        };
        let (stop, thread) = (stand.number, stand.stopped.thread);
        if let Some(thread) = thread
            && self.halts.is_no_failure(&stand.stopped)
            && !self.asks(&Order::Pause)
        {
            self.order(stop, Order::Continue { thread }, now);
        }
    }

    /// The adapter answered what [`Course::ask_for_halts`] asked for a panic.
    pub(super) fn panics_placed(&mut self, body: &Value) {
        self.halts.placed(body);
    }
}
