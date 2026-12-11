//! The close of an agent's own space that waits for the agent's turn to end (ADR 0219): what
//! oso keeps of it, when it reads the registry again, and when it is dropped.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk.

use std::time::Instant;

use super::super::super::super::App;
use super::{LOOK_AGAIN, Look, REGISTRY_AGREES_WITHIN, TURN_ENDS_WITHIN, same_sessions};
use crate::sessions::identity::SessionId;
use crate::sessions::registry_look::Found;
use crate::sessions::spaces::SpaceId;
use crate::sessions::tools::close::{
    Standing, close_dropped_said, closed_said, registry_keeps_open,
};
use crate::sessions::tools::registry_idle;
use crate::sessions::worker::SessionKey;

/// A close of the caller's own space, waiting for the caller's turn to end.
#[derive(Debug)]
pub(super) struct Deferred {
    pub(super) space: SpaceId,
    pub(super) caller: SessionKey,
    pub(super) caller_id: SessionId,
    pub(super) caller_name: String,
    /// When the call came, for [`TURN_ENDS_WITHIN`].
    pub(super) called: Instant,
    /// oso saw the caller's screen not settled (working, or asking) since the call: only a
    /// turn's end after that counts, so that a screen judged settled before the call, as one
    /// scrolled back may be, or a state that changes from done to idle as it is seen, is not
    /// taken for the end of the turn that called.
    pub(super) seen_busy: bool,
    /// Since when the caller's screen says its turn ended, while its registry has not agreed.
    pub(super) settled_since: Option<Instant>,
    /// The look that runs for it.
    pub(super) looking: Option<u64>,
    /// No look before this.
    pub(super) next_look: Option<Instant>,
}

/// What a waiting close does next.
enum Next {
    Wait,
    Drop(Option<String>),
    Look(Vec<(SessionKey, u32)>),
}

impl App {
    /// After each event: each close that waits for its caller's turn looks whether the turn
    /// ended, and reads the registry then.
    pub(in crate::app) fn sync_space_closes(&mut self) {
        self.end_slow_close_looks();
        if self.hosting.tools.closes.deferred.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut at = 0;
        while at < self.hosting.tools.closes.deferred.len() {
            match self.next_for_waiting_close(at, now) {
                Next::Wait => at += 1,
                Next::Drop(why) => {
                    let gone = self.hosting.tools.closes.deferred.remove(at);
                    if let Some(why) = why {
                        self.say_close_dropped(&gone, &why);
                    }
                }
                Next::Look(sessions) => {
                    let deferred = &self.hosting.tools.closes.deferred[at];
                    let look = Look {
                        pending: None,
                        space: deferred.space.clone(),
                        caller: deferred.caller,
                        caller_id: deferred.caller_id.clone(),
                        sessions,
                        started: Instant::now(),
                    };
                    match self.look_before_close(look) {
                        Some(token) => {
                            self.hosting.tools.closes.deferred[at].looking = Some(token);
                            at += 1;
                        }
                        None => {
                            let gone = self.hosting.tools.closes.deferred.remove(at);
                            self.say_close_dropped(
                                &gone,
                                "oso cannot read Claude Code's registry now; the space stays open",
                            );
                        }
                    }
                }
            }
        }
    }

    /// Before the loop waits, after the screens of terminals no window shows were taken: the
    /// waiting closes look again, as a caller's turn may have ended on a screen taken just now,
    /// with no event after it.
    pub(in crate::app) fn space_closes_due(&mut self) {
        if !self.hosting.tools.closes.deferred.is_empty() {
            self.sync_space_closes();
        }
    }

    /// What waiting close `at` does now.
    fn next_for_waiting_close(&mut self, at: usize, now: Instant) -> Next {
        let deferred = &self.hosting.tools.closes.deferred[at];
        if deferred.looking.is_some() {
            return Next::Wait;
        }
        let (key, id) = (deferred.caller, deferred.caller_id.clone());
        let (next_look, called) = (deferred.next_look, deferred.called);
        let Some(space) = (self.watch.spaces().find(&deferred.space))
            .filter(|&space| self.watch.spaces().get(space).is_some_and(|s| s.is_open()))
        else {
            // Closed meanwhile, by the person or another agent: nothing is left to do.
            return Next::Drop(None);
        };
        let session = self.hosting.table().get(key).filter(|s| s.id == id);
        let Some(session) = session else {
            return Next::Drop(Some("its session is gone; the space stays open".into()));
        };
        if !session.runs() || self.watch.is_hung_up(key) {
            return Next::Drop(Some(
                "its session stopped before the space closed; the space stays open".into(),
            ));
        }
        if self.space_of_session(session) != Some(space) {
            return Next::Drop(Some(
                "its session left the space; the space stays open".into(),
            ));
        }
        if now.duration_since(called) >= TURN_ENDS_WITHIN {
            return Next::Drop(Some(
                "its turn did not end within 10 minutes; the space stays open".into(),
            ));
        }
        if !self.settled_on_screen(key) {
            self.hosting.tools.closes.deferred[at].seen_busy = true;
        }
        let ended = self.hosting.tools.closes.deferred[at].seen_busy;
        let (Standing::Settled { pid }, true) = (self.close_standing(key), ended) else {
            // Its turn goes on, or another started before oso saw the end of this one.
            self.hosting.tools.closes.deferred[at].settled_since = None;
            return Next::Wait;
        };
        let deferred = &mut self.hosting.tools.closes.deferred[at];
        deferred.settled_since.get_or_insert(now);
        if next_look.is_some_and(|next| now < next) {
            return Next::Wait;
        }
        if self.agent_waits().is_some() {
            // Looked at again once the person may have paused, not on each of their keys.
            self.hosting.tools.closes.deferred[at].next_look = Some(now + LOOK_AGAIN);
            self.wake_after(LOOK_AGAIN);
            return Next::Wait;
        }
        match self.closing_sessions(space, Some(key)) {
            Ok(mut sessions) => {
                sessions.insert(0, (key, pid));
                Next::Look(sessions)
            }
            Err(why) => Next::Drop(Some(why)),
        }
    }

