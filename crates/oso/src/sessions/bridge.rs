//! Which hosted session a bridge belongs to (ADR 0121, "The bridge and the channel", Q19): the
//! one decision that lets a connection in without asking the person.
//!
//! Must not depend on: sockets, threads or `app`; the channel's server reads the peer and the
//! claim, the app holds the sessions, and this only judges them.
//!
//! `oso mcp` names its session with `OSO_SESSION` in its first request. The claim is believed
//! only if all of these hold, else the connection has no session and asks as ADR 0085 has it:
//!
//! - the process that connected runs this program, or it is the process the slot is bound
//!   to (below) for this `claude`, its id and its start both said and the same: an instance
//!   of oso proved it as it first held the slot, and a restart carries the binding, so an
//!   update that moves the program it runs aside, as a dist's swap does, keeps it in. A claim
//!   refused only by this is told to the person (`refused_only_by_program`);
//! - its parent is the session's `claude`, whose process id oso holds as its child, so the id
//!   cannot be reused while oso has not reaped it. Parent only: Claude Code starts a stdio MCP
//!   server itself. A driver may say that its bridge stands one process deeper (ADR 0341), and
//!   then it is the parent's parent, and only that: [`seen_from`] puts it where the parent is
//!   looked for, and all the rest here holds of it as of a parent;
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

use super::driver::Place;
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

/// `peer` and its starts as [`admit`] judges them, for a session whose driver starts its bridge at
/// `place`: the process there stands as the peer's parent. `above` is the parent's parent and when
/// it started, as the system said. The process between must be named with its start, else nothing
/// stands there, and the claim is refused. Only for the judging: a question names `peer` as it is.
pub fn seen_from(
    place: Place,
    (peer, starts): (Peer, Starts),
    above: Option<(PeerProcess, Option<SystemTime>)>,
) -> (Peer, Starts) {
    match place {
        Place::Parent => (peer, starts),
        Place::Grandparent => {
            let between = peer.parent.is_some() && starts.parent.is_some();
            let (parent, started) = above.filter(|_| between).unzip();
            let started = started.flatten();
            (
                Peer { parent, ..peer },
                Starts {
                    parent: started,
                    ..starts
                },
            )
        }
    }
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

    /// Whether `peer`, which started at `started`, is the process bound for the `claude`
    /// `child`: one an instance of oso proved its bridge as it first held the slot, which a
    /// restart carries, so it still is though an update moved the program it runs.
    fn proves(&self, child: u32, peer: &Peer, started: Option<SystemTime>) -> bool {
        self.child == child && self.is(peer, started)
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
    let parent = peer.parent.as_ref().map(PeerProcess::pid)?;
    sessions.into_iter().position(|session| {
        // The process bound was proved oso's as it first held the slot.
        let bound = (session.bound).is_some_and(|b| b.proves(parent, peer, starts.process));
        session.id == claim
            && session.child == Some(parent)
            && (peer.runs_this_program || bound)
            && !session.bridged
            && (session.bound).is_none_or(|bound| bound.lets(parent, peer, starts.process))
            && (session.tied).is_none_or(|tie| tie.lets(parent, peer, starts.process))
            && (!session.carried
                || session
                    .started
                    .is_some_and(|started| starts.parent == Some(started)))
    })
}

/// The session among `sessions` that the connection of `peer`, claiming `claim`, would belong
/// to if it ran this program, by its index: a claim refused only as `peer` runs another
/// program, such as an `oso mcp` an update moved aside, whom the person is told of. `None` if
/// it runs this program, or would be refused anyway.
pub fn refused_only_by_program<'a>(
    peer: &Peer,
    claim: Option<&SessionId>,
    starts: Starts,
    sessions: impl IntoIterator<Item = Candidate<'a>>,
) -> Option<usize> {
    if peer.runs_this_program {
        return None;
    }
    let as_ours = Peer {
        runs_this_program: true,
        ..peer.clone()
    };
    admit(&as_ours, claim, starts, sessions)
}

/// Whose plugin a connection is (ADR 0341, section 10), by the session's index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginOf {
    Its(usize),
    /// Another process than the one its plugin first came from says it is this session's.
    Another(usize),
    /// The process oso started is one further up, and the session's plugin has not come: a launcher
    /// may run the agent as its child.
    Launched(usize),
    No,
}

