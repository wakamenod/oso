//! Whether a native session's process takes a message into the turn under way (ADR 0303), and the
//! time between a turn's end and the next one, which the process starts itself with a message it
//! had not read.
//!
//! Must not depend on: threads, the stream or the UI; the clock is the caller's.
//!
//! - It takes one from [`OLDEST`] on, as `system/init` says its version, and only if it says that
//!   it can drop what it has not read ([`CANCELS`]). A version that does not read as three numbers
//!   takes none: the message is queued, as before. opencode says so in its handshake.
//! - After a turn that left a message unread, the session counts as busy until the next turn
//!   starts, at most [`GAP`]: else a queued message would go first.

use std::time::{Duration, Instant};

use crate::sessions::driver::event::session::Ready;

/// The oldest CLI measured to read a message in the turn it was sent into.
const OLDEST: [u32; 3] = [2, 1, 358];
/// What `system/init`'s capabilities say when an interrupt can drop the messages not read.
const CANCELS: &str = "interrupt_cancel_queued_v1";
/// How long the next turn has to start: slack, as it took at most 8 ms (measured, CLI 2.1.358).
const GAP: Duration = Duration::from_secs(5);

/// One process's steering.
#[derive(Debug, Default)]
pub struct Steering {
    takes: bool,
    /// The person was told that it takes none, which is said once.
    told: bool,
    /// The next turn is to start by then.
    by: Option<Instant>,
    /// The person stopped the turn since the last message was sent into it.
    stopped: bool,
    /// The turn under way has only to read what the last one left (ADR 0341, step 8.4).
    reads_on: bool,
}

impl Steering {
    /// The process said that it is ready, and what it can do.
    pub fn ready(&mut self, ready: &Ready, capabilities: &[String]) {
        let cancels = capabilities.iter().any(|name| name == CANCELS);
        self.takes = cancels && version(&ready.version).is_some_and(|version| version >= OLDEST);
    }

    /// Whether opencode takes one, as its handshake says; no `Ready` of its does.
    pub fn on_opencode(&mut self, takes: bool) {
        self.takes = takes;
    }

    /// A message goes into the turn.
    pub fn sent(&mut self) {
        self.stopped = false;
    }

    /// The person stopped the turn.
    pub fn stop(&mut self) {
        self.stopped = true;
    }

    /// Whether they did since the last message was sent into it.
    pub fn stopped(&self) -> bool {
        self.stopped
    }

    /// The process ended: the next says for itself.
    pub fn process_ended(&mut self) {
        (self.takes, self.by, self.reads_on) = (false, None, false);
    }

    /// Whether the process takes a message into a turn.
    pub fn takes(&self) -> bool {
        self.takes
    }

    /// Whether to tell the person that it takes none: the first time alone.
    pub fn tell(&mut self) -> bool {
        !std::mem::replace(&mut self.told, true)
    }

    /// A turn ended at `now` with a message `unread`, or none. Whether the session still counts as
    /// busy.
    pub fn turn_ended(&mut self, unread: bool, now: Instant) -> bool {
        self.by = unread.then(|| now + GAP);
        unread
    }

    /// opencode reads on after the turn that ended, as if that went on, if `reads`.
    pub fn read_on(&mut self, reads: bool) {
        self.reads_on = reads;
    }

    /// Whether it does.
    pub fn reads_on(&self) -> bool {
        self.reads_on
    }

    /// A turn runs.
    pub fn turn_started(&mut self) {
        self.by = None;
    }

    /// When the wait for the next turn ends, if one is under way.
    pub fn deadline(&self) -> Option<Instant> {
        self.by
    }

    /// The messages the next turn was to start with were dropped: none comes, and a wait for it is over
    /// ([`Steering::gave_up`]).
    pub fn no_turn_comes(&mut self) {
        self.by = self.by.map(|_| Instant::now());
    }

    /// Whether that wait ended at `now`, with no turn: said once.
    pub fn gave_up(&mut self, now: Instant) -> bool {
        self.by.take_if(|by| *by <= now).is_some()
    }
}

/// `text`'s version, if it is three numbers.
fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.').map(|part| part.parse().ok());
    let version = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(version)
}

#[cfg(test)]
mod tests {
    use super::{CANCELS, GAP, Instant, Ready, Steering};

    fn takes(version: &str, capability: &str) -> bool {
        let mut steering = Steering::default();
        let ready = Ready {
            version: version.to_owned(),
            ..Ready::default()
        };
        steering.ready(&ready, &[capability.to_owned()]);
        steering.takes()
    }

    #[test]
    fn a_process_known_to_take_a_message_into_a_turn_does() {
        for version in ["2.1.358", "2.1.1000", "2.2.0", "10.0.0"] {
            assert!(takes(version, CANCELS), "{version}");
            assert!(!takes(version, "interrupt_receipt_v1"), "{version}");
        }
        for version in [
            "2.1.357",
            "2.0.999",
            "1.9.999",
            "",
            "2.1",
            "2.1.358.1",
            "2.1.358-x",
            "x",
        ] {
            assert!(!takes(version, CANCELS), "{version}");
        }
        assert!(!Steering::default().takes(), "not said yet");
    }

    #[test]
    fn the_wait_for_the_next_turn_ends_with_it_or_in_time() {
        let now = Instant::now();
        let mut steering = Steering::default();
        assert!(!steering.turn_ended(false, now) && steering.deadline().is_none());
        assert!(steering.turn_ended(true, now));
        assert!(!steering.gave_up(now));
        steering.turn_started();
        assert!(!steering.gave_up(now + GAP), "the turn started");
        assert!(steering.turn_ended(true, now));
        assert!(steering.gave_up(now + GAP) && !steering.gave_up(now + GAP));
    }
}
