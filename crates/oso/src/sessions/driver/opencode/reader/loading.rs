//! The earlier turns that opencode sends again as it loads a conversation (ADR 0341, step 7.2), kept until
//! the load is answered and then given at once.
//!
//! Must not depend on: `native`, threads or the UI; a value the reader owns.
//!
//! - **None of them is an event of the session's:** they happened before, so nothing may take them for a
//!   turn, a wait or an end. Only messages, calls with their results and compactions are kept, as
//!   opencode sends no more of them.
//! - The newest are kept, within [`MAX_BYTES`] of their text and [`MAX_EVENTS`], held as they come; what is
//!   cut starts at a message of the person's, where there is one. Pictures have [`MAX_PICTURES`] of
//!   their own, past which the oldest lose their bytes and keep their place. What calls work on is not
//!   counted: each was cut as it was read, and there are at most [`MAX_EVENTS`].
//! - **What the session can be set to, and its commands, are of now:** they are given as they come.
//! - `Debug` gives counts only: what a conversation says is never logged.

use std::collections::VecDeque;
use std::fmt;

use super::{Gave, Own, Reader, Start, Told};
use crate::sessions::driver::acp::connection::{Read, Said, Turn};
use crate::sessions::driver::event::call::ToolResult;
use crate::sessions::driver::event::{Block, Event};

/// The most text of the earlier turns kept, in bytes; the newest event is kept whatever its length.
pub const MAX_BYTES: usize = 8 << 20;
/// The most events of them kept.
pub const MAX_EVENTS: usize = 4000;
/// The most bytes of their pictures kept.
pub const MAX_PICTURES: usize = 64 << 20;
/// What an event costs beside its text.
const EVENT_COST: usize = 256;

/// A conversation's earlier turns, as opencode sent them, oldest first.
#[derive(Clone, Default, PartialEq)]
pub struct Loaded {
    pub events: Vec<Event>,
    /// Earlier ones are left out, and how many of them were messages of the person's.
    pub cut: bool,
    pub prompts_left_out: usize,
    /// Lines of the load that did not read.
    pub unreadable: usize,
}

impl fmt::Debug for Loaded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Loaded")
            .field("events", &self.events.len())
            .field("cut", &self.cut)
            .field("prompts_left_out", &self.prompts_left_out)
            .field("unreadable", &self.unreadable)
            .finish()
    }
}

/// The earlier turns while they come.
#[derive(Default)]
pub(super) struct Loading {
    events: VecDeque<Event>,
    bytes: usize,
    pictures: usize,
    cut: bool,
    prompts_left_out: usize,
    unreadable: usize,
}

impl fmt::Debug for Loading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Loading({} events)", self.events.len())
    }
}

impl Reader {
    /// What `read` gives while the earlier turns come: nothing of them, but all at once with the answer that
    /// opens the session. Nothing runs before that, so what is asked then is refused.
    pub(super) fn loads(&mut self, read: Read, start: Option<Start>, turn: Turn) -> Gave {
        let mut reply = read.reply;
        let start = start.map(|start| Told::Own(Own::Start(start)));
        if let Said::Asked(id) = &read.said {
            reply.extend(self.connection.reject(id));
        }
        if !matches!(read.said, Said::Opened(_)) {
            let (events, _) = self.told(read.said, turn);
            let (of_now, of_turns) = (events.into_iter())
                .partition::<Vec<_>, _>(|e| matches!(e, Event::Options(_) | Event::Commands(_)));
            if let Some(loading) = &mut self.loading {
                of_turns.into_iter().for_each(|event| loading.keep(event));
            }
            // What the session can be set to is no part of its turns, and is said once.
            let told = of_now.into_iter().map(Told::Event).chain(start).collect();
            return Gave { told, reply };
        }
        let session = self.session.clone().unwrap_or_default();
        let last = self.lanes.end(&session);
        // One refused is asked for again, or is over: what came with it is no one's.
        let mut loading = self.loading.replace(Loading::default()).unwrap_or_default();
        last.into_iter().for_each(|event| loading.keep(event));
        // A subagent said to run was at work before.
        self.children.clear();
        let (events, own) = self.told(read.said, turn);
        let mut told = Vec::new();
        if (events.iter()).any(|event| matches!(event, Event::Ready { .. })) {
            self.loading = None;
            told.push(Told::Own(Own::Loaded(Box::new(loading.loaded()))));
        }
        told.extend(events.into_iter().map(Told::Event));
        told.extend(own.map(Told::Own));
        told.extend(start);
        Gave { told, reply }
    }
}