    /// A waiting close's look ended: the space closes now if every rule still holds; else it
    /// waits on, or is dropped, saying why.
    pub(super) fn waiting_close_looked(&mut self, token: u64, look: &Look, found: &[Found]) {
        let closes = &mut self.hosting.tools.closes;
        let Some(at) = closes
            .deferred
            .iter()
            .position(|d| d.looking == Some(token))
        else {
            return;
        };
        closes.deferred[at].looking = None;
        let now = Instant::now();
        // The rules again, now: what changed since the look is looked at afresh.
        let sessions = match self.next_for_waiting_close(at, now) {
            Next::Look(sessions) => sessions,
            Next::Wait => return,
            Next::Drop(why) => {
                let gone = self.hosting.tools.closes.deferred.remove(at);
                if let Some(why) = why {
                    self.say_close_dropped(&gone, &why);
                }
                return;
            }
        };
        if !same_sessions(&sessions, &look.sessions) {
            // Looked at again at once.
            return;
        }
        let Some(space) = self.watch.spaces().find(&look.space) else {
            return;
        };
        // Paired with the entries in the order they were read, the caller's first.
        let (caller, others) = look
            .sessions
            .split_first()
            .map_or((None, &[][..]), |(c, o)| (Some(c), o));
        let (caller_found, others_found) = found
            .split_first()
            .map_or((None, &[][..]), |(c, o)| (Some(c), o));
        if let Err(why) = self.registry_lets_close(space, others, others_found) {
            let gone = self.hosting.tools.closes.deferred.remove(at);
            return self.say_close_dropped(&gone, &why);
        }
        if let (Some(&(_, pid)), Some(found)) = (caller, caller_found) {
            let entry = found.as_ref().map(|(entry, live)| (entry, *live));
            if let Err(not) = registry_idle(pid, entry) {
                let deferred = &mut self.hosting.tools.closes.deferred[at];
                let waited = (deferred.settled_since)
                    .is_some_and(|since| now.duration_since(since) >= REGISTRY_AGREES_WITHIN);
                if waited {
                    let gone = self.hosting.tools.closes.deferred.remove(at);
                    let name = gone.caller_name.clone();
                    let label = self.space_label(space);
                    return self.say_close_dropped(&gone, &registry_keeps_open(&name, &label, not));
                }
                deferred.next_look = Some(now + LOOK_AGAIN);
                self.wake_after(LOOK_AGAIN);
                return;
            }
        }
        let gone = self.hosting.tools.closes.deferred.remove(at);
        // Marked permanent while the close waited (ADR 0275).
        if let Some(why) = self.permanent_refusal(space) {
            return self.say_close_dropped(&gone, &why);
        }
        let keys: Vec<SessionKey> = look.sessions.iter().map(|&(key, _)| key).collect();
        let label = self.space_label(space);
        let Some(pages) = self.archive_space(space, keys, true) else {
            // A prompt opened since: it waits on.
            let mut gone = gone;
            gone.next_look = Some(now + LOOK_AGAIN);
            self.hosting.tools.closes.deferred.push(gone);
            self.wake_after(LOOK_AGAIN);
            return;
        };
        self.editor.message(format!(
            "Agent: {}",
            closed_said(&gone.caller_name, &label, true, pages)
        ));
        self.agent_log("space_close: closed after the caller's turn");
    }

    /// Says that waiting close `gone` was dropped, `why`.
    pub(super) fn say_close_dropped(&mut self, gone: &Deferred, why: &str) {
        let label = (self.watch.spaces().find(&gone.space))
            .map_or_else(String::new, |at| self.space_label(at));
        self.editor.message(format!(
            "Agent: {}",
            close_dropped_said(&gone.caller_name, &label, why)
        ));
        self.agent_log("space_close: dropped");
    }

    /// Drops each waiting close whose caller's registry has had [`REGISTRY_AGREES_WITHIN`] since
    /// its screen's turn end, with no look running: so that looks that time out, as on a hung
    /// disk, start no more threads.
    pub(super) fn drop_closes_past_the_registry(&mut self) {
        let now = Instant::now();
        let mut at = 0;
        while let Some(deferred) = self.hosting.tools.closes.deferred.get(at) {
            let past = deferred.looking.is_none()
                && (deferred.settled_since)
                    .is_some_and(|since| now.duration_since(since) >= REGISTRY_AGREES_WITHIN);
            if past {
                let gone = self.hosting.tools.closes.deferred.remove(at);
                self.say_close_dropped(
                    &gone,
                    "Claude Code's registry did not answer in time; the space stays open",
                );
            } else {
                at += 1;
            }
        }
    }
}
