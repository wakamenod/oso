//! The hosts left at start: which a session's row names, and what the echo says.
//!
//! Must not depend on: a host or the app; plain values in and out.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::SystemTime;

use oso_session_host::wire::{Claude, Looked, StateDir};

use super::listing::{echo, kept, lost};
use super::state::{Hosts, not_proven, runs_on, stop_left_question, stop_question};
use crate::app::sessions::hosting::Hosting;
use crate::sessions::driver::Driver;
use crate::sessions::hosted::New;
use crate::sessions::hosts::{Seen, Unseen};
use crate::sessions::identity::{Origin, SessionId};
use crate::sessions::stream::host::found::{Left, Why};
use crate::sessions::worktree::foreign::{ForeignSession, foreign_in};

fn left(pid: u32, session: Option<&str>, why: Why) -> Left {
    Left {
        pid,
        started: Some(SystemTime::UNIX_EPOCH),
        began: Some(SystemTime::UNIX_EPOCH),
        session: session.map(str::to_owned),
        why,
    }
}

#[test]
fn a_stopped_sessions_row_names_its_host_another_oso_has_or_one_not_attached() {
    let stopped = HashMap::from([("a", 1), ("b", 2), ("c", 3), ("d", 4), ("e", 5)]);
    let found = [
        left(10, Some("a"), Why::Owned(Some(7))),
        left(11, Some("b"), Why::NotAttached),
        // Not this session's: nothing on its row.
        left(12, Some("c"), Why::NotStopped),
        left(13, None, Why::Unseen(Unseen::Unverified)),
        left(15, Some("d"), Why::Unseen(Unseen::Replaced)),
        left(16, Some("e"), Why::Driver),
        // Not a session stopped here.
        left(14, Some("z"), Why::Owned(None)),
    ];
    let kept = kept(&found, &stopped);
    let mut named: Vec<_> = kept
        .iter()
        .map(|(key, left)| (*key, left.pid, left.says))
        .collect();
    named.sort_unstable();
    assert_eq!(
        named,
        [
            (1, 10, "its host runs it for another oso"),
            (2, 11, "its host could not be attached"),
            (4, 15, "its host could not be verified when oso started"),
            (5, 16, "its host runs a driver this oso does not know"),
        ]
    );
    // Only the one not verified is named as running on.
    assert_eq!(kept[&4].unverified, Some(SystemTime::UNIX_EPOCH));
    assert!(kept[&1].unverified.is_none() && kept[&2].unverified.is_none());
}

#[test]
fn the_echo_counts_every_host_left() {
    assert_eq!(echo(0), None);
    assert_eq!(
        echo(1).as_deref(),
        Some("1 session host not attached: M-x session-hosts")
    );
    assert_eq!(
        echo(3).as_deref(),
        Some("3 session hosts not attached: M-x session-hosts")
    );
}

/// After a restart the hosts of the sessions it ended may still be going.
#[test]
fn after_a_restart_only_a_host_that_may_hold_a_session_is_counted() {
    for why in [
        Why::Owned(None),
        Why::NotAttached,
        Why::Driver,
        Why::Unseen(Unseen::Unverified),
        Why::Unseen(Unseen::Replaced),
    ] {
        assert!(lost(why), "{why:?}");
    }
    assert!(!lost(Why::NotStopped));
    assert!(!lost(Why::Unseen(Unseen::Unreachable)));
}

/// The columns of the echo area's one row in a window of the default size.
const ECHO_COLUMNS: usize = 98;

/// The largest process ID macOS gives.
const LONGEST_PID: u32 = 99_998;

#[test]
fn a_stop_of_a_session_whose_host_is_not_verified_says_what_ends_it_whatever_its_name() {
    let useful = "Not stopped: host 99998 is unverified. It ends at most 30 min after its oso; then \
                  resume it";
    assert_eq!(
        runs_on("docs", LONGEST_PID),
        format!("{useful} (docs)"),
        "the session is named"
    );
    let long = "a session with a long name ".repeat(8);
    let shown: String = (runs_on(&long, LONGEST_PID).chars())
        .take(ECHO_COLUMNS)
        .collect();
    assert!(shown.starts_with(useful), "{shown}");
}

#[test]
fn a_stop_of_a_host_not_proven_says_what_ends_it_in_one_row() {
    let said = not_proven(LONGEST_PID);
    assert_eq!(
        said,
        "Host 99998 not stopped: it is unverified; a host ends at most 30 min after its oso has gone"
    );
    assert!(said.chars().count() <= ECHO_COLUMNS, "{said}");
}

