//! A debugging session (ADR 0371): [`Session::start`] gives it a thread, which checks the gate, starts
//! the adapter in a process group of its own, and goes through the start, the stops and the end. The
//! UI thread only asks, through [`Session`]'s methods, and takes what was reported
//! ([`Session::take_report`]); it never reads, writes, parses or waits on an adapter.
//!
//! Must not depend on: the tip crate, the configuration or the editor; the caller says what to start
//! and whether it may ([`Gate`]), and how to wake the UI.
//!
//! - One adapter, once: it is never started again by itself.
//! - **The end** (`ending`): the adapter is asked to end the program, its input is closed, and it is
//!   ended if it does not end. Then what it started is ended too, each process proven to be its.
//! - Unlike a language server's messages, a program's output never ends the session: the reader waits,
//!   and what the UI does not take in time is dropped from the oldest on.

mod calling;
mod course;
mod ending;
mod outbox;
mod pipes;
mod running;

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use oso_lsp::framing::{Frame, FrameError};
use oso_platform::process::Executable;
use serde_json::Value;

use crate::answer::{
    self, Frames, OutputKind, Place, Placed, Scope, Stopped, Thread, Throw, Variable, Variables,
    frames, scopes, variables,
};
use crate::ask::{Ask, Command, Expression, FileBreakpoints, How, Launch};
use crate::limits::{ANSWER_WAIT, CALL_WAIT, END_WAIT, INITIALIZE_WAIT};

use ending::Processes;
use outbox::Outbox;

/// Whether the adapter may start now, and what to start, run on the session's thread just before the
/// start: `Err` says why not, for a person. The tip crate looks at the project's trust here again.
pub type Gate = Box<dyn FnOnce() -> Result<Found, String> + Send>;

/// Wakes the UI thread, which then calls [`Session::take_report`].
pub type Wake = Box<dyn Fn() + Send>;

/// The adapter to start, and the program for it.
pub struct Found {
    pub adapter: Executable,
    pub args: Vec<OsString>,
    /// Where the adapter runs, which is not where the program does.
    pub cwd: PathBuf,
    /// The project's root, left out of the adapter's `PATH`.
    pub root: PathBuf,
    /// The names of variables it takes from oso's environment, beyond the process module's allowlist.
    pub inherit: Vec<String>,
    /// Variables it gets with these values.
    pub set: Vec<(&'static str, OsString)>,
    pub speaks: Speaks,
    pub launch: Launch,
    /// Starts the program itself, halted, in place of the adapter, which then attaches to it. It is asked once the
    /// adapter runs, on the session's thread, and may wait there.
    pub starts: Option<Starts>,
    /// Done on the session's thread once the adapter says that the program runs, as to remove what only its start needed.
    pub begun: Option<Box<dyn FnOnce() + Send>>,
    /// Done on the session's thread once none of its processes is left, as to remove what was made for it.
    pub after: Option<Box<dyn FnOnce() + Send>>,
}

/// Starts this program halted before its first instruction, or says why not, for a person.
pub type Starts = Box<dyn FnOnce(Command) -> Result<Halted, String> + Send>;

/// A program that the caller started halted. The session ends it with the adapter.
pub struct Halted {
    /// Its number, of the caller's own child.
    pub number: u32,
    /// Dropped once the adapter has the program, or will not have it. Until then nobody may ask for the program's end, so
    /// that its number stays its own.
    pub held: Box<dyn Send>,
}

/// What an adapter's messages go over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Speaks {
    /// Its standard input and output.
    Streams,
    /// A connection that it makes to oso. What it writes to its own streams then counts as printed by the
    /// program, which has the same ones.
    Calls(Calls),
}

/// How an adapter that connects to oso is told where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Calls {
    /// The argument that the socket's path is put behind, after the others.
    pub argument: &'static str,
    /// The private directory for the socket, oso's own if `None`. Tests name one.
    pub dir: Option<PathBuf>,
}

/// How long the session waits, `limits`' waits by [`Default`]. Tests pass shorter ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waits {
    /// For the connection of an adapter that makes one.
    pub call: Duration,
    /// For `initialize`.
    pub initialize: Duration,
    /// For an answer about a stop.
    pub answer: Duration,
    /// For each step of the end.
    pub end: Duration,
}

impl Waits {
    /// `limits`' waits.
    const USUAL: Self = Self {
        call: CALL_WAIT,
        initialize: INITIALIZE_WAIT,
        answer: ANSWER_WAIT,
        end: END_WAIT,
    };
}

