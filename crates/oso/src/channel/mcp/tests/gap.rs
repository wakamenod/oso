//! Calls caught in `oso-restart`'s gap (ADR 0281, section 5), against a channel whose
//! connections and calls go as each test scripts them.
//!
//! Must not depend on: a socket or a running oso.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::gap::{HOLD_FOR, NOT_EXECUTED, RESTARTING, UNKNOWN};
use super::super::stdin::Interrupt;
use super::super::{Bridge, Connect, Failed, Link};
use super::{call, response, text};

/// How each connection attempt and each call goes, in order, and what happened.
#[derive(Default)]
struct Script {
    /// Each connection attempt: `false` fails, as when no socket listens. Past the end, they
    /// succeed.
    connects: VecDeque<bool>,
    /// Each tool call's result. Past the end, they succeed.
    calls: VecDeque<Result<Value, Failed>>,
    /// How many connections were tried, and how many tool calls reached a connection.
    tried: usize,
    called: usize,
    /// Asked on each connection attempt, to cancel the call in flight from there.
    on_connect: Option<Box<dyn FnMut(usize)>>,
}

struct Scripted(Rc<RefCell<Script>>);

impl Link for Scripted {
    fn call(&mut self, method: &str, _: Value) -> Result<Value, Failed> {
        if method == "version" {
            return Ok(json!({ "protocol": crate::channel::protocol::PROTOCOL_VERSION }));
        }
        let mut script = self.0.borrow_mut();
        script.called += 1;
        script
            .calls
            .pop_front()
            .unwrap_or_else(|| Ok(json!({ "ok": true })))
    }
}

/// A bridge over `script`, which a restart is likely to have caught if `likely`.
fn bridge(script: &Rc<RefCell<Script>>, likely: bool) -> Bridge {
    let script = Rc::clone(script);
    let connect: Connect = Box::new(move || {
        let tried = {
            let mut s = script.borrow_mut();
            s.tried += 1;
            s.tried
        };
        let hook = script.borrow_mut().on_connect.take();
        if let Some(mut hook) = hook {
            hook(tried);
            script.borrow_mut().on_connect = Some(hook);
        }
        match script.borrow_mut().connects.pop_front() {
            Some(false) => Err("no oso instance has the agent channel on".into()),
            _ => Ok(Box::new(Scripted(Rc::clone(&script))) as Box<dyn Link>),
        }
    });
    Bridge::new(connect).holding_with(Box::new(move || likely))
}

fn is_error(answered: &Value) -> bool {
    answered["result"]["isError"] == true
}

#[test]
fn a_call_sent_with_no_response_is_unknown_and_never_sent_again() {
    let script: Rc<RefCell<Script>> = Rc::default();
    script.borrow_mut().calls = VecDeque::from([Err(Failed::Unknown("eof".into()))]);
    let mut bridge = bridge(&script, true);
    let answered = response(&mut bridge, &call("state", &json!({})));
    assert!(is_error(&answered));
    assert_eq!(text(&answered), UNKNOWN);
    assert_eq!(script.borrow().called, 1, "not sent again");
}

#[test]
fn a_call_that_could_not_reach_oso_is_held_until_the_new_instance_takes_it() {
    let script: Rc<RefCell<Script>> = Rc::default();
    let mut bridge = bridge(&script, true);
    response(&mut bridge, &call("state", &json!({})));
    // The connection breaks under the next call's write, and the next two connections fail.
    {
        let mut s = script.borrow_mut();
        s.calls = VecDeque::from([Err(Failed::Unreached("broken pipe".into()))]);
        s.connects = VecDeque::from([false, false]);
    }
    let answered = response(&mut bridge, &call("state", &json!({})));
    assert!(!is_error(&answered), "{answered}");
    let s = script.borrow();
    assert_eq!(
        s.tried, 4,
        "the first connection, two refused, and the one that took it"
    );
    assert_eq!(
        s.called, 3,
        "the call before, the one that broke, and the one that ran"
    );
}

