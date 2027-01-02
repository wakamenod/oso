//! `session-resume` of a session on opencode whose conversation the record does not name (ADR 0341, "A resume
//! asks the host again"): its host is asked first, and the session is taken over from it, or resumes in the
//! conversation its log names.
//!
//! Must not depend on: sockets or the host's protocol; the start's side asks, on a thread of its own.
//!
//! - **One at a time,** and nothing else waits for it. `C-g` drops it: a host attached by then is let go.
//! - **Only where the record was read so.** A session that this oso started itself is known to have opened its
//!   conversation or not.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::app::sessions::hosts::say_gone;
use crate::app::{App, UserEvent};
use crate::sessions::driver::Driver;
use crate::sessions::hosted::Hosted;
use crate::sessions::start::asking;
use crate::sessions::stream::host::{self, found};
use crate::sessions::worker::SessionKey;

/// The host's answer a `session-resume` waits for.
#[derive(Debug)]
pub(super) struct Asking {
    key: SessionKey,
    number: u64,
    /// Told to its thread: nothing waits for the answer any more.
    dropped: Arc<AtomicBool>,
}

/// What asking came to.
#[derive(Debug)]
pub(crate) struct Asked {
    key: SessionKey,
    number: u64,
    found: found::Hosts,
}

impl super::Attaching {
    /// The record names no conversation of the sessions `keys`, on opencode.
    fn names_none(&mut self, keys: impl IntoIterator<Item = SessionKey>) {
        self.unnamed.extend(keys);
    }

    /// The log of session `key`'s host shows that opencode never opened its conversation.
    pub(in crate::app::sessions::hosting::native) fn never_opened(&mut self, key: SessionKey) {
        self.unnamed.remove(&key);
    }

    /// Nothing waits for session `key`'s host any more, unless it is being taken over from it.
    fn asked(&mut self, key: SessionKey) {
        if !self.attached.contains(&key) {
            self.looking.remove(&key);
        }
        self.wanted.remove(&key);
    }
}

impl App {
    /// Once the record is read: the sessions on opencode whose conversation it does not name.
    pub(super) fn note_unnamed(&mut self) {
        let unnamed: Vec<SessionKey> = (self.hosting.table.iter())
            .filter(|session| session.driver == Driver::Opencode && session.conversation.is_none())
            .map(|session| session.key)
            .collect();
        (self.hosting.natives.resuming.attaching).names_none(unnamed);
    }

    /// Whether the record names no conversation of `session`'s, and no host's log showed that there is none.
    pub(in crate::app::sessions::hosting::native) fn conversation_unknown(
        &self,
        session: &Hosted,
    ) -> bool {
        let attaching = &self.hosting.natives.resuming.attaching;
        session.conversation.is_none() && attaching.unnamed.contains(&session.key)
    }

    /// The person resumes session `key`: has its host asked first if only that may know its conversation.
    /// Whether it is.
    pub(in crate::app::sessions::hosting) fn asks_host_again(&mut self, key: SessionKey) -> bool {
        let Some(session) = self.hosting.table.get(key) else {
            return false;
        };
        let attaching = &self.hosting.natives.resuming.attaching;
        if !self.conversation_unknown(session)
            || session.runs()
            || self.restart_going()
            || !self.hosting.natives.has(key)
            || attaching.still_ends(key)
            || !host::may_attach()
        {
            return false;
        }
        if let Some(asking) = &attaching.asking {
            let other = self.hosting.table.get(asking.key);
            let other = other.map_or("another session", |other| other.name.as_str());
            let said = format!("oso still asks for {other}'s host: try again in a moment");
            self.editor.message(said);
            return true;
        }
        let (id, name) = (session.id.clone(), session.name.clone());
        let attaching = &mut self.hosting.natives.resuming.attaching;
        attaching.asks += 1;
        let (number, dropped) = (attaching.asks, Arc::new(AtomicBool::new(false)));
        let (waker, names) = (self.waker.clone(), self.names_taker(Duration::ZERO));
        let told = Arc::clone(&dropped);
        let started = std::thread::Builder::new()
            .name("oso-native-attach".into())
            .spawn(move || {
                let mut found = asking::ask(&id, &told);
                let names = names.take(&mut found);
                let ending = found.unfinished();
                let asked = Asked { key, number, found };
                waker.send(UserEvent::HostAsked(Box::new(asked), names));
                say_gone(&waker, ending);
            });
        if let Err(e) = started {
            log::warn!("session hosts: cannot start the thread that asks them: {e}");
            self.names_taken(Vec::new());
            return false;
        }
        let attaching = &mut self.hosting.natives.resuming.attaching;
        attaching.looking.insert(key);
        attaching.asking = Some(Asking {
            key,
            number,
            dropped,
        });
        self.editor.set_resume_asks(true);
        (self.editor).message(format!("Asking {name}'s host for its conversation…"));
        true
    }

