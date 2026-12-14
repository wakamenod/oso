//! The gate that holds what an attached host's stream read until the app opens it.
//!
//! Must not depend on: a host; the gate alone.

use std::sync::{Arc, Mutex};

use super::Gate;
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
