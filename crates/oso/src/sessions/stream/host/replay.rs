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

use super::opencode::Replayed;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::{Lines, Wrote};

/// How long the connection is quiet between two frames once the replay is over.
pub(super) const SETTLE: Duration = Duration::from_millis(250);

/// What is read before the live lines.
#[derive(Debug)]
pub(super) enum Before {
    /// Nothing: this oso started the host.
    Nothing,
    Claude(Replay),
    Opencode(Replayed),
}

impl Before {
    pub(super) fn claude(self) -> Option<Replay> {
        match self {
            Self::Claude(replay) => Some(replay),
            Self::Nothing | Self::Opencode(_) => None,
        }
    }

    pub(super) fn opencode(self) -> Option<Replayed> {
        match self {
            Self::Opencode(replay) => Some(replay),
            Self::Nothing | Self::Claude(_) => None,
        }
    }
}

/// What a host replayed.
#[derive(Debug, Default)]
pub(super) struct Replay {
    pub(super) lines: Vec<ReadLine>,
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

    /// The uuid of each message in it that the CLI says it took, if it has one.
    pub(super) fn taken(&self) -> Vec<String> {
        (self.lines.iter())
            .filter_map(|line| match &line.event {
                Some(Event::User { message, .. }) if message.taken => message.uuid.clone(),
                _ => None,
            })
            .collect()
    }
}

/// A line replayed, with what it says if it is the CLI's.
#[derive(Debug)]
pub(super) struct ReadLine {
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
            Event::Request(request) => seq < self.floor || self.ids.contains(request.id()),
            Event::RequestUnread => seq < self.floor,
            Event::Cancel(_) => true,
            _ => false,
        }
    }
}

/// Reads what the host replays after its hello, whose floor is `floor` and pins `pins`, until
/// the connection is quiet between two frames.
pub(super) fn read(
    driver: Lines,
    connection: &mut ControlStream,
    floor: u64,
    pins: Vec<u64>,
) -> io::Result<Replay> {
    Ok(settle(driver, lines(connection)?, floor, pins))
}

/// The lines the host replays after its hello, until the connection is quiet between two frames.
pub(super) fn lines(connection: &mut ControlStream) -> io::Result<Vec<Line>> {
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
    Ok(lines)
}

/// `lines`, the CLI's read by `driver`, with what they say of the requests the oso before dealt with and
/// wrote.
fn settle(driver: Lines, lines: Vec<Line>, floor: u64, pins: Vec<u64>) -> Replay {
    let mut open: Vec<String> = Vec::new();
    let mut ids = HashSet::new();
    let mut asked = None;
    let lines = (lines.into_iter())
        .map(|line| {
            let event = match line.kind {
                Kind::Out => Some(driver.parse(&line.bytes)),
                Kind::In => {
                    match driver.wrote(&line.bytes) {
                        Wrote::Answer(id) => {
                            open.retain(|open| *open != id);
                            ids.insert(id);
                        }
                        Wrote::Request(id) => asked = asked.max(Some(id)),
                        Wrote::Message | Wrote::Other => {}
                    }
                    None
                }
                _ => None,
            };
            match &event {
                Some(Event::Request(request)) => open.push(request.id().to_owned()),
                Some(Event::Cancel(Some(id))) => {
                    open.retain(|open| open != id);
                    ids.insert(id.clone());
                }
                Some(Event::TurnEnded { .. }) => ids.extend(open.drain(..)),
                _ => {}
            }
            ReadLine { line, event }
        })
        .collect();
    Replay {
        lines,
        settled: Settled { ids, floor },
        pins,
        asked,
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
