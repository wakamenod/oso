//! A request caught as the channel stops for `oso-restart` (ADR 0281): told it did not run if
//! it was read but not handed on, and nothing for another stop.
//!
//! Must not depend on: `app` or a window.

use std::io::BufRead;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;

use super::Running;
use crate::channel::wire::response_result;

/// Two requests, the second read while the UI holds the first: the channel then stops, for a
/// restart if `restart`, before the second is handed on. What the client reads after the
/// first's reply.
fn second_as_the_channel_stops(restart: bool) -> String {
    let running = Running::new();
    let mut client = running.connect();
    client.send("version", None);
    running.answer(true);
    client.reply().unwrap();
    client.send("state", None);
    let first = running.next();
    client.send("state", None);
    // The reader takes the second line while the first waits for the UI.
    std::thread::sleep(Duration::from_millis(300));
    running.shared.restarting.store(restart, Ordering::Release);
    running.shared.stop.store(true, Ordering::Release);
    first
        .reply
        .unwrap()
        .send(Ok(json!({ "version": 1 })))
        .unwrap();
    assert_eq!(
        client.reply().unwrap()["version"],
        1,
        "the first is answered"
    );
    let mut line = String::new();
    client.reader.read_line(&mut line).unwrap();
    line
}

#[test]
fn a_request_not_handed_on_as_the_channel_stops_for_a_restart_is_told_it_did_not_run() {
    let line = second_as_the_channel_stops(true);
    assert_eq!(
        response_result(&line).unwrap_err(),
        crate::channel::wire::RESTARTING
    );
    // Any other stop closes the connection with no word, as before.
    assert_eq!(second_as_the_channel_stops(false), "");
}
