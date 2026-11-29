//! Which hosted session a bridge belongs to (ADR 0121, "The bridge and the channel", Q19): the
//! one decision that lets a connection in without asking the person.
//!
//! Must not depend on: sockets, threads or `app`; the channel's server reads the peer and the
//! claim, the app holds the sessions, and this only judges them.
//!
//! `oso mcp` names its session with `OSO_SESSION` in its first request. The claim is believed
//! only if all of these hold, else the connection has no session and asks as ADR 0085 has it:
//!
//! - the process that connected runs this program;
//! - its parent is the session's `claude`, whose process id oso holds as its child, so the id
//!   cannot be reused while oso has not reaped it. Parent only: Claude Code starts a stdio MCP
//!   server itself;
//! - the id claimed is that session's;
//! - the session's terminal has not ended;
//! - no other connection holds that session already, and none from another process did while
//!   its `claude` runs: the slot is bound to the process that first held it, known by its id
//!   and when it started, so the same bridge connects again after a dropped connection, and
//!   where the system does not say when a process started, none connects again unasked;
//! - for a native session's channel slot, the process is the one bound to its permission
//!   slot, which its bridge takes as MCP's `initialize` comes (ADR 0165, step 2); where the
//!   system says no start, the one with that id while its connection there is open;
//! - for a session carried over a restart, `oso dev`'s or `oso-restart`'s, whose `claude` is no
//!   longer oso's child (until one is started in this instance),
//!   the parent also started when that `claude` did, so a process that took its id after it
//!   ended is not believed (ADR 0120, step 11).

use std::time::SystemTime;

use oso_platform::control::{Peer, PeerProcess};

use super::identity::SessionId;
use super::start::gone::same_start;

/// When a connecting process, and its parent, started, as the system said: read off the UI
/// thread as the connection came. `None` where it did not say.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Starts {
    /// The process that connected.
    pub process: Option<SystemTime>,
    /// Its parent.
    pub parent: Option<SystemTime>,
}

/// The process that first held a session's bridge slot, for its `claude`'s life: only it may
/// hold the slot again while that `claude` runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bound {
    /// The `claude` it was proved the bridge of.
    child: u32,
    /// The process, and when it started, as the system said: with either not said, no
    /// process holds the slot again unasked.
    pid: Option<u32>,
    started: Option<SystemTime>,
}

impl Bound {
    /// The binding of `peer`, which started at `started`, as the bridge of its parent's
    /// session; `None` if the system named no parent.
    pub fn of(peer: &Peer, started: Option<SystemTime>) -> Option<Self> {
        let child = peer.parent.as_ref()?.pid();
        let pid = peer.process.as_ref().map(PeerProcess::pid);
        Some(Self {
            child,
            pid,
            started,
        })
    }

    /// The binding a restart carried (ADR 0133) of the session whose `claude` is `child`, to
    /// the process `pid`, which started at `started`.
    pub const fn carried(child: u32, pid: u32, started: SystemTime) -> Self {
        Self {
            child,
            pid: Some(pid),
            started: Some(started),
        }
    }

    /// The process bound and when it started, if the system said both and it is bound for the
    /// `claude` `child`: what a restart carries.
    pub fn process_for(&self, child: u32) -> Option<(u32, SystemTime)> {
        (self.child == child).then_some(self.pid.zip(self.started))?
    }

    /// Whether `peer`, which started at `started`, may hold the slot of the session whose
    /// `claude` is `child`: any may once a later `claude` runs, and for the same one only the
    /// process that held it, its id and its start both said and the same, as two reads of one
    /// start are (`same_start`).
    fn lets(&self, child: u32, peer: &Peer, started: Option<SystemTime>) -> bool {
        self.child != child || self.is(peer, started)
    }

    /// Whether `peer`, which started at `started`, is the process bound: its id and its start
    /// both said and the same.
    fn is(&self, peer: &Peer, started: Option<SystemTime>) -> bool {
        self.same_pid(peer)
            && (self.started).is_some_and(|then| started.is_some_and(|now| same_start(now, then)))
    }

    /// Whether `peer` has the process id bound, as the system said it.
    fn same_pid(&self, peer: &Peer) -> bool {
        self.pid.is_some() && peer.process.as_ref().map(PeerProcess::pid) == self.pid
    }