impl Default for Waits {
    fn default() -> Self {
        Self::USUAL
    }
}

/// Where a session is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Until the program runs.
    Starting,
    Running,
    Standing(Stand),
    /// Being ended, for this.
    Ending(Over),
    /// Nothing of it runs any more.
    Ended(Over),
}

/// A stop of the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stand {
    /// oso's number for it, which a question about it names.
    pub number: u64,
    pub stopped: Stopped,
}

/// Why a session is over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Over {
    /// The program ended, with this code if the adapter said it.
    Program(Option<i64>),
    /// The person ended it.
    Asked,
    /// It could not go on, and why.
    Failed(String),
}

/// What a person asks at a stop, or of a running program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Continue {
        thread: i64,
    },
    /// One line further, over calls.
    Next {
        thread: i64,
    },
    /// One line further, into a call.
    StepIn {
        thread: i64,
    },
    /// On until the function returns.
    StepOut {
        thread: i64,
    },
    /// Of a running program.
    Pause,
    Threads,
    Frames {
        thread: i64,
        from: u32,
    },
    Scopes {
        frame: i64,
    },
    Variables {
        of: i64,
        from: u32,
    },
    /// Where the variable that came with the number `of` is declared.
    Place {
        of: i64,
    },
    /// The value of `text` in the call `frame`. While one is worked out, the program goes on by nothing else.
    Evaluate {
        frame: i64,
        text: Expression,
        how: How,
    },
}

impl Order {
    /// Whether the program goes on by it.
    fn moves(&self) -> bool {
        self.ask().is_some_and(|ask| ask.runs())
    }

    /// Whether the program may run for it, though it stands where it did after.
    fn works_out(&self) -> bool {
        matches!(
            self,
            Self::Evaluate {
                how: How::WorkOut,
                ..
            }
        )
    }

    /// Its request. A pause has none, as it needs a thread first.
    fn ask(&self) -> Option<Ask> {
        Some(match *self {
            Self::Continue { thread } => Ask::Continue { thread },
            Self::Next { thread } => Ask::Next { thread },
            Self::StepIn { thread } => Ask::StepIn { thread },
            Self::StepOut { thread } => Ask::StepOut { thread },
            Self::Pause => return None,
            Self::Threads => Ask::Threads,
            Self::Frames { thread, from } => Ask::Frames { thread, from },
            Self::Scopes { frame } => Ask::Scopes { frame },
            Self::Variables { of, from } => Ask::Variables { of, from },
            Self::Place { of } => Ask::Locations { of },
            Self::Evaluate {
                frame,
                ref text,
                how,
            } => Ask::Evaluate {
                frame,
                text: text.clone(),
                how,
            },
        })
    }

    /// Its answer, `None` for one that says nothing more than that it was done.
    fn answer(&self, body: &Value) -> Option<Answer> {
        let read = match self {
            Self::Threads => answer::threads(body).map(Answer::Threads),
            Self::Frames { .. } => frames(body).map(Answer::Frames),
            Self::Scopes { .. } => scopes(body).map(Answer::Scopes),
            Self::Variables { .. } => variables(body).map(Answer::Variables),
            Self::Place { .. } => answer::place(body).map(Answer::Place),
            Self::Evaluate { text, .. } => {
                answer::evaluated(text.as_str(), body).map(Answer::Value)
            }
            _ => return None,
        };
        let without = match self {
            Self::Evaluate { .. } => "the adapter's answer has no value",
            Self::Place { .. } => "the adapter's answer has no place",
            _ => "the adapter's answer has no list",
        };
        Some(read.unwrap_or_else(|_| Answer::Failed(without.into())))
    }
}

/// An answer to an [`Order`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Threads(Vec<Thread>),
    Frames(Frames),
    Scopes(Vec<Scope>),
    Variables(Variables),
    Place(Place),
    Value(Variable),
    /// It was not done, and why.
    Failed(String),
}

/// What an order led to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    /// The stop it was asked at.
    pub stop: u64,
    pub order: Order,
    pub answer: Answer,
}

/// Something for the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// What became of a file's breakpoints, one each in the order asked, or why of none.
    Placed(FileBreakpoints, Result<Vec<Placed>, String>),
    /// The program does not stop at a panic, or at an exception, as was asked for, and why.
    NoStop(String),
    /// A breakpoint changed, known by its number.
    Moved(Placed),
    Told(Told),
    /// The adapter asked for this, and oso refused.
    Refused(String),
    /// What the program printed, or the adapter said: outside text, not cleaned.
    Output(OutputKind, String),
}

