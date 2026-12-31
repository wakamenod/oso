//! A session in a carried terminal keeps its process, and so its own bridge, until its terminal is
//! back (ADR 0121, "A bridge slot is kept for its first process, as amended").
//!
//! Must not depend on: a window or a running agent.

use std::path::Path;
use std::time::{Duration, SystemTime};

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_platform::control::{Peer, PeerProcess};

use super::super::NativeSessions;
use super::super::carried::{carried_bridge, restored_bound, running_child};
use super::refresh;
use crate::channel::Connection;
use crate::sessions::bridge::Starts;
use crate::sessions::driver::Driver;
use crate::sessions::hosted::{Claim, New, Run, Table};
use crate::sessions::identity::{Origin, SessionId};
use crate::sessions::worker::SessionKey;
use crate::terminal::hosted::Terminals;

/// The session's process, its own bridge, and another process that it started.
const AGENT: u32 = 77;
const ITS: u32 = 9;
const OTHER: u32 = 10;

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

/// An oso that a restart carried a session's terminal to, as the import leaves it: the session
/// runs, its slot is kept for its own bridge, and its terminal is not back.
struct Carried {
    table: Table,
    terminals: Terminals,
    buffer: BufferId,
    key: SessionKey,
    id: SessionId,
    connections: u64,
}

impl Carried {
    fn new() -> Self {
        let mut table = Table::default();
        let (key, _) = table.reserve(Path::new("/p"), "s");
        let id = SessionId::from_random([1; 16]);
        let new = New {
            native: false,
            driver: Driver::Claude,
            id: id.clone(),
            root: None,
            parent: None,
            origin: Origin::Person,
            unasked_brief: None,
            changed: 1,
            model: None,
        };
        let buffer = Editor::default().add_terminal_buffer("*claude: s*");
        let mut terminals = Terminals::default();
        terminals.add(buffer).carried = Some(AGENT);
        let session = table.add(key, new).unwrap();
        session.buffer = Some(buffer);
        session.run = Run::Running { child: Some(AGENT) };
        session.carried = true;
        session.started = Some(at(100));
        session.bridge_bound = restored_bound(
            Some(AGENT),
            Some(crate::carry::terminals::CarriedBridge {
                pid: ITS,
                started: at(200 + u64::from(ITS)),
            }),
        );
        Self {
            table,
            terminals,
            buffer,
            key,
            id,
            connections: 0,
        }
    }

    /// What process `pid`, a child of the process `AGENT` that started at `parent`, is told.
    fn claims(&mut self, pid: u32, parent: Option<SystemTime>) -> Claim {
        refresh(&mut self.table, &NativeSessions::default(), &self.terminals);
        self.connections += 1;
        let connection = Connection {
            run: 1,
            number: self.connections,
        };
        let peer = Peer {
            process: Some(PeerProcess::new(pid, Some("oso"))),
            parent: Some(PeerProcess::new(AGENT, Some("claude"))),
            runs_this_program: true,
        };
        let starts = Starts {
            process: Some(at(200 + u64::from(pid))),
            parent,
        };
        (self.table).answer_claim(connection, &peer, Some(&self.id), starts, |_| true)
    }

    fn child(&self) -> Option<u32> {
        running_child(&self.table.get(self.key).unwrap().run)
    }
}

#[test]
fn a_carried_session_keeps_its_process_until_its_terminal_is_back() {
    let mut carried = Carried::new();
    let key = carried.key;
    assert_eq!(carried.claims(OTHER, Some(at(100))), Claim::Held(key));
    assert_eq!(carried.child(), Some(AGENT));
    assert_eq!(carried.claims(ITS, Some(at(100))), Claim::Holds(key));
}

#[test]
fn what_the_next_oso_is_told_of_a_carried_session_names_its_own_bridge() {
    let mut carried = Carried::new();
    carried.claims(OTHER, Some(at(100)));
    let session = carried.table.get(carried.key).unwrap();
    let said = carried_bridge(running_child(&session.run), session.bridge_bound);
    assert_eq!(said.map(|bridge| bridge.pid), Some(ITS));
}

/// The process ended meanwhile and another has its number: its start tells them apart.
#[test]
fn a_child_of_another_process_with_the_number_is_not_let_in() {
    for parent in [Some(at(101)), None] {
        for pid in [ITS, OTHER] {
            let claim = Carried::new().claims(pid, parent);
            assert_eq!(claim, Claim::No, "{pid}, {parent:?}");
        }
    }
}

#[test]
fn a_carried_session_that_failed_or_stopped_or_went_has_no_process() {
    let mut failed = Carried::new();
    failed.terminals.get_mut(failed.buffer).unwrap().ended = Some("failed".to_owned());
    assert_eq!(failed.claims(ITS, Some(at(100))), Claim::No);
    assert_eq!(failed.child(), None);

    let mut stopped = Carried::new();
    (stopped.table).ended(stopped.key, Some(0), 2).unwrap();
    assert_eq!(stopped.claims(ITS, Some(at(100))), Claim::No);
    assert_eq!(stopped.table.get(stopped.key).unwrap().run, Run::Stopped);

    // Its buffer was killed.
    let mut gone = Carried::new();
    gone.table.get_mut(gone.key).unwrap().buffer = None;
    assert_eq!(gone.claims(ITS, Some(at(100))), Claim::No);
    assert_eq!(gone.child(), None);
}
