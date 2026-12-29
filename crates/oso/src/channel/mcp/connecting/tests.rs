//! A link over a socket pair: its cut, which oso reads at once and which ends the call waiting
//! while oso still holds its end open, and who is told of its end.
//!
//! Must not depend on: a running oso; the test plays oso on the pair's other end.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::control::ControlStream;
use serde_json::json;

use super::super::{Bridge, Connect, Failed, Link};
use super::{LOOK_AGAIN, SocketLink};
use crate::channel::mcp::stdin::Input;
use crate::channel::protocol::PROTOCOL_VERSION;

/// Long enough for a thread's turn under load.
const PATIENCE: Duration = Duration::from_secs(10);

#[test]
fn a_cut_ends_the_call_and_oso_reads_the_end() {
    let (ours, oso) = ControlStream::pair().unwrap();
    let mut link = SocketLink::over(ours).unwrap();
    let close = link.closer().unwrap();
    let call = thread::spawn(move || link.call("ping", json!({})).map_err(|e| e.message()));
    let mut oso = BufReader::new(oso);
    let mut request = String::new();
    oso.read_line(&mut request).unwrap();
    assert!(request.contains("\"ping\""), "{request}");

    let cut = Instant::now();
    close();
    let mut rest = Vec::new();
    assert_eq!(oso.read_to_end(&mut rest).unwrap(), 0, "oso reads the end");
    let ended = call.join().unwrap();
    assert!(ended.is_err(), "{ended:?}");
    // Not at the reading thread's next look, though oso's end is still open.
    assert!(cut.elapsed() < LOOK_AGAIN, "{:?}", cut.elapsed());
    drop(oso);
}

/// A link over a pair whose other end the test plays, and what is told of its end.
fn told() -> (SocketLink, ControlStream, mpsc::Receiver<()>) {
    let (ours, oso) = ControlStream::pair().unwrap();
    let mut link = SocketLink::over(ours).unwrap();
    let (tell, told) = mpsc::channel();
    assert!(!link.on_end(Box::new(move || tell.send(()).unwrap())));
    (link, oso, told)
}

#[test]
fn osos_end_is_told_between_calls_and_the_next_request_never_reached_it() {
    let (mut link, oso, told) = told();
    drop(oso);
    told.recv_timeout(PATIENCE).expect("the end was told");
    let next = link.call("ping", json!({}));
    assert!(matches!(next, Err(Failed::Unreached(_))), "{next:?}");
    // One who asks later hears that it is over.
    assert!(link.on_end(Box::new(|| unreachable!("over already"))));
}

#[test]
fn an_end_this_side_made_is_not_told_and_oso_reads_it() {
    let (link, mut oso, told) = told();
    drop(link);
    let mut rest = Vec::new();
    assert_eq!(oso.read_to_end(&mut rest).unwrap(), 0, "oso reads the end");
    drop(oso);
    // The reading thread drops what it would tell once it ended.
    assert_eq!(
        told.recv_timeout(PATIENCE),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

/// oso turns a connection away as it accepts it, before it reads a request, and hangs up.
#[test]
fn what_oso_said_before_the_request_is_why_it_did_not_run() {
    let refusal = r#"{"id":null,"error":{"message":"too many connections this minute"}}"#;
    let refused = |link: &mut SocketLink| {
        let next = link.call("version", json!({}));
        assert!(
            matches!(&next, Err(Failed::Refused(why)) if why == "too many connections this minute"),
            "{next:?}"
        );
    };
    // Read before the call: the thread hands it over, and then waits to hand over the end.
    let (mut link, mut oso, _told) = told();
    writeln!(oso, "{refusal}").unwrap();
    drop(oso);
    thread::sleep(Duration::from_millis(50));
    refused(&mut link);
    // At any other moment too: the request may be written, or not.
    for _ in 0..50 {
        let (ours, mut oso) = ControlStream::pair().unwrap();
        let mut link = SocketLink::over(ours).unwrap();
        let turns_away = thread::spawn(move || writeln!(oso, "{refusal}"));
        refused(&mut link);
        turns_away.join().unwrap().unwrap();
    }
}

/// The call that takes the end drops its link, which ends the reading from this side too: who
/// ended it is settled before the call has it.
#[test]
fn osos_end_is_settled_before_the_call_waiting_hears_it() {
    let (mut link, oso, told) = told();
    let end = Arc::clone(&link.end);
    let (say, ended) = mpsc::channel();
    let call = thread::spawn(move || {
        let answer = link.call("ping", json!({}));
        // Said before the drop, which waits for the same lock.
        say.send(matches!(answer, Err(Failed::Unknown(_)))).unwrap();
        drop(link);
    });
    let mut oso = BufReader::new(oso);
    oso.read_line(&mut String::new()).unwrap();
    // While nobody can settle it, the call hears nothing.
    let held = end.lock().unwrap();
    drop(oso);
    assert_eq!(
        ended.recv_timeout(Duration::from_millis(300)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    drop(held);
    assert_eq!(ended.recv_timeout(PATIENCE), Ok(true));
    told.recv_timeout(PATIENCE).expect("the end was told");
    call.join().unwrap();
}

/// A bridge whose connections reach an oso that answers `version`, then `more` lines, and hangs
/// up; another instance took over.
fn hangs_up_after(more: usize) -> Bridge {
    let connect: Connect = Box::new(move || {
        let (ours, oso) = ControlStream::pair().unwrap();
        thread::spawn(move || {
            let mut oso = BufReader::new(oso);
            oso.read_line(&mut String::new()).unwrap();
            let version = json!({ "result": { "protocol": PROTOCOL_VERSION, "pid": 1 } });
            writeln!(oso.get_mut(), "{version}").unwrap();
            for _ in 0..more {
                oso.read_line(&mut String::new()).unwrap();
            }
        });
        Ok(Box::new(SocketLink::over(ours).unwrap()) as Box<dyn Link>)
    });
    Bridge::new(connect)
        .for_session(Some("id-1".into()))
        .connecting_again(Box::new(|_| true))
}

#[test]
fn an_end_under_a_waiting_call_begins_the_tries() {
    for _ in 0..20 {
        let mut bridge = hangs_up_after(1);
        let (inputs, heard) = mpsc::sync_channel(1);
        bridge.inputs = Some(inputs);
        let call = json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "state", "arguments": {} }
        });
        let answer = bridge.respond(&call.to_string()).unwrap();
        assert!(answer.to_string().contains("outcome unknown"), "{answer}");
        let Ok(Input::Ended(number)) = heard.recv_timeout(PATIENCE) else {
            panic!("the end was not told");
        };
        let now = Instant::now();
        bridge.connection_ended(number, now);
        assert!(bridge.again.due_in(now).is_some());
    }
}

/// The bridge's own thread alone empties the queue, so it may not wait for room there.
#[test]
fn an_end_as_it_connects_does_not_wait_for_room_among_the_requests() {
    let (say, done) = mpsc::channel();
    thread::spawn(move || {
        for _ in 0..50 {
            let mut bridge = hangs_up_after(0);
            let (inputs, _full) = mpsc::sync_channel(1);
            inputs.send(Input::TooLong).unwrap();
            bridge.inputs = Some(inputs);
            bridge.connect_early(super::super::Which::Channel);
        }
        say.send(()).unwrap();
    });
    done.recv_timeout(PATIENCE).expect("no connection waited");
}