/// The process of a session that runs, as a plugin's parent is judged against it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Runs {
    pub pid: u32,
    /// Whether it is no child of this oso, which then does not reap it, and its id may be another's.
    pub carried: bool,
    /// When it started, if the system said.
    pub started: Option<SystemTime>,
}

impl Runs {
    /// Whether it is the process `pid`, which started at `started`: compared for one that is no
    /// child of this oso, as [`admit`] does.
    fn is(&self, pid: u32, started: Option<SystemTime>) -> bool {
        self.pid == pid && (!self.carried || self.started.is_some() && self.started == started)
    }
}

/// Whose plugin `peer` is, by its `starts`, among `sessions`: each one's process and the process
/// its plugin is bound to. The plugin runs in a server that the session's process starts, so its
/// parent is that process ([`Runs`]). `above` is the parent's parent, named only to say that oso started a launcher.
///
/// Not asked, as it is asked of a bridge: whether it runs this program, as it is the agent's. So
/// this proves the process and not who speaks in it, which a project's own plugin does too.
pub fn plugin_of(
    peer: &Peer,
    starts: Starts,
    above: Option<u32>,
    sessions: impl IntoIterator<Item = (Option<Runs>, Option<Bound>)>,
) -> PluginOf {
    let Some(parent) = peer.parent.as_ref().map(PeerProcess::pid) else {
        return PluginOf::No;
    };
    for (index, (child, bound)) in sessions.into_iter().enumerate() {
        let Some(child) = child else { continue };
        if child.is(parent, starts.parent) {
            let lets = bound.is_none_or(|bound| bound.lets(parent, peer, starts.process));
            return match lets {
                true => PluginOf::Its(index),
                false => PluginOf::Another(index),
            };
        }
        // As deep as a command of the agent's shell: a launcher only while no plugin came.
        if above == Some(child.pid) {
            return match bound {
                None => PluginOf::Launched(index),
                Some(_) => PluginOf::Another(index),
            };
        }
    }
    PluginOf::No
}

#[cfg(test)]
mod tests {
    use oso_platform::control::{Peer, PeerProcess};

    use super::{
        Bound, Candidate, PluginOf, Runs, Starts, Tie, admit, plugin_of, refused_only_by_program,
        seen_from,
    };
    use crate::sessions::driver::{Driver, Place};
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

    /// The plugin runs in a server that is the session's process's own child: one deeper, as a shell
    /// of the agent's is, or one higher is not it, and neither is another process once one came.
    #[test]
    fn a_plugin_is_the_session_whose_process_is_its_parent() {
        use std::time::{Duration, SystemTime};
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let later = then + Duration::from_secs(1);
        let bound = |pid| Some(Bound::carried(200, pid, then));
        let own = |pid| {
            Some(Runs {
                pid,
                carried: false,
                started: None,
            })
        };
        let sessions = [(None, None), (own(100), None), (own(200), bound(900))];
        let starts = |process| Starts {
            process,
            parent: None,
        };
        let of = |parent, started, above| {
            plugin_of(
                &peer(false, parent),
                starts(started),
                above,
                sessions.iter().copied(),
            )
        };
        assert_eq!(of(Some(100), Some(then), Some(1)), PluginOf::Its(1));
        assert_eq!(of(Some(100), None, None), PluginOf::Its(1), "no start said");
        assert_eq!(of(Some(200), Some(then), None), PluginOf::Its(2), "again");
        let another = PluginOf::Another(2);
        assert_eq!(of(Some(200), Some(later), None), another, "its id, reused");
        assert_eq!(of(Some(200), None, None), another, "no start to compare");
        assert_eq!(of(Some(300), Some(then), Some(100)), PluginOf::Launched(1));
        assert_eq!(of(Some(300), Some(then), Some(200)), another, "a command");
        assert_eq!(of(Some(300), Some(then), Some(301)), PluginOf::No);
        assert_eq!(of(None, Some(then), Some(100)), PluginOf::No, "no parent");
        let moved = [(own(200), bound(901))];
        let other = plugin_of(&peer(false, Some(200)), starts(Some(then)), None, moved);
        assert_eq!(other, PluginOf::Another(0), "a second process");
        let next = [(own(200), Some(Bound::carried(199, 901, then)))];
        let after = plugin_of(&peer(false, Some(200)), starts(Some(then)), None, next);
        assert_eq!(after, PluginOf::Its(0), "bound for a former process");
    }