/// What was reported since the last [`Session::take_report`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub state: State,
    /// In the order it came.
    pub news: Vec<News>,
    /// How many bytes of output were dropped, as the UI did not take them in time.
    pub lost: usize,
    /// The last lines of the adapter's error stream, ready for rows, once the session ended.
    pub errors: Vec<String>,
}

/// What a program stops at besides its breakpoints.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StopsAt {
    /// At a panic of Rust's, one that the program would catch too.
    pub rust_panics: bool,
    pub throws: Vec<Throw>,
    /// Where a Go program fails.
    pub go_failures: bool,
    /// At an exception that nothing in a Python program catches.
    pub python_uncaught: bool,
    /// At one that nothing of the project's own code catches, as it fails a test.
    pub python_escapes: bool,
}

/// What reaches the session's thread: the UI's asks, and the pipes' news.
enum Event {
    Order(u64, Order),
    Breakpoints(FileBreakpoints),
    StopsAt(StopsAt),
    End,
    Quit,
    Frame(Frame),
    ReadEnd(Option<FrameError>),
    WriteFailed(io::ErrorKind),
}

/// A session's thread, and what the UI shares with it.
pub struct Session {
    events: Sender<Event>,
    outbox: Arc<Outbox>,
    processes: Processes,
    /// The session's own, over once nothing is left of it.
    thread: JoinHandle<()>,
}

impl Session {
    /// Starts the thread, which starts what `gate` finds. `number` is the session's among the others,
    /// for its threads' names. Never waits on the adapter.
    ///
    /// # Errors
    ///
    /// When the thread cannot be started.
    pub fn start(number: usize, gate: Gate, wake: Wake, waits: Waits) -> io::Result<Self> {
        let (events, receiver) = mpsc::channel();
        let outbox = Arc::new(Outbox::new(wake));
        let processes = Processes::default();
        let session = running::Running {
            number,
            waits,
            events: receiver,
            sender: events.clone(),
            outbox: Arc::clone(&outbox),
            processes: processes.clone(),
        };
        let thread = thread::Builder::new()
            .name(format!("oso-debug-{number}"))
            .spawn(move || session.run(gate))?;
        Ok(Self {
            events,
            outbox,
            processes,
            thread,
        })
    }

    /// What was reported since the last call, `None` if nothing.
    pub fn take_report(&self) -> Option<Report> {
        self.outbox.take()
    }

    /// Gives the breakpoints of a file, in place of those given before: now, or at the start for one
    /// that is not through yet.
    pub fn breakpoints(&self, file: FileBreakpoints) {
        let _ = self.events.send(Event::Breakpoints(file));
    }

    /// Gives what the program is to stop at besides its breakpoints, in place of what was given before.
    pub fn stops_at(&self, wanted: StopsAt) {
        let _ = self.events.send(Event::StopsAt(wanted));
    }

    /// Asks `order` at the stop numbered `stop`. One that is about another stop than the last is let
    /// go; a pause is about none.
    pub fn order(&self, stop: u64, order: Order) {
        let _ = self.events.send(Event::Order(stop, order));
    }

    /// Ends the program and the adapter, on the session's thread.
    pub fn end(&self) {
        let _ = self.events.send(Event::End);
    }

    /// Ends `sessions` as oso quits. All of them are asked at once, as [`Session::end`] asks, and this
    /// waits until they are over, at most `wait` for all together: a debugger that gets a signal while it
    /// holds a program can leave it. One that is not over by then gets `SIGTERM`, to the adapter's group
    /// and to each process noted as started by it, and its input is closed; none of that is waited for.
    /// While oso still runs, its thread goes on to end what stays.
    pub fn quit(sessions: &[&Self], wait: Duration) {
        for session in sessions {
            session.end();
        }
        ending::until(wait, || {
            sessions.iter().all(|session| session.thread.is_finished())
        });
        for session in sessions {
            if !session.thread.is_finished() {
                let _ = session.events.send(Event::Quit);
                session.processes.terminate();
            }
        }
    }
}

impl Drop for Session {
    /// A session no one holds is ended as [`Session::end`] ends it.
    fn drop(&mut self) {
        let _ = self.events.send(Event::End);
    }
}
