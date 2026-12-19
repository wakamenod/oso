//! The gate that holds what an attached host's stream read until the app opens it, the
//! asking again of a host another oso has, and which hosts a look says to attach.
//!
//! Must not depend on: a host; the gate, the asking again and the choice alone.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use oso_session_host::attach::NotAttached;
use oso_session_host::wire::{Claude, Looked, Refusal, StateDir};

use super::{Choice, Gate, Why, attach_within, choose};
use crate::sessions::hosts::{Seen, Unseen};
use crate::sessions::stream::Out;

fn ended(status: i32) -> Out {
    Out::Ended {
        status: Some(status),
        stderr: String::new(),
    }
}

fn status(out: &Out) -> Option<i32> {
    match out {
        Out::Ended { status, .. } => *status,
        _ => None,
    }
}

/// What came before the gate opened is handed on then, in order, and what comes after, as it
/// comes.
#[test]
fn the_gate_holds_until_opened_then_hands_on_in_order() {
    let gate = Gate::default();
    let mut deliver = gate.deliver();
    deliver(ended(1));
    deliver(ended(2));
    let outs = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&outs);
    gate.open(Box::new(move |out| into.lock().unwrap().push(status(&out))));
    assert_eq!(*outs.lock().unwrap(), [Some(1), Some(2)]);
    deliver(ended(3));
    assert_eq!(*outs.lock().unwrap(), [Some(1), Some(2), Some(3)]);
}

/// A host another oso has is asked again until it lets this one in, but only within the time
/// given, and no other refusal is asked again (ADR 0312, step 5).
#[test]
fn a_busy_host_is_asked_again_only_within_the_time_given() {
    fn busy<T>() -> Result<T, NotAttached> {
        Err(NotAttached::Refused(Refusal::Busy))
    }
    let mut asked = 0;
    let attached = attach_within(Duration::from_secs(10), || {
        asked += 1;
        if asked < 3 { busy() } else { Ok(asked) }
    });
    assert_eq!(attached.ok(), Some(3));
    let mut asked = 0;
    let attached = attach_within(Duration::ZERO, || {
        asked += 1;
        busy::<()>()
    });
    assert!(matches!(attached, Err(NotAttached::Refused(Refusal::Busy))));
    assert_eq!(asked, 1);
    let mut asked = 0;
    let attached = attach_within(Duration::from_secs(10), || {
        asked += 1;
        Err::<(), _>(NotAttached::Unproven)
    });
    assert!(matches!(attached, Err(NotAttached::Unproven)));
    assert_eq!(asked, 1);
}

const OURS: StateDir = StateDir {
    device: 1,
    inode: 2,
};

fn seen(state_dir: StateDir, session: &str, owner: Option<u32>) -> Seen {
    Seen {
        pid: 40,
        started: None,
        what: Ok(Looked {
            versions: (1, 2),
            session: session.to_owned(),
            state_dir,
            oso: Vec::new(),
            claude: Claude::Running {
                pid: 41,
                started_ns: 1,
            },
            owner,
            orphaned_ms: 0,
        }),
    }
}

#[test]
fn only_an_orphaned_host_of_this_state_directory_and_a_session_stopped_here_is_attached() {
    let stopped = HashSet::from(["a".to_owned()]);
    let theirs = StateDir {
        device: 1,
        inode: 3,
    };
    let none = Duration::ZERO;
    let chosen = |seen: &Seen, busy| choose(seen, OURS, &stopped, busy);
    assert_eq!(
        chosen(&seen(OURS, "a", None), none),
        Choice::Attach(Some("a".to_owned()))
    );
    assert_eq!(chosen(&seen(theirs, "a", None), none), Choice::Skip);
    assert_eq!(
        chosen(&seen(OURS, "b", None), none),
        Choice::Leave(Some("b".to_owned()), Why::NotStopped)
    );
    assert_eq!(
        chosen(&seen(OURS, "a", Some(7)), none),
        Choice::Leave(Some("a".to_owned()), Why::Owned(Some(7)))
    );
    // After a restart, the instance before's connection is on its way to close.
    assert_eq!(
        chosen(&seen(OURS, "a", Some(7)), Duration::from_secs(2)),
        Choice::Attach(Some("a".to_owned()))
    );
}

#[test]
fn a_host_of_version_1_is_attached_as_before_and_one_not_looked_at_is_left() {
    let stopped = HashSet::from(["a".to_owned()]);
    let unseen = |why| Seen {
        pid: 40,
        started: None,
        what: Err(why),
    };
    assert_eq!(
        choose(&unseen(Unseen::Older), OURS, &stopped, Duration::ZERO),
        Choice::Attach(None)
    );
    for why in [
        Unseen::Unreachable,
        Unseen::Unverified,
        Unseen::Replaced,
        Unseen::Unspoken,
    ] {
        assert_eq!(
            choose(&unseen(why), OURS, &stopped, Duration::ZERO),
            Choice::Leave(None, Why::Unseen(why))
        );
    }
}

#[test]
fn a_stopped_sessions_row_names_only_what_is_its_hosts() {
    assert_eq!(
        Why::Owned(None).says(),
        Some("its host runs it for another oso")
    );
    assert_eq!(
        Why::NotAttached.says(),
        Some("its host could not be attached")
    );
    assert_eq!(Why::NotStopped.says(), None);
    assert_eq!(Why::Unseen(Unseen::Older).says(), None);
    for why in [Unseen::Unverified, Unseen::Replaced] {
        let says = "its host could not be verified when oso started";
        assert_eq!(Why::Unseen(why).says(), Some(says));
    }
}

/// What the person's `a` says of a host it did not attach (step 7a).
#[test]
fn a_host_not_attached_by_a_says_why() {
    assert_eq!(Why::Owned(Some(7)).not_attached(), "another oso has it");
    assert_eq!(
        Why::NotStopped.not_attached(),
        "its session is not one stopped here"
    );
    assert_eq!(
        Why::Unseen(Unseen::Unspoken).not_attached(),
        "from a newer oso"
    );
    assert_eq!(Why::NotAttached.not_attached(), "it could not be attached");
}
