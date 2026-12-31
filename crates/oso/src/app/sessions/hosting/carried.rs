//! Hosted sessions carried over a restart (ADR 0120, step 11, ADR 0121, ADR 0133): what the
//! state says of the session a terminal runs, and hosting it again in the new instance with
//! its id, name, space, parent and baseline, running a `claude` that is not this instance's
//! child, whose start time its bridge's proof checks, and its channel slot kept for the
//! process the instance before kept it for (ADR 0121, "A bridge slot is kept for its first
//! process, as amended"). The sessions worker is told of it as of a start, so that its
//! screens are judged.
//!
//! Must not depend on: sockets, or the terminal's screen.

use oso_core::buffer::BufferId;

use crate::app::App;
use crate::carry::terminals::{CarriedBridge, SessionState, TerminalState};
use crate::sessions::bridge::Bound;
use crate::sessions::driver::Driver;
use crate::sessions::hosted::{Run, TuiProcess};
use crate::sessions::identity::{Origin, SessionId};
use crate::sessions::record::Remembered;
use crate::sessions::worker::Job;

impl App {
    /// What the state says of the session the terminal `buffer` runs, if it runs one.
    pub(in crate::app) fn carried_session_state(&self, buffer: BufferId) -> Option<SessionState> {
        let session = self
            .hosting
            .table
            .iter()
            .find(|s| s.buffer == Some(buffer))?;
        Some(SessionState {
            id: session.id.as_str().to_owned(),
            name: session.name.clone(),
            directory: session.directory.clone(),
            root: session.root.clone(),
            parent: session.parent.as_ref().map(|p| p.as_str().to_owned()),
            origin: Some(session.origin.name().to_owned()),
            baseline: session.baseline.clone(),
            pinned: session.pinned,
            changed: session.changed,
            launched_as: session.launched_as.clone(),
            bridge: carried_bridge(running_child(&session.run), session.bridge_bound),
        })
    }

    /// Hosts the session a carried terminal runs as it was, and returns its buffer: the one
    /// it came back in stopped, if it did, else a new one. `None` if the terminal runs no
    /// session, or one whose id is not one: it comes back as a plain terminal.
    pub(in crate::app) fn host_carried_session(
        &mut self,
        terminal: &TerminalState,
    ) -> Option<BufferId> {
        let ids = terminal.session.as_ref().and_then(|session| {
            let parent = match &session.parent {
                Some(parent) => Some(SessionId::parse(parent)?),
                None => None,
            };
            Some((session, SessionId::parse(&session.id)?, parent))
        });
        let (session, id, parent) = ids?;
        let known = self
            .hosting
            .table
            .iter()
            .find(|s| s.id == id)
            .map(|s| (s.key, s.buffer));
        let key = match known {
            Some((key, _)) => key,
            None => {
                let back = self.hosting.table.recall(vec![Remembered {
                    id,
                    name: session.name.clone(),
                    directory: session.directory.clone(),
                    root: session.root.clone(),
                    origin: Origin::read(session.origin.as_deref(), parent.is_some()),
                    parent,
                    pinned: session.pinned,
                    archived: false,
                    native: false,
                    driver: Driver::Claude,
                    conversation: None,
                    changed: session.changed,
                    baseline: session.baseline.clone(),
                    space: Default::default(),
                    reads: Vec::new(),
                    // The record's, once it is read (`Table::recall`).
                    model: None,
                    wake: Default::default(),
                }]);
                *back.first()?
            }
        };
        let stopped = known.and_then(|(_, buffer)| buffer);
        let buffer = match stopped {
            Some(buffer) if self.editor.buffer(buffer).is_some() => {
                self.terminals.map.restart(buffer);
                buffer
            }
            _ => {
                let buffer = self.editor.add_terminal_buffer(&terminal.name);
                self.terminals.map.add(buffer);
                buffer
            }
        };
        if let Some(hosted) = self.hosting.table.get_mut(key) {
            hosted.buffer = Some(buffer);
            hosted.run = Run::Running {
                child: terminal.pid,
            };
            hosted.carried = true;
            hosted.started = terminal.started;
            // Its `claude`, which a native resume waits to be gone for (ADR 0165, part 4d-2).
            hosted.tui_process = terminal.pid.map(|pid| TuiProcess {
                pid,
                started: terminal.started,
            });
            hosted.launched_as.clone_from(&session.launched_as);
            hosted.bridge_bound = restored_bound(terminal.pid, session.bridge);
        }
        // The worker judges only the sessions it was told of, as a start tells it: without
        // this, every screen of a carried session is dropped and its state never judged.
        if let Some(worker) = &self.sessions {
            worker.send(Job::Start(key, false));
        }
        // It stands where the session runs (ADR 0141).
        self.editor
            .set_buffer_directory(buffer, session.directory.clone());
        Some(buffer)
    }
}

