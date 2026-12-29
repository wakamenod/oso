//! The place where one message of another agent's waits for a worker (ADR 0370, section 3): when it goes, what
//! takes its place, and what became of the last one. The rules are here; the caller says where the session is and writes it.
//!
//! Must not depend on: threads, the stream or the UI.
//!
//! - **At most one waits.** A second is refused, or takes the first one's place where its sender asks for it: only a
//!   sender's own, never another's.
//! - **The person comes first,** by what holds a wake too ([`Holds::why`]), but for the rates, which a message has none of.
//! - **Who may write is judged as it goes,** not only as it was written: the sender may be no orchestrator any more. oso's
//!   line is made then too, so what waits is the sender's words alone.
//! - **It goes once.** Only one that the agent refused because a turn ran waits again, as that one was not taken, each time
//!   a little longer. After any other failure it is not sent again.

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::sessions::driver::event::turn::{How, TurnEnded};
use crate::sessions::identity::SessionId;
use crate::sessions::wake::{Holds, Why};

/// How long one that was refused because a turn ran waits at least, at first and at most: oso may know nothing of that turn.
const REFUSED_FIRST: Duration = Duration::from_secs(2);
const REFUSED_MOST: Duration = Duration::from_secs(60);

/// A message whose text was found fit to send (`sessions::tools::message`).
#[derive(Clone, PartialEq, Eq)]
pub struct Letter {
    /// The session whose agent wrote it.
    pub from: SessionId,
    /// Its words alone, without oso's line.
    pub text: String,
}

// No line of a log holds an agent's words.
impl std::fmt::Debug for Letter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Letter({} bytes)", self.text.len())
    }
}

/// A message's whole text as it is written, oso's line first.
#[derive(Clone, PartialEq, Eq)]
pub struct Given(pub String);

impl std::fmt::Debug for Given {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Given({} bytes)", self.0.len())
    }
}

/// What became of the last message that waits no more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Sent,
    /// The person dropped it.
    Dropped,
    /// Its sender may not write to that session any more.
    NotAllowed,
    /// It could not be written, or the session's process ended first: nobody read it.
    NotSent,
    /// It was written, and a turn or the session ended before it said that it took it: it may have been read.
    Unconfirmed,
}

/// What a sender is told of its message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    Waits,
    /// It was written, and the agent has not said yet that it took it.
    Goes,
    Over(Outcome),
}

/// Where the message is.
#[derive(Debug, Default)]
enum Place {
    #[default]
    Empty,
    Waits(Letter),
    /// Written, as `given`, and the agent has not said yet whether it took it.
    Goes {
        letter: Letter,
        given: Given,
        /// The name of its prompt, where prompts have one.
        prompt: Option<String>,
    },
}

/// What to do with the message that waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// None waits.
    Nothing,
    /// It waits on, at most so long where only the clock says when to look again.
    Wait(Why, Option<Duration>),
    /// It is gone, as this one, who wrote it, may not write there any more: they are to be told.
    NotAllowed(SessionId),
    /// Write this now, then say what came of it.
    Write(Given),
}

/// Why a message is not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The sender's own waits, which it may replace.
    OwnWaits,
    /// Another session's waits.
    AnothersWaits,
    /// The last one goes just now.
    Goes,
}

impl Refusal {
    /// What the sender is told.
    pub fn why(self) -> &'static str {
        match self {
            Self::OwnWaits => {
                "your last message still waits for that session: give replace: true to send this one in its place"
            }
            Self::AnothersWaits => {
                "a message of another session's waits for that session: try again once it went"
            }
            Self::Goes => "the last message goes to that session just now: try again in a moment",
        }
    }
}

/// The message to one session, and what became of the one before.
#[derive(Debug, Default)]
pub struct Letters {
    place: Place,
    /// Who wrote the last one that waits no more, and what became of it.
    last: Option<(SessionId, Outcome)>,
    /// How often in a row it was refused because a turn ran, and until when it waits for that.
    refused: u32,
    until: Option<Instant>,
    /// The ids of what the session's host says again to this oso, if it took the session over: none is of a message of its own.
    before: Option<HashSet<String>>,
}

