//! The bridge connections that hold a hosted session (ADR 0121): a claim is answered from
//! the running `claude`s' process ids as their terminals, or native sessions' streams, have
//! them, on the agent channel and on the sessions' socket (ADR 0165, step 2).
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::time::SystemTime;

use oso_platform::control::{Peer, PeerProcess};

use super::NativeSessions;
use crate::app::App;
use crate::channel::Connection;
use crate::sessions::bridge::{self, Starts};
use crate::sessions::driver::{Driver, Place};
use crate::sessions::hosted::{Claim, Run, Table};
use crate::sessions::identity::SessionId;
use crate::sessions::worker::SessionKey;
use crate::terminal::hosted::Terminals;

impl App {
    /// `peer`, which claims the session `claim`, and its starts, as `bridge::admit` judges them:
    /// seen from where that session's driver starts its bridge (ADR 0341, section 7). A session
    /// that is not native runs Claude Code's own interface, which starts it itself.
    pub(in crate::app) fn bridge_seen(
        &self,
        claim: &str,
        (peer, starts): (Peer, Starts),
        above: Option<(PeerProcess, Option<SystemTime>)>,
    ) -> (Peer, Starts) {
        let session = (self.hosting.table.iter()).find(|session| session.id.as_str() == claim);
        let place = session
            .and_then(|session| self.hosting.natives.driver(session.key))
            .map_or(Place::Parent, Driver::bridge);
        bridge::seen_from(place, (peer, starts), above)
    }

    /// Whether the connection of `peer` that claims the session `claim` is that hosted
    /// session's bridge (ADR 0121), answered with `answer`, which says whether the answer
    /// reached the server: then it holds the session. A claimant that would be its bridge
    /// but for another connection, or another process that held it, is `Held`.
    pub(in crate::app) fn session_bridge(
        &mut self,
        connection: Connection,
        peer: &Peer,
        claim: &str,
        starts: Starts,
        answer: impl FnOnce(bool) -> bool,
    ) -> Claim {
        let Some(id) = SessionId::parse(claim) else {
            answer(false);
            return Claim::No;
        };
        self.refresh_running_children();
        let claim = (self.hosting.table).answer_claim(connection, peer, Some(&id), starts, answer);
        // A native session's host keeps the binding at once, for an oso that attaches it after
        // this one crashed (ADR 0312, section 7).
        if let Claim::Holds(key) = claim {
            self.keep_in_host(key);
        }
        claim
    }

    /// Each running session's `claude` as its terminal, or a native session's stream, has it
    /// now: set once the child started, cleared before it is reaped. A bridge's claim, on the
    /// channel or the sessions' socket, is judged against it (ADR 0121, ADR 0165 step 2). A session
    /// being taken over has the process its takeover proved until its stream is here, and one in a
    /// carried terminal the process the state named until that terminal is back.
    pub(in crate::app) fn refresh_running_children(&mut self) {
        let hosting = &mut self.hosting;
        refresh(&mut hosting.table, &hosting.natives, &self.terminals.map);
    }

    /// The bridge connection `connection` went, or every one did, when it is `None`.
    pub(in crate::app) fn session_bridge_gone(&mut self, connection: Option<Connection>) {
        match connection {
            Some(connection) => self.hosting.table.bridge_gone(connection),
            None => self.hosting.table.bridges_gone(),
        }
    }
}

/// [`App::refresh_running_children`], of the sessions in `table`.
fn refresh(table: &mut Table, natives: &NativeSessions, terminals: &Terminals) {
    let children: Vec<(SessionKey, Option<u32>)> = (table.iter())
        .filter(|session| matches!(session.run, Run::Running { .. }))
        .map(|session| {
            // A native session's `claude` is its stream's process (ADR 0165).
            let native = (natives.pid(session.key)).or_else(|| natives.taken_pid(session.key));
            let child = native.or_else(|| terminals.get(session.buffer?)?.child());
            (session.key, child)
        })
        .collect();
    for (key, child) in children {
        if let Some(session) = table.get_mut(key) {
            session.run = Run::Running { child };
        }
    }
}

#[cfg(test)]
mod tests;