/// The `claude` that `run` runs, if it runs one oso knows the id of.
pub(in crate::app::sessions::hosting) const fn running_child(run: &Run) -> Option<u32> {
    match run {
        Run::Running { child } => *child,
        _ => None,
    }
}

/// What the state says of the process the channel slot of a session whose `claude` is
/// `child` is kept for, by `bound`: only a binding of that `claude`, its process's id and
/// start both said, and an id the state's reader takes, never the first process's.
pub(in crate::app::sessions::hosting) fn carried_bridge(
    child: Option<u32>,
    bound: Option<Bound>,
) -> Option<CarriedBridge> {
    let (pid, started) = bound?.process_for(child?)?;
    (pid > 1).then_some(CarriedBridge { pid, started })
}

/// The binding of the channel slot of a carried session whose `claude` is `child`, as the
/// state said it: none without that `claude`'s id, as then nothing tells it from a later one.
pub(in crate::app::sessions::hosting) fn restored_bound(
    child: Option<u32>,
    bridge: Option<CarriedBridge>,
) -> Option<Bound> {
    let (child, bridge) = child.zip(bridge)?;
    Some(Bound::carried(child, bridge.pid, bridge.started))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use oso_platform::control::{Peer, PeerProcess};

    use super::{carried_bridge, restored_bound};
    use crate::carry::terminals::CarriedBridge;
    use crate::sessions::bridge::Bound;

    /// The binding the instance before kept goes into the state and comes back as it was, for
    /// the `claude` it was kept for only.
    #[test]
    fn a_sessions_channel_binding_goes_over_a_restart_as_it_was() {
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let bridge = Peer {
            process: Some(PeerProcess::new(900, Some("oso"))),
            parent: Some(PeerProcess::new(100, Some("claude"))),
            runs_this_program: true,
        };
        let bound = Bound::of(&bridge, Some(then));
        let carried = carried_bridge(Some(100), bound);
        assert_eq!(
            carried,
            Some(CarriedBridge {
                pid: 900,
                started: then
            })
        );
        assert_eq!(restored_bound(Some(100), carried), bound, "back as it was");
        assert_eq!(carried_bridge(Some(101), bound), None, "another claude's");
        assert_eq!(carried_bridge(None, bound), None, "no claude known");
        assert_eq!(carried_bridge(Some(100), None), None, "none kept");
        let unsaid = Bound::of(&bridge, None);
        assert_eq!(carried_bridge(Some(100), unsaid), None, "no start said");
        let first = Peer {
            process: Some(PeerProcess::new(1, Some("oso"))),
            ..bridge.clone()
        };
        let first = Bound::of(&first, Some(then));
        assert_eq!(
            carried_bridge(Some(100), first),
            None,
            "an id the reader refuses"
        );
        assert_eq!(
            restored_bound(None, carried),
            None,
            "no claude to keep it for"
        );
    }

    /// A native session taken over has its permission slot bound as its channel's (ADR 0281):
    /// its channel slot, tied to that process, lets the same bridge in unasked, and no other.
    #[test]
    fn a_carried_native_sessions_channel_lets_its_own_bridge_in_again() {
        use crate::sessions::bridge::{Candidate, Starts, Tie, admit};
        use crate::sessions::identity::SessionId;

        let a = SessionId::from_random([1; 16]);
        let (then, claude) = (
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_699_999_000),
        );
        let bridge = |pid| Peer {
            process: Some(PeerProcess::new(pid, Some("oso"))),
            parent: Some(PeerProcess::new(100, Some("claude"))),
            runs_this_program: true,
        };
        let bound = restored_bound(
            Some(100),
            Some(CarriedBridge {
                pid: 900,
                started: then,
            }),
        );
        let channel = |permission_bound| Candidate {
            id: &a,
            child: Some(100),
            bridged: false,
            carried: true,
            started: Some(claude),
            bound,
            tied: Some(Tie {
                to: permission_bound,
                open: false,
            }),
        };
        let starts = Starts {
            process: Some(then),
            parent: Some(claude),
        };
        let admitted = |pid, permission_bound| {
            admit(&bridge(pid), Some(&a), starts, [channel(permission_bound)])
        };
        assert_eq!(admitted(900, bound), Some(0), "its own bridge");
        assert_eq!(admitted(901, bound), None, "another child of its claude");
        assert_eq!(
            admitted(900, None),
            None,
            "with no permission slot bound, none"
        );
    }
}
