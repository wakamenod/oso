//! How a session of opencode's starts, and when it may be sent a message (ADR 0341, section 4):
//! `initialize`, its version, `session/new`, and the plugin's word.
//!
//! Must not depend on: threads, clocks, processes or the UI; [`Clock`] is given the time.
//!
//! - No session is asked for of a version oso does not know; one that oso was not tested with is told.
//! - **No message goes unless the session is open and the plugin's word stands,** at the start and
//!   at any time after: without the word nothing says that opencode asks (section 5). The first
//!   message waits for both, whichever comes first.
//! - `session/new` refused because opencode has not read its models yet is sent again.

#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use crate::sessions::driver::acp::Failure;
use crate::sessions::driver::acp::connection::{Outcome, Refusal};
use crate::sessions::driver::acp::fields::Raw;
use crate::sessions::driver::acp::handshake::{Agent, Opened};

/// The most a start takes.
pub const LIMIT: Duration = Duration::from_secs(120);
/// When the person is told that it still starts.
pub const SLOW: Duration = Duration::from_secs(10);
/// How long after a refusal `session/new` is sent again.
pub const AGAIN: Duration = Duration::from_secs(1);
/// The first version oso knows, and the first it does not know any more.
const VERSIONS: [(u64, u64); 2] = [(2, 6), (3, 0)];
/// The one oso was tested with.
const TESTED: (u64, u64) = (2, 6);

/// What an answer brings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// `session/new` is to be sent, or `session/resume` for a conversation there is already.
    Open,
    /// It is to be sent again, [`AGAIN`] later.
    Wait,
    /// The session takes messages from now on: the first is this, if there is one.
    Ready(Option<String>),
    /// It does not start; why.
    Fail(Why),
}

/// Why a session did not start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// Its version, as it says it, which oso does not know.
    Version(String),
    SignedOut,
    /// The conversation there is already works in this other directory now.
    Elsewhere(String),
    /// It refused, in its own words.
    Refused(String),
    /// Its answer cannot be read, or names no session oso can use.
    Unread,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    /// `initialize` waits for its answer.
    #[default]
    Greeted,
    /// `session/new` waits for its answer.
    Asked,
    /// It was refused, and is to be sent again.
    Waits,
    /// The session is open.
    Open,
    Failed,
}

/// One session's start, and whether it may be sent a message since.
#[derive(Debug, Default)]
pub struct Begin {
    step: Step,
    /// The person's first message, until it goes.
    first: Option<String>,
    /// Whether the plugin's word stands.
    word: bool,
    /// [`Next::Ready`] was given.
    begun: bool,
    /// Its version, if oso knows it and was not tested with it.
    untested: Option<String>,
}

impl Begin {
    /// A start with the person's `first` message, its `initialize` not yet answered.
    pub fn new(first: Option<String>) -> Self {
        Self {
            first,
            ..Self::default()
        }
    }

    /// Whether a message may go now.
    pub fn takes_messages(&self) -> bool {
        self.begun && self.word
    }

    /// Whether the session is open, the plugin's word standing or not.
    pub fn is_open(&self) -> bool {
        self.step == Step::Open
    }

    /// Whether opencode has not said yet that it opened the session, nor why it does not.
    pub fn waits_to_open(&self) -> bool {
        matches!(self.step, Step::Greeted | Step::Asked | Step::Waits)
    }

    /// The version opencode says it is, if oso was not tested with it but starts it.
    pub fn untested(&self) -> Option<&str> {
        self.untested.as_deref()
    }

    /// `initialize` was answered.
    pub fn greeted(&mut self, answer: &Outcome<Agent>) -> Option<Next> {
        if self.step != Step::Greeted {
            return None;
        }
        Some(match answer {
            Ok(agent) => match numbers(&agent.version.text).filter(known) {
                Some(version) => {
                    self.untested = (version != TESTED).then(|| agent.version.text.clone());
                    self.step = Step::Asked;
                    Next::Open
                }
                None => self.fail(Why::Version(agent.version.text.clone())),
            },
            Err(refusal) => self.fail(why(refusal)),
        })
    }

