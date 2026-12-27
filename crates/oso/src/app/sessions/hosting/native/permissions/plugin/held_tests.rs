//! A plugin's connection that comes while its session is taken over: held, and judged once the
//! session's stream is here.
//!
//! Must not depend on: a window or a running agent.

use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant, SystemTime};

use oso_platform::control::{Peer, PeerProcess};
use oso_platform::process::Carried;

use super::super::super::adopt::Adopting;
use super::{Early, HELD, MAX_HELD, NotTaken, Plugins, Table, child_of};
use crate::channel::{Connection, Reply, Say};
use crate::sessions::bridge::Starts;
use crate::sessions::driver::Driver;
use crate::sessions::driver::opencode::plugin::state::Standing;
use crate::sessions::hosted::{New, Run};
use crate::sessions::identity::{Origin, SessionId};
use crate::sessions::worker::SessionKey;

const HELLO: &str = r#"{"oso":1,"hook":true,"directory":"/d","running":["ses_a"]}"#;
/// The session's process.
const AGENT: u32 = 100;

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

const fn connection(number: u64) -> Connection {
    Connection { run: 1, number }
}

/// A session on opencode, its takeover under way, whose plugin is waited for.
struct Taking {
    table: Table,
    adopting: Adopting,
    plugins: Plugins,
    key: SessionKey,
    now: Instant,
}

/// What a connection was told: its answer, once it has one, and what oso says to it.
struct Told(Receiver<Reply>, Receiver<String>);

impl Taking {
    fn new() -> Self {
        let mut table = Table::default();
        let (key, _) = table.reserve(Path::new("/p"), "s");
        let new = New {
            native: true,
            driver: Driver::Opencode,
            id: SessionId::from_random([1; 16]),
            root: None,
            parent: None,
            origin: Origin::Person,
            unasked_brief: None,
            changed: 1,
            model: None,
        };
        let session = table.add(key, new).unwrap();
        session.run = Run::Running { child: Some(AGENT) };
        session.carried = true;
        session.started = Some(at(1));
        let mut plugins = Plugins::default();
        plugins.wait_for(key, true);
        Self {
            table,
            adopting: Adopting::taking(key, Carried::new(AGENT, at(1))),
            plugins,
            key,
            now: Instant::now(),
        }
    }

    /// Process `pid`, a child of the session's process number, which started at `parent`, connects
    /// with `first`: whether it is held.
    fn comes(&mut self, number: u64, pid: u32, parent: u64, first: &str) -> (bool, Told) {
        let peer = Peer {
            process: Some(PeerProcess::new(pid, Some("opencode"))),
            parent: Some(PeerProcess::new(AGENT, Some("opencode"))),
            runs_this_program: false,
        };
        let starts = Starts {
            process: Some(at(u64::from(pid))),
            parent: Some(at(parent)),
        };
        let child = |key| child_of(&self.table, &self.adopting, key);
        let held = self.plugins.holds((&peer, starts, None), child);
        let ((say, said), (reply, answer)) = (Say::heard(), std::sync::mpsc::channel());
        if held {
            self.plugins.1.push(Early {
                connection: connection(number),
                peer,
                starts,
                above: None,
                first: first.to_owned(),
                say,
                reply,
                until: self.now + HELD,
            });
        }
        (held, Told(answer, said))
    }

    /// Its stream is here.
    fn is_here(&mut self) {
        self.adopting = Adopting::default();
    }

    /// What comes of the held ones that are due at `now`, by their connections, in their order.
    fn judged(&mut self, now: Instant) -> Vec<(u64, Result<usize, NotTaken>)> {
        let child = |key| child_of(&self.table, &self.adopting, key);
        let waits = self.plugins.waits(child);
        let mut came = Vec::new();
        while let Some(early) = self.plugins.next_early(waits, now) {
            let from = (&early.peer, early.starts, early.above);
            let said = (early.first.as_str(), early.say);
            let taken = self.plugins.came(early.connection, from, said, child, now);
            let changes = taken.map(|(_, changes)| changes.len());
            came.push((early.connection.number, changes));
        }
        came
    }

    fn standing(&mut self) -> Standing {
        self.plugins.standing(self.key, self.now).unwrap()
    }
}

