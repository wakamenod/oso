//! An archive closes the session's buffers (ADR 0275, section 5): its terminal, or a native
//! session's transcript, composer and the rest, once it no longer runs. Kept while one of them
//! is in the selected window, and while a terminal's input box holds the person's draft or is
//! scrolled back, or a native composer or answer holds text: a draft is not lost unasked (ADR
//! 0248). A kept draft is looked at again only after the person went to it and left. `[sessions]
//! archive_closes_buffers = false` keeps every buffer, as before.
//!
//! Must not depend on: key presses or how a frame is drawn.

use oso_core::buffer::BufferId;

use super::super::super::App;
use crate::sessions::worker::SessionKey;

/// The archived sessions whose buffers are still open, each with what it waits for.
#[derive(Debug, Default)]
pub(in crate::app) struct Closing {
    waiting: Vec<(SessionKey, Wait)>,
}

/// What an archived session's buffers wait for before they close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    /// Nothing known: looked at after each event.
    Look,
    /// A draft was found while no buffer of it was selected: left alone until one is.
    Draft,
}

/// What becomes of one waiting session's buffers after an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Nothing more to do for it: not archived any more, gone, or closing is off.
    Forget,
    /// It waits on, as `Wait` says.
    Keep(Wait),
    /// Its buffers close.
    Close,
}

/// What becomes of a waiting session: `archived` still and with buffers, `runs`, `shown` in
/// the selected window, waiting as `wait`, with `drafted` read only when it may close.
fn step(
    archived: bool,
    runs: bool,
    shown: bool,
    wait: Wait,
    drafted: impl FnOnce() -> bool,
) -> Step {
    if !archived {
        return Step::Forget;
    }
    if shown {
        // The person is at it: what it holds may change, so it is read again once left.
        return Step::Keep(Wait::Look);
    }
    if runs || wait == Wait::Draft {
        return Step::Keep(wait);
    }
    if drafted() {
        Step::Keep(Wait::Draft)
    } else {
        Step::Close
    }
}

impl App {
    /// Notes that session `key` was archived: its buffers close once nothing keeps them.
    pub(in crate::app) fn archived_buffers_close(&mut self, key: SessionKey) {
        let closing = &mut self.hosting.closing.waiting;
        if !closing.iter().any(|(waiting, _)| *waiting == key) {
            closing.push((key, Wait::Look));
        }
    }

    /// After each event: closes the buffers of each archived session that nothing keeps.
    pub(in crate::app) fn sync_archived_buffers(&mut self) {
        if self.hosting.closing.waiting.is_empty() {
            return;
        }
        if !self.configuration.archive_closes_buffers() {
            self.hosting.closing.waiting.clear();
            return;
        }
        let selected = self.editor.window().buffer();
        let waiting = std::mem::take(&mut self.hosting.closing.waiting);
        let mut kept = Vec::with_capacity(waiting.len());
        for (key, wait) in waiting {
            let Some(session) = self.hosting.table().get(key) else {
                continue;
            };
            let buffers = self.archived_session_buffers(key);
            let archived = session.archived && !buffers.is_empty();
            let runs = session.runs();
            let shown = buffers.contains(&selected);
            match step(archived, runs, shown, wait, || self.holds_draft(key)) {
                Step::Forget => {}
                Step::Keep(wait) => kept.push((key, wait)),
                Step::Close => self.close_session_buffers(key),
            }
        }
        // A session archived while this ran is kept with the rest.
        kept.append(&mut self.hosting.closing.waiting);
        self.hosting.closing.waiting = kept;
    }

    /// The buffers of session `key` the person may have open: its terminal or transcript,
    /// and a native session's composer and answer.
    fn archived_session_buffers(&self, key: SessionKey) -> Vec<BufferId> {
        let mut buffers: Vec<BufferId> = (self.hosting.table().get(key))
            .and_then(|session| session.buffer)
            .filter(|&buffer| self.editor.buffer(buffer).is_some())
            .into_iter()
            .collect();
        if let Some(drafts) = self.hosting.natives.draft_buffers(key) {
            buffers.extend(drafts.into_iter().flatten());
        }
        buffers
    }

    /// Whether session `key` holds the person's draft: in a terminal's input box, or one
    /// scrolled back, which may hide it; in a native composer or answer.
    pub(in crate::app) fn holds_draft(&self, key: SessionKey) -> bool {
        if let Some(drafts) = self.hosting.natives.draft_buffers(key) {
            return drafts
                .into_iter()
                .flatten()
                .filter_map(|id| self.editor.buffer(id))
                .any(|buffer| !buffer.text().is_empty());
        }
        let Some(buffer) = self.hosting.table().get(key).and_then(|s| s.buffer) else {
            return false;
        };
        self.scrolled_back(buffer)
            || self.input_box_of(buffer) == crate::sessions::send::InputBox::Held
    }

    /// Closes session `key`'s buffers. Its terminal's, or its transcript's, kill takes the
    /// rest with it, as a person's `C-x k` does: the session is archived already.
    fn close_session_buffers(&mut self, key: SessionKey) {
        if let Some(buffer) = self.hosting.table().get(key).and_then(|s| s.buffer) {
            self.editor.kill_buffer(buffer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Step, Wait, step};

    #[test]
    fn an_archived_session_s_buffers_close_once_nothing_keeps_them() {
        let none = || false;
        assert_eq!(step(true, false, false, Wait::Look, none), Step::Close);
        assert_eq!(step(false, false, false, Wait::Look, none), Step::Forget);
        // Running, it waits for its end; shown, for the person to leave it.
        assert_eq!(
            step(true, true, false, Wait::Look, none),
            Step::Keep(Wait::Look)
        );
        assert_eq!(
            step(true, false, true, Wait::Look, none),
            Step::Keep(Wait::Look)
        );
    }

    #[test]
    fn a_draft_keeps_them_until_the_person_went_to_it_and_left() {
        let read = std::cell::Cell::new(0);
        let drafted = || {
            read.set(read.get() + 1);
            true
        };
        assert_eq!(
            step(true, false, false, Wait::Look, drafted),
            Step::Keep(Wait::Draft)
        );
        // Not read again while it waits unseen: reading a screen costs.
        let again = || panic!("read again");
        assert_eq!(
            step(true, false, false, Wait::Draft, again),
            Step::Keep(Wait::Draft)
        );
        // Selected, it is read again once left.
        assert_eq!(
            step(true, false, true, Wait::Draft, again),
            Step::Keep(Wait::Look)
        );
        assert_eq!(step(true, false, false, Wait::Look, || false), Step::Close);
        assert_eq!(read.get(), 1);
        // Brought back from the archive, it is forgotten, draft or not.
        assert_eq!(step(false, false, false, Wait::Draft, again), Step::Forget);
    }
}
