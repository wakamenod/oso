//! What the sessions worker is told of a native session's state: how its process begins, and
//! what its stream says since.
//!
//! Must not depend on: the stream's threads; it is called with what they read.

use std::time::Duration;

use crate::app::App;
use crate::carry::native_carried::Turn;
use crate::sessions::state::{Begun, Target};
use crate::sessions::worker::{Job, SessionKey};

impl App {
    /// Gives the sessions worker the tracker of native session `key`, as its process `begun`.
    pub(super) fn start_tracker(&self, key: SessionKey, begun: Begun) {
        if let Some(worker) = &self.sessions {
            worker.send(Job::StartStream(key, begun));
        }
    }

    /// How native session `key` begins in this oso, whose process ran in another: its `turn`
    /// goes on, or it is done, or failed, since the end the oso before told, if nobody saw it
    /// (ADR 0312).
    pub(super) fn begun_before(&self, key: SessionKey, turn: &Turn) -> Begun {
        if turn.running {
            return Begun::Working(Duration::from_millis(turn.ran_ms.unwrap_or(0)));
        }
        let ended = self.hosting.natives.resuming.attaching.ended_before(key);
        ended.unwrap_or(Begun::Idle)
    }

    /// Gives the sessions worker `target` for native session `key`, as its stream says it.
    pub(super) fn tell_tracker(&self, key: SessionKey, target: Target) {
        if let Some(worker) = &self.sessions {
            worker.send(Job::Stream(key, target));
        }
    }
}
