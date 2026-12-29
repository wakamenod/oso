//! A hosted session's bridge making its connection to the channel again by itself (ADR 0121),
//! against a stand-in channel whose connections end when the test says.
//!
//! Must not depend on: a socket or a running oso.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::{Bridge, Connect, Failed, Link};
use super::{call, response, text};
use crate::channel::protocol::PROTOCOL_VERSION;
use crate::channel::wire::TOO_MANY;

/// The stand-in channel: the instance that answers, what each connection was told of it and what
/// refuses the next ones.
#[derive(Default)]
struct Oso {
    pid: Cell<u32>,
    versions: RefCell<Vec<Value>>,
    refusals: RefCell<Vec<&'static str>>,
    calls: Cell<usize>,
    /// oso has ended each connection by the time the bridge asks to hear of it.
    over: Cell<bool>,
}

struct To(Rc<Oso>);

impl Link for To {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, Failed> {
        if method != "version" {
            self.0.calls.set(self.0.calls.get() + 1);
            return Ok(json!({}));
        }
        self.0.versions.borrow_mut().push(params);
        match self.0.refusals.borrow_mut().pop() {
            Some(why) => Err(Failed::Refused(why.into())),
            None => Ok(json!({ "protocol": PROTOCOL_VERSION, "pid": self.0.pid.get() })),
        }
    }

    fn on_end(&mut self, _told: Box<dyn FnOnce() + Send>) -> bool {
        self.0.over.get()
    }
}

/// A bridge of `session` started by instance 1; an instance took over once `oso.pid` is another.
fn bridge(oso: &Rc<Oso>, session: Option<&str>) -> Bridge {
    oso.pid.set(1);
    let (connects, follows) = (Rc::clone(oso), Rc::clone(oso));
    let connect: Connect =
        Box::new(move || Ok(Box::new(To(Rc::clone(&connects))) as Box<dyn Link>));
    Bridge::new(connect)
        .for_session(session.map(Into::into))
        .connecting_again(Box::new(move |was| Some(follows.pid.get()) != was))
}

/// Every look that is to come, the clock moved to each.
fn let_it_look(bridge: &mut Bridge) {
    let mut now = Instant::now();
    while let Some(due) = bridge.again.due_in(now) {
        now += due;
        bridge.connect_again(now);
    }
}

fn initialize(bridge: &mut Bridge) {
    response(
        bridge,
        &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
    );
}

#[test]
fn a_session_is_connected_again_after_a_restart_with_no_call() {
    let oso: Rc<Oso> = Rc::default();
    let mut bridge = bridge(&oso, Some("id-1"));
    initialize(&mut bridge);
    oso.pid.set(2);
    bridge.connection_ended(1, Instant::now());
    assert!(bridge.channel.link.is_none());
    let_it_look(&mut bridge);
    let early = json!({ "session": "id-1", "early": true });
    assert_eq!(*oso.versions.borrow(), [early.clone(), early]);
    assert_eq!(bridge.connected_to, Some(2));
    response(&mut bridge, &call("state", &json!({})));
    assert_eq!(oso.versions.borrow().len(), 2, "that one serves the call");
}

#[test]
fn a_channel_the_person_stopped_is_left_alone() {
    let oso: Rc<Oso> = Rc::default();
    let mut bridge = bridge(&oso, Some("id-1"));
    initialize(&mut bridge);
    bridge.connection_ended(1, Instant::now());
    let_it_look(&mut bridge);
    assert_eq!(oso.versions.borrow().len(), 1, "the same instance runs");
}

#[test]
fn an_end_heard_late_takes_no_newer_connection_away() {
    let oso: Rc<Oso> = Rc::default();
    let mut bridge = bridge(&oso, Some("id-1"));
    initialize(&mut bridge);
    // A call found the connection broken and made another before the end was heard.
    bridge.channel.link = None;
    response(&mut bridge, &call("state", &json!({})));
    bridge.connection_ended(1, Instant::now());
    assert!(bridge.channel.link.is_some());
    assert_eq!(bridge.again.due_in(Instant::now()), None);
}

#[test]
fn a_call_during_the_tries_connects_at_once_and_ends_them() {
    let oso: Rc<Oso> = Rc::default();
    let mut bridge = bridge(&oso, Some("id-1"));
    initialize(&mut bridge);
    oso.pid.set(2);
    bridge.connection_ended(1, Instant::now());
    response(&mut bridge, &call("state", &json!({})));
    assert_eq!(oso.versions.borrow().len(), 2);
    let_it_look(&mut bridge);
    assert_eq!(oso.versions.borrow().len(), 2, "no try after it");
}

#[test]
fn a_bridge_of_no_session_waits_for_a_call() {
    let oso: Rc<Oso> = Rc::default();
    let mut bridge = bridge(&oso, None);
    response(&mut bridge, &call("state", &json!({})));
    oso.pid.set(2);
    bridge.connection_ended(1, Instant::now());
    let_it_look(&mut bridge);
    assert_eq!(oso.versions.borrow().len(), 1);
}

#[test]
fn a_call_turned_away_for_the_crowd_is_sent_again_and_then_told_so() {
    let oso: Rc<Oso> = Rc::default();
    let mut bridge = bridge(&oso, Some("id-1"));
    oso.refusals.borrow_mut().extend([TOO_MANY, TOO_MANY]);
    let answered = response(&mut bridge, &call("state", &json!({})));
    assert_ne!(answered["result"]["isError"], true, "{answered}");
    assert_eq!((oso.versions.borrow().len(), oso.calls.get()), (3, 1));
    // A crowd that stays is said, in oso's words.
    bridge.channel.link = None;
    oso.refusals.borrow_mut().extend([TOO_MANY; 1000]);
    let started = Instant::now();
    let answered = response(&mut bridge, &call("state", &json!({})));
    assert_eq!(text(&answered), TOO_MANY);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(oso.calls.get(), 1);
}

#[test]
fn a_connection_over_as_it_is_made_begins_the_tries_at_once() {
    let oso: Rc<Oso> = Rc::default();
    let mut bridge = bridge(&oso, Some("id-1"));
    let (inputs, heard) = mpsc::sync_channel(1);
    bridge.inputs = Some(inputs);
    oso.over.set(true);
    initialize(&mut bridge);
    assert!(bridge.channel.link.is_none());
    assert!(bridge.again.due_in(Instant::now()).is_some());
    assert!(
        heard.try_recv().is_err(),
        "nothing waits among the requests"
    );
    oso.over.set(false);
    oso.pid.set(2);
    let_it_look(&mut bridge);
    assert_eq!(bridge.connected_to, Some(2));
}
