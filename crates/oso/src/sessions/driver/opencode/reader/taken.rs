//! That opencode took the person's message (ADR 0341). It repeats a message only in a load, never one
//! sent live, so a live one is given as [`Event::User`] once its turn reacts.
//!
//! Must not depend on: threads or the UI; a value the reader owns.
//!
//! - One prompt is open at most, so each message is told by its own turn, in order, and once.
//! - The session's own text, thought or call says so, if its id was not there before: what is left of an
//!   earlier turn may still come once the next prompt went. One with no id cannot be told from that.
//! - A permission request says so for its call. No subagent's update does, nor what comes outside a turn,
//!   such as the commands, the usage or the title.
//! - Else the answer to the prompt does, unless it is an error: then nothing says that it was taken.
//! - A turn that opencode started itself in the moment before the prompt went, before the plugin told of it,
//!   has new ids too, and reads as the reply. oso sends nothing while it knows of one.

use std::collections::VecDeque;
use std::num::NonZeroU32;

use super::Reader;
use super::lines::{self, Whose};
use crate::sessions::driver::acp::tools::ToolCall;
use crate::sessions::driver::acp::update::Update;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::incoming::Incoming;
use crate::sessions::driver::opencode::turns::named;

/// The most messages remembered: what is left of an earlier turn is of its last ones.
const MAX_MESSAGES: usize = 64;

/// The message sent last, and what was there before it.
#[derive(Debug, Default)]
pub(super) struct Taken {
    /// The open prompt's number and text, until its turn reacts.
    waits: Option<(u64, String)>,
    /// The number of the last prompt that held a message.
    last: Option<u64>,
    /// The ids of the session's messages that came last, the newest at the back.
    messages: VecDeque<String>,
}

impl Taken {
    /// oso sent `text` as prompt `number`.
    pub(super) fn sent(&mut self, number: u64, text: &str) {
        self.waits = Some((number, text.to_owned()));
        self.last = Some(number);
    }

    /// Whether message `id` is among the last ones that came.
    pub(super) fn knows(&self, id: &str) -> bool {
        self.messages.iter().rev().any(|known| known == id)
    }

    /// Notes message `id`. Whether it was not there before.
    fn message(&mut self, id: &str) -> bool {
        if self.knows(id) {
            return false;
        }
        if self.messages.len() >= MAX_MESSAGES {
            self.messages.pop_front();
        }
        self.messages.push_back(id.to_owned());
        true
    }
}

impl Reader {
    /// The name of the last message's prompt, which its turn's end has too.
    pub fn last_prompt(&self) -> Option<String> {
        self.taken.last.map(named)
    }

    /// What comes before the events of `update`, of the session itself: the message sent last, if this is
    /// the first that its turn says.
    pub(super) fn reacts(&mut self, update: &Update) -> Vec<Event> {
        match update {
            Update::Reply(chunk) | Update::Thought(chunk) => {
                let new = (chunk.message.as_deref()).is_some_and(|id| self.taken.message(id));
                if new { self.took() } else { Vec::new() }
            }
            Update::Tool(call) | Update::ToolChanged(call) => self.reacts_with(call),
            _ => Vec::new(),
        }
    }

    /// As [`Reader::reacts`], for `call`, which may be a subagent's.
    pub(super) fn reacts_with(&mut self, call: &ToolCall) -> Vec<Event> {
        let own = lines::whose(call.meta.as_ref()) == Whose::Own;
        let session = self.session.as_deref();
        match own && session.is_some_and(|session| !self.calls.knows(session, &call.id)) {
            true => self.took(),
            false => Vec::new(),
        }
    }

    /// The prompt has its answer, an error if `failed`: what comes before the turn's end.
    pub(super) fn answered(&mut self, failed: bool) -> Vec<Event> {
        if failed {
            self.taken.waits = None;
        }
        self.took()
    }

    /// The message that waits, as taken, after what is left of the text before it.
    fn took(&mut self) -> Vec<Event> {
        let (Some((number, text)), Some(session)) =
            (self.taken.waits.take(), self.session.as_deref())
        else {
            return Vec::new();
        };
        let mut events = self.lanes.end(session);
        events.push(Event::User {
            message: Incoming {
                taken: true,
                text: Some(text),
                prompt: u32::try_from(number).ok().and_then(NonZeroU32::new),
                ..Incoming::default()
            },
            origin: Default::default(),
        });
        events
    }
}
