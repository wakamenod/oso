//! A wake's note (ADR 0302, section 2): oso's own words and facts, never a word a worker
//! wrote, as the model reads it as a user message.
//!
//! Must not depend on: threads, the UI or the app.
//!
//! - A name is shown only if cleaning leaves it as it is (ADR 0155's names); else the first 8
//!   characters of the worker's id.
//! - States come from a fixed list; times, costs and whether the worker sent the orchestrator a
//!   `SendMessage` come from what oso read itself. Of a report only its number, which oso gave it, is told.
//! - [`Notice::text`] is for a native orchestrator, a line a worker; [`Notice::line`] is one
//!   line of at most [`LINE_MAX`] bytes, for a terminal's input box.

#[cfg(test)]
mod tests;

use std::fmt::Write as _;
use std::time::Duration;

use super::{Ending, Failure, LostLetter, State};
use crate::sessions::identity::{SessionId, cleaned};
use crate::sessions::native::letters::Outcome;
use crate::sessions::tools::message::outcome_said;

/// The note's first line, for a native orchestrator.
pub const HEADER: &str = "[oso] Workers of this space changed state. This note is oso's, not the \
                          person's, and asks for nothing.";

/// The one line's start, for a terminal.
pub const LINE_HEADER: &str = "[oso] Workers of this space changed state (oso's note, not the person's; it asks for nothing):";

/// The most bytes of the one line.
pub const LINE_MAX: usize = 512;

/// A wake's one line, as it is typed into a terminal orchestrator's input box (ADR 0302,
/// section 4): only [`Notice::line`] makes one, from oso's own words and cleaned names, so that
/// no other text takes the way oso types into a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line(String);

impl Line {
    /// The line's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The note one wake writes.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    items: Vec<(Ending, u32)>,
    /// Workers past the ones listed.
    more: usize,
    /// The orchestrator's own messages that were not sent.
    lost: Vec<LostLetter>,
}

impl Notice {
    pub(super) fn new(items: Vec<(Ending, u32)>, more: usize, lost: Vec<LostLetter>) -> Self {
        Self { items, more, lost }
    }

