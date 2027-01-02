//! A session's thread (ADR 0371): the gate, the start of the adapter, and the loop that hands messages
//! and asks to the course and does what it says.
//!
//! Must not depend on: the UI thread or the tip crate; only the events and the outbox cross to the UI.

use std::ffi::{OsStr, OsString};
use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Instant;

use oso_lsp::framing::Frame;
use oso_lsp::json;
use oso_platform::process::{self, Child, Sink, Source, Spawn};

use crate::limits::{ALIVE_INTERVAL, LOOK_INTERVAL};

use super::calling::Call;
use super::course::{Course, Do};
use super::ending::Processes;
use super::outbox::Outbox;
use super::pipes::{self, Aside, Pipes};
use super::{Event, Found, Gate, Halted, Over, Speaks, State, Waits};

pub(super) struct Running {
    pub(super) number: usize,
    pub(super) waits: Waits,
    pub(super) events: Receiver<Event>,
    pub(super) sender: Sender<Event>,
    pub(super) outbox: Arc<Outbox>,
    pub(super) processes: Processes,
}

/// What holds the number of a program that the caller started, if it did.
type Held = Option<Box<dyn Send>>;

/// What is done once the program runs.
type Begun = Option<Box<dyn FnOnce() + Send>>;

/// When the adapter's processes were last looked for, and whether another look waits.
#[derive(Default)]
struct Looks {
    last: Option<Instant>,
    owed: bool,
}

/// Starts the adapter of `found`, with `argument` after its own, which names the socket if it has one.
fn spawn(found: &Found, argument: Option<OsString>) -> io::Result<Child> {
    let speaks = argument.is_none();
    let args: Vec<OsString> = found.args.iter().cloned().chain(argument).collect();
    let inherit: Vec<&str> = found.inherit.iter().map(String::as_str).collect();
    let set: Vec<(&str, &OsStr)> = (found.set.iter())
        .map(|(name, value)| (*name, value.as_os_str()))
        .collect();
    process::spawn(&Spawn {
        executable: &found.adapter,
        args: &args,
        cwd: Some(&found.cwd),
        project: Some(&found.root),
        inherit: &inherit,
        stdin: if speaks {
            Source::Piped
        } else {
            Source::Closed
        },
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: cfg!(unix),
        own_session: false,
        set: &set,
        terminal: None,
        pass_fd: None,
        // They name the person's program.
        args_logged: false,
    })
}

