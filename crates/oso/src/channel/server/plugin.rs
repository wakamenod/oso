//! A connection of oso's plugin in an agent's own process (ADR 0341, section 10), on the sessions'
//! socket alone: its first line told apart from a bridge's, its lines handed to the UI thread as
//! they come, and what oso says to it.
//!
//! Must not depend on: what its lines mean, which the UI thread reads, or editor state.
//!
//! - A bridge's first line is a request, which has a `method`. The plugin's has `oso` and none.
//! - The UI thread says whether the process is a session's. Nothing else of it is read before.
//! - No line of it is answered. What oso says is written on a thread of its own, so that a plugin
//!   that does not read holds nobody up, and the UI closes the connection by dropping [`Say`].
//! - Lines go on being read once the UI takes none, as while oso exits: its last word to the plugin, to stop
//!   its turns, goes on this same connection after that.

use std::collections::VecDeque;
use std::io::{self, Write as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::control::{ControlStream, Peer};
use serde_json::Value;

use super::admitting::{above, parent_started, started};
use super::{Connection, Event, Line, Request, Shared};

/// The most lines of one connection in [`FLOOD_IN`]: some 650 turns that begin and end.
#[cfg(not(test))]
pub(super) const MAX_LINES: usize = 2000;
/// The most lines of one connection in a test, which writes each.
#[cfg(test)]
pub(super) const MAX_LINES: usize = 50;
const FLOOD_IN: Duration = Duration::from_secs(10);
/// How long the UI has to say whether it takes a plugin.
#[cfg(not(test))]
const ANSWER: Duration = super::REPLY_TIMEOUT;
#[cfg(test)]
const ANSWER: Duration = Duration::from_secs(2);
/// How many lines of oso's may wait to be written.
const WAITING: usize = 16;

/// What oso says to one plugin. Dropping it closes the connection.
#[derive(Debug)]
pub struct Say(mpsc::SyncSender<String>);

impl Say {
    /// One with what it is given to say, for a test.
    #[cfg(test)]
    pub fn heard() -> (Self, mpsc::Receiver<String>) {
        let (say, said) = mpsc::sync_channel(WAITING);
        (Self(say), said)
    }

    /// Has `line`, with its end, written; `false` when the connection went or does not read.
    pub fn say(&self, line: String) -> bool {
        self.0.try_send(line).is_ok()
    }
}

/// Whether `first`, a connection's first line, is meant as the plugin's.
pub(super) fn is_plugins(first: &str) -> bool {
    serde_json::from_str::<Value>(first).is_ok_and(|line| {
        line.as_object()
            .is_some_and(|line| line.contains_key("oso") && !line.contains_key("method"))
    })
}

/// Serves the plugin of `peer` whose first line is `first`, until it goes or the UI lets it go.
/// `admitted` is set before the UI is asked, as it may take the plugin after [`ANSWER`], when nobody
/// waits any more: it hears of the end after that, and of a refused one's, which it does not hold.
pub(super) fn serve<S>(
    first: String,
    (peer, connection): (Peer, Connection),
    (lines, writer, shared): (&mpsc::Receiver<Line>, ControlStream, &Shared),
    (cut, admitted): (&Arc<AtomicBool>, &mut bool),
    send: &S,
) -> io::Result<()>
where
    S: Fn(Request) -> bool,
{
    *admitted = true;
    let (say, said) = mpsc::sync_channel(WAITING);
    let (reply, replied) = mpsc::channel();
    let hello = Request {
        connection,
        event: Event::Plugin {
            parent_started: parent_started(&peer),
            started: started(&peer),
            above: above(&peer),
            peer,
            first,
            say: Say(say),
        },
        reply: Some(reply),
    };
    let taken = send(hello) && matches!(replied.recv_timeout(ANSWER), Ok(Ok(Value::Bool(true))));
    if !taken {
        return Ok(());
    }
    write_on_a_thread(writer, said, Arc::clone(cut))?;
    let mut flood = Flood::default();
    loop {
        let line = match lines.recv() {
            Ok(Line::Text(line)) => line,
            // None of the plugin's is so long: the UI is told as of any that is none.
            Ok(Line::TooLong) => String::new(),
            Ok(Line::End) | Err(_) => break,
        };
        if shared.stop.load(Ordering::Acquire) || cut.load(Ordering::Acquire) {
            break;
        }
        let event = if flood.lets(Instant::now()) {
            Event::PluginLine(line)
        } else {
            Event::PluginFlood
        };
        let flooded = matches!(event, Event::PluginFlood);
        // Not taken once the event loop ended, which is before the exit speaks to the plugin.
        let _ = send(Request {
            connection,
            event,
            reply: None,
        });
        if flooded {
            break;
        }
    }
    Ok(())
}

/// Writes what is `said` until its sender is dropped or a write fails, then sets `cut`, at which
/// the connection's reading ends.
fn write_on_a_thread(
    mut writer: ControlStream,
    said: mpsc::Receiver<String>,
    cut: Arc<AtomicBool>,
) -> io::Result<()> {
    thread::Builder::new()
        .name("oso-plugin-write".into())
        .spawn(move || {
            for line in said {
                if writer.write_all(line.as_bytes()).is_err() {
                    break;
                }
            }
            cut.store(true, Ordering::Release);
        })?;
    Ok(())
}

/// When the last [`MAX_LINES`] lines came.
#[derive(Default)]
struct Flood(VecDeque<Instant>);

impl Flood {
    /// Whether a line that comes now is within the limit.
    fn lets(&mut self, now: Instant) -> bool {
        while (self.0.front()).is_some_and(|&at| now.saturating_duration_since(at) >= FLOOD_IN) {
            self.0.pop_front();
        }
        self.0.push_back(now);
        self.0.len() <= MAX_LINES
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{FLOOD_IN, Flood, MAX_LINES, is_plugins};

    #[test]
    fn a_bridges_request_is_not_taken_for_the_plugins_first_line() {
        assert!(is_plugins(r#"{"oso":1,"hook":true,"running":[]}"#));
        assert!(
            is_plugins(r#"{"oso":9}"#),
            "of another version, to be told so"
        );
        for text in [
            r#"{"id":1,"method":"version","params":{}}"#,
            r#"{"id":1,"method":"version","oso":1}"#,
            r#"{"hook":true}"#,
            r#"["oso"]"#,
            "oso",
            "",
        ] {
            assert!(!is_plugins(text), "{text}");
        }
    }

    #[test]
    fn the_limit_counts_the_lines_of_any_ten_seconds() {
        let (mut flood, now) = (Flood::default(), Instant::now());
        for _ in 0..MAX_LINES {
            assert!(flood.lets(now));
        }
        assert!(!flood.lets(now + FLOOD_IN - Duration::from_millis(1)));
        let mut flood = Flood::default();
        for _ in 0..MAX_LINES {
            assert!(flood.lets(now));
        }
        assert!(flood.lets(now + FLOOD_IN), "the earlier ones are past");
    }
}
