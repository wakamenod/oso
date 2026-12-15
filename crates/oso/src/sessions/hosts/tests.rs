//! The hosts' rows and why a look found none: plain values in, text out.
//!
//! Must not depend on: a host or the private directory.

use std::collections::{HashMap, HashSet};
use std::io;

use oso_session_host::attach::NotAttached;
use oso_session_host::wire::{Claude, End, Looked, Refusal, StateDir};

use super::{Known, Seen, Unseen, row};

const OURS: StateDir = StateDir {
    device: 1,
    inode: 2,
};

fn looked(owner: Option<u32>, orphaned_ms: u64, claude: Claude) -> Looked {
    Looked {
        versions: (1, 2),
        session: "1b2c-session".to_owned(),
        state_dir: OURS,
        oso: b"/o".to_vec(),
        claude,
        owner,
        orphaned_ms,
    }
}

fn seen(pid: u32, what: Result<Looked, Unseen>) -> Seen {
    Seen {
        pid,
        started: None,
        what,
    }
}

const RUNNING: Claude = Claude::Running {
    pid: 9,
    started_ns: 1,
};

#[test]
fn a_row_says_the_session_its_place_its_owner_and_its_claude() {
    let known = Known {
        state_dir: Some(OURS),
        here: HashSet::from([41]),
        names: HashMap::from([("1b2c-session".to_owned(), "fix\u{7}-it".to_owned())]),
    };
    assert_eq!(
        row(&seen(41, Ok(looked(Some(7), 0, RUNNING))), &known),
        "     41  fix-it  this state directory  attached here  claude running"
    );
    assert_eq!(
        row(&seen(42, Ok(looked(Some(7), 0, RUNNING))), &known),
        "     42  fix-it  this state directory  another oso's (7)  claude running"
    );
    let ended = Claude::Ended(End::Code(3));
    assert_eq!(
        row(
            &seen(43, Ok(looked(None, 125_000, ended))),
            &Known::default()
        ),
        "     43  1b2c-session  another state directory  orphaned 2 min  claude ended, exit code 3"
    );
    let killed = Claude::Ended(End::Signal(15));
    assert_eq!(
        row(
            &seen(44, Ok(looked(None, 9_000, killed))),
            &Known::default()
        ),
        "     44  1b2c-session  another state directory  orphaned 9 s  claude ended by signal 15"
    );
    assert_eq!(
        row(&seen(45, Err(Unseen::Older)), &known),
        "     45  from an older oso"
    );
}

#[test]
fn why_a_look_found_no_host() {
    let gone = || NotAttached::Unreachable(io::ErrorKind::ConnectionRefused.into());
    assert_eq!(Unseen::of(&gone(), false), None, "gone: left out");
    assert_eq!(Unseen::of(&gone(), true), Some(Unseen::Unreachable));
    for (why, unseen) in [
        (NotAttached::Unproven, Unseen::Unverified),
        (NotAttached::Refused(Refusal::Malformed), Unseen::Older),
        (NotAttached::Refused(Refusal::Version), Unseen::Unspoken),
        (NotAttached::Refused(Refusal::Unverified), Unseen::Refused),
        (NotAttached::Refused(Refusal::Busy), Unseen::Refused),
        (NotAttached::Malformed, Unseen::Silent),
    ] {
        assert_eq!(Unseen::of(&why, true), Some(unseen), "{why:?}");
    }
}
