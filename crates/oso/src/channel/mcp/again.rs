//! A hosted session's bridge connecting to the agent channel again by itself (ADR 0121, "A bridge
//! connects again by itself"): when it tries, and what makes it stop.
//!
//! Must not depend on: sockets or the bridge's JSON-RPC; it counts pauses and asks whether another
//! instance took over.
//!
//! - oso ended the connection: the bridge tries only once a follows record names an instance that
//!   took over from the one it was connected to. A channel the person stopped names none, so it
//!   stays stopped.
//! - The agent cancelled a call, which closed the connection: the bridge tries the same instance,
//!   and if it cannot be reached, goes on as above.
//! - It looks after each of [`PAUSES`], a minute in all, then stops. Before the first connection
//!   it waits up to [`SPREAD`] more, a random time, so that many sessions do not come at once.
//! - Each try is as early as the one at `initialize`: a claim oso does not believe is refused at
//!   once and nothing asks the person. The bridge then stops, except once after a cancel, as oso
//!   may not have seen the old connection end yet.
//! - A call never waits for any of this: it connects at once, and that ends the tries.

use std::hash::{BuildHasher, RandomState};
use std::time::{Duration, Instant};

use super::{Bridge, Failed, Which, gap, say};

/// The pauses before each look, in seconds: a minute in all.
const PAUSES: [u64; 6] = [1, 2, 4, 8, 15, 30];

/// The most a bridge waits, by chance, before it first connects again.
const SPREAD: Duration = Duration::from_secs(5);

/// Whether another instance took over from the one with this process id, which the bridge was
/// connected to last.
pub(super) type Newer = Box<dyn FnMut(Option<u32>) -> bool>;

/// Why the connection is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// oso ended it: it restarted, or its channel stopped.
    Ended,
    /// The bridge closed it, as the agent cancelled the call that waited on it.
    Cancelled,
}

/// The tries under way.
#[derive(Clone, Copy, Debug)]
struct Trying {
    why: Why,
    /// Which of [`PAUSES`] is waited now.
    pause: usize,
    due: Instant,
    /// The random wait is over or under way.
    spread: bool,
    /// oso refused a try already.
    refused: bool,
}

/// What came of a try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tried {
    /// oso could not be reached.
    Away,
    /// oso takes no more connections now.
    Crowded,
    /// oso did not let the bridge in unasked.
    Refused,
    /// There is a connection, or none can be had.
    Over,
}

/// When the bridge connects again.
#[derive(Default)]
pub(super) struct Again {
    /// `None` for a bridge that never connects by itself: one of no hosted session.
    newer: Option<Newer>,
    trying: Option<Trying>,
}

impl Again {
    /// Asks `newer` whether another instance took over.
    pub(super) fn asking(newer: Newer) -> Self {
        Self {
            newer: Some(newer),
            trying: None,
        }
    }

    /// The connection went at `now`, for `why`.
    pub(super) fn lost(&mut self, why: Why, now: Instant) {
        if self.newer.is_some() {
            self.trying = Some(Trying {
                why,
                pause: 0,
                due: now + Duration::from_secs(PAUSES[0]),
                spread: false,
                refused: false,
            });
        }
    }

    /// No try is made any more.
    pub(super) fn stop(&mut self) {
        self.trying = None;
    }

    /// How long until the next look, if one is to come.
    pub(super) fn due_in(&self, now: Instant) -> Option<Duration> {
        self.trying
            .map(|trying| trying.due.saturating_duration_since(now))
    }

    /// Whether to connect at `now`, a look that is due: the bridge was connected to `was` last,
    /// and `spread` is the random wait before a first connection.
    pub(super) fn look(&mut self, now: Instant, was: Option<u32>, spread: Duration) -> bool {
        let (Some(trying), Some(newer)) = (&mut self.trying, &mut self.newer) else {
            return false;
        };
        if now < trying.due {
            return false;
        }
        if trying.why == Why::Ended && !newer(was) {
            self.pause(now);
            return false;
        }
        if !std::mem::replace(&mut trying.spread, true) && !spread.is_zero() {
            trying.due = now + spread;
            return false;
        }
        true
    }

    /// The try at `now` came to `tried`.
    pub(super) fn tried(&mut self, tried: Tried, now: Instant) {
        let Some(trying) = &mut self.trying else {
            return;
        };
        match tried {
            Tried::Over => self.stop(),
            Tried::Refused if trying.why == Why::Ended || trying.refused => self.stop(),
            Tried::Refused => {
                trying.refused = true;
                self.pause(now);
            }
            Tried::Crowded => self.pause(now),
            Tried::Away => {
                // The channel stopped, or oso restarts: only another instance is tried now.
                trying.why = Why::Ended;
                self.pause(now);
            }
        }
    }

    /// The next look comes after the next pause, if there is one left.
    fn pause(&mut self, now: Instant) {
        let Some(trying) = &mut self.trying else {
            return;
        };
        trying.pause += 1;
        match PAUSES.get(trying.pause) {
            Some(&seconds) => trying.due = now + Duration::from_secs(seconds),
            None => self.trying = None,
        }
    }
}

/// A random time below [`SPREAD`].
fn spread() -> Duration {
    // The standard library's hasher has random keys: no crate is needed for a pause.
    let random = RandomState::new().hash_one(std::process::id());
    let most = u64::try_from(SPREAD.as_millis()).unwrap_or(u64::MAX);
    Duration::from_millis(random % most)
}

impl Bridge {
    /// The bridge connects to the channel again by itself, asking `newer` whether another
    /// instance took over. Only for a hosted session's bridge.
    pub(super) fn connecting_again(mut self, newer: Newer) -> Self {
        if self.session.is_some() {
            self.again = Again::asking(newer);
        }
        self
    }

    /// oso ended the channel's connection `number`, which no call waited on or whose call has
    /// failed: the bridge drops it, and begins to look for the instance that took over.
    pub(super) fn connection_ended(&mut self, number: u64, now: Instant) {
        // A call has made another since.
        if number != self.connection {
            return;
        }
        // As if it broke under the next call, which is then held while oso restarts (ADR 0281).
        if self.channel.link.take().is_some() {
            self.channel.broke.at(now);
        }
        self.again.lost(Why::Ended, now);
    }

    /// Looks, at `now`, whether to connect again, and does if so.
    pub(super) fn connect_again(&mut self, now: Instant) {
        if self.channel.link.is_some() {
            return self.again.stop();
        }
        if !self.again.look(now, self.connected_to, spread()) {
            return;
        }
        let tried = match self.link_up(Which::Channel, false) {
            Ok(()) => {
                say("connected to oso again");
                Tried::Over
            }
            Err(failed) => {
                let tried = came_to(&failed);
                say(&format!("connecting again: {}", failed.message()));
                tried
            }
        };
        self.again.tried(tried, Instant::now());
    }
}

/// What a try that failed so came to.
fn came_to(failed: &Failed) -> Tried {
    match failed {
        Failed::Unreached(_) => Tried::Away,
        Failed::Refused(why) if why == gap::RESTARTING => Tried::Away,
        Failed::Refused(why) if gap::crowded(why) => Tried::Crowded,
        Failed::Refused(_) => Tried::Refused,
        // It speaks another protocol, or answered what is no response.
        Failed::Broken(_) | Failed::Unknown(_) | Failed::Cancelled => Tried::Over,
    }
}

#[cfg(test)]
mod tests;