    /// After each event: `C-g` dropped the `session-resume` that waits for a host's answer.
    pub(in crate::app) fn sync_host_asked(&mut self) {
        if self.editor.resume_asks() {
            return;
        }
        let attaching = &mut self.hosting.natives.resuming.attaching;
        if let Some(asking) = attaching.asking.take() {
            asking.dropped.store(true, Ordering::Release);
            attaching.asked(asking.key);
            self.hold_unawaited();
        }
    }

    /// The hosts answered, or did not in time: the session is taken over, or resumes, or stays stopped and why is
    /// said. Once dropped, its host is let go as it was found, and only what it cannot say twice is kept.
    pub(in crate::app) fn host_asked(&mut self, asked: Asked) {
        let Asked { key, number, found } = asked;
        let attaching = &mut self.hosting.natives.resuming.attaching;
        let waits = (attaching.asking.as_ref()).is_some_and(|asking| asking.number == number);
        let mut taken = Vec::new();
        for looked in found.looked {
            match looked {
                found::Looked::Found(found) if !waits => found.stream.detach(),
                looked => taken.extend(self.looked_at(looked, false)),
            }
        }
        if !waits {
            return;
        }
        self.editor.set_resume_asks(false);
        let attaching = &mut self.hosting.natives.resuming.attaching;
        attaching.asking = None;
        attaching.asked(key);
        self.hold_unawaited();
        self.request_redraw();
        if let Some(name) = taken.first() {
            return self.say_reattached(name);
        }
        let Some(session) = self.hosting.table.get(key) else {
            return;
        };
        // Told to end, it resumes once it has gone (`hosts_unfinished`).
        if session.runs() || (self.hosting.natives.resuming.attaching).still_ends(key) {
            return;
        }
        if let Some(why) = found.left.iter().find_map(|left| left.why.says()) {
            let said = format!("Session {} does not resume: {why}", session.name);
            return self.editor.message(said);
        }
        match self.resume_hosted(key, false) {
            // The person's resume: no agent resumed it any more (ADR 0153).
            Ok(()) => self.forget_agent_resume(key),
            Err(why) => self.editor.message(why),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Attaching;

    /// Asked for, its host is awaited, so what is sent waits; then no more, unless the session is taken over.
    #[test]
    fn a_session_whose_host_is_asked_is_awaited_until_it_answered() {
        let mut attaching = Attaching::default();
        attaching.looks_for([]);
        for key in [1, 2] {
            attaching.looking.insert(key);
            attaching.wants(key);
            assert!(attaching.awaits(key));
        }
        attaching.attached.insert(2);
        attaching.asked(1);
        attaching.asked(2);
        assert!(!attaching.awaits(1));
        assert!(attaching.awaits(2), "until its stream is let through");
        assert!(
            attaching.wanted().is_empty(),
            "nothing resumes a second time"
        );
    }

    #[test]
    fn a_log_that_shows_no_conversation_is_known() {
        let mut attaching = Attaching::default();
        attaching.names_none([1, 2]);
        attaching.never_opened(1);
        assert!(!attaching.unnamed.contains(&1) && attaching.unnamed.contains(&2));
    }
}
