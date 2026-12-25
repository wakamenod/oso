//! `a` in `*Session Hosts*` on Unix, where hosts run (ADR 0312, step 7a): the person attaches
//! an orphaned host of this state directory whose session is stopped here, as one found at
//! start is attached, and its session is taken over.
//!
//! Must not depend on: key presses or how a frame is drawn; the host is looked at and attached
//! on `oso-native-attach`, never on the UI thread.

use std::time::Duration;

use crate::app::{App, UserEvent, Waker};
use crate::sessions::hosts::Seen;
use crate::sessions::stream::host::found;

/// Tells, once the opencodes of `ending` have gone or were waited for long enough: after what the look found
/// was handed on, so that no other session waits for them.
pub(in crate::app::sessions) fn say_gone(waker: &Waker, ending: Vec<found::Unfinished>) {
    if !ending.is_empty() {
        found::wait_gone(&ending);
        waker.send(UserEvent::HostsEnded(ending));
    }
}

impl App {
    /// `session-host-attach`: the host at point in `*Session Hosts*`, attached on a thread of
    /// its own if its row says it may be; else why not.
    pub(super) fn attach_host(&mut self) {
        let Some(seen) = self.host_at_point() else {
            return;
        };
        let pid = seen.pid;
        let session = match self.attachable(&seen) {
            Ok(session) => session,
            Err(why) => {
                return (self.editor).message(format!("Session host {pid} is not attached: {why}"));
            }
        };
        let (waker, names) = (self.waker.clone(), self.names_taker(Duration::ZERO));
        let started = std::thread::Builder::new()
            .name("oso-native-attach".into())
            .spawn(move || {
                let mut found = found::attach_one(pid, session);
                let names = names.take(&mut found);
                let ending = found.unfinished();
                waker.send(UserEvent::HostAttached(pid, Box::new(found), names));
                say_gone(&waker, ending);
            });
        match started {
            Ok(_) => (self.editor).message(format!("Attaching session host {pid}…")),
            Err(e) => {
                self.names_taken(Vec::new());
                (self.editor).error(format!("Session host {pid} is not attached: {e}"));
            }
        }
    }

    /// The session of host `seen`, if its row says it may be attached: an orphaned host of this
    /// state directory, whose session is stopped here; else why not. Its attach looks again.
    fn attachable(&self, seen: &Seen) -> Result<String, &'static str> {
        let looked = seen.what.as_ref().map_err(|why| why.says())?;
        if Some(looked.state_dir) != self.hosting.hosts.state_dir {
            return Err("it is another state directory's");
        }
        if self.hosting.natives.hosts_here().contains_key(&seen.pid) {
            return Err("it is attached here already");
        }
        if looked.owner.is_some() {
            return Err("another oso has it");
        }
        if (self.hosting.hosts.foreign).contains_key(&looked.session) {
            return Err(found::Why::Driver.not_attached());
        }
        if self.stopped_native(&looked.session).is_none() {
            return Err("its session is not one stopped here");
        }
        Ok(looked.session.clone())
    }

    /// Host `pid`, which the person's `a` asked for, attached as `found` says: its session
    /// taken over, or told how its `claude` ended; or why it was not.
    pub(in crate::app) fn host_attached(&mut self, pid: u32, found: found::Hosts) {
        if found.looked.is_empty() && found.left.is_empty() {
            (self.editor).message(format!("Session host {pid} is not attached: it is gone"));
        }
        for left in found.left {
            let why = left.why.not_attached();
            (self.editor).message(format!("Session host {pid} is not attached: {why}"));
        }
        for looked in found.looked {
            match looked {
                found::Looked::Found(found) => match self.take_over_host(*found, false) {
                    Some(name) => (self.editor).message(format!(
                        "Reattached {name}: it kept running while oso was not."
                    )),
                    None => (self.editor).message(format!(
                        "Session host {pid} is not attached: its session is no longer stopped"
                    )),
                },
                found::Looked::Ended { session, end } => self.host_ended(&session, end),
                found::Looked::Unfinished(unfinished) => self.host_ending(&unfinished),
            }
        }
        self.request_redraw();
    }
}
