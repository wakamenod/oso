//! Native sessions whose `claude -p` ran on in its host while no oso ran (ADR 0312, step 4b):
//! the oso that starts next takes each over from its host, as one carried over `oso-restart` is
//! taken over (`adopt`).
//!
//! Must not depend on: sockets or the host's protocol; the stream's side attaches, on a
//! thread of its own.
//!
//! - **When.** Once the record is read, a dev build with the switch on looks for the hosts of
//!   the native sessions it has stopped, and not to resume for a restart. Any other oso leaves
//!   every host to its orphan timeout.
//! - **After `oso-restart`** (step 5), the new instance looks only once the instance before has
//!   gone, which let go of the hosts of the sessions it left to them; one that stays keeps
//!   them, and this one looks for none. A host whose connection to the instance before has
//!   not closed yet is asked again, for a while.
//! - **Taken over.** Its earlier rows are read again from the transcript first, then one note,
//!   "Kept running while oso was not (N min).", or after a restart "Carried over
//!   oso-restart.", then what its host replays and its live lines.
//!   Its mode, model, effort, Remote Control, turn and bridge binding are as the host's blob
//!   says; what the blob does not say is as the record has it. The bridge finds this oso
//!   through the follows record, which names the oso the blob says started the session.
//! - **Repeats.** Until the first message its transcript did not draw, what the replay says
//!   again is dropped: messages by their ids, the parts of a streamed one, and the person's
//!   messages the oso before wrote, by their text, once their replay is dropped. Those left
//!   show as sent, just before that first message. A call a dropped message makes, which the
//!   rows hold as unfinished, runs again (step 7a-2): its process still waits on it, so the
//!   request for it the replay brings finds it.
//! - **An end already told.** The lines of a turn whose end the blob says was told are drawn as
//!   any, and say nothing of its state: the session is as the blob has it, done since the turn
//!   ended or idle, and nobody is told or woken. Only that very `result` is meant: without it in
//!   the replay, or with two of it, every end is told.
//! - **Said.** `*Messages*` names each session taken over, and the echo area says how many,
//!   but after a restart, which carries them as it carries the others. A host whose `claude`
//!   ended says how in its session, which stays stopped.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime};

use oso_platform::process::Carried;

use crate::app::App;
use crate::carry::host_blob::ToldEnd;
use crate::sessions::driver::event::Event;
use crate::sessions::state::Begun;
#[cfg(unix)]
use crate::sessions::stream::host::may_attach;
use crate::sessions::worker::SessionKey;

/// The native sessions taken over from their hosts.
#[derive(Debug, Default)]
pub(in crate::app) struct Attaching {
    /// Those taken over, until they end: their host says how.
    attached: HashSet<SessionKey>,
    /// Those whose hosts are looked for, from the record's read until each is taken over or
    /// the look ends without it: a send to one is queued as to a process starting, not held
    /// for the person ("A send while a session is being attached, as amended").
    looking: HashSet<SessionKey>,
    /// Those the person resumed meanwhile, on opencode: resumed once the look ends without them.
    wanted: HashSet<SessionKey>,
    /// The record was read, which says whose hosts are looked for: until then, as a restart's
    /// carried composer may be sent to first, each session with no process may be.
    read: bool,
    /// The instance before stays, with its hosts: none is looked for here.
    #[cfg(unix)]
    left: bool,
    /// Those whose replay may say again what their transcript drew.
    replaying: HashMap<SessionKey, Replaying>,
    /// Those whose replay has a turn's end the oso before told, until it comes (ADR 0312, "An
    /// end already told, as amended").
    retold: HashMap<SessionKey, Again>,
    /// The opencodes that were told to end (ADR 0341, step 7.4): nothing else may work in the conversation of
    /// one that still runs.
    ending: HashMap<SessionKey, Carried>,
    /// The sessions on opencode whose conversation the record did not name as it was read, which their hosts may
    /// know.
    #[cfg(unix)]
    unnamed: HashSet<SessionKey>,
    /// The host's answer that a `session-resume` waits for, and how many were asked for.
    #[cfg(unix)]
    asking: Option<asking::Asking>,
    #[cfg(unix)]
    asks: u64,
    /// The readings of what those on opencode said before their logs (ADR 0341).
    #[cfg(unix)]
    pub(super) readings: super::opencode::earlier::Readings,
}

impl Attaching {
    /// The opencode of session `key`, `process`, was told to end.
    #[cfg(unix)]
    pub(super) fn ends(&mut self, key: SessionKey, process: Carried) {
        self.ending.insert(key, process);
    }

    /// Whether session `key`'s opencode, which was told to end, may still run.
    pub(super) fn still_ends(&self, key: SessionKey) -> bool {
        (self.ending.get(&key)).is_some_and(|process| process.runs().unwrap_or(true))
    }

    /// The end of session `key` its replay tells again, if it is to come.
    pub(super) fn retold(&mut self, key: SessionKey) -> Option<&mut Again> {
        if self.retold.get(&key).is_some_and(|again| again.over) {
            self.retold.remove(&key);
        }
        self.retold.get_mut(&key)
    }

