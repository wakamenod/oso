//! What a native session's host keeps for the next oso (ADR 0312, section 3, "The metadata
//! blob"; step 4a): said again as the session runs, so that an oso that attaches the host after
//! this one has gone knows what no line says.
//!
//! Must not depend on: the stream's threads; it reads the app's own state and sends one frame.
//!
//! - It is said as the session starts, as each turn starts and ends, as a turn's end is told and
//!   seen (`told`), and as the session's bridge is let in (step 7a-2): the oso that attaches the host after a crash restores the
//!   binding the bridge took here, as a restart does. With none restored, its bridge is asked
//!   about as another agent: a native session's channel slot is tied to its permission slot,
//!   which the bridge took as it started, from this oso.
//! - The mode is the one the process has now, as a carried session's is (ADR 0281, section 2).

use std::time::SystemTime;

use super::super::carried::{carried_bridge, running_child};
use super::opencode::Watch;
use crate::app::App;
use crate::carry::host_blob::{self, First, HostBlob};
use crate::sessions::worker::SessionKey;

impl App {
    /// Keeps native session `key`'s blob in its host if a turn started or ended since it was
    /// `was_busy`.
    pub(super) fn keep_in_host_if_turned(&self, key: SessionKey, was_busy: bool) {
        let native = self.hosting.natives.map.get(&key);
        if native.is_some_and(|native| native.composing.busy != was_busy) {
            self.keep_in_host(key);
        }
    }

    /// Keeps native session `key`'s blob in its host, if a host runs it.
    pub(in crate::app) fn keep_in_host(&self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        let Some(stream) = (native.stream.as_ref()).filter(|stream| stream.hosted()) else {
            return;
        };
        let Some(session) = self.hosting.table.get(key) else {
            return;
        };
        let mut resume = self.native_resume_of(key);
        if let Some(resume) = &mut resume {
            resume.mode = native.mode.in_force_mode();
        }
        let blob = HostBlob {
            oso: Some(self.name_known_to(key)),
            resume,
            name: Some(session.name.clone()),
            bridge: carried_bridge(running_child(&session.run), session.bridge_bound),
            turn: (native.composing.turn_since)
                .and_then(|since| SystemTime::now().checked_sub(since.elapsed())),
            ended: self.told_end(key),
            own_permissions: (native.opencode.as_ref()).is_some_and(Watch::own),
            own_turn: (native.opencode.as_ref())
                .is_some_and(|watch| watch.turning.runs_own(stream.prompted())),
            first: (native.opencode.as_ref())
                .and_then(|watch| watch.first.clone().map(First::Kept)),
        };
        if let Some(blob) = host_blob::write(&blob) {
            stream.keep_in_host(blob);
        }
    }
}
