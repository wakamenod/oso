//! A session's thread (ADR 0371): the gate, the start of the adapter, and the loop that hands messages
//! and asks to the course and does what it says.
//!
//! Must not depend on: the UI thread or the tip crate; only the events and the outbox cross to the UI.

use std::ffi::OsStr;
use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Instant;

use oso_lsp::framing::Frame;
use oso_lsp::json;
use oso_platform::process::{self, Sink, Source, Spawn};

use crate::limits::{ALIVE_INTERVAL, LOOK_INTERVAL};

use super::course::{Course, Do};
use super::ending::{self, Processes};
use super::outbox::Outbox;
use super::pipes::{self, Pipes};
use super::{Event, Found, Gate, Over, State, Waits};

pub(super) struct Running {
    pub(super) number: usize,
    pub(super) waits: Waits,
    pub(super) events: Receiver<Event>,
    pub(super) sender: Sender<Event>,
    pub(super) outbox: Arc<Outbox>,
    pub(super) processes: Processes,
}

/// When the adapter's processes were last looked for, and whether another look waits.
#[derive(Default)]
struct Looks {
    last: Option<Instant>,
    owed: bool,
}

impl Running {
    /// The whole session, from the gate to the end.
    pub(super) fn run(self, gate: Gate) {
        let found = gate();
        // What was asked while the gate looked. An end asked for by now starts nothing.
        let mut early: Vec<Event> = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            if matches!(event, Event::End | Event::Quit) {
                return self.over(Over::Asked);
            }
            early.push(event);
        }
        let started = found.and_then(|found| {
            let pipes = self.spawn(&found).map_err(|error| {
                format!("{} did not start: {error}", found.adapter.path().display())
            })?;
            Ok((pipes, found.launch))
        });
        let (pipes, launch) = match started {
            Ok(started) => started,
            Err(why) => return self.over(Over::Failed(why)),
        };
        let mut course = Course::new(launch, self.waits, Instant::now());
        for event in early {
            Self::take(&mut course, &pipes, event);
        }
        self.follow(&mut course, &pipes);
        let errors = pipes.errors.clone();
        drop(pipes);
        self.processes.end(self.waits.end);
        course.gone();
        self.outbox.ended(course.state(), errors.last_lines());
    }

    /// Ends before anything was started.
    fn over(&self, over: Over) {
        self.outbox.ended(&State::Ended(over), Vec::new());
    }

    fn spawn(&self, found: &Found) -> io::Result<Pipes> {
        let inherit: Vec<&str> = found.inherit.iter().map(String::as_str).collect();
        let set: Vec<(&str, &OsStr)> = (found.set.iter())
            .map(|(name, value)| (*name, OsStr::new(value)))
            .collect();
        let mut child = process::spawn(&Spawn {
            executable: &found.adapter,
            args: &found.args,
            cwd: Some(&found.cwd),
            project: Some(&found.root),
            inherit: &inherit,
            stdin: Source::Piped,
            stdout: Sink::Piped,
            stderr: Sink::Piped,
            own_process_group: cfg!(unix),
            own_session: false,
            set: &set,
            terminal: None,
            pass_fd: None,
            // They name the person's program.
            args_logged: false,
        })?;
        let streams = (child.stdin.take())
            .zip(child.stdout.take())
            .zip(child.stderr.take())
            .map(|((stdin, stdout), stderr)| (stdin, stdout, stderr))
            .ok_or_else(|| io::Error::other("it has no pipes"));
        match streams.and_then(|streams| pipes::start(self.number, streams, &self.sender)) {
            Ok(pipes) => {
                self.processes.hold(child);
                Ok(pipes)
            }
            Err(error) => {
                let _ = ending::reap(child);
                Err(error)
            }
        }
    }

    /// Follows the course until it closes.
    fn follow(&self, course: &mut Course, pipes: &Pipes) {
        let mut look_at = Instant::now() + ALIVE_INTERVAL;
        let mut looks = Looks::default();
        loop {
            if self.carry_out(course, pipes, &mut looks) {
                return;
            }
            let until = course.due().map_or(look_at, |due| due.min(look_at));
            let wait = until.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(wait) {
                Ok(event) => Self::take(course, pipes, event),
                Err(RecvTimeoutError::Timeout) => {}
                // Not while this holds a sender itself.
                Err(RecvTimeoutError::Disconnected) => course.lost("oso let go of it".into()),
            }
            let now = Instant::now();
            course.tick(now);
            if now >= look_at {
                look_at = now + ALIVE_INTERVAL;
                if looks.owed {
                    self.look(&mut looks);
                }
                if !self.processes.runs() {
                    // What it wrote last is read first, if that is there.
                    while let Ok(event) = self.events.try_recv() {
                        Self::take(course, pipes, event);
                    }
                    course.lost("the adapter ended".into());
                }
            }
        }
    }

    /// Does what the course says; whether it says to close.
    fn carry_out(&self, course: &mut Course, pipes: &Pipes, looks: &mut Looks) -> bool {
        let mut news = Vec::new();
        let mut close = false;
        for one in course.take() {
            match one {
                Do::Send(body) => {
                    if pipes.send(&body).is_err() {
                        course.lost("the adapter does not read what oso sends".into());
                        close = true;
                    }
                }
                Do::Tell(one) => news.push(one),
                // An adapter can stop its program, or say that it started one, as often as it likes.
                // The look at the end is never put off.
                Do::Look => {
                    let ends = matches!(course.state(), State::Ending(_));
                    if ends
                        || looks
                            .last
                            .is_none_or(|last| last.elapsed() >= LOOK_INTERVAL)
                    {
                        self.look(looks);
                    } else {
                        looks.owed = true;
                    }
                }
                Do::Close => close = true,
            }
        }
        self.outbox.report(course.state(), news);
        close
    }

    fn look(&self, looks: &mut Looks) {
        self.processes.look();
        *looks = Looks {
            last: Some(Instant::now()),
            owed: false,
        };
    }

    fn take(course: &mut Course, pipes: &Pipes, event: Event) {
        let now = Instant::now();
        match event {
            Event::Order(stop, order) => course.order(stop, order, now),
            Event::Breakpoints(file) => course.breakpoints(file, now),
            Event::StopsAt(wanted) => course.stops_at(wanted, now),
            Event::End => course.end(Over::Asked, now),
            Event::Quit => course.quit(),
            Event::Frame(frame) => {
                pipes.looked();
                match frame {
                    Frame::Message(bytes) => match json::parse(&bytes) {
                        Ok(message) => course.message(message, now),
                        Err(why) => {
                            let why = format!("the adapter sent a message that is {why}");
                            course.end(Over::Failed(why), now);
                        }
                    },
                    Frame::Dropped { .. } => {
                        let why = "the adapter sent a message that is too large";
                        course.end(Over::Failed(why.into()), now);
                    }
                }
            }
            Event::ReadEnd(None) => course.lost("the adapter closed its output".into()),
            Event::ReadEnd(Some(error)) => course.lost(format!("the adapter's output: {error}")),
            Event::WriteFailed(kind) => {
                course.lost(format!("the adapter does not read what oso sends: {kind}"));
            }
        }
    }
}
