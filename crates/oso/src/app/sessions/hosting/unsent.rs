//! What the person wrote to a new session that did not start: its buffers go, so the brief it was
//! to start with, its queue and its composer's draft go to the kill ring, as a dropped review
//! draft's text does (ADR 0122).
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - It is one entry, in the order it would have gone, and stays out of the OS clipboard. It is
//!   secret if any of it came from a buffer that may hold secrets.
//! - An agent's brief and one oso composed are not the person's, and are not kept.

use std::collections::HashMap;

use oso_core::buffer::Buffer;

use crate::app::App;
use crate::sessions::native::queue::Queue;
use crate::sessions::worker::SessionKey;

/// What the person wrote in one buffer, and whether it may hold secrets.
#[derive(Clone, Default)]
pub(in crate::app) struct Written {
    text: String,
    secret: bool,
}

impl std::fmt::Debug for Written {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Written({} bytes)", self.text.len())
    }
}

impl Written {
    /// What `buffer` holds; nothing of one whose text no kill may take.
    pub(in crate::app::sessions) fn of(buffer: &Buffer) -> Self {
        if !buffer.verdict().may_be_killed() {
            return Self::default();
        }
        Self {
            text: buffer.text().to_string(),
            secret: buffer.is_secret(),
        }
    }
}

/// The briefs the person wrote for sessions whose start is under way.
pub(in crate::app::sessions) type Briefs = HashMap<SessionKey, Written>;

impl App {
    /// Keeps the brief `written` in the kill ring, as its session's start was refused at once.
    /// Whether it says anything.
    pub(super) fn keep_brief(&mut self, written: &Written) -> bool {
        self.keep_written(Some(written.clone()), None, None)
    }

    /// New session `key` did not start, and its buffers are about to go: keeps what was written to
    /// it in the kill ring. Whether there was anything.
    pub(super) fn keep_unsent(&mut self, key: SessionKey) -> bool {
        let brief = self.hosting.worktrees.starting.remove(&key);
        let (draft, queue) = self.hosting.natives.unsent(key);
        let draft = draft.and_then(|id| self.editor.buffer(id)).map(Written::of);
        self.keep_written(brief, queue, draft)
    }

    fn keep_written(
        &mut self,
        brief: Option<Written>,
        queue: Option<String>,
        draft: Option<Written>,
    ) -> bool {
        let secret = (brief.iter().chain(&draft)).any(|written| written.secret);
        let text = joined([
            brief.map(|written| written.text),
            queue,
            draft.map(|written| written.text),
        ]);
        (self.editor)
            .kill_new_from_program(&text, false, secret, None)
            .is_some()
    }

    /// Keeps `text`, which the person wrote and which goes nowhere, in the kill ring, and says `why`.
    /// No prompt that takes such a text gives a secret one.
    pub(in crate::app::sessions::hosting) fn keep_words(&mut self, why: &str, text: &str) {
        let kept = (self.editor)
            .kill_new_from_program(text, false, false, None)
            .is_some();
        self.say_not_started(why, kept);
    }

    /// Says `why` a session did not start, and where what was written to it is, if it was `kept`.
    pub(super) fn say_not_started(&mut self, why: &str, kept: bool) {
        if !kept {
            return self.editor.message(why);
        }
        let yank = self.dispatcher.where_is(&self.editor, "yank");
        self.editor.message(format!(
            "{why} (what you wrote is in the kill ring: {yank} yanks it)"
        ));
    }
}

/// The messages that wait in `queue`, which never hold a secret.
pub(super) fn waiting(queue: &Queue) -> String {
    joined(
        queue
            .waiting()
            .map(|queued| Some(queued.message.text.clone())),
    )
}

/// Those of `texts` that say something, with an empty line between.
fn joined(texts: impl IntoIterator<Item = Option<String>>) -> String {
    let said: Vec<String> = (texts.into_iter().flatten())
        .filter(|text| !text.trim().is_empty())
        .collect();
    said.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::{Written, joined, waiting};
    use crate::sessions::native::queue::{Queue, Run, Turn};

    #[test]
    fn what_was_written_is_kept_in_the_order_it_would_have_gone() {
        let starting = Turn {
            run: Run::Starting,
            busy: false,
            leaving: false,
        };
        let mut queue = Queue::default();
        assert_eq!(waiting(&queue), "");
        let _ = queue.send("first".into(), starting);
        let _ = queue.send("second".into(), starting);
        let written = [Some("a brief".into()), Some(waiting(&queue)), None];
        assert_eq!(joined(written), "a brief\n\nfirst\n\nsecond");
        assert_eq!(joined([None, Some(" \n".into())]), "", "nothing said");
    }

    #[test]
    fn what_was_written_is_not_in_the_debug_output() {
        let written = Written {
            text: "mine".into(),
            secret: false,
        };
        assert_eq!(format!("{written:?}"), "Written(4 bytes)");
    }
}
