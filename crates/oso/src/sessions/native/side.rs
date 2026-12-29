//! A native session's side questions (ADR 0239): `/btw` typed in its composer, the question in
//! flight from its request to its answer, cancel or time-out, and the exchanges kept, which the
//! float shows and the next question sends back as `history`. The caller writes the lines this
//! makes and draws.
//!
//! Must not depend on: threads, the stream or the UI; the clock is the caller's.
//!
//! - One question is in flight at a time (Q3); one asked meanwhile is refused.
//! - A question goes only while the control layer says the CLI speaks it: on tier 2.
//! - An answer goes to the question in flight by its id. One cancelled, timed out after
//!   [`ANSWER_WAIT`], or whose process ended is answered no more: its id is forgotten, so the
//!   CLI's later answer to it is none.
//! - At most [`MAX_KEPT`] exchanges are kept, the oldest dropped first. Only those the model
//!   answered go back in `history`: the last [`MAX_HISTORY`], within [`MAX_HISTORY_BYTES`].
//! - Nothing here is written anywhere: an exchange lives as long as the session's state.

pub mod drawn;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::control::Control;
use crate::sessions::driver::claude::wire::control::cancel;
use crate::sessions::driver::claude::wire::side::{self, Fallback, Past, Progress, SideAnswer};
use crate::sessions::driver::request::Request;

/// How long a side question has to be answered (Q10).
pub const ANSWER_WAIT: Duration = Duration::from_secs(120);
/// The most exchanges sent back in `history`.
pub const MAX_HISTORY: usize = 10;
/// The most bytes of questions, answers and notices sent back in `history`.
pub const MAX_HISTORY_BYTES: usize = 64 << 10;
/// The most exchanges kept.
pub const MAX_KEPT: usize = 100;
/// The word that makes the composer's text a side question.
pub const COMMAND: &str = "/btw";
/// How a CLI that does not know a request says so.
const UNSUPPORTED: &str = "Unsupported control request subtype";

/// What the composer's text asks, when it is a side question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typed<'a> {
    /// `/btw` alone: show what was asked.
    Bare,
    /// `/btw` and the question, trimmed.
    Question(&'a str),
}

/// A line to write on the session's standard input, made here alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line(String);

impl Line {
    /// The line's text, ending in `\n`.
    pub(crate) fn into_text(self) -> String {
        self.0
    }
}

/// A question asked, and what came of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    pub question: String,
    pub outcome: Outcome,
}

/// What came of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The model's answer, cut to [`side::MAX_ANSWER`] if `cut`, and the model that gave it in
    /// the session model's place after a refusal.
    Answered {
        text: String,
        cut: bool,
        fallback: Option<Fallback>,
    },
    /// The CLI's own text in the answer's place: an API error, or a call to a tool.
    Synthetic(String),
    /// No answer.
    Failed(Failure),
}

/// Why a question has no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The CLI refused it, saying why.
    Refused(String),
    /// The CLI does not know the request.
    Unsupported,
    /// The answer held no text.
    NoAnswer,
    /// The person cancelled it.
    Cancelled,
    /// No answer came within [`ANSWER_WAIT`].
    TimedOut,
    /// The session's process ended before it answered.
    Ended,
}

/// Why a question was not asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// It has no text.
    Empty,
    /// Another is in flight.
    Busy,
    /// The session's CLI has yet to answer `initialize`, and has time left to.
    Starting,
    /// The session's CLI does not speak the control layer.
    NoControl,
}

/// The question in flight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub question: String,
    /// When it was asked.
    pub since: Instant,
    /// The API retry's attempt and limit, while the CLI says it retries.
    pub retry: Option<(Option<u64>, Option<u64>)>,
    id: u64,
    by: Instant,
}

/// One session's side questions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Side {
    exchanges: VecDeque<Exchange>,
    waiting: Option<Waiting>,
    /// An exchange ended that the person has not seen.
    unread: bool,
    /// What changed since the host last took it.
    changed: Option<Changed>,
}

/// What changed of a session's side questions, for the host to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Changed {
    /// The question in flight, or the exchanges, but none ended.
    Waiting,
    /// An exchange ended: answered, failed, cancelled or given up.
    Ended,
}

/// What `text`, the composer's, asks if it is a side question: `/btw` after any blanks, in any
/// case, then a blank or the end.
pub fn typed(text: &str) -> Option<Typed<'_>> {
    let text = text.trim_start();
    let word = text.get(..COMMAND.len())?;
    if !word.eq_ignore_ascii_case(COMMAND) {
        return None;
    }
    let rest = &text[COMMAND.len()..];
    if rest.chars().next().is_some_and(|c| !c.is_whitespace()) {
        return None;
    }
    Some(match rest.trim() {
        "" => Typed::Bare,
        question => Typed::Question(question),
    })
}

impl Side {
    /// Asks `question` at `now`, through `control` if the session has one: the line to write,
    /// or why it is not asked. If the line is not written, [`Side::not_written`] says so.
    pub fn ask(
        &mut self,
        control: Option<&mut Control>,
        question: &str,
        now: Instant,
    ) -> Result<Line, Refusal> {
        let question = question.trim();
        if question.is_empty() {
            return Err(Refusal::Empty);
        }
        if self.waiting.is_some() {
            return Err(Refusal::Busy);
        }
        let control = control.ok_or(Refusal::NoControl)?;
        if !control.has(Request::SideQuestion) {
            return Err(if control.initializing() {
                Refusal::Starting
            } else {
                Refusal::NoControl
            });
        }
        let id = control.ask(Request::SideQuestion);
        let line = side::request(id, question, &self.history());
        self.waiting = Some(Waiting {
            question: question.to_owned(),
            since: now,
            retry: None,
            id,
            by: now + ANSWER_WAIT,
        });
        self.note(Changed::Waiting);
        Ok(Line(line))
    }

