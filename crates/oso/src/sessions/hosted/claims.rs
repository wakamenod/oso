//! A hosted session's bridges (ADR 0121): which connection holds a session, on the agent
//! channel, and for a native session on the sessions' socket too, where its bridge asks the
//! person's permission (ADR 0165, step 2). Each claim is judged as `bridge::admit` has it, and
//! each slot is bound to the process that first held it while the session's `claude` runs.
//!
//! Must not depend on: `app`, `dispatch` or threads; methods of the table over its sessions.

use super::super::bridge::{self, Bound, Candidate, Starts, Tie};
use super::{Connection, Hosted, Run, SessionId, SessionKey, Table};

impl Hosted {
    /// The connection it holds in `slot`.
    fn slot(&self, slot: Slot) -> Option<Connection> {
        match slot {
            Slot::Channel => self.bridge,
            Slot::Permission => self.permission_bridge,
        }
    }

    fn slot_mut(&mut self, slot: Slot) -> &mut Option<Connection> {
        match slot {
            Slot::Channel => &mut self.bridge,
            Slot::Permission => &mut self.permission_bridge,
        }
    }

    /// The process that first held `slot`, if one did.
    const fn bound(&self, slot: Slot) -> Option<Bound> {
        match slot {
            Slot::Channel => self.bridge_bound,
            Slot::Permission => self.permission_bound,
        }
    }

    fn bound_mut(&mut self, slot: Slot) -> &mut Option<Bound> {
        match slot {
            Slot::Channel => &mut self.bridge_bound,
            Slot::Permission => &mut self.permission_bound,
        }
    }

    /// Whether a connection holds its `slot` now, or a process other than `peer`, which
    /// started at `started`, holds or held it or, for a native session's channel slot, the
    /// permission slot it is tied to: what makes `peer` a second claimant, whom the person is
    /// told of, rather than one refused only as nothing is bound yet. The process that holds the
    /// channel slot is none: its bridge connects there again by itself, and oso may not have seen
    /// the end of its last connection (ADR 0121).
    fn held_by_another(
        &self,
        slot: Slot,
        peer: &oso_platform::control::Peer,
        started: Option<std::time::SystemTime>,
    ) -> bool {
        let Some(child) = peer
            .parent
            .as_ref()
            .map(oso_platform::control::PeerProcess::pid)
        else {
            return false;
        };
        // Kept for a process of this `claude`: `other` below says whether for `peer`.
        let kept = slot == Slot::Channel
            && self
                .bound(slot)
                .and_then(|b| b.process_for(child))
                .is_some();
        let other =
            |bound: Option<Bound>| bound.is_some_and(|b| b.other_than(child, peer, started));
        (self.slot(slot).is_some() && !kept)
            || other(self.bound(slot))
            || (slot == Slot::Channel && self.native && other(self.permission_bound))
    }
}

/// Which of a session's bridge connections: to the agent channel, or to the sessions' socket
/// for the person's permission (ADR 0165, step 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Channel,
    Permission,
}

/// What a bridge's claim came to, on the agent channel or the sessions' socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Claim {
    /// The session holds the connection now.
    Holds(SessionKey),
    /// The connection would be this session's bridge, but it holds another already, or
    /// another process held it while its `claude` runs.
    Held(SessionKey),
    /// The connection would be this session's bridge, but it runs another program than this
    /// oso, as an `oso mcp` from before an update that moved its build aside does, and is not
    /// the process the slot is bound to.
    AnotherBuild(SessionKey),
    No,
}

/// What a claim came to, by the session's index.
enum Claimed {
    Holds(usize),
    Held(usize),
    AnotherBuild(usize),
    No,
}

impl Table {
    /// Whether the connection of `peer`, claiming `claim`, is a hosted session's bridge, as
    /// `bridge::admit` judges it. If so, that session holds it from now on.
    #[cfg(test)]
    pub fn admit(
        &mut self,
        connection: Connection,
        peer: &oso_platform::control::Peer,
        claim: Option<&SessionId>,
        starts: Starts,
    ) -> Option<&Hosted> {
        let index = self.admit_in(Slot::Channel, connection, peer, (claim, starts))?;
        self.bind(index, Slot::Channel, peer, starts);
        Some(&self.sessions[index])
    }

    /// The session of `claim` that `peer`'s connection is the bridge of, by `bridge::admit`
    /// over the sessions that may hold one in `slot`; it holds `connection` there from now on.
    fn admit_in(
        &mut self,
        slot: Slot,
        connection: Connection,
        peer: &oso_platform::control::Peer,
        (claim, starts): (Option<&SessionId>, Starts),
    ) -> Option<usize> {
        let index = bridge::admit(peer, claim, starts, self.candidates(slot, true))?;
        *self.sessions[index].slot_mut(slot) = Some(connection);
        Some(index)
    }

    /// Binds the session `index`'s `slot` to `peer`, the process that holds it now, while its
    /// `claude` runs: `bridge::admit` let it in, so any binding before was a former
    /// `claude`'s, or this same process's. One with no parent named, which `bridge::admit`
    /// never lets in, leaves the binding as it was.
    fn bind(
        &mut self,
        index: usize,
        slot: Slot,
        peer: &oso_platform::control::Peer,
        starts: Starts,
    ) {
        if let Some(bound) = Bound::of(peer, starts.process) {
            *self.sessions[index].bound_mut(slot) = Some(bound);
        }
    }