impl Letters {
    /// This oso takes the session over from its host, which says again what has these `ids`.
    #[cfg_attr(
        not(any(unix, test)),
        allow(dead_code, reason = "hosts run on Unix only")
    )]
    pub fn said_before(&mut self, ids: impl IntoIterator<Item = String>) {
        self.before = Some(ids.into_iter().collect());
    }

    /// Whether a line with `id` is one that the host says again; `None` where nothing tells.
    pub fn says_again(&self, id: Option<&str>) -> Option<bool> {
        match (&self.before, id) {
            (None, _) => Some(false),
            (Some(before), Some(id)) => Some(before.contains(id)),
            (Some(_), None) => None,
        }
    }

    /// Keeps `letter` to go, in the place of its sender's own if `replace` says so. Whether it took one's place.
    ///
    /// # Errors
    ///
    /// Why it is not kept; the one that waits stays as it is.
    pub fn put(&mut self, letter: Letter, replace: bool) -> Result<bool, Refusal> {
        let replaced = match &self.place {
            Place::Empty => false,
            Place::Goes { .. } => return Err(Refusal::Goes),
            Place::Waits(waits) if waits.from != letter.from => return Err(Refusal::AnothersWaits),
            Place::Waits(_) if !replace => return Err(Refusal::OwnWaits),
            Place::Waits(_) => true,
        };
        self.place = Place::Waits(letter);
        Ok(replaced)
    }

    /// The message that waits.
    pub fn waiting(&self) -> Option<&Letter> {
        match &self.place {
            Place::Waits(letter) => Some(letter),
            Place::Empty | Place::Goes { .. } => None,
        }
    }

    /// What `asker` is told of its own message, the newest to this session: nothing where another session wrote that one, not
    /// even that there is one. An outcome is known until the next message, or as long as this oso runs.
    pub fn said_to(&self, asker: &SessionId) -> Option<Told> {
        match &self.place {
            Place::Waits(letter) => (letter.from == *asker).then_some(Told::Waits),
            Place::Goes { letter, .. } => (letter.from == *asker).then_some(Told::Goes),
            Place::Empty => (self.last.as_ref())
                .filter(|(from, _)| from == asker)
                .map(|(_, outcome)| Told::Over(*outcome)),
        }
    }

    /// Why the message that waits does not go at `now` under `holds`, and how long at most where the clock says.
    pub fn held(&self, holds: Holds, now: Instant) -> Option<(Why, Option<Duration>)> {
        self.waiting()?;
        if let Some(why) = holds.why() {
            let left = match why {
                Why::Typing(left) => Some(left),
                _ => None,
            };
            return Some((why, left));
        }
        let left = self.until?.checked_duration_since(now)?;
        (!left.is_zero()).then_some((Why::Busy, Some(left)))
    }

    /// The message that waits goes at `now` if nothing of `holds` holds it, as `given` makes it: its text below oso's line,
    /// or `None` where its sender may not write to the session any more.
    pub fn next(
        &mut self,
        holds: Holds,
        now: Instant,
        given: impl FnOnce(&Letter) -> Option<String>,
    ) -> Next {
        if let Some((why, left)) = self.held(holds, now) {
            return Next::Wait(why, left);
        }
        let Some(letter) = self.waiting() else {
            return Next::Nothing;
        };
        let from = letter.from.clone();
        let Some(given) = given(letter).map(Given) else {
            self.over(Outcome::NotAllowed);
            return Next::NotAllowed(from);
        };
        if let Place::Waits(letter) = std::mem::take(&mut self.place) {
            self.place = Place::Goes {
                letter,
                given: given.clone(),
                prompt: None,
            };
        }
        Next::Write(given)
    }

    /// The text written last, until the agent said what came of it.
    pub fn goes(&self) -> Option<&str> {
        match &self.place {
            Place::Goes { given, .. } => Some(&given.0),
            Place::Empty | Place::Waits(_) => None,
        }
    }

    /// The message to write now was written, as `prompt`.
    pub fn went_as(&mut self, name: Option<String>) {
        if let Place::Goes { prompt, .. } = &mut self.place {
            *prompt = name;
        }
    }

    /// Whether what is said of `prompt` can be of the message that goes. After a restart a host says again what was said of
    /// the ones before it.
    pub fn is_of(&self, prompt: Option<&str>) -> bool {
        match &self.place {
            Place::Goes {
                prompt: Some(own), ..
            } => prompt.is_none_or(|prompt| prompt == own),
            Place::Goes { prompt: None, .. } => true,
            Place::Empty | Place::Waits(_) => false,
        }
    }

    /// The agent took the message that goes.
    pub fn taken(&mut self) {
        if self.goes().is_some() {
            self.over(Outcome::Sent);
        }
    }

    /// The agent refused the message that goes at `now`, as a turn runs: it waits again.
    pub fn refused_for_a_turn(&mut self, now: Instant) {
        self.place = match std::mem::take(&mut self.place) {
            Place::Goes { letter, .. } => {
                let wait = REFUSED_FIRST.saturating_mul(1 << self.refused.min(8));
                self.until = Some(now + wait.min(REFUSED_MOST));
                self.refused += 1;
                Place::Waits(letter)
            }
            other => other,
        };
    }

    /// The message to write now could not be written: who wrote it, to be told.
    pub fn not_written(&mut self) -> Option<SessionId> {
        self.goes()?;
        self.over(Outcome::NotSent)
    }

    /// `turn` ended, and nothing said that the agent took the message that goes: who wrote it, to be told if its own turn did
    /// not end well. One that ended well had read it. A turn that no prompt started, which has no name, is opencode's own and
    /// says nothing of it; and one prompt is open at most, so any other end is the message's.
    pub fn turn_ended(&mut self, turn: &TurnEnded) -> Option<SessionId> {
        self.goes()?;
        turn.uuid.as_ref()?;
        if turn.how == How::Done {
            self.over(Outcome::Sent);
            return None;
        }
        self.over(Outcome::Unconfirmed)
    }

    /// A turn ended, and it cannot be told whether the message that goes was read: who wrote it, to be told.
    pub fn not_known(&mut self) -> Option<SessionId> {
        self.goes()?;
        self.over(Outcome::Unconfirmed)
    }

    /// The session's process ended before the message was taken: who wrote it, to be told.
    pub fn ended(&mut self) -> Option<SessionId> {
        self.over(match self.place {
            Place::Goes { .. } => Outcome::Unconfirmed,
            Place::Empty | Place::Waits(_) => Outcome::NotSent,
        })
    }

    /// The person drops the message that waits: who wrote it, to be told.
    pub fn drop_waiting(&mut self) -> Option<SessionId> {
        self.waiting()?;
        self.over(Outcome::Dropped)
    }

    fn over(&mut self, outcome: Outcome) -> Option<SessionId> {
        match std::mem::take(&mut self.place) {
            Place::Empty => None,
            Place::Waits(letter) | Place::Goes { letter, .. } => {
                (self.refused, self.until) = (0, None);
                self.last = Some((letter.from.clone(), outcome));
                Some(letter.from)
            }
        }
    }
}