impl Loading {
    /// Keeps `event`, if it is one of the conversation's own that the rows show.
    pub(super) fn keep(&mut self, event: Event) {
        self.unreadable += usize::from(matches!(event, Event::Unreadable { .. }));
        if !shows(&event) {
            return;
        }
        self.bytes += text(&event);
        self.pictures += pictures(&event);
        self.events.push_back(event);
        while self.events.len() > 1 && (self.bytes > MAX_BYTES || self.events.len() > MAX_EVENTS) {
            self.leave_out();
        }
        if self.pictures > MAX_PICTURES {
            self.drop_pictures();
        }
    }

    /// All that is kept.
    pub(super) fn loaded(mut self) -> Loaded {
        if self.cut && self.events.iter().any(prompts) {
            while self.events.front().is_some_and(|event| !prompts(event)) {
                self.leave_out();
            }
        }
        Loaded {
            events: self.events.into(),
            cut: self.cut,
            prompts_left_out: self.prompts_left_out,
            unreadable: self.unreadable,
        }
    }

    fn leave_out(&mut self) {
        let Some(event) = self.events.pop_front() else {
            return;
        };
        self.bytes -= text(&event);
        self.pictures -= pictures(&event);
        self.cut = true;
        self.prompts_left_out += usize::from(prompts(&event));
    }

    /// Drops the oldest pictures' bytes until the rest are within [`MAX_PICTURES`].
    fn drop_pictures(&mut self) {
        let results = self.events.iter_mut().flat_map(results_mut);
        for image in results.flat_map(|result| &mut result.images.read) {
            if self.pictures <= MAX_PICTURES {
                return;
            }
            if let Some(bytes) = image.bytes.take() {
                self.pictures -= bytes.len();
            }
        }
    }
}

/// Whether `event` is of the conversation itself: not a subagent's, nor how one streamed.
fn shows(event: &Event) -> bool {
    match event {
        Event::Message(message) => message.parent.is_none(),
        Event::User { message, .. } => message.parent.is_none(),
        Event::Compacted(_) => true,
        _ => false,
    }
}

/// Whether `event` is a message of the person's.
fn prompts(event: &Event) -> bool {
    matches!(event, Event::User { message, .. } if message.text.is_some())
}

/// What `event` costs of [`MAX_BYTES`].
fn text(event: &Event) -> usize {
    let block = |block: &Block| match block {
        Block::Text(text) | Block::Thinking { text, .. } => text.len(),
        // What a call works on is cut as it is read.
        Block::ToolUse { .. } | Block::Other => 0,
    };
    let result = |result: &ToolResult| {
        let hunks = result.patch.iter().flat_map(|hunk| &hunk.lines);
        result.text.len() + hunks.map(String::len).sum::<usize>()
    };
    EVENT_COST
        + match event {
            Event::Message(message) => message.blocks.iter().map(block).sum(),
            Event::User { message, .. } => {
                message.text.as_ref().map_or(0, String::len)
                    + message.results.iter().map(result).sum::<usize>()
            }
            _ => 0,
        }
}

/// The bytes of `event`'s pictures.
fn pictures(event: &Event) -> usize {
    let Event::User { message, .. } = event else {
        return 0;
    };
    let images = message
        .results
        .iter()
        .flat_map(|result| &result.images.read);
    images
        .filter_map(|image| Some(image.bytes.as_ref()?.len()))
        .sum()
}

fn results_mut(event: &mut Event) -> &mut [ToolResult] {
    match event {
        Event::User { message, .. } => &mut message.results,
        _ => &mut [],
    }
}
