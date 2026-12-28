//! The turns' ends a native session's host is told are told already (ADR 0312, "An end already
//! told, as amended"): the oso that attaches the host after this one draws what the host
//! replays of such a turn, and tells no one of its end again.
//!
//! Must not depend on: the stream's threads; it reads the app's own state and says the blob.
//!
//! - An end is told by its `result`'s uuid. One with none is told again, as before.
//! - It is named only once it is safe: no wake of its worker waits in this oso. While one does,
//!   sent later, listed for the next or held, a crash loses it, so the next oso is to tell it
//!   again. A wake the person dropped waits no more.
//! - A restart's state carries the wakes that wait: as it is exported, the last end goes named
//!   to the host too. A restart that stays takes that back.
//! - The blob says too when the turn ended, whether it failed, and whether its session is still
//!   done, failed or to review with nobody having seen it: that mark is in no line.

use std::time::SystemTime;

use super::attached::{Again, Retold};
use super::{Native, note, recap, wakes};
use crate::app::App;
use crate::carry::host_blob::ToldEnd;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::turn::TurnEnded;
use crate::sessions::native::status::Clock;
use crate::sessions::native::turns;
use crate::sessions::state::{State, Target};
use crate::sessions::stream::Stream;
use crate::sessions::worker::SessionKey;

/// The last ends of one native session's turns, as its host is to know them.
#[derive(Debug, Default)]
pub(super) struct Told {
    /// The last whose wake waits no more, if one was owed.
    safe: Option<ToldEnd>,
    /// A later one, whose wake may wait in this oso.
    owed: Option<ToldEnd>,
    /// The last one as a restart's state was exported, with its wake.
    exported: Option<ToldEnd>,
    /// What the host was last told.
    said: Option<ToldEnd>,
}

impl Told {
    /// Its turn ended now, by `result`, `failed` if that is what its tracker is told.
    pub(super) fn ended(&mut self, result: &TurnEnded, failed: bool) {
        if let Some(uuid) = &result.uuid {
            self.owed = Some(ToldEnd {
                result: uuid.clone(),
                at: SystemTime::now(),
                unseen: true,
                failed,
            });
        }
    }

    /// The process was taken over from its host, which said `end` was told, its wake with it,
    /// waiting in this oso now if `waits`.
    #[cfg_attr(
        not(any(unix, test)),
        expect(dead_code, reason = "hosts run on Unix only")
    )]
    pub(super) fn taken_over(end: Option<ToldEnd>, waits: bool) -> Self {
        let (safe, owed) = if waits { (None, end) } else { (end, None) };
        Self {
            safe,
            owed,
            ..Self::default()
        }
    }

    /// No wake of its last end waits in this oso any more: the host may be told that end.
    fn settled(&mut self) {
        if let Some(end) = self.owed.take() {
            self.safe = Some(end);
        }
    }

    /// A restart's state was exported, with the wake of its last end if one waits.
    fn exported(&mut self) {
        self.exported = self.owed.clone().or_else(|| self.safe.clone());
    }

    /// What the host is to be told: while a restart goes, what its state was exported with.
    fn end(&self, going: bool) -> Option<&ToldEnd> {
        match &self.exported {
            Some(end) if going => Some(end),
            _ => self.safe.as_ref(),
        }
    }
}

/// Gives `native` the `event` of its stream, before its rows take it, whose clock it sets: the
/// turn it ends, if it is new, or one the oso before told, as `retold` finds, which tells no one.
/// Whether it is new. `refused`: it only says that a message was refused, so it ends no turn for a wake. `seen`: the
/// person is in front of the session, at `clock`.
pub(super) fn watch(
    native: &mut Native,
    retold: Option<&mut Again>,
    event: &Event,
    refused: bool,
    (seen, clock): (bool, Option<Clock>),
) -> bool {
    let told = retold.map_or(Retold::No, |retold| retold.takes(event));
    native.rows.set_clock(match &told {
        Retold::Last(end) => clock.map(|clock| note::at(end.at, clock)),
        _ => clock,
    });
    let new = told == Retold::No;
    wakes::watch_turn(native, event, new && !refused);
    match (told, event) {
        (Retold::No, event) => {
            if let Event::TurnEnded { turn, .. } = event {
                let failed = turns::target(event) == Some(Target::TurnFailed);
                native.told.ended(turn, failed);
            }
            recap::recap_event(native, event, seen);
        }
        (Retold::Told, _) => {}
        (Retold::Last(end), _) => native.unseen = end.unseen,
    }
    new
}

impl App {
    /// The last end native session `key`'s host is told is told already, as its blob says it.
    pub(super) fn told_end(&self, key: SessionKey) -> Option<ToldEnd> {
        let (end, unseen) = self.end_to_tell(key, self.hosting.natives.map.get(&key)?)?;
        Some(ToldEnd {
            unseen,
            ..end.clone()
        })
    }

    /// That end of session `key`, `native`, and whether the person has not seen it yet, as its
    /// state says.
    fn end_to_tell<'n>(&self, key: SessionKey, native: &'n Native) -> Option<(&'n ToldEnd, bool)> {
        let end = native.told.end(self.hosting.natives.going.holds(key))?;
        let unseen = match self.watch.state(key) {
            // Its turn's end is told its tracker, and not said by it yet.
            Some(State::Working | State::Done | State::TurnFailed | State::ReadyForReview) => true,
            Some(State::Idle | State::NeedsInput(_)) => false,
            // It is being taken over.
            Some(State::Stopped | State::Failed) | None => end.unseen,
        };
        Some((end, unseen))
    }

    /// After each event, once the wakes went: an end whose worker's wake waits no more is safe,
    /// and each host whose session's last told end changed, or was seen, is told.
    pub(super) fn tell_told_ends(&mut self) {
        let owing: Vec<SessionKey> = (self.hosting.natives.map.iter())
            .filter(|(_, native)| native.told.owed.is_some())
            .map(|(key, _)| *key)
            .filter(|key| !self.wake_waits_for(*key))
            .collect();
        for key in owing {
            if let Some(native) = self.hosting.natives.map.get_mut(&key) {
                native.told.settled();
            }
        }
        // Nothing is copied while nothing changed: this runs after each key too.
        let changed: Vec<SessionKey> = (self.hosting.natives.map.iter())
            .filter(|(_, native)| native.stream.as_ref().is_some_and(Stream::hosted))
            .filter(|(key, native)| {
                let end = self.end_to_tell(**key, native);
                let said = native.told.said.as_ref();
                end.map(|(end, unseen)| (&end.result, end.at, unseen))
                    != said.map(|end| (&end.result, end.at, end.unseen))
            })
            .map(|(key, _)| *key)
            .collect();
        for key in changed {
            self.tell_host(key);
        }
    }

    /// The restart's state was exported, the wakes that wait with it: each host it leaves a
    /// session to is told the session's last end, whose wake the state has if it has one.
    pub(in crate::app) fn tell_exported_ends(&mut self) {
        let left: Vec<SessionKey> = (self.hosting.natives.map.keys().copied())
            .filter(|key| self.hosting.natives.going.holds(*key))
            .collect();
        for key in left {
            if let Some(native) = self.hosting.natives.map.get_mut(&key) {
                native.told.exported();
            }
            self.tell_host(key);
        }
    }

    fn tell_host(&mut self, key: SessionKey) {
        self.keep_in_host(key);
        let said = self.told_end(key);
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.told.said = said;
        }
    }
}

#[cfg(test)]
mod tests;
