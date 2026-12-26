//! Reading an opencode session through its host (ADR 0341, step 7.4): as `host`'s own reader does for
//! Claude Code, with a reader that remembers, whose own answers go on the writer's queue.
//!
//! Must not depend on: `app` or the UI thread; the stream's reading thread runs it.
//!
//! - What a host replays was read already, all of it, as the reader was made again of it
//!   (`opencode::reader::again`): here its events are handed on, then what opencode still waits for is
//!   written. Pins and the floor follow only after the replay, so that nothing held is let go
//!   meanwhile.
//! - Where the reader cannot go on, the host ends the process as a stop does, and the stream says why.

use std::sync::Arc;
use std::sync::mpsc::Sender;

use oso_platform::control::Rereading;
use oso_session_host::wire::{End, FromHost, Kind, Line, ToHost, read_frame};

use super::frames::pin_all;
use super::holding::Holding;
use super::{Hosted, crashed};
use crate::sessions::driver::acp::parse;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::opencode::reader::{Own, Told};
use crate::sessions::driver::talk::Talk;
use crate::sessions::stream::process::Process;
use crate::sessions::stream::read::{Item, item};
use crate::sessions::stream::write::Replies;
use crate::sessions::stream::{Failed, MAX_ERR, NotSent, Noted};

/// What a host replayed, read.
#[derive(Debug)]
pub(super) struct Replayed {
    pub(super) lines: Vec<Line>,
    /// What they say, in order, each with its line's number.
    pub(super) told: Vec<(u64, Told)>,
    /// The answers opencode still waits for.
    pub(super) reply: Vec<String>,
    /// The lines the log pins, and its floor.
    pub(super) pins: Vec<u64>,
    pub(super) floor: u64,
}

/// What the reader hands to, and what it changes of its stream.
pub(super) struct Ours {
    pub(super) queue: Sender<Item>,
    pub(super) frames: Sender<Vec<u8>>,
    pub(super) replies: Replies,
    pub(super) failed: Arc<Noted>,
}

/// Why the reading ends.
enum Stopped {
    /// opencode ended, or nothing takes what is read.
    Over,
    Failed(Failed),
}

/// Reads the host's lines, `replay`'s first, until opencode ends or the connection does.
pub(super) fn read(
    talk: &Talk,
    connection: &mut Rereading,
    replay: Option<Replayed>,
    ours: &Ours,
    process: &Process,
) {
    let Process::Hosted(hosted) = process else {
        return;
    };
    let mut reader = Reader {
        talk,
        ours,
        hosted,
        holding: Holding::default(),
        pinned: Vec::new(),
        floor: 0,
        stderr: Vec::new(),
        status: None,
        end_read: false,
    };
    let mut stopped = replay.and_then(|replay| reader.replayed(replay).err());
    while stopped.is_none()
        && let Ok(Some(body)) = read_frame(connection)
    {
        let Ok(FromHost::Line(line)) = FromHost::from_body(&body) else {
            break;
        };
        stopped = reader.line(line).err();
    }
    if let Some(Stopped::Failed(why)) = stopped {
        ours.failed.note(why);
        ours.replies.close();
        hosted.kill();
    } else if !reader.end_read {
        crashed::look(hosted);
    }
    hosted.end(reader.status);
    let stderr = String::from_utf8_lossy(&reader.stderr).into_owned();
    let _ = ours.queue.send(Item::Ended {
        status: reader.status,
        stderr,
    });
}

struct Reader<'a> {
    talk: &'a Talk,
    ours: &'a Ours,
    hosted: &'a Hosted,
    holding: Holding,
    pinned: Vec<u64>,
    floor: u64,
    stderr: Vec<u8>,
    status: Option<i32>,
    end_read: bool,
}

impl Reader<'_> {
    /// Hands on what `replay` says, then writes what opencode still waits for.
    fn replayed(&mut self, replay: Replayed) -> Result<(), Stopped> {
        self.pinned = replay.pins;
        self.floor = replay.floor;
        let mut told = replay.told.into_iter().peekable();
        for line in replay.lines {
            match line.kind {
                Kind::Out => self.holding.read(line.seq, &parse(&line.bytes)),
                Kind::In => self.holding.wrote(line.seq, &line.bytes),
                _ => self.other(&line)?,
            }
            while let Some((_, told)) = told.next_if(|(seq, _)| *seq <= line.seq) {
                self.hand(match told {
                    Told::Event(event) => event,
                    Told::Own(own) => Event::Opencode(Box::new(own)),
                })?;
            }
            self.seen(line.seq)?;
        }
        self.hand(Event::Opencode(Box::new(Own::Replayed)))?;
        self.hold();
        self.write(replay.reply)
    }

    /// Hands on what `line`, a live one, says, and then its number.
    fn line(&mut self, line: Line) -> Result<(), Stopped> {
        match line.kind {
            Kind::Out => {
                let mut heard = true;
                let (holding, ours) = (&mut self.holding, self.ours);
                let pid = self.hosted.id();
                let reply = self
                    .talk
                    .read_noting(
                        &line.bytes,
                        |read| holding.read(line.seq, read),
                        |event| {
                            heard = heard && ours.queue.send(item(event, pid)).is_ok();
                        },
                    )
                    .map_err(|_| Stopped::Failed(Failed::Broken))?;
                self.write(reply)?;
                heard.then_some(()).ok_or(Stopped::Over)?;
            }
            Kind::In => self.holding.wrote(line.seq, &line.bytes),
            _ => self.other(&line)?,
        }
        // Before the line is acked: the host drops one that is and that nothing holds.
        self.hold();
        self.seen(line.seq)
    }

    /// A line of neither's: standard error, one the host left out, or the end.
    fn other(&mut self, line: &Line) -> Result<(), Stopped> {
        match &line.kind {
            Kind::Err => {
                self.stderr.extend_from_slice(&line.bytes);
                let over = self.stderr.len().saturating_sub(MAX_ERR);
                self.stderr.drain(..over);
                Ok(())
            }
            Kind::Gap { bytes, .. } | Kind::Skipped { bytes } => {
                let bytes = usize::try_from(*bytes).unwrap_or(usize::MAX);
                self.hand(Event::Unreadable { bytes })
            }
            Kind::End(end) => {
                self.end_read = true;
                self.status = match end {
                    End::Code(code) => Some(*code),
                    _ => None,
                };
                let _ = self.seen(line.seq);
                Err(Stopped::Over)
            }
            Kind::Out | Kind::In => Ok(()),
        }
    }

    fn hand(&self, event: Event) -> Result<(), Stopped> {
        let handed = self.ours.queue.send(item(event, self.hosted.id()));
        handed.map_err(|_| Stopped::Over)
    }

    fn seen(&self, seq: u64) -> Result<(), Stopped> {
        (self.ours.queue.send(Item::Seen(seq))).map_err(|_| Stopped::Over)
    }

    /// Has the writer write `reply`, the reader's own answers.
    fn write(&self, reply: Vec<String>) -> Result<(), Stopped> {
        for line in reply {
            // Once the input closed, the process is ending, and needs none.
            if self.ours.replies.offer(line) == Err(NotSent::Full) {
                return Err(Stopped::Failed(Failed::NotReading));
            }
        }
        Ok(())
    }

    /// Tells the host what its log is to keep, where that changed.
    fn hold(&mut self) {
        pin_all(self.holding.pins(), &mut self.pinned, &self.ours.frames);
        let floor = self.holding.floor();
        if floor > self.floor {
            self.floor = floor;
            let _ = self.ours.frames.send(ToHost::Floor(floor).to_bytes());
        }
    }
}
