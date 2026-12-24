//! The hosts left at start: which a session's row names, and what the echo says.
//!
//! Must not depend on: a host or the app; plain values in and out.

use std::collections::HashMap;
use std::time::SystemTime;

use super::listing::{echo, kept, lost};
use super::state::{not_proven, runs_on};
use crate::sessions::hosts::Unseen;
use crate::sessions::stream::host::found::{Left, Why};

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