    /// `session/new` was answered; `usable` is whether its answer gave a session oso can use.
    pub fn opened(&mut self, answer: &Outcome<Opened>, usable: bool) -> Option<Next> {
        if self.step != Step::Asked {
            return None;
        }
        match answer {
            Ok(_) if usable => {
                self.step = Step::Open;
                self.ready()
            }
            Ok(_) => Some(self.fail(Why::Unread)),
            Err(Refusal::Failed(failure)) if not_ready(failure) => {
                self.step = Step::Waits;
                Some(Next::Wait)
            }
            Err(refusal) => Some(self.fail(why(refusal))),
        }
    }

    /// Whether `session/new` is to be sent now, its wait after [`Next::Wait`] over.
    pub fn again(&mut self) -> bool {
        let waits = self.step == Step::Waits;
        if waits {
            self.step = Step::Asked;
        }
        waits
    }

    /// The plugin's word stands from now on, or does not.
    pub fn word(&mut self, stands: bool) -> Option<Next> {
        self.word = stands;
        self.ready()
    }

    /// The start is over once both are there, and its message goes.
    fn ready(&mut self) -> Option<Next> {
        (self.step == Step::Open && self.word && !self.begun).then(|| {
            self.begun = true;
            Next::Ready(self.first.take())
        })
    }

    /// The start comes to nothing, and its message goes to nobody.
    fn fail(&mut self, why: Why) -> Next {
        self.step = Step::Failed;
        self.first = None;
        Next::Fail(why)
    }
}

/// The two numbers that the version `text` starts with.
fn numbers(text: &str) -> Option<(u64, u64)> {
    let mut parts = text.split('.').map(|part| part.parse::<u64>().ok());
    Some((parts.next()??, parts.next()??))
}

/// Whether oso knows `version`.
fn known(version: &(u64, u64)) -> bool {
    let [from, below] = VERSIONS;
    (from..below).contains(version)
}

/// Whether opencode refused only because its models are not read yet.
fn not_ready(failure: &Failure) -> bool {
    let data = failure.data.as_ref().and_then(Raw::value);
    data.is_some_and(|data| data["errorName"] == "CatalogNotReady")
}

/// The directory opencode says a conversation belongs to, as it refuses to open it in another.
fn elsewhere(failure: &Failure) -> Option<String> {
    let data = failure.data.as_ref().and_then(Raw::value)?;
    (data["sessionId"].is_string() && data["cwd"].is_string())
        .then(|| data["directory"].as_str().map(str::to_owned))?
}

fn why(refusal: &Refusal) -> Why {
    match refusal {
        Refusal::Failed(failure) if failure.signed_out() => Why::SignedOut,
        Refusal::Failed(failure) => match elsewhere(failure) {
            Some(directory) => Why::Elsewhere(directory),
            None => Why::Refused(failure.message.text.clone()),
        },
        Refusal::Unread => Why::Unread,
    }
}

/// What a start's time brings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    /// The person is to be told that it still starts.
    Slow,
    /// `session/new` is to be sent again.
    Again,
    /// [`LIMIT`] is over.
    Over,
}

/// The time of one start, until it is over.
#[derive(Debug)]
pub struct Clock {
    since: Instant,
    told_slow: bool,
    again: Option<Instant>,
}

impl Clock {
    pub fn new(now: Instant) -> Self {
        Self {
            since: now,
            told_slow: false,
            again: None,
        }
    }

    /// That of a process taken over at `now`, whose session is open: only its plugin is waited for.
    #[cfg(unix)]
    pub fn taken_over(now: Instant) -> Self {
        Self {
            told_slow: true,
            ..Self::new(now)
        }
    }

    /// [`Next::Wait`] came at `now`.
    pub fn waits(&mut self, now: Instant) {
        self.again = Some(now + AGAIN);
    }

    /// What is due at `now`, one at a time.
    pub fn due(&mut self, now: Instant) -> Option<Due> {
        if now >= self.since + LIMIT {
            return Some(Due::Over);
        }
        if self.again.take_if(|at| now >= *at).is_some() {
            return Some(Due::Again);
        }
        if !self.told_slow && now >= self.since + SLOW {
            self.told_slow = true;
            return Some(Due::Slow);
        }
        None
    }

    /// When something is due next.
    pub fn next(&self) -> Instant {
        let slow = (!self.told_slow).then_some(self.since + SLOW);
        let limit = self.since + LIMIT;
        [slow, self.again]
            .into_iter()
            .flatten()
            .fold(limit, Instant::min)
    }
}
