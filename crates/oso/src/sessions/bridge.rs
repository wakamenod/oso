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
    /// The process, and when it started; `None` if the system did not say either, and then
    /// no process holds the slot again unasked.
    process: Option<(u32, SystemTime)>,
}

impl Bound {
    /// The binding of `peer`, which started at `started`, as the bridge of its parent's
    /// session; `None` if the system named no parent.
    pub fn of(peer: &Peer, started: Option<SystemTime>) -> Option<Self> {
        let child = peer.parent.as_ref()?.pid();
        let process = peer.process.as_ref().map(PeerProcess::pid).zip(started);
        Some(Self { child, process })
    }

    /// Whether `peer`, which started at `started`, may hold the slot of the session whose
    /// `claude` is `child`: any may once a later `claude` runs, and for the same one only the
    /// process that held it, its id and its start both said and the same, as two reads of one
    /// start are (`same_start`).
    fn lets(&self, child: u32, peer: &Peer, started: Option<SystemTime>) -> bool {
        self.child != child
            || self.process.is_some_and(|(pid, then)| {
                peer.process.as_ref().map(PeerProcess::pid) == Some(pid)
                    && started.is_some_and(|now| same_start(now, then))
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
            && (!session.carried
                || session
                    .started
                    .is_some_and(|started| starts.parent == Some(started)))
    })
}

#[cfg(test)]
mod tests {
    use oso_platform::control::{Peer, PeerProcess};

    use super::{Bound, Candidate, Starts, admit};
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
}