/// The last lines that the adapter wrote on its error stream; none if it did not start.
fn last_lines(aside: Option<&Aside>) -> Vec<String> {
    aside.map(Aside::last_lines).unwrap_or_default()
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
        let mut found = match found {
            Ok(found) => found,
            Err(why) => return self.over(Over::Failed(why)),
        };
        let after = found.after.take();
        let mut aside = None;
        let begun = (self.begin(&found, &mut aside, &mut early))
            .and_then(|pipes| self.start_halted(pipes, &mut found));
        let over = match begun {
            Ok(Some((pipes, held))) => {
                let mut course = Course::new(found.launch, self.waits, Instant::now());
                for event in early {
                    Self::take(&mut course, &pipes, event);
                }
                self.follow(&mut course, &pipes, held, found.begun);
                let line = pipes.close();
                self.processes.end(self.waits.end);
                if let Some(line) = line {
                    line.shutdown();
                }
                if let Some(after) = after {
                    after();
                }
                course.gone();
                return self
                    .outbox
                    .ended(course.state(), last_lines(aside.as_ref()));
            }
            Ok(None) => Over::Asked,
            Err(why) => Over::Failed(why),
        };
        // No message reached it, so nothing else tells it to end.
        self.processes.terminate();
        self.processes.end(self.waits.end);
        if let Some(after) = after {
            after();
        }
        self.outbox
            .ended(&State::Ended(over), last_lines(aside.as_ref()));
    }

    /// Starts the program halted, if that is not the adapter's to do, and has the adapter attach to it. Gives beside the
    /// pipes what holds the program's number.
    fn start_halted(
        &self,
        pipes: Option<Pipes>,
        found: &mut Found,
    ) -> Result<Option<(Pipes, Held)>, String> {
        let Some((pipes, starts)) = pipes.map(|pipes| (pipes, found.starts.take())) else {
            return Ok(None);
        };
        let Some(starts) = starts else {
            return Ok(Some((pipes, None)));
        };
        let command = (found.launch.command()).ok_or("oso cannot start this program itself")?;
        let Halted { number, held } = starts(command)?;
        self.processes.add(number);
        found.launch = found.launch.clone().attached(number);
        Ok(Some((pipes, Some(held))))
    }

    /// Ends before anything was started.
    fn over(&self, over: Over) {
        self.outbox.ended(&State::Ended(over), Vec::new());
    }

    /// Starts the adapter and what carries its messages. `None` if the end was asked for before it had
    /// connected. What else was asked by then goes to `early`.
    fn begin(
        &self,
        found: &Found,
        aside: &mut Option<Aside>,
        early: &mut Vec<Event>,
    ) -> Result<Option<Pipes>, String> {
        let name = found.adapter.path().display();
        let failed = |error: io::Error| format!("{name} did not start: {error}");
        let call = match &found.speaks {
            Speaks::Streams => None,
            Speaks::Calls(calls) => {
                let call = Call::open(calls, self.number).map_err(|error| {
                    format!("oso cannot take the connection of {name}: {error}")
                })?;
                let argument = call.argument(calls);
                Some((call, argument))
            }
        };
        let argument = call.as_ref().map(|(_, argument)| argument.clone());
        let mut child = spawn(found, argument).map_err(failed)?;
        let (stdin, stdout, stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let adapter = child.id();
        self.processes.hold(child);
        let without = || failed(io::Error::other("it has no pipes"));
        let (stdout, stderr) = stdout.zip(stderr).ok_or_else(without)?;
        let Some((call, _)) = call else {
            *aside = Some(pipes::keep_errors(self.number, stderr).map_err(failed)?);
            let streams = (stdin.ok_or_else(without)?, stdout);
            return pipes::over_streams(self.number, streams, &self.sender)
                .map(Some)
                .map_err(failed);
        };
        *aside = Some(
            pipes::report_prints(self.number, (stdout, stderr), &self.outbox).map_err(failed)?,
        );
        let (mut asked, mut gone) = (false, false);
        let line = call.wait(adapter, Instant::now() + self.waits.call, || {
            while let Ok(event) = self.events.try_recv() {
                match event {
                    Event::End | Event::Quit => asked = true,
                    event => early.push(event),
                }
            }
            gone = !self.processes.runs();
            asked || gone
        });
        match line {
            Ok(Some(line)) => pipes::over_line(self.number, line, &self.sender)
                .map(Some)
                .map_err(failed),
            Ok(None) if asked => Ok(None),
            Ok(None) => Err(format!("{name} ended before it connected to oso")),
            Err(error) if error.kind() == io::ErrorKind::TimedOut => Err(format!(
                "{name} did not connect to oso within {} seconds",
                self.waits.call.as_secs()
            )),
            Err(error) => Err(format!("oso cannot take the connection of {name}: {error}")),
        }
    }

    /// Follows the course until it closes. `held` holds the number of a program that the adapter is to attach to, and is let
    /// go of as soon as it has answered.
    fn follow(&self, course: &mut Course, pipes: &Pipes, mut held: Held, mut begun: Begun) {
        let mut look_at = Instant::now() + ALIVE_INTERVAL;
        let mut looks = Looks::default();
        loop {
            if self.carry_out(course, pipes, &mut looks, &mut begun) {
                return;
            }
            if course.has_answered_start() {
                drop(held.take());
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
    fn carry_out(
        &self,
        course: &mut Course,
        pipes: &Pipes,
        looks: &mut Looks,
        begun: &mut Begun,
    ) -> bool {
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
                Do::Begun => {
                    if let Some(begun) = begun.take() {
                        begun();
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
