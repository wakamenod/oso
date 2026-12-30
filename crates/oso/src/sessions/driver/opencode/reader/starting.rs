//! What a reader sends by itself to start its session, and the person's messages (ADR 0341,
//! section 4), as `begin` allows them.
//!
//! Must not depend on: threads, clocks or the UI; it gives the lines to write.

use super::super::begin::{Begin, Next};
use super::super::lines;
use super::loading::Loading;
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

    /// The version opencode says it is, empty until it greeted.
    #[cfg(unix)]
    pub fn version(&self) -> &str {
        &self.version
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
        let (number, line) = self.connection.send(Sent::Prompt, line)?;
        self.taken.sent(number, text);
        // It brings along what joined before.
        self.steering.doubt();
        Some(line)
    }

    /// Notes whether the plugin's word stands: the line of the first message, if it goes now.
    pub fn word(&mut self, stands: bool) -> Option<String> {
        match self.begin.word(stands) {
            Some(Next::Ready(first)) => self.prompt(&first?),
            _ => None,
        }
    }

    /// The line that opens the session once more, after [`Start::Waits`].
    pub fn again(&mut self) -> Option<String> {
        if self.begin.again() {
            self.open()
        } else {
            None
        }
    }

    /// Says whether the hook of oso's plugin is on in the session.
    pub fn hooked(mut self, hooked: bool) -> Self {
        self.hooked = hooked;
        self
    }

    /// Has it start with the conversation's earlier turns, which opencode then sends.
    pub fn with_earlier(mut self, earlier: bool) -> Self {
        self.loading = earlier.then(Loading::default);
        self
    }

    fn open(&mut self) -> Option<String> {
        let how = match self.session.as_deref() {
            None => Open::New,
            Some(session) if self.loading.is_some() => Open::Load(session),
            Some(session) => Open::Resume(session),
        };
        let line = |id| handshake::open(id, how, &self.directory);
        Some(self.connection.send(Sent::Open, line)?.1)
    }

    /// What the answer `said` brings to the start: a line to write, and what to tell.
    pub(super) fn starts(&mut self, said: &Said) -> (Option<String>, Option<Start>) {
        let next = match said {
            Said::Initialized(answer) => self.begin.greeted(answer),
            Said::Opened(answer) => {
                let new = answer.as_ref().ok().and_then(|new| new.session.as_deref());
                let conversation = self.conversation(new);
                let usable = conversation.is_some();
                // The first message names it.
                if answer.is_ok() && usable {
                    self.session = conversation;
                }
                self.begin.opened(answer, usable)
            }
            _ => None,
        };
        match next {
            None => (None, None),
            // The oso before wrote it, or its start was not over.
            Some(_) if self.silent => (None, None),
            Some(Next::Open) => {
                let untested = self.begin.untested().map(str::to_owned);
                (self.open(), untested.map(Start::Untested))
            }
            Some(Next::Wait) => (None, Some(Start::Waits)),
            Some(Next::Ready(first)) => (
                first.and_then(|first| self.prompt(&first)),
                Some(Start::Ready),
            ),
            Some(Next::Fail(why)) => (None, Some(Start::Failed(why))),
        }
    }

    /// The conversation's id, `new` being what an answer gave: none if it is none of opencode's, or not the
    /// one this reader has already, as another's rows are not in its buffer.
    pub(super) fn conversation(&self, new: Option<&str>) -> Option<String> {
        let ours = self.session.as_deref();
        let id = new.or(ours)?;
        let same = ours.is_none_or(|ours| ours == id);
        (same && lines::is_conversation(id)).then(|| id.to_owned())
    }
}
