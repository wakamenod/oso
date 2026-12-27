//! The messages sent into a turn of opencode's (ADR 0303, step 2; ADR 0341, step 8.4): whether each joined it,
//! and whether it was read, which opencode never says.
//!
//! Must not depend on: threads, clocks or the UI; a value the reader owns, which gives lines and events.
//!
//! - One waits for its answer at a time. `injected` says that it joined, `promptRequired` that no turn took it.
//! - **One that joined was read once the session writes a message with an id not seen before the answer.** A
//!   call's lines have no message's id, so they say nothing.
//! - One that joined as its turn ended waits in opencode for the next prompt. [`Reader::read_on`] gives an empty
//!   one, which costs a request and may run a tool. So it is given only where it is certain that the message was not
//!   read, and once for each message.
//! - **It is not certain** if, since the message was sent, a call of the session's changed, a subagent said
//!   anything or runs, a text came with no id, a compaction ran or a line did not read; if the answer came once
//!   the turn was over; if the turn was opencode's own; or if another oso sent it.
//! - Nor once any prompt went after it, an empty one or the person's: that gave it to the model.
//! - No empty prompt goes after a turn that was cancelled or failed, certain or not.
//! - The number of an empty prompt is made of its message's. So a reader made again from a log that lost its line
//!   gives that number to no other request (`stream::host::holding` pins no empty prompt).

use super::lines::{self, Steered};
use super::{Reader, Told};
use crate::sessions::driver::acp::connection::{Outcome, PICKED, Said, Sent, Turn};
use crate::sessions::driver::acp::prompt::{self, Stop};
use crate::sessions::driver::acp::update::Update;
use crate::sessions::driver::event::{Event, Steer};

/// The most messages that joined and may be unread at once.
pub(super) const MAX_JOINED: usize = 8;

/// The messages sent into a turn.
#[derive(Debug, Default)]
pub(super) struct Steering {
    /// opencode says that it takes them.
    pub(super) takes: bool,
    /// The one that waits for its answer.
    asked: Option<Sending>,
    /// Those that joined and are not known to be read, oldest first.
    joined: Vec<Sending>,
}

/// A message sent into a turn.
#[derive(Debug)]
struct Sending {
    /// Its request's number.
    number: u64,
    /// Something came since that leaves it open whether it was read.
    doubt: bool,
    /// A turn ended before its answer came.
    late: bool,
    /// An empty prompt may go for it: its turn ended by itself, and it was certainly not read.
    may: bool,
}

impl Sending {
    fn id(&self) -> String {
        format!("steer-{}", self.number)
    }
}

/// What a line says of whether what joined was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Says {
    Nothing,
    /// A new message of the session's.
    Read,
    Doubt,
}

impl Steering {
    /// oso sent one, as request `number`: its id.
    pub(super) fn sent(&mut self, number: u64) -> String {
        let sending = Sending {
            number,
            doubt: false,
            late: false,
            may: false,
        };
        let id = sending.id();
        self.asked = Some(sending);
        id
    }

    /// Whether what was sent until now was read cannot be told for certain any more.
    pub(super) fn doubt(&mut self) {
        for sending in self.joined.iter_mut().chain(&mut self.asked) {
            (sending.doubt, sending.may) = (true, false);
        }
    }

    /// A turn ended: what is said of each that joined and was not read, for certain if `sure` and nothing else
    /// leaves it open. `by_itself` if it was neither stopped nor failed.
    pub(super) fn left(&mut self, sure: bool, by_itself: bool) -> Vec<Event> {
        if let Some(asked) = &mut self.asked {
            asked.late = true;
        }
        (self.joined.iter_mut())
            .map(|sending| {
                let sure = sure && !sending.doubt;
                sending.may = sure && by_itself;
                let id = sending.id();
                Event::Steer(Steer::Unread { id, sure })
            })
            .collect()
    }

    /// The session wrote a new message.
    fn read(&mut self) -> Vec<Event> {
        // Written before the answer came, so that its request may have had the message or not.
        if let Some(asked) = &mut self.asked {
            asked.doubt = true;
        }
        (self.joined.drain(..))
            .map(|sending| Event::Steer(Steer::Read(sending.id())))
            .collect()
    }

    /// The answer `outcome` to request `number`, a prompt open then or not (`prompted`).
    fn answered(
        &mut self,
        number: u64,
        outcome: &Outcome<serde_json::Value>,
        prompted: bool,
    ) -> Vec<Event> {
        let Some(mut sending) = self.asked.take_if(|asked| asked.number == number) else {
            return Vec::new();
        };
        let id = sending.id();
        let steered = outcome.as_ref().ok().map(lines::steered);
        let mut events = vec![Event::Steer(match steered {
            Some(Steered::Joined) => Steer::Joined(id.clone()),
            Some(Steered::NoTurn) => Steer::NotTaken { id, again: false },
            Some(Steered::Other(_)) | None => Steer::Unsaid(id),
        })];
        if steered == Some(Steered::Joined) {
            if sending.late || !prompted {
                sending.doubt = true;
                let id = sending.id();
                events.push(Event::Steer(Steer::Unread { id, sure: false }));
            }
            self.joined.push(sending);
        }
        events
    }
}