    /// The process of a session taken over is known by its id and its start, as for its bridge.
    #[test]
    fn a_plugin_of_a_session_taken_over_is_known_by_its_parents_start_too() {
        use std::time::{Duration, SystemTime};
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let later = then + Duration::from_secs(1);
        let of = |started, parent| {
            let runs = Runs {
                pid: 100,
                carried: true,
                started,
            };
            let starts = Starts {
                process: Some(later),
                parent,
            };
            plugin_of(&peer(false, Some(100)), starts, None, [(Some(runs), None)])
        };
        assert_eq!(of(Some(then), Some(then)), PluginOf::Its(0));
        assert_eq!(of(Some(then), Some(later)), PluginOf::No);
        assert_eq!(of(Some(then), None), PluginOf::No, "its start not said");
        assert_eq!(of(None, None), PluginOf::No, "neither said");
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

    /// An update that moves the build aside, as a dist's swap does, leaves the bridge from
    /// before it running another program by its path: the process the slot is bound to is
    /// still let in, and any other only if it runs this program. One refused only by its
    /// program is told apart, for the person.
    #[test]
    fn the_bound_bridge_is_let_in_though_an_update_moved_its_program() {
        use std::time::{Duration, SystemTime};
        let a = SessionId::from_random([1; 16]);
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let carried_at = then - Duration::from_secs(60);
        let moved = |pid, parent| Peer {
            runs_this_program: false,
            ..bridge(pid, parent)
        };
        let carried = |bound| {
            [Candidate {
                id: &a,
                child: Some(100),
                bridged: false,
                carried: true,
                started: Some(carried_at),
                bound,
                tied: None,
            }]
        };
        let at = |process| Starts {
            process,
            parent: Some(carried_at),
        };
        let bound = Some(Bound::carried(100, 900, then));
        let admitted = |peer: &Peer, process, bound| {
            admit(peer, Some(&a), at(process), carried(bound).iter().copied())
        };
        assert_eq!(
            admitted(&moved(900, 100), Some(then), bound),
            Some(0),
            "the process bound"
        );
        assert_eq!(
            admitted(&bridge(901, 100), Some(then), None),
            Some(0),
            "a new one that runs this program, none bound"
        );
        // Refused; by its program only where the binding would let a process of this
        // program in.
        for (case, peer, process, bound, only_by_program) in [
            ("none bound", moved(900, 100), Some(then), None, true),
            ("another process", moved(901, 100), Some(then), bound, false),
            (
                "a later start",
                moved(900, 100),
                Some(then + Duration::from_secs(1)),
                bound,
                false,
            ),
            ("a start not said", moved(900, 100), None, bound, false),
            (
                "bound for a former claude",
                moved(900, 100),
                Some(then),
                Some(Bound::carried(101, 900, then)),
                true,
            ),
        ] {
            assert_eq!(admitted(&peer, process, bound), None, "{case}");
            assert_eq!(
                refused_only_by_program(&peer, Some(&a), at(process), carried(bound)),
                only_by_program.then_some(0),
                "{case}: refused only by its program"
            );
        }
    }

    /// A bridge of another program is refused where nothing is bound, and told apart only if
    /// its program is all that refuses it.
    #[test]
    fn a_claim_refused_only_by_its_program_is_told_apart() {
        let a = SessionId::from_random([1; 16]);
        let moved = |pid, parent| Peer {
            runs_this_program: false,
            ..bridge(pid, parent)
        };
        let own_one = [own(&a, Some(100), false)];
        let peer = moved(900, 100);
        let unsaid = Starts::default();
        assert_eq!(admit(&peer, Some(&a), unsaid, own_one), None);
        assert_eq!(
            refused_only_by_program(&peer, Some(&a), unsaid, own_one),
            Some(0)
        );
        // Refused for more than its program, or not refused: nothing to tell.
        assert_eq!(
            refused_only_by_program(&moved(900, 101), Some(&a), unsaid, own_one),
            None,
            "not its claude's"
        );
        assert_eq!(
            refused_only_by_program(&bridge(900, 100), Some(&a), unsaid, own_one),
            None,
            "it runs this program"
        );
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

    /// Whether a claim is let in, seen from `place`, in the chain a driver's own server makes (ADR
    /// 0341, section 7): the session's process is 100, its server 500, and the bridge the server's
    /// child.
    fn let_in_from(place: Place, peer: Peer, server_start_said: bool, above: Option<u32>) -> bool {
        use std::time::{Duration, SystemTime};
        let a = SessionId::from_random([1; 16]);
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let starts = Starts {
            process: Some(then),
            parent: server_start_said.then_some(then),
        };
        let above = above.map(|pid| (PeerProcess::new(pid, Some("agent")), Some(then)));
        let (seen, starts) = seen_from(place, (peer, starts), above);
        admit(&seen, Some(&a), starts, [own(&a, Some(100), false)]).is_some()
    }

    #[test]
    fn a_bridge_one_process_deeper_is_let_in_at_that_place_alone() {
        let deeper =
            |parent, above| let_in_from(Place::Grandparent, bridge(900, parent), true, Some(above));
        assert!(deeper(500, 100), "the server's child");
        assert!(!deeper(700, 500), "one more between, as the agent's shell");
        assert!(!deeper(100, 1), "one fewer, the session's own child");
        assert!(!deeper(500, 101), "another session's");
        assert!(
            !let_in_from(Place::Parent, bridge(900, 500), true, Some(100)),
            "a driver whose agent starts it itself"
        );
    }

    #[test]
    fn a_bridge_one_process_deeper_needs_each_process_named() {
        let deeper =
            |peer, start_said, above| let_in_from(Place::Grandparent, peer, start_said, above);
        assert!(deeper(bridge(900, 500), true, Some(100)), "all named");
        assert!(!deeper(bridge(900, 500), true, None), "none named above");
        assert!(
            !deeper(bridge(900, 500), false, Some(100)),
            "the server's start not said"
        );
        assert!(
            !deeper(peer(true, None), true, Some(100)),
            "the server not named"
        );
        let other = Peer {
            runs_this_program: false,
            ..bridge(900, 500)
        };
        assert!(!deeper(other, true, Some(100)), "not oso");
    }

    /// One process deeper, the slot is bound for the session's own process, not for the server
    /// between, and a carried session's process must have started when it did.
    #[test]
    fn a_bridge_one_process_deeper_is_bound_and_carried_by_the_sessions_process() {
        use std::time::{Duration, SystemTime};
        let a = SessionId::from_random([1; 16]);
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let agent_at = then - Duration::from_secs(60);
        let seen = |pid, server, above_started| {
            let starts = Starts {
                process: Some(then),
                parent: Some(then),
            };
            let above = Some((PeerProcess::new(100, Some("agent")), above_started));
            seen_from(Place::Grandparent, (bridge(pid, server), starts), above)
        };
        let (first, starts) = seen(900, 500, Some(agent_at));
        let bound = Bound::of(&first, starts.process);
        assert_eq!(
            bound.and_then(|bound| bound.process_for(100)),
            Some((900, then))
        );
        let carried = [Candidate {
            carried: true,
            started: Some(agent_at),
            bound,
            ..own(&a, Some(100), false)
        }];
        let admitted = |(peer, starts): (Peer, Starts)| admit(&peer, Some(&a), starts, carried);
        assert_eq!(admitted(seen(900, 500, Some(agent_at))), Some(0));
        assert_eq!(
            admitted(seen(901, 500, Some(agent_at))),
            None,
            "another child of the server"
        );
        assert_eq!(
            admitted(seen(900, 500, Some(then))),
            None,
            "a later process with the session's process's id"
        );
        assert_eq!(admitted(seen(900, 500, None)), None, "its start not said");
    }

    /// Claude's claims are judged as they came, whatever stands above.
    #[test]
    fn claudes_bridge_is_judged_by_its_parent_as_it_came() {
        let above = Some((PeerProcess::new(1, None), None));
        let as_it_came = (bridge(900, 100), Starts::default());
        assert_eq!(
            seen_from(Driver::Claude.bridge(), as_it_came.clone(), above),
            as_it_came
        );
    }
}
