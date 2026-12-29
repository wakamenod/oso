//! What a host replays, read for the driver of its session: Claude Code's lines each by themselves
//! (`replay`), opencode's by a reader made again of all of them (ADR 0341, step 7.4).
//!
//! Must not depend on: `app` or the UI thread; the attach thread reads it.
//!
//! - An opencode whose start was not over has no reader: its caller ends it, and the session resumes.

use std::io;
use std::sync::{Arc, Mutex};

use oso_platform::control::ControlStream;
use oso_session_host::wire::{Kind, Line};

use super::opencode::Replayed;
use super::replay::{self, Before};
use crate::sessions::driver::acp::written::{Written, written};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::opencode::reader::again::{Again, Logged, NotOver};
use crate::sessions::driver::opencode::reader::{Reader, Told};
use crate::sessions::driver::talk::Talk;
use crate::sessions::driver::{Driver, Lines};

/// A replay, read.
pub(super) struct Read {
    /// What goes on reading and writing; `None` for an opencode whose start was not over.
    pub(super) talk: Option<Talk>,
    pub(super) before: Before,
    /// The last line's number.
    pub(super) last: Option<u64>,
    /// The last request of oso's that it holds.
    pub(super) asked: Option<u64>,
    /// Whether it holds a message of the person's that went to opencode.
    pub(super) prompted: bool,
    /// Whether it shows that opencode never opened a conversation.
    pub(super) never_opened: bool,
    /// The conversation it names, of one on opencode.
    pub(super) conversation: Option<String>,
    /// What names the end of each turn in it that has one.
    pub(super) results: Vec<String>,
    /// What names each message in it that Claude Code says it took.
    pub(super) taken: Vec<String>,
}

impl Read {
    /// What the host of a session of `driver` replays, whose log has `floor` and `pins`. One on opencode is `hooked` as
    /// [`Reader::hooked`] says.
    pub(super) fn of(
        driver: Driver,
        connection: &mut ControlStream,
        (floor, pins): (u64, Vec<u64>),
        hooked: bool,
    ) -> io::Result<Self> {
        match driver {
            Driver::Claude => {
                let replay = replay::read(Lines::Claude, connection, floor, pins)?;
                Ok(Self {
                    talk: Some(Talk::Claude),
                    last: replay.lines.last().map(|line| line.line.seq),
                    asked: replay.asked,
                    results: replay.results(),
                    taken: replay.taken(),
                    prompted: false,
                    never_opened: false,
                    conversation: None,
                    before: Before::Claude(replay),
                })
            }
            Driver::Opencode => Ok(Self::opencode(
                replay::lines(connection)?,
                floor,
                pins,
                hooked,
            )),
        }
    }

    fn opencode(lines: Vec<Line>, floor: u64, pins: Vec<u64>, hooked: bool) -> Self {
        let last = lines.last().map(|line| line.seq);
        let logged = lines.iter().filter_map(|line| match line.kind {
            Kind::Out => Some(Logged::Opencode(line.seq, &line.bytes)),
            Kind::In => Some(Logged::Oso(line.seq, &line.bytes)),
            _ => None,
        });
        let again = Reader::made_again(logged, hooked);
        let never_opened = matches!(again, Err(NotOver { never_opened: true }));
        let conversation = (again.as_ref().ok())
            .and_then(|again| again.reader.session())
            .map(str::to_owned);
        let (talk, told, reply) = match again {
            Ok(Again {
                reader,
                told,
                reply,
            }) => (
                Some(Talk::Opencode(Arc::new(Mutex::new(reader)))),
                told,
                reply,
            ),
            Err(_) => (None, Vec::new(), Vec::new()),
        };
        let results = (told.iter())
            .filter_map(|(_, told)| match told {
                Told::Event(Event::TurnEnded { turn, .. }) => turn.uuid.clone(),
                _ => None,
            })
            .collect();
        let prompted = lines.iter().any(|line| {
            line.kind == Kind::In
                && matches!(written(&line.bytes), Written::Request { text: Some(_), .. })
        });
        Self {
            talk,
            prompted,
            never_opened,
            conversation,
            before: Before::Opencode(Replayed {
                lines,
                told,
                reply,
                pins,
                floor,
            }),
            last,
            // The reader numbers oso's requests itself.
            asked: None,
            results,
            // Each names its prompt.
            taken: Vec::new(),
        }
    }
}
