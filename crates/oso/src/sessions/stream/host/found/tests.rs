//! The gate that holds what an attached host's stream read until the app opens it, the
//! asking again of a host another oso has, and which hosts a look says to attach.
//!
//! Must not depend on: a host; the gate, the asking again and the choice alone, and a hello
//! played here.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use oso_platform::control::ControlStream;
use oso_session_host::attach::{Attached, NotAttached};
use oso_session_host::wire::{
    self, Claude, End, FromHost, Hello, Kind, Line, Refusal, StateDir, ToHost, read_frame,
    write_frame,
};

use super::{
    Choice, Gate, Looked, Taken, Unfinished, Why, attach_within, choose, taken, wait_gone_within,
};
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
        what: Ok(wire::Looked {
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

/// A host whose blob names a driver this oso does not know is let go with nothing said to it,
/// whether its process runs or ended: its line and its end are not acked (ADR 0341). One of
/// Claude's that ended is told, its line acked.
#[test]
fn a_host_of_a_driver_not_known_is_let_go_with_nothing_acked() {
    // No process has this ID, so that nothing here can reach one.
    const NONE: u32 = i32::MAX.unsigned_abs();
    let sessions = HashSet::from(["a".to_owned()]);
    let taken_of = |blob: &str, claude| {
        let (ours, mut host) = ControlStream::pair().unwrap();
        let line = FromHost::Line(Line {
            seq: 1,
            kind: Kind::Out,
            bytes: b"{}".to_vec(),
        });
        write_frame(&mut host, &line.to_bytes()).unwrap();
        host.shutdown_write();
        let hello = Hello {
            versions: (1, 2),
            session: "a".to_owned(),
            claude,
            blob: blob.as_bytes().to_vec(),
            floor: 1,
            pins: Vec::new(),
            orphaned_ms: 5,
        };
        let attached = Attached {
            pid: NONE,
            hello,
            connection: ours,
        };
        let taken = taken(attached, &sessions);
        (host.set_read_timeout(Some(Duration::from_secs(10)))).unwrap();
        // Let go with the line above unread, the host's end is reset on Linux and ends elsewhere.
        // An ack would be read before either.
        let said = match read_frame(&mut host) {
            Err(e) if e.kind() == ErrorKind::ConnectionReset => None,
            read => read.unwrap(),
        };
        (taken, said.map(|body| ToHost::from_body(&body).unwrap()))
    };
    let ended = Claude::Ended(End::Code(0));
    let running = Claude::Running {
        pid: NONE,
        started_ns: 1,
    };
    for claude in [running, ended] {
        for driver in [r#""unknown""#, "3"] {
            let blob = format!(r#"{{"v":1,"session":{{"id":"a","driver":{driver}}}}}"#);
            let (taken, said) = taken_of(&blob, claude);
            let Err(Taken::Not(session, why)) = taken else {
                panic!("taken: {blob}");
            };
            assert_eq!((session.as_deref(), why), (Some("a"), Why::Driver));
            assert_eq!(said, None, "let go in silence");
        }
    }
    let (claude, opencode) = (
        r#"{"v":1,"session":{"driver":"claude"}}"#,
        r#"{"v":1,"session":{"driver":"opencode"}}"#,
    );
    for blob in [claude, opencode, r#"{"v":1}"#, ""] {
        let (taken, said) = taken_of(blob, ended);
        assert!(matches!(taken, Ok(Looked::Ended { .. })), "{blob}");
        assert_eq!(said, Some(ToHost::Ack(1)), "{blob}");
    }
    assert_eq!(
        Why::Driver.not_attached(),
        "this oso does not know its driver"
    );
}

/// An opencode that was still starting is ended through its host, and what the oso before kept in the host
/// comes with it, its first message too, with whether the log shows that one went.
#[test]
fn an_opencode_that_was_still_starting_is_ended_and_said() {
    let greeting = r#"{"id":1,"method":"initialize","params":{}}"#;
    let blob = br#"{"v":1,"session":{"id":"a","driver":"opencode"},"first":"hello"}"#;
    let mut process = crate::sessions::stream::host::tests::stand_in();
    let (ours, mut host) = ControlStream::pair().unwrap();
    let line = FromHost::Line(Line {
        seq: 1,
        kind: Kind::In,
        bytes: greeting.into(),
    });
    write_frame(&mut host, &line.to_bytes()).unwrap();
    host.shutdown_write();
    let attached = Attached {
        pid: process.id(),
        hello: Hello {
            versions: (1, 2),
            session: "a".to_owned(),
            // This process, which started at another time.
            claude: Claude::Running {
                pid: std::process::id(),
                started_ns: 1,
            },
            blob: blob.to_vec(),
            floor: 1,
            pins: Vec::new(),
            orphaned_ms: 5,
        },
        connection: ours,
    };
    let taken = taken(attached, &HashSet::from(["a".to_owned()]));
    let Ok(Looked::Unfinished(unfinished)) = taken else {
        let _ = process.kill();
        panic!("{:?}", taken.is_ok());
    };
    assert_eq!(unfinished.session, "a");
    assert_eq!(unfinished.blob, blob);
    assert!(!unfinished.prompted);
    assert!(unfinished.never_opened);
    assert_eq!(unfinished.pid, std::process::id());
    // Its host was told to end; else this waits for its whole minute.
    let began = std::time::Instant::now();
    let _ = process.wait();
    assert!(began.elapsed() < Duration::from_secs(30));
}

/// Those told to end are waited for together, for one limit over all, and one that has gone for none of it.
#[test]
fn those_told_to_end_are_waited_for_once() {
    let own = std::process::id();
    let runs = oso_platform::process::start_time(own).unwrap().unwrap();
    let ending = |started| Unfinished {
        session: "a".to_owned(),
        pid: own,
        started,
        blob: Vec::new(),
        prompted: false,
        conversation: None,
        never_opened: false,
    };
    // This process as one started at another time has gone.
    let gone = ending(std::time::UNIX_EPOCH);
    let limit = Duration::from_millis(200);
    let took = |ending: &[Unfinished], limit| {
        let began = std::time::Instant::now();
        wait_gone_within(ending, limit);
        began.elapsed()
    };
    assert!(took(&[gone.clone(), gone.clone()], Duration::from_secs(60)) < Duration::from_secs(30));
    let many = vec![ending(runs); 50];
    let waited = took(&many, limit);
    assert!(waited >= limit && waited < limit * 25, "{waited:?}");
}
