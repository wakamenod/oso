//! The hosts' rows and why a look found none: plain values in, text out.
//!
//! Must not depend on: a host or the private directory.

use std::collections::{HashMap, HashSet};
use std::io;

use oso_session_host::attach::NotAttached;
use oso_session_host::wire::{Claude, End, Looked, Refusal, StateDir};

use oso_platform::process;

use super::{Known, Seen, Unseen, row, session_under};
use crate::sessions::identity::SessionId;
use crate::sessions::registry::Entry;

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
        foreign: HashMap::new(),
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
    assert_eq!(
        row(&seen(46, Err(Unseen::Replaced)), &known),
        "     46  unverified: its program was replaced or removed since it started"
    );
}

#[test]
fn why_a_look_found_no_host() {
    let gone = || NotAttached::Unreachable(io::ErrorKind::ConnectionRefused.into());
    assert_eq!(Unseen::of(&gone(), false), None, "gone: left out");
    assert_eq!(Unseen::of(&gone(), true), Some(Unseen::Unreachable));
    for (why, unseen) in [
        (NotAttached::Unproven, Unseen::Unverified),
        (NotAttached::Replaced, Unseen::Replaced),
        (NotAttached::Refused(Refusal::Malformed), Unseen::Older),
        (NotAttached::Refused(Refusal::Version), Unseen::Unspoken),
        (NotAttached::Refused(Refusal::Unverified), Unseen::Refused),
        (NotAttached::Refused(Refusal::Busy), Unseen::Refused),
        (NotAttached::Malformed, Unseen::Silent),
    ] {
        assert_eq!(Unseen::of(&why, true), Some(unseen), "{why:?}");
    }
}

/// Neither is ever signalled, whatever the reason said.
#[test]
fn a_host_whose_file_was_replaced_is_as_little_proven_as_any_other_unverified() {
    for why in [Unseen::Unverified, Unseen::Replaced] {
        assert!(why.unverified() && !why.proven(), "{why:?}");
        let mut seen = seen(47, Err(why));
        seen.started = Some(std::time::SystemTime::now());
        assert_eq!(seen.stoppable(), None, "{why:?}");
    }
    assert!(!Unseen::Unreachable.unverified());
    assert!(!Unseen::Older.unverified() && Unseen::Older.proven());
}

/// This process stands in for the `claude` a registry entry names, under itself and its parent.
#[test]
fn an_unverified_host_is_named_by_the_session_whose_claude_runs_under_it() {
    let this = std::process::id();
    let started = (process::start_time(this).unwrap().unwrap())
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let id = SessionId::from_random([7; 16]);
    let entry = Entry {
        pid: this,
        session_id: Some(id.clone()),
        started_at: Some(u64::try_from(started.as_millis()).unwrap()),
        ..Entry::default()
    };
    let named = Some(id.as_str().to_owned());
    let stopped = HashSet::from([id.as_str().to_owned()]);
    let under = |host, sessions: &_, entry: &Entry| {
        session_under(host, sessions, std::slice::from_ref(entry))
    };
    assert_eq!(under(this, &stopped, &entry), named);
    let parent = std::os::unix::process::parent_id();
    assert_eq!(under(parent, &stopped, &entry), named);
    // Another process, a session not stopped here, or one whose process ID was given again.
    assert_eq!(under(u32::MAX, &stopped, &entry), None);
    assert_eq!(under(this, &HashSet::new(), &entry), None);
    let again = Entry {
        started_at: Some(1),
        ..entry
    };
    assert_eq!(under(this, &stopped, &again), None);
}

/// The host of a newer oso's session (ADR 0341): what runs in it is not called `claude`.
#[test]
fn a_row_says_that_its_sessions_driver_is_not_known() {
    let known = |driver: Option<&str>| Known {
        foreign: HashMap::from([("1b2c-session".to_owned(), driver.map(str::to_owned))]),
        ..Known::default()
    };
    let host = seen(41, Ok(looked(None, 9_000, RUNNING)));
    let row_of = |driver| row(&host, &known(driver));
    let start = "     41  1b2c-session  another state directory  orphaned 9 s  agent running  ";
    assert_eq!(
        row_of(Some("opencode")),
        format!("{start}its driver is not known here (opencode)")
    );
    assert_eq!(row_of(None), format!("{start}its driver is not known here"));
    assert_eq!(known(None).agent(&host), "agent");
    assert_eq!(Known::default().agent(&host), "claude");
    assert_eq!(known(None).agent(&seen(41, Err(Unseen::Older))), "claude");
}
