//! What a host replays to the oso that attached it (ADR 0312, step 4b), read whole before the
//! stream's threads start, so that what the oso before dealt with is known before anything is
//! handed on.
//!
//! Must not depend on: `app` or the UI thread; the attach thread reads it.
//!
//! - The host writes its hello and every line its log kept in one go, before any live line.
//!   The replay is read until the connection is quiet for [`SETTLE`] between two frames; a
//!   frame begun is read whole, within the host's [`QUIET_PEER`].
//! - A request of the CLI's in it is dealt with, and never handed on again: one before the
//!   floor, an earlier turn's; one an input line answered, or the CLI withdrew; one a result
//!   came after. A withdrawal in it closes nothing.
//! - The person's messages among its input lines are handed on as written (`Event::Wrote`):
//!   the app shows as sent those its transcript did not draw. The ids of the requests the oso
//!   before wrote are said, so that the next one is asked after them.

use std::collections::HashSet;
use std::io::{self, Read};
use std::time::Duration;

use oso_platform::control::ControlStream;
use oso_session_host::limits::QUIET_PEER;
use oso_session_host::wire::{FromHost, Kind, Line, read_frame};
use serde_json::Value;

use crate::sessions::driver::claude::wire::{self, control, permission};
use crate::sessions::driver::event::Event;

/// How long the connection is quiet between two frames once the replay is over.
pub(super) const SETTLE: Duration = Duration::from_millis(250);

/// What a host replayed.
#[derive(Debug, Default)]
pub(super) struct Replay {
    pub(super) lines: Vec<Replayed>,
    pub(super) settled: Settled,
    /// The lines its log pins, as its hello says.
    pub(super) pins: Vec<u64>,
    /// The last request of oso's its input lines hold.
    pub(super) asked: Option<u64>,
}

impl Replay {
    /// The uuid of each `result` in it that has one.
    pub(super) fn results(&self) -> Vec<String> {
        (self.lines.iter())
            .filter_map(|line| match &line.event {
                Some(Event::TurnEnded { turn, .. }) => turn.uuid.clone(),
                _ => None,
            })
            .collect()
    }
}

/// A line replayed, with what it says if it is the CLI's.
#[derive(Debug)]
pub(super) struct Replayed {
    pub(super) line: Line,
    pub(super) event: Option<Event>,
}

/// What the oso before dealt with of the CLI's requests.
#[derive(Debug, Default)]
pub(super) struct Settled {
    /// The requests answered, withdrawn, or of a turn that ended.
    ids: HashSet<String>,
    /// The log's floor: the line that started the last turn.
    floor: u64,
}

impl Settled {
    /// Whether `event`, of the line numbered `seq`, is a request the oso before dealt with, or
    /// a withdrawal.
    pub(super) fn dealt_with(&self, event: &Event, seq: u64) -> bool {
        match event {
            Event::Request(request) => seq < self.floor || self.ids.contains(request_id(request)),
            Event::RequestUnread => seq < self.floor,
            Event::Cancel(_) => true,
            _ => false,
        }
    }
}

/// Reads what the host replays after its hello, whose floor is `floor` and pins `pins`, until
/// the connection is quiet between two frames.
pub(super) fn read(
    connection: &mut ControlStream,
    floor: u64,
    pins: Vec<u64>,
) -> io::Result<Replay> {
    let mut lines = Vec::new();
    loop {
        connection.set_read_timeout(Some(SETTLE))?;
        let mut frame = Settling {
            connection,
            begun: false,
        };
        let body = match read_frame(&mut frame) {
            Ok(Some(body)) => body,
            Ok(None) => break,
            Err(e) if !frame.begun && is_timeout(&e) => break,
            Err(e) => return Err(e),
        };
        match FromHost::from_body(&body)? {
            FromHost::Line(line) => lines.push(line),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
    connection.set_read_timeout(None)?;
    Ok(settle(lines, floor, pins))
}

/// `lines`, the CLI's read, with what they say of the requests the oso before dealt with and
/// wrote.
fn settle(lines: Vec<Line>, floor: u64, pins: Vec<u64>) -> Replay {
    let mut open: Vec<String> = Vec::new();
    let mut ids = HashSet::new();
    let mut asked = None;
    let lines = (lines.into_iter())
        .map(|line| {
            let event = match line.kind {
                Kind::Out => Some(wire::parse(&line.bytes)),
                Kind::In => {
                    match written(&line.bytes) {
                        Written::Answer(id) => {
                            open.retain(|open| *open != id);
                            ids.insert(id);
                        }
                        Written::Request(id) => asked = asked.max(Some(id)),
                        Written::Other => {}
                    }
                    None
                }
                _ => None,
            };
            match &event {
                Some(Event::Request(request)) => open.push(request_id(request).to_owned()),
                Some(Event::Cancel(Some(id))) => {
                    open.retain(|open| open != id);
                    ids.insert(id.clone());
                }
                Some(Event::TurnEnded { .. }) => ids.extend(open.drain(..)),
                _ => {}
            }
            Replayed { line, event }
        })
        .collect();
    Replay {
        lines,
        settled: Settled { ids, floor },
        pins,
        asked,
    }
}

/// What a line oso wrote is, of what the replay needs.
enum Written {
    /// An answer to the CLI's request of this id.
    Answer(String),
    /// A request of oso's, by its number.
    Request(u64),
    Other,
}

fn written(line: &[u8]) -> Written {
    let Ok(line) = serde_json::from_slice::<Value>(line) else {
        return Written::Other;
    };
    let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_owned);
    match line.get("type").and_then(Value::as_str) {
        Some("control_response") => {
            let id = text(line.get("response").and_then(|it| it.get("request_id")));
            id.map_or(Written::Other, Written::Answer)
        }
        Some("control_request") => (text(line.get("request_id")))
            .and_then(|id| control::id_of(&id))
            .map_or(Written::Other, Written::Request),
        _ => Written::Other,
    }
}

/// The text of `line`, a message oso wrote, as the CLI's replay of it would say it.
pub(super) fn wrote(line: &[u8]) -> Option<String> {
    match wire::parse(line) {
        Event::User { message, .. } => message.text,
        _ => None,
    }
}

fn request_id(request: &permission::Request) -> &str {
    match request {
        permission::Request::Asked(asked) => &asked.request_id,
        permission::Request::Unreadable { request_id, .. }
        | permission::Request::Unsupported { request_id, .. } => request_id,
    }
}

fn is_timeout(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// The connection, read for one frame: once its first byte came, the rest has the host's
/// [`QUIET_PEER`] in place of [`SETTLE`].
struct Settling<'a> {
    connection: &'a mut ControlStream,
    begun: bool,
}

impl Read for Settling<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let read = self.connection.read(bytes)?;
        if !self.begun && read > 0 {
            self.begun = true;
            self.connection.set_read_timeout(Some(QUIET_PEER))?;
        }
        Ok(read)
    }
}

#[cfg(test)]
pub(super) mod tests;