    /// How session `key`, being taken over, begins if the oso before told its turn's end and
    /// nobody saw it: done or failed, since then.
    pub(super) fn ended_before(&self, key: SessionKey) -> Option<Begun> {
        let end = (self.retold.get(&key)).map(|again| &again.end)?;
        let ago = (end.unseen).then(|| end.at.elapsed().unwrap_or_default())?;
        let now = Instant::now();
        let since = now.checked_sub(ago).unwrap_or(now);
        Some(match end.failed {
            true => Begun::TurnFailed(since),
            false => Begun::Done(since),
        })
    }

    /// Whether session `key`'s host is looked for, or it is being taken over from it, or may
    /// be, as the record is not read yet. Not where no host may be attached.
    pub(in crate::app) fn awaits(&self, key: SessionKey) -> bool {
        self.looking.contains(&key) || (!self.read && may_attach())
    }

    /// The person resumes session `key`, which is awaited.
    pub(in crate::app::sessions::hosting) fn wants(&mut self, key: SessionKey) {
        self.wanted.insert(key);
    }

    /// Those the person resumed that are awaited no more.
    #[cfg(unix)]
    pub(super) fn wanted(&mut self) -> Vec<SessionKey> {
        let all = std::mem::take(&mut self.wanted);
        let (awaited, ready): (HashSet<_>, HashSet<_>) =
            all.into_iter().partition(|key| self.awaits(*key));
        self.wanted = awaited;
        ready.into_iter().collect()
    }

    /// The record was read: the sessions `looked` are those whose hosts are looked for.
    #[cfg(unix)]
    pub(super) fn looks_for(&mut self, looked: impl IntoIterator<Item = SessionKey>) {
        self.read = true;
        if !self.left {
            self.looking.extend(looked);
        }
    }

    /// No host is looked for, before the record is read or after: the instance before stays.
    #[cfg(unix)]
    pub(super) fn leave(&mut self) {
        self.left = true;
        self.looking.clear();
    }

    /// The look for hosts ended: only those taken over are awaited still, until their streams
    /// are let through.
    #[cfg(unix)]
    pub(super) fn looked(&mut self) {
        let attached = &self.attached;
        self.looking.retain(|key| attached.contains(key));
    }

    /// Session `key` is taken over, or will not be: whether its host was awaited.
    pub(super) fn awaited(&mut self, key: SessionKey) -> bool {
        self.looking.remove(&key)
    }

    /// Session `key` ended, or was not taken over: whether it had been, from its host.
    pub(super) fn ended(&mut self, key: SessionKey) -> bool {
        self.replaying.remove(&key);
        self.retold.remove(&key);
        self.attached.remove(&key)
    }
}

/// Where hosts run (ADR 0312, step 8): none is attached on Windows.
#[cfg(not(unix))]
fn may_attach() -> bool {
    false
}

/// What a session's replay holds back while it may say again what the transcript drew.
#[derive(Debug, Default)]
struct Replaying {
    /// The ids of the messages its rows drew, once its first events came.
    seen: Option<HashSet<String>>,
    /// The person's messages the oso before wrote, not yet known to be drawn, oldest first.
    wrote: Vec<String>,
}

/// An end the oso before told, which the replay tells again.
#[derive(Debug)]
pub(super) struct Again {
    end: ToldEnd,
    /// It came.
    over: bool,
}

/// What an event of a replay is of what the oso before told.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Retold {
    /// It comes after it, or nothing was told: it is new.
    No,
    /// It comes before the end told.
    Told,
    /// It is that end.
    Last(ToldEnd),
}

impl Again {
    pub(super) fn takes(&mut self, event: &Event) -> Retold {
        if self.over {
            return Retold::No;
        }
        self.over = matches!(event, Event::TurnEnded { turn, .. }
            if turn.uuid.as_deref() == Some(&self.end.result));
        if self.over {
            Retold::Last(self.end.clone())
        } else {
            Retold::Told
        }
    }
}

/// `end`, which a host's blob says was told, if its time can be one of a process `started` then,
/// by `now`: else it says nothing, and its end is told again.
#[cfg_attr(
    not(any(unix, test)),
    expect(dead_code, reason = "hosts run on Unix only")
)]
fn credible(end: Option<ToldEnd>, started: SystemTime, now: SystemTime) -> Option<ToldEnd> {
    end.filter(|end| (started..=now).contains(&end.at))
}

/// `end` again, if just one of the `results` a host replays is its.
#[cfg_attr(
    not(any(unix, test)),
    expect(dead_code, reason = "hosts run on Unix only")
)]
pub(super) fn again(end: Option<&ToldEnd>, results: &[String]) -> Option<Again> {
    let end = end.filter(|end| results.iter().filter(|uuid| **uuid == end.result).count() == 1)?;
    Some(Again {
        end: end.clone(),
        over: false,
    })
}

#[cfg(unix)]
impl super::NativeSessions {
    /// The hosts of the native sessions that run here, by process ID: each one's session.
    pub(in crate::app) fn hosts_here(&self) -> HashMap<u32, SessionKey> {
        (self.map.iter())
            .filter_map(|(key, native)| Some((native.stream.as_ref()?.host_pid()?, *key)))
            .collect()
    }
}

