//! The native sessions' hosts in the app (ADR 0312, step 6b): `*Session Hosts*`, filled once
//! every host is looked at on a thread of its own, its `k`, and the hosts found at start but
//! not attached, which a stopped session's row of `*Spaces*` names.
//!
//! Must not depend on: key presses or how a frame is drawn; the hosts are looked at on
//! `oso-session-hosts`, never on the UI thread.
//!
//! - `k` asks first, naming the host and its session; its `y` runs `session-host-stop` again,
//!   which finds the stop asked, whatever buffer is selected by then.
//! - A host attached here is stopped as `session-stop` stops its session: through it, with no
//!   signal (the author's choice, 2026-12-14). Any other is sent `SIGTERM`, only while its
//!   process is still the one that started when it was looked at, and only one proven a host.
//! - `session-stop` on a stopped session whose host another oso has asks the same, and stops
//!   that host so.
//! - One whose host could not be verified, as after an install replaced its file, says so there
//!   and in a refused resume's question: it is never signalled, and ends by itself.
//! - `a` attaches an orphaned host of this state directory whose session is stopped here, as
//!   one found at start is attached (step 7a): the host another oso of this state directory
//!   left when it crashed, which no oso takes by itself.

#[cfg(unix)]
mod attaching;
#[cfg(unix)]
mod listing;
#[cfg(unix)]
mod state;
#[cfg(unix)]
pub(in crate::app::sessions) use attaching::say_gone;
#[cfg(unix)]
pub(crate) use listing::Listed;
#[cfg(unix)]
pub(in crate::app) use state::Hosts;

/// Whether `request` is one of the session hosts' (ADR 0312, steps 6b and 7a).
pub(in crate::app) fn is_hosts(request: &oso_core::editor::SessionRequest) -> bool {
    use oso_core::editor::SessionRequest::{HostAttach, HostStop, Hosts};
    matches!(request, Hosts | HostStop | HostAttach)
}

// Hosts run on Unix only.
#[cfg(not(unix))]
impl crate::app::App {
    pub(in crate::app) fn hosts_request(&mut self, _: oso_core::editor::SessionRequest) {
        self.editor.message("Session hosts run on Unix only");
    }

    pub(in crate::app) fn host_left_why(&self, _: u64) -> Option<&'static str> {
        None
    }

    pub(in crate::app) fn unverified_host(&self, _: u64) -> Option<u32> {
        None
    }

    pub(in crate::app) fn drop_unasked_host_stop(&mut self) {}

    pub(in crate::app::sessions) fn redraw_hosts(&mut self) {}

    pub(in crate::app) fn ask_stop_left_host(&mut self, _: u64) -> bool {
        false
    }
}

#[cfg(all(test, unix))]
mod tests;