    /// Whether a process other than `peer`, which started at `started`, is bound for the
    /// `claude` `child`: what makes `peer` a second claimant, whom the person is told of. A
    /// former `claude`'s is not, nor one the system's word cannot tell from `peer`.
    pub fn other_than(&self, child: u32, peer: &Peer, started: Option<SystemTime>) -> bool {
        let starts_agree = match (self.started, started) {
            (Some(then), Some(now)) => same_start(now, then),
            _ => true,
        };
        self.child == child && !(self.same_pid(peer) && starts_agree)
    }
}

/// What a native session's channel slot is tied to (ADR 0165, step 2): the process its
/// permission slot is bound to, which its bridge takes as MCP's `initialize` comes, and
/// whether that process holds its connection there now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tie {
    pub to: Option<Bound>,
    pub open: bool,
}

impl Tie {
    /// Whether `peer`, which started at `started`, may hold the channel slot of the session
    /// whose `claude` is `child`: the process bound, its id and start said and the same; or,
    /// where the system said no start, the one with its id while its connection there is
    /// open, as then that process runs and no other can have its id.
    fn lets(&self, child: u32, peer: &Peer, started: Option<SystemTime>) -> bool {
        self.to.is_some_and(|bound| {
            bound.child == child
                && (bound.is(peer, started)
                    || (self.open && bound.started.is_none() && bound.same_pid(peer)))
        })
    }
}

/// A hosted session as the decision sees it.
#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    pub id: &'a SessionId,
    /// Its `claude`'s process id while it runs and is not reaped.
    pub child: Option<u32>,
    /// A connection holds this session already.
    pub bridged: bool,
    /// Whether its `claude` is not oso's child: one carried over a restart.
    pub carried: bool,
    /// When that `claude` started, if the system said.
    pub started: Option<std::time::SystemTime>,
    /// The process that first held this slot, if one did.
    pub bound: Option<Bound>,
    /// For a native session's channel slot, its [`Tie`]: only the process its permission slot
    /// is bound to may hold this slot, and with none bound there yet, none may. `None` for any
    /// other slot.
    pub tied: Option<Tie>,
}

/// The session among `sessions` that the connection of `peer`, claiming `claim`, belongs to,
/// by its index; `None` if it must ask the person.
pub fn admit<'a>(
    peer: &Peer,
    claim: Option<&SessionId>,
    starts: Starts,
    sessions: impl IntoIterator<Item = Candidate<'a>>,
) -> Option<usize> {
    let claim = claim?;
    if !peer.runs_this_program {
        return None;
    }
    let parent = peer.parent.as_ref().map(PeerProcess::pid)?;
    sessions.into_iter().position(|session| {
        session.id == claim
            && session.child == Some(parent)
            && !session.bridged
            && (session.bound).is_none_or(|bound| bound.lets(parent, peer, starts.process))
            && (session.tied).is_none_or(|tie| tie.lets(parent, peer, starts.process))
            && (!session.carried
                || session
                    .started
                    .is_some_and(|started| starts.parent == Some(started)))
    })
}

#[cfg(test)]
mod tests {
    use oso_platform::control::{Peer, PeerProcess};

    use super::{Bound, Candidate, Starts, Tie, admit};
    use crate::sessions::identity::SessionId;

