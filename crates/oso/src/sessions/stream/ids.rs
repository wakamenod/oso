//! The ids a stream gives the messages for a turn under way, and their write (ADR 0303).
//!
//! Must not depend on: `app`, the process or what the lines say.
//!
//! - They go on from the system's random bytes, whose read may wait: a thread of the stream's reads
//!   them as it starts, never the UI thread. Until then, and where the system gives none, the stream
//!   gives no id, and a message for the turn under way is queued.

use std::sync::{Arc, Mutex, PoisonError, mpsc};

use super::{Deliver, NotSent, Stream, batch, named};
use crate::sessions::identity::{MessageIds, random_bytes};

/// A stream's message ids, once made.
#[derive(Debug, Default)]
pub(super) struct Ids(Mutex<Option<MessageIds>>);

impl Ids {
    /// Makes them, on a thread of the stream's.
    pub(super) fn make(&self) {
        // Read before the lock, which the UI thread takes.
        match random_bytes() {
            Ok(base) => *self.lock() = Some(MessageIds::new(base)),
            Err(e) => log::warn!("no ids for a session's messages: {e}"),
        }
    }

    /// Whether they are made.
    pub(super) fn made(&self) -> bool {
        self.lock().is_some()
    }

    /// An id not given before.
    pub(super) fn next(&self) -> Option<String> {
        self.lock().as_mut().map(MessageIds::next)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<MessageIds>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Stream {
    /// Starts the thread that hands on what `events` gives, once it has made the messages' ids.
    pub(super) fn batching(
        &self,
        events: mpsc::Receiver<super::read::Item>,
        deliver: Deliver,
        acks: Option<batch::Acks>,
    ) -> std::io::Result<()> {
        let ids = Arc::clone(&self.ids);
        named("oso-native-batch", move || {
            ids.make();
            batch::batch(&events, deliver, acks);
        })
    }

    /// Whether it can give a message an id, which one for the turn under way needs.
    pub fn gives_ids(&self) -> bool {
        self.ids.made()
    }

    /// Hands `text` to the writer as the person's message for the turn under way, as
    /// [`Stream::send`] does one for the next (ADR 0303), and gives its id.
    pub fn steer(&self, text: &str) -> Result<String, NotSent> {
        let mut id = None;
        self.made(|| {
            let (line, its) = self.talk.steer(text, || self.ids.next())?;
            id = Some(its);
            Some(line)
        })?;
        id.ok_or(NotSent::Unable)
    }

    /// Whether opencode says that it takes a message into a turn.
    pub fn steers(&self) -> bool {
        self.talk.steers()
    }

    /// Hands on the empty prompt that has opencode read what joined the last turn unread, as
    /// [`Talk::read_on`](crate::sessions::driver::talk::Talk::read_on) has it.
    pub fn read_on(&self) -> Result<(), NotSent> {
        self.made(|| self.talk.read_on())
    }
}
