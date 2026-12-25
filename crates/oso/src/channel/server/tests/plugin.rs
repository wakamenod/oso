//! oso's plugin on the sessions' socket (ADR 0341, section 10), against a stand-in UI.
//!
//! Must not depend on: `app` or a window; the stand-in answers in their place.

use std::io::{BufRead as _, Read as _, Write as _};
use std::sync::mpsc;
use std::time::Duration;

use oso_platform::control::Socket;
use serde_json::json;

use super::super::plugin::MAX_LINES;
use super::super::{Event, Say};
use super::{Client, Running};
use crate::channel::server::Shared;
use crate::channel::wire::MAX_LINE;

const HELLO: &str = r#"{"oso":1,"hook":true,"running":[]}"#;
fn send(client: &mut Client, line: &str) {
    writeln!(client.stream, "{line}").unwrap();
}

/// A plugin the UI took, and what the UI says to it with.
fn taken(running: &Running) -> (Client, Say) {
    let mut client = running.connect();
    send(&mut client, HELLO);
    let request = running.next();
    let Event::Plugin { first, say, .. } = request.event else {
        panic!("not a plugin: {:?}", request.event);
    };
    assert_eq!(first, HELLO);
    request.reply.unwrap().send(Ok(json!(true))).unwrap();
    (client, say)
}

fn is_gone(running: &Running) -> bool {
    matches!(running.next().event, Event::Gone)
}

#[test]
fn a_plugin_that_is_taken_is_heard_and_spoken_to() {
    let running = Running::sessions();
    let (mut client, say) = taken(&running);
    send(&mut client, "one");
    send(&mut client, "two");
    for expected in ["one", "two"] {
        let event = running.next().event;
        assert!(matches!(&event, Event::PluginLine(line) if line == expected));
    }
    assert!(say.say("{\"interrupt\":\"ses_a\"}\n".to_owned()));
    let mut line = String::new();
    client.reader.read_line(&mut line).unwrap();
    assert_eq!(
        line, "{\"interrupt\":\"ses_a\"}\n",
        "and no answer to a line"
    );
    drop(say);
    line.clear();
    assert_eq!(
        client.reader.read_to_string(&mut line).unwrap(),
        0,
        "closed"
    );
    assert!(is_gone(&running));
}

/// oso's exit tells the plugin to stop its turns once the event loop ended, when no line reaches the UI
/// any more: one that comes then does not close the connection.
#[test]
fn a_line_that_the_ui_no_longer_takes_leaves_the_connection_open_for_its_last_word() {
    let (refused, lines) = mpsc::channel();
    let running = Running::on(Socket::Session, Shared::sessions(7), move |request, _| {
        let line = matches!(request.event, Event::PluginLine(_));
        if line {
            refused.send(()).unwrap();
        }
        !line
    });
    let (mut client, say) = taken(&running);
    for line in ["one", "two"] {
        send(&mut client, line);
        (lines.recv_timeout(Duration::from_secs(5))).expect("the line is read");
    }
    assert!(say.say("stop\n".to_owned()));
    let mut word = String::new();
    client.reader.read_line(&mut word).unwrap();
    assert_eq!(word, "stop\n");
}

#[test]
fn the_ui_hears_that_a_plugin_went() {
    let running = Running::sessions();
    let (client, _say) = taken(&running);
    drop(client);
    assert!(is_gone(&running));
}

/// The UI may still take it, with nothing behind it: it must hear of the end after that.
#[test]
fn the_ui_hears_that_a_plugin_went_that_it_answers_too_late() {
    let running = Running::sessions();
    let mut client = running.connect();
    send(&mut client, HELLO);
    let request = running.next();
    assert!(matches!(request.event, Event::Plugin { .. }), "{request:?}");
    let mut said = String::new();
    assert_eq!(client.reader.read_to_string(&mut said).unwrap(), 0);
    // Nobody waits for this any more.
    let _ = request.reply.unwrap().send(Ok(json!(true)));
    assert!(is_gone(&running));
}

#[test]
fn a_plugin_that_is_refused_is_closed_with_no_word() {
    let running = Running::sessions();
    for reply in [Ok(json!(false)), Err("no".to_owned())] {
        let mut client = running.connect();
        send(&mut client, HELLO);
        send(&mut client, "more");
        running.next().reply.unwrap().send(reply).unwrap();
        let mut said = String::new();
        // The unread line may turn the end into a reset.
        let _ = client.reader.read_to_string(&mut said);
        assert_eq!(said, "");
        assert!(is_gone(&running), "which finds nothing to end");
    }
    let quiet = running.events.recv_timeout(Duration::from_millis(100));
    assert!(quiet.is_err(), "{quiet:?}");
}

#[test]
fn a_flood_of_lines_ends_the_connection() {
    let running = Running::sessions();
    let (mut client, _say) = taken(&running);
    for _ in 0..=MAX_LINES {
        send(&mut client, "x");
    }
    for _ in 0..MAX_LINES {
        assert!(matches!(running.next().event, Event::PluginLine(_)));
    }
    assert!(matches!(running.next().event, Event::PluginFlood));
    assert!(is_gone(&running));
}

/// The UI is told, as the plugin would connect again after a mere close.
#[test]
fn a_line_too_long_is_told_as_none_of_the_plugins_and_ends_the_connection() {
    let running = Running::sessions();
    let (mut client, _say) = taken(&running);
    // The end of it may find the connection closed.
    let _ = writeln!(client.stream, "{}", "x".repeat(MAX_LINE + 2));
    let event = running.next().event;
    assert!(matches!(&event, Event::PluginLine(line) if line.is_empty()));
    assert!(is_gone(&running));
}

#[test]
fn the_agent_channel_takes_no_plugin() {
    let running = Running::new();
    let mut client = running.connect();
    send(&mut client, HELLO);
    // It is a bad request there, which asks the person as any first request does.
    let request = running.next();
    assert!(matches!(request.event, Event::Asks { .. }), "{request:?}");
}