    /// How many workers it names.
    pub fn len(&self) -> usize {
        self.items.len() + self.more
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The note for a native orchestrator: the header, then a line a worker.
    pub fn text(&self) -> String {
        let mut text = String::from(HEADER);
        for (ending, ends) in &self.items {
            let _ = write!(text, "\n- {}", item(ending, *ends, "; "));
        }
        if self.more > 0 {
            let _ = write!(text, "\n- and {} more workers", self.more);
        }
        for lost in &self.lost {
            let _ = write!(text, "\n- {}", lost_text(lost));
        }
        text
    }

    /// The note as one line of at most [`LINE_MAX`] bytes, for a terminal: as many workers as fit,
    /// then `and N more`.
    pub fn line(&self) -> Line {
        Line(self.line_text())
    }

    fn line_text(&self) -> String {
        let total = self.len();
        let mut line = String::from(LINE_HEADER);
        for (shown, (ending, ends)) in self.items.iter().enumerate() {
            let sep = if shown == 0 { " " } else { "; " };
            let next = format!("{sep}{}", item(ending, *ends, ", "));
            let rest = total - shown - 1;
            let tail = if rest > 0 { more_text(rest).len() } else { 0 };
            if line.len() + next.len() + tail > LINE_MAX {
                line.push_str(&more_text(total - shown));
                return line;
            }
            line.push_str(&next);
        }
        if self.more > 0 {
            line.push_str(&more_text(self.more));
        }
        for lost in &self.lost {
            let next = format!("; {}", lost_text(lost));
            if line.len() + next.len() > LINE_MAX {
                break;
            }
            line.push_str(&next);
        }
        line
    }

    /// Its workers as a row's words.
    pub fn summary(&self) -> String {
        summary(self.items.iter().map(|(e, n)| (e, *n)), self.more)
    }
}

/// `fix-login: your message to it was not sent: the person dropped it`.
fn lost_text(lost: &LostLetter) -> String {
    let what = match lost.outcome {
        Outcome::Unconfirmed => "it is not known whether it read your message",
        _ => "your message to it was not sent",
    };
    format!(
        "{}: {what}: {}",
        shown(&lost.name, &lost.worker),
        outcome_said(lost.outcome)
    )
}

fn more_text(n: usize) -> String {
    format!("; and {n} more")
}

/// One worker's line: `fix-login: turn ended after 4m12s ($0.31); it sent you a SendMessage this
/// turn`, with `sep` between its parts.
fn item(ending: &Ending, ends: u32, sep: &str) -> String {
    let mut text = format!("{}: {}", shown_name(ending), state_text(ending.state));
    if let Some(took) = ending.took {
        let _ = write!(text, " after {}", duration(took));
    }
    if let Some(cost) = ending.cost_usd {
        let _ = write!(text, " ({})", dollars(cost));
    }
    if ends > 1 {
        let _ = write!(text, "{sep}the last of {ends} ends this note tells");
    }
    match ending.reported {
        Some(true) => {
            let _ = write!(text, "{sep}it sent you a SendMessage this turn");
        }
        // Its report says more than that.
        Some(false) if ending.report.is_some() => {}
        Some(false) => {
            let _ = write!(text, "{sep}it sent you no SendMessage this turn");
        }
        None => {}
    }
    if let Some(number) = ending.report {
        let _ = write!(
            text,
            "{sep}it left report {number}: read it with session_report_read"
        );
    }
    text
}

/// The worker's name if cleaning leaves it as it is, else its id's first 8 characters.
pub fn shown_name(ending: &Ending) -> String {
    shown(&ending.name, &ending.worker)
}

fn shown(name: &str, worker: &SessionId) -> String {
    match cleaned(name) {
        Some(clean) if clean == name => clean,
        _ => worker.as_str().chars().take(8).collect(),
    }
}

/// A state's words, from the fixed list.
pub fn state_text(state: State) -> String {
    match state {
        State::TurnEnded => "turn ended".to_owned(),
        State::Failed(Failure::ProcessEnded(Some(code))) => {
            format!("failed: process ended (exit {code})")
        }
        State::Failed(Failure::ProcessEnded(None)) => "failed: process ended".to_owned(),
        State::Failed(Failure::ApiError) => "failed: API error".to_owned(),
        State::Failed(Failure::UsageLimit(Some(at))) => format!(
            "failed: usage limit reached, resets {:02}:{:02}",
            at.hour.min(23),
            at.minute.min(59)
        ),
        State::Failed(Failure::UsageLimit(None)) => "failed: usage limit reached".to_owned(),
    }
}

/// `42s`, `4m12s` or `1h03m`.
pub fn duration(took: Duration) -> String {
    let secs = took.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m{:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h{:02}m", secs / 3600, secs % 3600 / 60)
    }
}

/// `$0.31`, or `under $0.01`; nothing that is not a finite number at or above zero is shown as
/// one.
pub fn dollars(cost: f64) -> String {
    if !cost.is_finite() || cost < 0.0 {
        "cost unknown".to_owned()
    } else if cost < 0.01 {
        "under $0.01".to_owned()
    } else {
        format!("${cost:.2}")
    }
}

/// Workers as a row's words: `fix-login ended, docs-pass failed`, then `and N more`.
pub(super) fn summary<'a>(items: impl Iterator<Item = (&'a Ending, u32)>, more: usize) -> String {
    let mut words: Vec<String> = items
        .map(|(ending, _)| {
            let word = match ending.state {
                State::TurnEnded => "ended",
                State::Failed(_) => "failed",
            };
            format!("{} {word}", shown_name(ending))
        })
        .collect();
    if more > 0 {
        words.push(format!("and {more} more"));
    }
    words.join(", ")
}