    /// The sessions as candidates for `slot`: a running session's `claude`, for the
    /// permission slot only a native one's (ADR 0165, step 2); one that holds a connection
    /// there is `bridged`, one another process held is `bound`, and a native one's channel slot
    /// is `tied` to its permission slot's process, unless not `held_counts`.
    fn candidates(&self, slot: Slot, held_counts: bool) -> impl Iterator<Item = Candidate<'_>> {
        self.sessions.iter().map(move |session| Candidate {
            id: &session.id,
            child: match session.run {
                Run::Running { child } if slot == Slot::Channel || session.native => child,
                _ => None,
            },
            bridged: held_counts && session.slot(slot).is_some(),
            // A carried session's `claude` is a terminal's, never native: a start in this
            // instance, native or not, ends its being carried (`Hosted::started_here`).
            carried: session.carried,
            started: session.started,
            bound: session.bound(slot).filter(|_| held_counts),
            // The channel's bridge of a native session is the process that asks permission.
            tied: (held_counts && slot == Slot::Channel && session.native).then_some(Tie {
                to: session.permission_bound,
                open: session.permission_bridge.is_some(),
            }),
        })
    }

    /// Answers the claim of `connection`, from `peer`, to be `claim`'s bridge: [`Table::admit`],
    /// then `answer` with whether it was admitted, which says whether the answer reached the
    /// one who asked. An admission whose answer did not reach is undone: the asker took the
    /// connection as no bridge. Whether the session holds it now, or held another, as
    /// [`Table::answer_permission_claim`] says.
    pub fn answer_claim(
        &mut self,
        connection: Connection,
        peer: &oso_platform::control::Peer,
        claim: Option<&SessionId>,
        starts: Starts,
        answer: impl FnOnce(bool) -> bool,
    ) -> Claim {
        let claimed = self.answer_in(Slot::Channel, connection, peer, (claim, starts), answer);
        self.claim_of(claimed)
    }

    fn claim_of(&self, claimed: Claimed) -> Claim {
        match claimed {
            Claimed::Holds(index) => Claim::Holds(self.sessions[index].key),
            Claimed::Held(index) => Claim::Held(self.sessions[index].key),
            Claimed::AnotherBuild(index) => Claim::AnotherBuild(self.sessions[index].key),
            Claimed::No => Claim::No,
        }
    }

    /// As [`Table::answer_claim`], for the connection `connection` to the sessions' socket of
    /// a running native session's bridge, which asks the person's permission for the session's
    /// calls (ADR 0165, step 2). Says whether the session holds it now, or held another, which
    /// is what a second claimant of a session that passes the claim, such as a command the
    /// session runs, is told, and one that claims it after the first went.
    pub fn answer_permission_claim(
        &mut self,
        connection: Connection,
        peer: &oso_platform::control::Peer,
        claim: Option<&SessionId>,
        starts: Starts,
        answer: impl FnOnce(bool) -> bool,
    ) -> Claim {
        let claimed = self.answer_in(Slot::Permission, connection, peer, (claim, starts), answer);
        self.claim_of(claimed)
    }

    fn answer_in(
        &mut self,
        slot: Slot,
        connection: Connection,
        peer: &oso_platform::control::Peer,
        claim: (Option<&SessionId>, Starts),
        answer: impl FnOnce(bool) -> bool,
    ) -> Claimed {
        let index = self.admit_in(slot, connection, peer, claim);
        let reached = answer(index.is_some());
        match index {
            Some(index) if reached => {
                self.bind(index, slot, peer, claim.1);
                Claimed::Holds(index)
            }
            Some(index) => {
                *self.sessions[index].slot_mut(slot) = None;
                Claimed::No
            }
            None => self.refused_why(slot, peer, claim),
        }
    }

    /// Why a claim `bridge::admit` refused was refused, if the person is told: the one it
    /// would have been, had `peer` run this program; else the one it would have been, had the
    /// slot been free, if another holds or held it, whatever program `peer` runs.
    fn refused_why(
        &self,
        slot: Slot,
        peer: &oso_platform::control::Peer,
        (claim, starts): (Option<&SessionId>, Starts),
    ) -> Claimed {
        let by_program =
            bridge::refused_only_by_program(peer, claim, starts, self.candidates(slot, true));
        if let Some(index) = by_program {
            return Claimed::AnotherBuild(index);
        }
        let as_ours = oso_platform::control::Peer {
            runs_this_program: true,
            ..peer.clone()
        };
        match bridge::admit(&as_ours, claim, starts, self.candidates(slot, false)) {
            Some(index) if self.sessions[index].held_by_another(slot, peer, starts.process) => {
                Claimed::Held(index)
            }
            _ => Claimed::No,
        }
    }

    /// The session whose permission bridge `connection` is, if one is: the claim the tests read.
    #[cfg(test)]
    pub fn by_permission_bridge(&self, connection: Connection) -> Option<&Hosted> {
        self.sessions
            .iter()
            .find(|session| session.permission_bridge == Some(connection))
    }

    /// The sessions' socket stopped: no session holds a connection to it.
    pub fn permission_bridges_gone(&mut self) {
        for session in &mut self.sessions {
            session.permission_bridge = None;
        }
    }

    /// The sessions' socket's connection `connection` went: no session holds it.
    pub fn permission_bridge_gone(&mut self, connection: Connection) {
        for session in &mut self.sessions {
            if session.permission_bridge == Some(connection) {
                session.permission_bridge = None;
            }
        }
    }

    /// The bridge connection `connection` went: its session holds none.
    pub fn bridge_gone(&mut self, connection: Connection) {
        for session in &mut self.sessions {
            if session.bridge == Some(connection) {
                session.bridge = None;
            }
        }
    }

    /// The channel stopped: no session holds a connection.
    pub fn bridges_gone(&mut self) {
        for session in &mut self.sessions {
            session.bridge = None;
        }
    }
}