impl Reader {
    /// Whether opencode says that it takes a message into a turn.
    pub fn steers(&self) -> bool {
        self.steering.takes
    }

    /// The line that sends `text`, the person's, into the turn under way, and its id. `None` where opencode
    /// takes none, while the last one waits for its answer, or while [`MAX_JOINED`] may be unread.
    pub fn steer(&mut self, text: &str) -> Option<(String, String)> {
        let steering = &self.steering;
        let room = steering.asked.is_none() && steering.joined.len() < MAX_JOINED;
        if !(steering.takes && room && self.begin.takes_messages()) {
            return None;
        }
        let session = self.session.as_deref()?;
        let line = |number| lines::steer(number, session, text);
        let (number, line) = self.connection.send(Sent::Other, line)?;
        Some((line, self.steering.sent(number)))
    }

    /// The empty prompt that has opencode read what joined, if it is certain that some was not read.
    pub fn read_on(&mut self) -> Option<String> {
        let unread = self.steering.joined.iter().rev().find(|it| it.may)?;
        let number = PICKED + unread.number;
        if !self.begin.takes_messages() || !self.children.is_empty() {
            return None;
        }
        let session = self.session.as_deref()?;
        let line = |number| prompt::empty(number, session);
        let line = self.connection.send_as(number, Sent::Prompt, line)?;
        self.steering.doubt();
        Some(line)
    }

    /// What `said`, read while the turn was as `turn` says, tells of the messages sent into it. Before the reader
    /// takes the ids it holds.
    pub(super) fn steers_heard(&mut self, said: &Said, turn: Turn) -> Vec<Event> {
        match said {
            Said::Answered(number, outcome) => {
                let prompted = turn.prompt.is_some();
                return self.steering.answered(*number, outcome, prompted);
            }
            Said::TurnEnded(outcome) => {
                let done = matches!(outcome, Ok(ended) if ended.why == Stop::Done);
                // A turn that the plugin ended first may be another one's by now.
                let sure = self.told.is_none() && self.children.is_empty();
                return self.steering.left(sure, done && !turn.cancelled);
            }
            _ => {}
        }
        match self.says_of_steers(said) {
            Says::Nothing => Vec::new(),
            Says::Read => self.steering.read(),
            Says::Doubt => {
                self.steering.doubt();
                Vec::new()
            }
        }
    }

    fn says_of_steers(&self, said: &Said) -> Says {
        let update = match said {
            Said::Update(notice) if self.session.as_deref() == Some(&notice.session) => {
                &notice.update
            }
            Said::Other { method, .. } if method == lines::CHILD_UPDATE => return Says::Doubt,
            // A call that asks.
            Said::Asked(_) | Said::Unreadable { .. } => return Says::Doubt,
            _ => return Says::Nothing,
        };
        match update {
            Update::Reply(chunk) | Update::Thought(chunk) => match chunk.message.as_deref() {
                Some(id) if self.taken.knows(id) => Says::Nothing,
                Some(_) => Says::Read,
                None => Says::Doubt,
            },
            // Whosever the call is.
            Update::Tool(_) | Update::ToolChanged(_) | Update::Compaction(_) => Says::Doubt,
            _ => Says::Nothing,
        }
    }
}

/// Settles, in `told` of a log read again, what no turn took: one whose text went as a prompt since is told no
/// more, and any other is the person's to send again.
pub(super) fn not_sent_since(told: &mut Vec<(u64, Told)>) {
    let mut went = Vec::new();
    for at in 0..told.len() {
        let Told::Event(Event::Steer(Steer::NotTaken { id, .. })) = &told[at].1 else {
            continue;
        };
        let id = id.clone();
        let text = told[..at].iter().find_map(|(_, told)| match told {
            Told::Event(Event::Steered { text, id: its }) if *its == id => Some(text.clone()),
            _ => None,
        });
        let sent = |told: &(u64, Told)| matches!(&told.1, Told::Event(Event::Wrote(wrote)) if Some(wrote) == text.as_ref());
        if told[at..].iter().any(sent) {
            went.push(id);
        } else {
            told[at].1 = Told::Event(Event::Steer(Steer::NotTaken { id, again: true }));
        }
    }
    told.retain(|(_, told)| match told {
        Told::Event(Event::Steered { id, .. } | Event::Steer(Steer::NotTaken { id, .. })) => {
            !went.contains(id)
        }
        _ => true,
    });
}