/// The question says the same of a host as its row: whose state directory it is, as the look that
/// filled the list read it, and `claude` only where the driver is Claude's.
#[test]
fn a_stops_question_says_the_directory_and_the_agent_as_the_row_does() {
    let ours = StateDir {
        device: 1,
        inode: 2,
    };
    let seen = |session: &str| Seen {
        pid: 41,
        started: Some(SystemTime::UNIX_EPOCH),
        what: Ok(Looked {
            versions: (1, 2),
            session: session.to_owned(),
            state_dir: ours,
            oso: b"/o".to_vec(),
            claude: Claude::Running {
                pid: 9,
                started_ns: 1,
            },
            owner: None,
            orphaned_ms: 9_000,
        }),
    };
    let stopped = HashMap::from([("ours", 1), ("blob", 2)]);
    let found = [
        left(41, Some("ours"), Why::NotAttached),
        left(41, Some("blob"), Why::Driver),
    ];
    let mut hosts = Hosts::default();
    hosts.state_dir = Some(ours);
    hosts.left = kept(&found, &stopped);
    hosts.foreign = HashMap::from([("record".to_owned(), Some("unknown".to_owned()))]);
    let asked = |hosts: &Hosts, session| {
        let known = hosts.known(HashSet::new(), HashMap::new(), &stopped);
        stop_question(&seen(session), &known)
    };
    assert_eq!(
        asked(&hosts, "ours"),
        "Stop session host 41 (ours  this state directory  orphaned 9 s  claude running)? It ends \
         its claude."
    );
    assert_eq!(
        asked(&hosts, "record"),
        "Stop session host 41 (record  this state directory  orphaned 9 s  agent running  its \
         driver is not known here (unknown))? It ends its agent."
    );
    assert_eq!(
        asked(&hosts, "blob"),
        "Stop session host 41 (blob  this state directory  orphaned 9 s  agent running  its \
         driver is not known here)? It ends its agent."
    );
    hosts.state_dir = Some(StateDir {
        device: 1,
        inode: 3,
    });
    assert!(asked(&hosts, "ours").contains("  another state directory  "));
}

/// `session-stop` on the row of a session whose host was left at start.
#[test]
fn a_stop_of_a_session_whose_host_was_left_says_what_it_ends() {
    let stopped = HashMap::from([("a", 1), ("b", 2)]);
    let found = [
        left(10, Some("a"), Why::Owned(None)),
        left(11, Some("b"), Why::Driver),
    ];
    let kept = kept(&found, &stopped);
    assert_eq!(
        stop_left_question("docs", &kept[&1]),
        "Stop session host 10 of docs, its host runs it for another oso? It ends its claude."
    );
    assert_eq!(
        stop_left_question("docs", &kept[&2]),
        "Stop session host 11 of docs, its host runs a driver this oso does not know? It ends its \
         agent."
    );
}

/// A stopped session whose host said a driver this oso does not know holds its worktree, as one
/// of the record's does; one whose host was left for another reason does not (ADR 0341).
#[test]
fn a_stopped_session_whose_hosts_driver_is_not_known_holds_its_worktree() {
    let mut hosting = Hosting::default();
    let mut stopped = |n: u8, directory: &str| {
        let (key, _) = hosting.table.reserve(Path::new(directory), "s");
        let new = New {
            native: true,
            driver: Driver::Claude,
            model: None,
            id: SessionId::from_random([n; 16]),
            root: None,
            parent: None,
            origin: Origin::Person,
            unasked_brief: None,
            changed: 1,
        };
        assert!(hosting.table.add(key, new).is_some());
        hosting.table.ended(key, Some(0), 2);
        key
    };
    let keys = HashMap::from([("a", stopped(1, "/r/a")), ("b", stopped(2, "/r/b"))]);
    let found = [
        left(10, Some("a"), Why::Driver),
        left(11, Some("b"), Why::NotAttached),
    ];
    hosting.hosts.left = kept(&found, &keys);
    hosting.worktrees.foreign = vec![ForeignSession {
        directory: "/r/c".into(),
        driver: Some("unknown".to_owned()),
    }];
    let foreign = hosting.foreign_sessions();
    let holding = |worktree: &str| foreign_in(&foreign, Path::new(worktree));
    assert_eq!(holding("/r/a"), [None], "its host names no driver");
    assert!(holding("/r/b").is_empty());
    assert_eq!(holding("/r/c"), [Some("unknown".to_owned())]);
}