/// Held, it has no answer and nothing it said counts; then it is judged as any other.
#[test]
fn a_plugin_is_heard_only_once_the_sessions_stream_is_here() {
    let mut taking = Taking::new();
    let (held, told) = taking.comes(1, 900, 1, HELLO);
    assert!(held);
    assert_eq!(taking.judged(taking.now), []);
    assert_eq!(taking.standing(), Standing::Waiting);
    assert_eq!(taking.plugins.runs(taking.key, "ses_a"), (false, false));
    assert!(!taking.plugins.interrupt(taking.key, "ses_a"));
    let line = r#"{"type":"idle","session":"ses_a"}"#;
    assert_eq!(taking.plugins.said(connection(1), line), None);
    assert!(told.0.try_recv().is_err() && told.1.try_recv().is_err());
    taking.is_here();
    let came = taking.judged(taking.now);
    assert!(matches!(came[..], [(1, Ok(_))]), "{came:?}");
    assert_eq!(taking.standing(), Standing::Stands);
    assert!(taking.plugins.runs(taking.key, "ses_a").0);
}

/// Held is not taken: each check is made then, the start of the parent too.
#[test]
fn a_held_connection_is_judged_in_full() {
    for (parent, first, why) in [
        (2, HELLO, NotTaken::NoSessions),
        (1, "{\"oso\":1}", NotTaken::Unread(1)),
        (
            1,
            "{\"oso\":2,\"hook\":true,\"directory\":\"/d\",\"running\":[]}",
            NotTaken::Version(1),
        ),
    ] {
        let mut taking = Taking::new();
        let why = match why {
            NotTaken::Unread(_) => NotTaken::Unread(taking.key),
            NotTaken::Version(_) => NotTaken::Version(taking.key),
            why => why,
        };
        assert!(taking.comes(1, 900, parent, first).0, "{why:?}");
        taking.is_here();
        assert_eq!(taking.judged(taking.now), [(1, Err(why))]);
        assert_ne!(taking.standing(), Standing::Stands, "{why:?}");
    }
}

/// Each is held, and the first one judged is the session's: its process may have a second
/// directory, and another process is refused.
#[test]
fn a_second_connection_of_the_session_waits_behind_the_first() {
    let mut taking = Taking::new();
    let other = HELLO.replace("/d", "/e");
    for (number, pid, first) in [(1, 900, HELLO), (2, 901, HELLO), (3, 900, other.as_str())] {
        assert!(taking.comes(number, pid, 1, first).0, "{number}");
    }
    taking.is_here();
    let came = taking.judged(taking.now);
    let another = Err(NotTaken::Another(taking.key));
    assert!(
        matches!(came[..], [(1, Ok(_)), (2, _), (3, Ok(_))]),
        "{came:?}"
    );
    assert_eq!(came[1].1, another);
    assert_eq!(taking.standing(), Standing::Stands);
}

/// Its time over, or with no room, it is refused, which ends nothing: it is taken when it comes again.
#[test]
fn one_that_is_not_held_or_waited_too_long_is_refused_and_may_come_again() {
    let mut taking = Taking::new();
    for number in 0..MAX_HELD as u64 {
        assert!(taking.comes(number, 900, 1, HELLO).0, "{number}");
    }
    assert!(!taking.comes(99, 900, 1, HELLO).0, "no room");
    let before = taking.now + HELD.checked_sub(Duration::from_millis(1)).unwrap();
    assert_eq!(taking.judged(before), []);
    let came = taking.judged(taking.now + HELD);
    assert_eq!(came.len(), MAX_HELD);
    assert!(
        came.iter()
            .all(|(_, came)| *came == Err(NotTaken::NoSessions))
    );
    assert_eq!(taking.standing(), Standing::Waiting);
    taking.is_here();
    let (held, _) = taking.comes(100, 900, 1, HELLO);
    assert!(!held, "its process is known, and it is judged at once");
    let peer = Peer {
        process: Some(PeerProcess::new(900, Some("opencode"))),
        parent: Some(PeerProcess::new(AGENT, Some("opencode"))),
        runs_this_program: false,
    };
    let starts = Starts {
        process: Some(at(900)),
        parent: Some(at(1)),
    };
    let child = |key| child_of(&taking.table, &taking.adopting, key);
    let said = (HELLO, Say::heard().0);
    let from = (&peer, starts, None);
    let taken = (taking.plugins).came(connection(100), from, said, child, taking.now);
    assert!(taken.is_ok(), "{:?}", taken.err());
    assert_eq!(taking.standing(), Standing::Stands);
}
