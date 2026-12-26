//! The text of a session's messages as it streams, and of each of its subagents': blocks numbered,
//! and each given whole once it ended (ADR 0341).
//!
//! Must not depend on: threads or the UI; a value the reader owns.
//!
//! - A session has one block open at most. Another kind, another message, or a chunk that is no
//!   text ends it, and so does [`Lanes::end`].
//! - A block's number is above that of every block before it, whichever message they are of, as a
//!   call or a thought can come between two texts of one message. So the numbers of a message's
//!   blocks say their order, not their place.
//! - A message with no id gets one that no agent's can be, as an id read has no control character.
//! - The person's own message, which an earlier turn's replay gives, is given whole only.
//! - What is held is bounded: at most [`MAX_LANES`] open blocks, each cut to [`MAX_TEXT`].

use super::Of;
use crate::sessions::driver::acp::tools::Block as Given;
use crate::sessions::driver::acp::update::Chunk;
use crate::sessions::driver::event::incoming::Incoming;
use crate::sessions::driver::event::{
    Block, BlockKind, Event, MAX_TEXT, Message, Part, Partial, Usage,
};

/// The most sessions with a block open at once: past it, the one opened longest ago ends.
pub const MAX_LANES: usize = 64;

/// What the id of a message starts with that the reader made up, as opencode gave none.
pub const MADE_UP: char = '\u{1}';

/// What a block is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Reply,
    Thought,
    Person,
}

/// A block under way.
#[derive(Debug)]
struct Open {
    session: String,
    parent: Option<String>,
    /// The id the agent gave its message, if it gave one.
    named: Option<String>,
    /// The id its events have.
    message: String,
    kind: Kind,
    index: u64,
    text: String,
    model: String,
}

/// The open blocks.
#[derive(Debug, Default)]
pub(super) struct Lanes {
    open: Vec<Open>,
    /// The number of the next block.
    next: u64,
}

impl Lanes {
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.open.len()
    }

    /// What `chunk`, more of a message of `kind`, gives; `model` is what writes it.
    pub(super) fn chunk(
        &mut self,
        of: Of<'_>,
        kind: Kind,
        chunk: &Chunk,
        model: &str,
    ) -> Vec<Event> {
        let Given::Text(text) = &chunk.block else {
            return self.end(of.session);
        };
        let goes_on = |open: &Open| {
            // One that names no message is more of the one under way.
            let same = chunk.message.is_none() || chunk.message == open.named;
            open.session == of.session && open.kind == kind && same
        };
        let mut events = Vec::new();
        let at = match self.open.iter().position(goes_on) {
            Some(at) => at,
            None => {
                events = self.end(of.session);
                if text.text.is_empty() {
                    return events;
                }
                if self.open.len() >= MAX_LANES {
                    events.extend(self.open.remove(0).ended());
                }
                let open = Open {
                    session: of.session.to_owned(),
                    parent: of.parent.map(str::to_owned),
                    named: chunk.message.clone(),
                    message: (chunk.message.clone())
                        .unwrap_or_else(|| format!("{MADE_UP}{}", self.next)),
                    kind,
                    index: self.next,
                    text: String::new(),
                    model: model.to_owned(),
                };
                self.next += 1;
                events.extend(open.started());
                self.open.push(open);
                self.open.len() - 1
            }
        };
        let open = &mut self.open[at];
        let room = MAX_TEXT - open.text.len();
        let kept = &text.text[..text.text.floor_char_boundary(room)];
        open.text.push_str(kept);
        if kind != Kind::Person && !text.text.is_empty() {
            events.push(open.part(Part::Delta {
                index: open.index,
                text: text.text.clone(),
            }));
        }
        events
    }

    /// Ends the block under way in `session`, if there is one.
    pub(super) fn end(&mut self, session: &str) -> Vec<Event> {
        let at = self.open.iter().position(|open| open.session == session);
        at.map_or_else(Vec::new, |at| self.open.remove(at).ended())
    }
}

impl Open {
    fn part(&self, part: Part) -> Event {
        Event::Partial(Partial {
            message_id: self.message.clone(),
            parent: self.parent.clone(),
            part,
        })
    }

    fn started(&self) -> Option<Event> {
        let block = match self.kind {
            Kind::Reply => BlockKind::Text,
            Kind::Thought => BlockKind::Thinking,
            Kind::Person => return None,
        };
        let index = self.index;
        Some(self.part(Part::Start { index, block }))
    }

    fn ended(self) -> Vec<Event> {
        let stop = self.part(Part::Stop { index: self.index });
        let block = match self.kind {
            Kind::Person => {
                return vec![Event::User {
                    message: Incoming {
                        parent: self.parent,
                        text: Some(self.text),
                        ..Incoming::default()
                    },
                    origin: Default::default(),
                }];
            }
            Kind::Reply => Block::Text(self.text),
            Kind::Thought => Block::Thinking {
                text: self.text,
                millis: None,
            },
        };
        let whole = Event::Message(Message {
            id: self.message,
            uuid: None,
            parent: self.parent,
            blocks: vec![block],
            usage: Some(Usage {
                model: self.model,
                context_tokens: None,
            }),
        });
        vec![stop, whole]
    }
}