    /// What a case is called, who connects, what it claims, the sessions, and the one let in.
    type Case<'a> = (
        &'a str,
        Peer,
        Option<&'a SessionId>,
        &'a [Candidate<'a>],
        Option<usize>,
    );

    /// A session oso started, its `claude` its own child.
    fn own(id: &SessionId, child: Option<u32>, bridged: bool) -> Candidate<'_> {
        Candidate {
            id,
            child,
            bridged,
            carried: false,
            started: None,
            bound: None,
            tied: None,
        }
    }

    fn peer(runs_this_program: bool, parent: Option<u32>) -> Peer {
        Peer {
            process: Some(PeerProcess::new(900, Some("oso"))),
            parent: parent.map(|pid| PeerProcess::new(pid, Some("claude"))),
            runs_this_program,
        }
    }

    #[test]
    fn only_a_bridge_started_by_its_own_session_is_let_in_unasked() {
        let (a, b) = (
            SessionId::from_random([1; 16]),
            SessionId::from_random([2; 16]),
        );
        let sessions = [own(&a, Some(100), false), own(&b, Some(200), false)];
        let ended = [own(&a, None, false)];
        let bridged = [own(&a, Some(100), true)];
        let cases: [Case<'_>; 9] = [
            (
                "its own",
                peer(true, Some(100)),
                Some(&a),
                &sessions,
                Some(0),
            ),
            (
                "the other",
                peer(true, Some(200)),
                Some(&b),
                &sessions,
                Some(1),
            ),
            ("no claim", peer(true, Some(100)), None, &sessions, None),
            (
                "another's id",
                peer(true, Some(100)),
                Some(&b),
                &sessions,
                None,
            ),
            ("not oso", peer(false, Some(100)), Some(&a), &sessions, None),
            ("no parent", peer(true, None), Some(&a), &sessions, None),
            (
                "not the child",
                peer(true, Some(101)),
                Some(&a),
                &sessions,
                None,
            ),
            ("ended", peer(true, Some(100)), Some(&a), &ended, None),
            (
                "held already",
                peer(true, Some(100)),
                Some(&a),
                &bridged,
                None,
            ),
        ];
        for (case, peer, claim, sessions, expected) in cases {
            assert_eq!(
                admit(&peer, claim, Starts::default(), sessions.iter().copied()),
                expected,
                "{case}"
            );
        }
    }

    /// A binding a restart carried keeps the slot for that process, as the instance before kept
    /// it, and says what it binds as it was made.
    #[test]
    fn a_carried_binding_keeps_the_slot_for_its_process() {
        use std::time::{Duration, SystemTime};
        let a = SessionId::from_random([1; 16]);
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let bridge = |pid| Peer {
            process: Some(PeerProcess::new(pid, Some("oso"))),
            ..peer(true, Some(100))
        };
        let of = |started| Bound::of(&bridge(900), started);
        assert_eq!(
            of(Some(then)).and_then(|b| b.process_for(100)),
            Some((900, then))
        );
        assert_eq!(of(None).and_then(|b| b.process_for(100)), None, "no start");
        assert_eq!(
            of(Some(then)).and_then(|b| b.process_for(101)),
            None,
            "another claude's"
        );
        let held = [Candidate {
            bound: Some(Bound::carried(100, 900, then)),
            ..own(&a, Some(100), false)
        }];
        let starts = Starts {
            process: Some(then),
            parent: None,
        };
        let admitted = |pid| admit(&bridge(pid), Some(&a), starts, held.iter().copied());
        assert_eq!(admitted(900), Some(0), "its process");
        assert_eq!(admitted(901), None, "another child of its claude");
    }

    #[test]
    fn a_carried_sessions_bridge_must_have_the_parent_that_started_then() {
        use std::time::{Duration, SystemTime};
        let a = SessionId::from_random([1; 16]);
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let carried = [Candidate {
            id: &a,
            child: Some(100),
            bridged: false,
            carried: true,
            started: Some(then),
            bound: None,
            tied: None,
        }];
        let by = peer(true, Some(100));
        let parent = |parent| Starts {
            process: None,
            parent,
        };
        let admitted = |started| admit(&by, Some(&a), parent(started), carried.iter().copied());
        assert_eq!(admitted(Some(then)), Some(0));
        assert_eq!(
            admitted(Some(then + Duration::from_secs(1))),
            None,
            "a later process with the same id"
        );
        assert_eq!(admitted(None), None, "a start the system did not say");
        let unknown = [Candidate {
            started: None,
            ..carried[0]
        }];
        assert_eq!(
            admit(&by, Some(&a), parent(Some(then)), unknown.iter().copied()),
            None,
            "a carried session whose start is unknown lets no bridge in unasked"
        );
    }

    /// A peer `pid` whose parent is `parent`.
    fn bridge(pid: u32, parent: u32) -> Peer {
        Peer {
            process: Some(PeerProcess::new(pid, Some("oso"))),
            parent: Some(PeerProcess::new(parent, Some("claude"))),
            runs_this_program: true,
        }
    }

    #[test]
    fn a_slot_is_kept_for_the_process_that_first_held_it_while_its_claude_runs() {
        use std::time::{Duration, SystemTime};
        let a = SessionId::from_random([1; 16]);
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let started = |process| Starts {
            process,
            parent: None,
        };
        let first = bridge(900, 100);
        let bound = Bound::of(&first, Some(then));
        let held = [Candidate {
            bound,
            ..own(&a, Some(100), false)
        }];
        let admitted =
            |peer: &Peer, process| admit(peer, Some(&a), started(process), held.iter().copied());
        assert_eq!(
            admitted(&first, Some(then)),
            Some(0),
            "the same process again"
        );
        assert_eq!(
            admitted(&bridge(901, 100), Some(then)),
            None,
            "another child of the same claude"
        );
        assert_eq!(
            admitted(&first, Some(then + Duration::from_secs(1))),
            None,
            "a later process with the same id"
        );
        assert_eq!(
            admitted(&first, Some(then + Duration::from_millis(400))),
            Some(0),
            "its start read again, a second's rounding apart"
        );
        assert_eq!(
            admitted(&first, None),
            None,
            "a start the system did not say"
        );
        // A later `claude` of the session is free of the binding.
        let later = [Candidate {
            bound,
            ..own(&a, Some(200), false)
        }];
        assert_eq!(
            admit(
                &bridge(901, 200),
                Some(&a),
                started(None),
                later.iter().copied()
            ),
            Some(0)
        );
        // Bound with no start said: no process holds it again unasked.
        let unknown = [Candidate {
            bound: Bound::of(&first, None),
            ..own(&a, Some(100), false)
        }];
        assert_eq!(
            admit(
                &first,
                Some(&a),
                started(Some(then)),
                unknown.iter().copied()
            ),
            None
        );
        assert_eq!(Bound::of(&peer(true, None), Some(then)), None, "no parent");
    }

    #[test]
    fn a_native_sessions_channel_slot_takes_only_the_process_that_asks_permission() {
        use std::time::{Duration, SystemTime};
        let a = SessionId::from_random([1; 16]);
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let asks = bridge(900, 100);
        let tied = |to| {
            [Candidate {
                tied: Some(Tie { to, open: true }),
                ..own(&a, Some(100), false)
            }]
        };
        let at = |process| Starts {
            process,
            parent: None,
        };
        let admitted = |peer: &Peer, started, tie| {
            admit(peer, Some(&a), at(started), tied(tie).iter().copied())
        };
        let bound = Bound::of(&asks, Some(then));
        assert_eq!(
            admitted(&asks, Some(then), bound),
            Some(0),
            "the one that asks"
        );
        assert_eq!(
            admitted(&bridge(901, 100), Some(then), bound),
            None,
            "another child of its claude"
        );
        assert_eq!(
            admitted(&asks, Some(then + Duration::from_secs(1)), bound),
            None,
            "a later process with its id"
        );
        assert_eq!(admitted(&asks, None, bound), None, "a start not said");
        assert_eq!(admitted(&asks, Some(then), None), None, "none asks yet");
        let former = Bound::of(&bridge(900, 50), Some(then));
        assert_eq!(
            admitted(&asks, Some(then), former),
            None,
            "a former claude's"
        );
    }

    /// Where the system says no start, as on Windows, a native session's channel slot takes
    /// the process that holds its permission connection open now: while that connection is
    /// held, its process runs, so no other can have its id.
    #[test]
    fn with_no_start_said_the_channel_takes_the_process_whose_permission_connection_is_open() {
        let a = SessionId::from_random([1; 16]);
        let asks = bridge(900, 100);
        let to = Bound::of(&asks, None);
        let tied = |open| {
            [Candidate {
                tied: Some(Tie { to, open }),
                ..own(&a, Some(100), false)
            }]
        };
        let unsaid = Starts::default();
        let admitted =
            |peer: &Peer, open| admit(peer, Some(&a), unsaid, tied(open).iter().copied());
        assert_eq!(admitted(&asks, true), Some(0), "its connection there open");
        assert_eq!(admitted(&asks, false), None, "its connection there gone");
        assert_eq!(admitted(&bridge(901, 100), true), None, "another process");
        assert_eq!(admitted(&bridge(900, 101), true), None, "another claude's");
    }
}