    /// Cancels the question in flight, at the person's word: the line that tells the CLI, if
    /// one is in flight.
    pub fn cancel(&mut self, control: Option<&mut Control>) -> Option<Line> {
        let id = self.end(control, Failure::Cancelled)?;
        Some(Line(cancel(id)))
    }

    /// Forgets every exchange, so that the next question goes with no history.
    pub fn clear(&mut self) {
        self.exchanges.clear();
        self.unread = false;
        self.note(Changed::Waiting);
    }

    /// The exchanges kept, oldest first.
    pub fn exchanges(&self) -> impl DoubleEndedIterator<Item = &Exchange> + ExactSizeIterator {
        self.exchanges.iter()
    }

    /// The question in flight.
    pub fn waiting(&self) -> Option<&Waiting> {
        self.waiting.as_ref()
    }

    /// Whether an exchange ended that the person has not seen.
    pub fn unread(&self) -> bool {
        self.unread
    }

    /// The person saw the exchanges.
    pub fn seen(&mut self) {
        self.unread = false;
    }

    /// Whether something changed since [`Side::take_changed`] was last called.
    pub fn changed(&self) -> bool {
        self.changed.is_some()
    }

    /// What changed since this was last called.
    pub fn take_changed(&mut self) -> Option<Changed> {
        self.changed.take()
    }

    fn note(&mut self, changed: Changed) {
        if self.changed != Some(Changed::Ended) {
            self.changed = Some(changed);
        }
    }
}

impl Side {
    /// The line of the question in flight was not written: its process is gone.
    pub fn not_written(&mut self, control: Option<&mut Control>) {
        self.end(control, Failure::Ended);
    }

    /// The CLI says where request `id` is: whether it was the question in flight's.
    pub fn progress(&mut self, id: u64, progress: Progress) -> bool {
        let Some(waiting) = self.waiting.as_mut().filter(|waiting| waiting.id == id) else {
            return false;
        };
        waiting.retry = match progress {
            Progress::Retry { attempt, max } => Some((attempt, max)),
            Progress::Started | Progress::Other => None,
        };
        self.note(Changed::Waiting);
        true
    }

    /// The control layer's answer to request `id`, refused with `error` if `Some`, else holding
    /// `answer`: whether it was the question in flight's.
    pub fn answered(&mut self, id: u64, error: Option<&str>, answer: Option<&SideAnswer>) -> bool {
        let Some(waiting) = self.waiting.take_if(|waiting| waiting.id == id) else {
            return false;
        };
        let outcome = match (error, answer) {
            (Some(why), _) if why.starts_with(UNSUPPORTED) => Outcome::Failed(Failure::Unsupported),
            (Some(why), _) => Outcome::Failed(Failure::Refused(why.to_owned())),
            (None, Some(answer)) => match (&answer.text, answer.synthetic) {
                (Some(text), true) => Outcome::Synthetic(text.clone()),
                (Some(text), false) if !text.trim().is_empty() => Outcome::Answered {
                    text: text.clone(),
                    cut: answer.cut,
                    fallback: answer.fallback.clone(),
                },
                _ => Outcome::Failed(Failure::NoAnswer),
            },
            (None, None) => Outcome::Failed(Failure::NoAnswer),
        };
        self.keep(waiting.question, outcome, true);
        true
    }

    /// When the question in flight stops waiting, if one is.
    pub fn deadline(&self) -> Option<Instant> {
        self.waiting.as_ref().map(|waiting| waiting.by)
    }

    /// What is due at `now`: the cancel of a question not answered in time.
    pub fn due(&mut self, control: Option<&mut Control>, now: Instant) -> Option<Line> {
        if self.deadline().is_none_or(|by| now < by) {
            return None;
        }
        let id = self.end(control, Failure::TimedOut)?;
        Some(Line(cancel(id)))
    }

    /// The session's process ended: the question in flight, if any, is answered no more.
    pub fn ended(&mut self) {
        self.end(None, Failure::Ended);
    }

    /// Ends the question in flight for `failure`, forgetting its id in `control`: its id.
    fn end(&mut self, control: Option<&mut Control>, failure: Failure) -> Option<u64> {
        let waiting = self.waiting.take()?;
        if let Some(control) = control {
            control.forget(waiting.id);
        }
        let read = failure == Failure::Cancelled;
        self.keep(waiting.question, Outcome::Failed(failure), !read);
        Some(waiting.id)
    }

    fn keep(&mut self, question: String, outcome: Outcome, unread: bool) {
        if self.exchanges.len() == MAX_KEPT {
            self.exchanges.pop_front();
        }
        self.exchanges.push_back(Exchange { question, outcome });
        self.unread |= unread;
        self.note(Changed::Ended);
    }

    /// The exchanges the model answered, to send back, oldest first.
    fn history(&self) -> Vec<Past<'_>> {
        let mut bytes = 0;
        let mut past: Vec<Past<'_>> = (self.exchanges.iter().rev())
            .filter_map(|exchange| match &exchange.outcome {
                Outcome::Answered { text, fallback, .. } => Some(Past {
                    question: &exchange.question,
                    response: text,
                    notice: fallback.as_ref().map(|fallback| fallback.notice.as_str()),
                }),
                Outcome::Synthetic(_) | Outcome::Failed(_) => None,
            })
            .take(MAX_HISTORY)
            .take_while(|past| {
                bytes +=
                    past.question.len() + past.response.len() + past.notice.map_or(0, str::len);
                bytes <= MAX_HISTORY_BYTES
            })
            .collect();
        past.reverse();
        past
    }
}

#[cfg(test)]
mod tests;
