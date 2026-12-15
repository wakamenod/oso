//! The hosts left at start: which a session's row names, and what the echo says.
//!
//! Must not depend on: a host or the app; plain values in and out.

use std::collections::HashMap;
use std::time::SystemTime;

use super::listing::{echo, kept};
use crate::sessions::hosts::Unseen;
use crate::sessions::stream::host::found::{Left, Why};

fn left(pid: u32, session: Option<&str>, why: Why) -> Left {
    Left {
        pid,
        started: Some(SystemTime::UNIX_EPOCH),
        session: session.map(str::to_owned),
        why,
    }
}

#[test]
fn a_stopped_sessions_row_names_its_host_another_oso_has_or_one_not_attached() {
    let stopped = HashMap::from([("a", 1), ("b", 2), ("c", 3)]);
    let found = [
        left(10, Some("a"), Why::Owned(Some(7))),
        left(11, Some("b"), Why::NotAttached),
        // Not this session's: nothing on its row.
        left(12, Some("c"), Why::NotStopped),
        left(13, None, Why::Unseen(Unseen::Unverified)),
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
        ]
    );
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