#[test]
fn a_call_oso_refused_as_restarting_is_held_too() {
    let script: Rc<RefCell<Script>> = Rc::default();
    let mut bridge = bridge(&script, true);
    response(&mut bridge, &call("state", &json!({})));
    script.borrow_mut().calls = VecDeque::from([Err(Failed::Refused(RESTARTING.into()))]);
    let answered = response(&mut bridge, &call("state", &json!({})));
    assert!(!is_error(&answered), "{answered}");
    assert_eq!(script.borrow().tried, 2, "connected again for it");
}

#[test]
fn a_held_call_that_never_reaches_oso_is_not_executed_and_the_next_fails_at_once() {
    let script: Rc<RefCell<Script>> = Rc::default();
    let mut bridge = bridge(&script, true);
    response(&mut bridge, &call("state", &json!({})));
    {
        let mut s = script.borrow_mut();
        s.calls = VecDeque::from([Err(Failed::Unreached("broken pipe".into()))]);
        s.connects = VecDeque::from([false; 1000]);
    }
    let started = Instant::now();
    let answered = response(&mut bridge, &call("state", &json!({})));
    assert!(started.elapsed() >= HOLD_FOR, "held for the whole hold");
    assert!(is_error(&answered));
    assert_eq!(text(&answered), NOT_EXECUTED);
    let started = Instant::now();
    let answered = response(&mut bridge, &call("state", &json!({})));
    assert!(started.elapsed() < HOLD_FOR / 2, "not held again");
    assert_eq!(
        text(&answered),
        "no oso instance has the agent channel on",
        "today's word"
    );
}

#[test]
fn a_bridge_that_never_connected_or_sees_no_restart_is_not_held() {
    // Never connected: no connection broke.
    let script: Rc<RefCell<Script>> = Rc::default();
    script.borrow_mut().connects = VecDeque::from([false, false]);
    let mut never = bridge(&script, true);
    let answered = response(&mut never, &call("state", &json!({})));
    assert_eq!(text(&answered), "no oso instance has the agent channel on");
    assert_eq!(script.borrow().tried, 1);
    // Connected, but no restart is likely: the person turned the channel off.
    let script: Rc<RefCell<Script>> = Rc::default();
    let mut off = bridge(&script, false);
    response(&mut off, &call("state", &json!({})));
    {
        let mut s = script.borrow_mut();
        s.calls = VecDeque::from([Err(Failed::Unreached("broken pipe".into()))]);
        s.connects = VecDeque::from([false]);
    }
    let started = Instant::now();
    let answered = response(&mut off, &call("state", &json!({})));
    assert!(is_error(&answered));
    assert_eq!(text(&answered), "broken pipe");
    assert!(
        started.elapsed() < Duration::from_millis(100),
        "failed at once"
    );
}

#[test]
fn the_agent_can_cancel_a_held_call() {
    let script: Rc<RefCell<Script>> = Rc::default();
    let mut bridge = bridge(&script, true);
    response(&mut bridge, &call("state", &json!({})));
    let interrupt: Arc<Interrupt> = Arc::clone(&bridge.interrupt);
    {
        let mut s = script.borrow_mut();
        s.calls = VecDeque::from([Err(Failed::Unreached("broken pipe".into()))]);
        s.connects = VecDeque::from([false; 1000]);
        // The agent cancels the call (id 7) on the third connection attempt of the hold.
        s.on_connect = Some(Box::new(move |tried| {
            if tried == 4 {
                interrupt.cancel(json!(7));
            }
        }));
    }
    let started = Instant::now();
    let answered = bridge.respond(&call("state", &json!({})).to_string());
    assert!(answered.is_none(), "a cancelled call gets no response");
    assert!(started.elapsed() < HOLD_FOR, "the hold ended at the cancel");
}
