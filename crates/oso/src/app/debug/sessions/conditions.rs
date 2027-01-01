//! A stop at a breakpoint with a condition (ADR 0371): which one it was, and whether LLDB says that it could not
//! work the condition out.
//!
//! Must not depend on: how the window shows it.
//!
//! - The stop itself does not tell a condition that holds from one that LLDB could not work out. LLDB's words on
//!   that come behind the stop, as its own output: a line for the person, not a message of the protocol. So the
//!   condition is shown at once, which is right in both cases, and the words change it if they come.
//! - They count only in what LLDB says itself, never in what the program prints, and only with the number of the
//!   breakpoint that the program stands at. Worded another way they are not known, and stand in the output alone.

use std::path::Path;

use oso_dap::answer::{Stopped, Why};
use oso_dap::ask::Expression;
use oso_dap::session::{Stand, State};

use super::super::shown::Hit;
use super::super::stack::{Head, Reason};
use super::Live;
use super::stops::words;
use crate::app::App;

/// How LLDB's words begin, before the breakpoint's number.
const WRONG: &str = "error: stopped due to an error evaluating condition of breakpoint ";

/// The most bytes shown of what a program says of its failure.
const MAX_FAILURE: usize = 200;

/// The most numbers of breakpoints kept that LLDB's words named at one stop.
const MAX_WRONG: usize = 64;

/// The numbers of the breakpoints whose condition could not be worked out, by the adapter's words `said`.
pub(super) fn wrong(said: &str) -> impl Iterator<Item = i64> + '_ {
    (said.lines())
        .filter_map(|line| line.strip_prefix(WRONG))
        .filter_map(|rest| {
            let end = rest.find(|c: char| !c.is_ascii_digit())?;
            rest[..end].parse().ok()
        })
}

/// The breakpoint with a condition that a program stands at.
#[derive(Debug)]
pub(super) struct StoodAt {
    stop: u64,
    /// The adapter's number for it.
    id: Option<i64>,
    condition: Expression,
    /// Its condition could not be worked out.
    wrong: bool,
}

impl StoodAt {
    pub(super) fn new(stop: u64, hit: Hit) -> Self {
        Self {
            stop,
            id: hit.id,
            condition: hit.condition,
            wrong: false,
        }
    }
}

impl Live {
    /// Notes the breakpoint with a condition that the program stands at, at `stand`, if it is one: by what the
    /// adapter says of the stop, or else by the line `at` where it stands, once that is known.
    pub(super) fn note_condition(&mut self, stand: &Stand, at: Option<(&Path, usize)>) {
        let known = (self.stood_at.as_ref()).is_some_and(|of| of.stop == stand.number);
        if known || stand.stopped.why != Why::Breakpoint {
            return;
        }
        let hit = self.fates.hit(&stand.stopped.hit, at);
        self.stood_at = hit.map(|hit| StoodAt::new(stand.number, hit));
        self.take_wrong();
    }

    /// Takes in which conditions could not be worked out. Whether that of the breakpoint stood at is one, and was
    /// not known to be.
    fn take_wrong(&mut self) -> bool {
        let Some(of) = &mut self.stood_at else {
            return false;
        };
        let wrong = of.id.is_some_and(|id| self.wrong.contains(&id));
        wrong && !std::mem::replace(&mut of.wrong, true)
    }

    /// Why the program stands at `stand`.
    pub(super) fn reason(&self, stand: &Stand) -> Reason {
        match self.stood_at.as_ref().filter(|of| of.stop == stand.number) {
            Some(of) if of.wrong => Reason::WrongCondition,
            Some(of) => Reason::Condition(of.condition.clone()),
            None => failure(&stand.stopped, self.tested.is_some())
                .unwrap_or_else(|| words(stand.stopped.why).into()),
        }
    }
}

/// The failure that the program stands at with what it says of it, which Go prints only as the program goes on, and
/// Python as it ends. In a program of `tests` what runs them catches every exception, so there it is one that the
/// project's own code lets go.
fn failure(stopped: &Stopped, tests: bool) -> Option<Reason> {
    if stopped.why == Why::Uncaught {
        let class = stopped.words.as_ref()?;
        let said = match &stopped.kind {
            Some(text) if text != class => format!("{class}: {text}"),
            _ => class.clone(),
        };
        let said = oso_dap::limits::shown(&said, MAX_FAILURE);
        let word = if tests {
            "an exception that leaves your code"
        } else {
            words(stopped.why)
        };
        return Some(Reason::Failure(word, said));
    }
    let fails = matches!(stopped.why, Why::Panic | Why::Fatal);
    let said =
        (stopped.words.as_ref()).filter(|words| fails && Some(*words) != stopped.kind.as_ref())?;
    Some(Reason::Failure(
        words(stopped.why),
        oso_dap::limits::shown(said, MAX_FAILURE),
    ))
}

impl App {
    /// The adapter said that the conditions of the breakpoints numbered `wrong` could not be worked out: the
    /// window of the session `at` says so if its program stands at one of them.
    pub(super) fn conditions_wrong(&mut self, at: usize, wrong: Vec<i64>) {
        let live = &mut self.debugger.live[at];
        if wrong.is_empty() || !matches!(live.state, State::Standing(_)) {
            return;
        }
        let room = MAX_WRONG.saturating_sub(live.wrong.len());
        live.wrong.extend(wrong.into_iter().take(room));
        if !live.take_wrong() {
            return;
        }
        let (root, name) = (live.root().to_owned(), live.name.clone());
        self.change_calls(&root, |stack| {
            if let Head::Stands(reason) = &mut stack.head
                && !reason.is_none()
            {
                *reason = Reason::WrongCondition;
            }
        });
        if !self.calls_show(&root) {
            let said = format!("{name} stopped: {}", Reason::WrongCondition.text());
            self.editor.echo_withheld_text(said);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lldb_s_words_on_a_condition_are_known_by_their_start_alone() {
        let of = |said: &str| wrong(said).collect::<Vec<_>>();
        let said = "error: stopped due to an error evaluating condition of breakpoint 12.1: \"nosuch == 1\"\nCouldn't parse conditional expression:\n";
        assert_eq!(of(said), [12]);
        assert_eq!(of(&said.repeat(2)), [12, 12]);
        for other in [
            "",
            "Couldn't parse conditional expression:\n",
            "a: error: stopped due to an error evaluating condition of breakpoint 1.1: \"x\"\n",
            "error: stopped due to an error evaluating condition of breakpoint x\n",
            "error: stopped due to an error evaluating condition of breakpoint 1",
            "error: stopped due to an error evaluating condition of breakpoint 99999999999999999999.1\n",
        ] {
            assert_eq!(of(other), [0; 0], "{other:?}");
        }
    }
}
