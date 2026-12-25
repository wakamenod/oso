//! What a reader sends by itself to start its session, and the person's messages (ADR 0341,
//! section 4), as `begin` allows them.
//!
//! Must not depend on: threads, clocks or the UI; it gives the lines to write.

use super::super::begin::{Begin, Next};
use super::super::lines;
use super::{Reader, Start};
use crate::sessions::driver::acp::connection::{Said, Sent};
use crate::sessions::driver::acp::handshake::{self, Open};
use crate::sessions::driver::acp::prompt;

impl Reader {
    /// With `first` as the person's first message, which goes once it may.
    pub fn starting(mut self, first: Option<String>) -> Self {
        self.begin = Begin::new(first);
        self
    }

    /// The line of the person's message `text`; `None` when none may go now: before the start is
    /// over, while the plugin's word does not stand, or while the last one is answered.
    pub fn message(&mut self, text: &str) -> Option<String> {
        if !self.begin.takes_messages() {
            return None;
        }
        self.prompt(text)
    }

    /// Whether the session is open and the plugin's word stands. [`Start::Ready`] comes with a line of
    /// opencode's alone, so it does not say so when the word is the last to come.
    pub fn takes_messages(&self) -> bool {
        self.begin.takes_messages()
    }

    fn prompt(&mut self, text: &str) -> Option<String> {
        let session = self.session.as_deref()?;
        let line = |id| prompt::prompt(id, session, text);
        Some(self.connection.send(Sent::Prompt, line)?.1)
    }

    /// Notes whether the plugin's word stands: the line of the first message, if it goes now.
    pub fn word(&mut self, stands: bool) -> Option<String> {
        match self.begin.word(stands) {
            Some(Next::Ready(first)) => self.prompt(&first?),
            _ => None,
        }
    }

    /// The line of `session/new` once more, after [`Start::Waits`].
    pub fn again(&mut self) -> Option<String> {
        if self.begin.again() {
            self.open()
        } else {
            None
        }
    }

    fn open(&mut self) -> Option<String> {
        let line = |id| handshake::open(id, Open::New, &self.directory);
        Some(self.connection.send(Sent::Open, line)?.1)
    }

    /// What the answer `said` brings to the start: a line to write, and what to tell.
    pub(super) fn starts(&mut self, said: &Said) -> (Option<String>, Option<Start>) {
        let next = match said {
            Said::Initialized(answer) => self.begin.greeted(answer),
            Said::Opened(answer) => {
                let new = answer.as_ref().ok().and_then(|new| new.session.as_deref());
                let usable = self.conversation(new).is_some();
                // The first message names it.
                if answer.is_ok() {
                    self.session = self.conversation(new);
                }
                self.begin.opened(answer, usable)
            }
            _ => None,
        };
        match next {
            None => (None, None),
            Some(Next::Open) => (self.open(), None),
            Some(Next::Wait) => (None, Some(Start::Waits)),
            Some(Next::Ready(first)) => (
                first.and_then(|first| self.prompt(&first)),
                Some(Start::Ready),
            ),
            Some(Next::Fail(why)) => (None, Some(Start::Failed(why))),
        }
    }

    /// The conversation's id, `new` being what an answer gave: none if it is none of opencode's.
    pub(super) fn conversation(&self, new: Option<&str>) -> Option<String> {
        let id = new.or(self.session.as_deref());
        id.filter(|id| lines::is_conversation(id))
            .map(str::to_owned)
    }
}
