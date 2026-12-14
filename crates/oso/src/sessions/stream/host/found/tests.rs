//! The gate that holds what an attached host's stream read until the app opens it, and the
//! asking again of a host another oso has.
//!
//! Must not depend on: a host; the gate and the asking again alone.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use oso_session_host::attach::NotAttached;
use oso_session_host::wire::Refusal;

use super::{Gate, attach_within};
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