impl App {
    /// Whether native session `key`'s host ended with no end of its `claude`'s said.
    pub(super) fn native_host_crashed(&self, key: SessionKey) -> bool {
        let native = self.hosting.natives.map.get(&key);
        native
            .and_then(|native| native.stream.as_ref())
            .is_some_and(crate::sessions::stream::Stream::host_crashed)
    }

    /// Says in native session `key`'s rows that its host crashed: the session is stopped,
    /// and is not resumed by itself.
    pub(super) fn note_host_crashed(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        // ADR 0312, section 9.
        let said = format!("{}'s host ended unexpectedly.", native.driver.name());
        let change = native.rows.note(&said);
        super::draw(&mut self.editor, native, [change]);
    }

    /// Drops from `events` of native session `key`, taken over from its host, what its
    /// transcript drew already, until the first message it did not draw.
    pub(super) fn drop_attached_repeats(&mut self, key: SessionKey, events: &mut Vec<Event>) {
        let natives = &mut self.hosting.natives;
        let Some(replaying) = natives.resuming.attaching.replaying.get_mut(&key) else {
            return;
        };
        let Some(native) = natives.map.get(&key) else {
            return;
        };
        // The past is drawn before the first events come: the gate holds them until then.
        let seen =
            (replaying.seen).get_or_insert_with(|| native.rows.kept_ids().into_iter().collect());
        let mut again = Vec::new();
        if drop_replayed(seen, &mut replaying.wrote, events, &mut again) {
            natives.resuming.attaching.replaying.remove(&key);
        }
        self.run_again(key, &again);
    }

    /// Native session `key`'s calls `ids`, which a stream taken over said again: those its
    /// rows hold as unfinished run again, as its process still runs them (step 7a-2).
    pub(super) fn run_again(&mut self, key: SessionKey, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let changes = native.rows.run_again(ids);
        super::draw(&mut self.editor, native, changes);
    }
}

/// Adds to `into` the ids of the calls `event` makes, if it is an assistant's message.
pub(super) fn calls_of(event: &Event, into: &mut Vec<String>) {
    if let Event::Message(message) = event {
        for block in &message.blocks {
            if let crate::sessions::driver::event::Block::ToolUse { call, .. } = block {
                into.push(call.id.clone());
            }
        }
    }
}

/// Drops from `events` those `seen` holds, and the parts of streamed messages, until the
/// first message it does not hold; holds back in `wrote` the person's messages written, and
/// drops each whose replay is dropped; adds to `again` the calls the dropped make. Whether
/// that first message came: those left in `wrote` go just before it, and nothing more is
/// dropped.
fn drop_replayed(
    seen: &HashSet<String>,
    wrote: &mut Vec<String>,
    events: &mut Vec<Event>,
    again: &mut Vec<String>,
) -> bool {
    let mut kept = Vec::with_capacity(events.len());
    let mut over = false;
    for event in events.drain(..) {
        if over {
            kept.push(event);
            continue;
        }
        match (super::adopt::uuid(&event), &event) {
            (_, Event::Wrote(text)) => wrote.push(text.clone()),
            // Known by its id: drawn, or not read when the transcript was, and it shows so now.
            (_, Event::Steered { id, .. }) if seen.contains(id) => {}
            // Its message is drawn whole once it comes.
            (_, Event::Partial(_)) => {}
            (Some(id), _) if seen.contains(id) => {
                calls_of(&event, again);
                if let Event::User { message, .. } = &event
                    && message.taken
                    && let Some(at) = (message.text.as_ref())
                        .and_then(|text| wrote.iter().position(|wrote| wrote == text))
                {
                    wrote.remove(at);
                }
            }
            (Some(_), _) => {
                over = true;
                kept.extend(wrote.drain(..).map(Event::Wrote));
                kept.push(event);
            }
            (None, _) => kept.push(event),
        }
    }
    *events = kept;
    over
}

/// The note where a session taken over from its host begins, `orphaned` how long no oso was
/// attached.
#[cfg_attr(
    not(any(unix, test)),
    expect(dead_code, reason = "hosts run on Unix only")
)]
fn kept_running(orphaned: Duration) -> String {
    let minutes = orphaned.as_secs().div_ceil(60).max(1);
    format!("Kept running while oso was not ({minutes} min).")
}

// Hosts run on Unix only.
#[cfg(not(unix))]
impl App {
    pub(in crate::app) fn attach_hosts(&mut self) {}

    pub(in crate::app) fn attach_hosts_left(&mut self) {}

    pub(in crate::app) fn leave_hosts(&mut self) {}

    pub(in crate::app::sessions::hosting) fn asks_host_again(&mut self, _: SessionKey) -> bool {
        false
    }

    pub(super) fn conversation_unknown(&self, _: &crate::sessions::hosted::Hosted) -> bool {
        false
    }

    pub(in crate::app) fn sync_host_asked(&mut self) {}
}

#[cfg(unix)]
mod asking;
#[cfg(unix)]
mod taking;
#[cfg(unix)]
pub(crate) use asking::Asked;

#[cfg(test)]
mod tests;
