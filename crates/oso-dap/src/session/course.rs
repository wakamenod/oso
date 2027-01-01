//! The course of a session (ADR 0371): what may be asked when, and what each answer and event means.
//! It is told the time and the messages, and says what to do; it waits for nothing itself.
//!
//! Must not depend on: threads, pipes or processes; `running` carries out what this says.
//!
//! - **The start:** `initialize`; once it is answered, `launch`; once the adapter also said that it
//!   takes breakpoints, those of every file; once all of these are answered, `configurationDone` if
//!   the adapter waits for it. `launch` may be answered before or after any of the last three.
//! - **The first list of threads is nobody's:** LLDB answers the first `threads` with those from before
//!   the program ran on, so the session asks right behind `configurationDone`, and tells no one.
//! - **Each stop has a number of oso's own.** Frames and variables belong to it, so a question about
//!   another stop is not sent, and an answer that comes after the program went on is dropped.
//! - **A breakpoint with a condition goes only to an adapter that can stop by one.** For another it is told as
//!   not placed, and why.
//! - **One step at a time:** a step or a continue goes only from a stop, and ends it at once.
//! - **One expression is worked out at a time,** and until its answer no step goes: the program may run for it.
//!   It has no limit, as an adapter still busy with it would do nothing else either; the person can end
//!   the program.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::answer::{self, Able, Event, OutputKind, Stopped};
use crate::ask::{Ask, By, FileBreakpoints, How, Launch};
use crate::limits::{ASKS_MAX, FILES_MAX, FLOOD_MESSAGES_MAX, FLOOD_WINDOW};
use crate::message::{self, Incoming, Outcome};

use super::{Answer, News, Order, Over, Stand, State, Told, Waits};
use conditions::Placing;
use halts::Halts;

mod conditions;
mod halts;

/// Said of what cannot be done while an expression is worked out.
const WORKS: &str = "an expression is still worked out";
/// Said of a look that an adapter would work out instead.
const NO_LOOK: &str = "this debugger cannot look at a value without working it out";

/// What the session's thread is to do.
pub(super) enum Do {
    /// Send this message, not framed.
    Send(Vec<u8>),
    /// Tell the UI.
    Tell(News),
    /// Note which processes are the adapter's.
    Look,
    /// Close the adapter's input and end it: nothing more is asked of it.
    Close,
}

/// A request in flight, and until when it may be, if it has a limit.
struct Waiting {
    asked: Asked,
    until: Option<Instant>,
}

/// What a request in flight was for.
enum Asked {
    Initialize,
    Launch,
    ConfigurationDone,
    Breakpoints(Placing),
    /// The breakpoints for a panic, and the filters for exceptions.
    Panics,
    Throws,
    /// The person's, at the stop of this number.
    Order(u64, Order),
    /// The threads, right behind `configurationDone`. Nothing waits for the answer.
    FirstThreads,
    /// The threads, to pause the first of them.
    ToPause,
    Disconnect,
}

pub(super) struct Course {
    waits: Waits,
    seq: i64,
    waiting: HashMap<i64, Waiting>,
    able: Able,
    /// How to start the program, until that was sent.
    launch: Option<Launch>,
    by: By,
    /// `initialize` was answered.
    met: bool,
    /// The adapter said that it takes breakpoints.
    takes: bool,
    /// The breakpoints known at the start were sent.
    placed: bool,
    /// The start is asked for in full.
    configured: bool,
    /// Each file's breakpoints, as last given.
    files: Vec<FileBreakpoints>,
    halts: Halts,
    state: State,
    /// The number of the last stop.
    stops: u64,
    /// The stop that the step in flight left, to stand there again if it is refused.
    left: Option<Stand>,
    /// The thread that stopped last, or before any stop the first that is known, which a pause names.
    thread: Option<i64>,
    /// The program's exit code, and until when the adapter may say that the debugging ended.
    exited: Option<(Option<i64>, Instant)>,
    flood: (Instant, usize),
    todo: Vec<Do>,
}

impl Course {
    /// Begins: the first request is among what is to do.
    pub(super) fn new(launch: Launch, waits: Waits, now: Instant) -> Self {
        let mut course = Self {
            waits,
            seq: 0,
            waiting: HashMap::new(),
            able: Able::default(),
            by: launch.by(),
            launch: Some(launch),
            met: false,
            takes: false,
            placed: false,
            configured: false,
            files: Vec::new(),
            halts: Halts::default(),
            state: State::Starting,
            stops: 0,
            left: None,
            thread: None,
            exited: None,
            flood: (now, 0),
            todo: Vec::new(),
        };
        course.ask(&Ask::Initialize, Asked::Initialize, now);
        course
    }

    /// What is to do since the last call, in order.
    pub(super) fn take(&mut self) -> Vec<Do> {
        std::mem::take(&mut self.todo)
    }

    /// Where the session is.
    pub(super) fn state(&self) -> &State {
        &self.state
    }

    /// The first moment something is due.
    pub(super) fn due(&self) -> Option<Instant> {
        let ended = self.exited.map(|(_, until)| until);
        let answers = self.waiting.values().filter_map(|waiting| waiting.until);
        answers.chain(ended.filter(|_| !self.ending())).min()
    }

    fn ending(&self) -> bool {
        matches!(self.state, State::Ending(_) | State::Ended(_))
    }

    fn ask(&mut self, ask: &Ask, asked: Asked, now: Instant) {
        let wait = match asked {
            Asked::Initialize => Some(self.waits.initialize),
            Asked::Disconnect => Some(self.waits.end),
            Asked::ToPause => Some(self.waits.answer),
            Asked::Order(_, ref order) if !order.moves() && !order.works_out() => {
                Some(self.waits.answer)
            }
            // A start reads the program's debug information, which can take long, and a step or an
            // expression ends when the program does it. The person can end each.
            _ => None,
        };
        self.seq += 1;
        self.todo.push(Do::Send(ask.body(self.seq)));
        let until = wait.map(|wait| now + wait);
        self.waiting.insert(self.seq, Waiting { asked, until });
    }

    /// The breakpoints of a file, in place of those given before. Before the adapter takes them
    /// they are kept for then.
    pub(super) fn breakpoints(&mut self, file: FileBreakpoints, now: Instant) {
        if self.ending() {
            return;
        }
        let known = self.files.iter().position(|old| old.path() == file.path());
        match known {
            Some(at) if file.points().is_empty() => drop(self.files.swap_remove(at)),
            Some(at) => self.files[at] = file.clone(),
            None if file.points().is_empty() => return,
            None if self.files.len() == FILES_MAX => {
                let why = format!("there are breakpoints in {FILES_MAX} files already");
                self.tell(News::Placed(file, Err(why)));
                return;
            }
            None => self.files.push(file.clone()),
        }
        if self.placed {
            self.place(file, now);
        }
    }

    fn place(&mut self, file: FileBreakpoints, now: Instant) {
        let (placing, sent) = Placing::new(file, self.able);
        self.ask(&Ask::SetBreakpoints(sent), Asked::Breakpoints(placing), now);
    }

    /// What the person asks at the stop numbered `stop`. One of another stop is let go, but a pause,
    /// which belongs to none.
    pub(super) fn order(&mut self, stop: u64, order: Order, now: Instant) {
        if order == Order::Pause {
            if self.state != State::Running || self.asks(&Order::Pause) {
                return;
            }
            match self.thread {
                Some(thread) => self.pause(thread, now),
                None => self.ask_to_pause(now),
            }
            return;
        }
        let State::Standing(stand) = &self.state else {
            return;
        };
        if stand.number != stop {
            return;
        }
        if (order.moves() || order.works_out()) && self.works() {
            return self.told(stop, order, Answer::Failed(WORKS.into()));
        }
        let looks = matches!(order, Order::Evaluate { how: How::Look, .. });
        if looks && !self.able.looks {
            return self.told(stop, order, Answer::Failed(NO_LOOK.into()));
        }
        if let Order::Evaluate { text, how, .. } = &order
            && let Some(why) = self.by.refuses(text, *how)
        {
            return self.told(stop, order, Answer::Failed(why.into()));
        }
        if order.moves() {
            self.left = Some(stand.clone());
            self.state = State::Running;
        } else {
            let asks = (self.waiting.values())
                .filter(|waiting| matches!(waiting.asked, Asked::Order(at, _) if at == stop))
                .count();
            if asks >= ASKS_MAX {
                let why = Answer::Failed("too many questions wait for the debugger".into());
                self.told(stop, order, why);
                return;
            }
        }
        if let Some(ask) = order.ask() {
            self.ask(&ask, Asked::Order(stop, order), now);
        }
    }

    /// Asks for the threads, to pause the first of them. The list that is on its way already serves:
    /// LLDB gives no other while the program runs.
    fn ask_to_pause(&mut self, now: Instant) {
        let first = (self.waiting.values_mut())
            .find(|waiting| matches!(waiting.asked, Asked::FirstThreads));
        match first {
            Some(first) => {
                *first = Waiting {
                    asked: Asked::ToPause,
                    until: Some(now + self.waits.answer),
                };
            }
            None => self.ask(&Ask::Threads, Asked::ToPause, now),
        }
    }

    fn pause(&mut self, thread: i64, now: Instant) {
        let asked = Asked::Order(self.stops, Order::Pause);
        self.ask(&Ask::Pause { thread }, asked, now);
    }

    /// Whether an expression is worked out at the last stop.
    fn works(&self) -> bool {
        (self.waiting.values()).any(|waiting| {
            matches!(&waiting.asked, Asked::Order(at, order) if *at == self.stops && order.works_out())
        })
    }

    /// Whether `order`, or the question that leads to it, is in flight.
    fn asks(&self, order: &Order) -> bool {
        self.waiting.values().any(|waiting| match &waiting.asked {
            Asked::Order(_, asked) => asked == order,
            Asked::ToPause => *order == Order::Pause,
            _ => false,
        })
    }

    /// Ends the session, as `over` says: the adapter is asked to end the program.
    pub(super) fn end(&mut self, over: Over, now: Instant) {
        if self.ending() {
            return;
        }
        self.state = State::Ending(over);
        self.waiting.clear();
        // What the adapter started is looked for while it still names it.
        self.todo.push(Do::Look);
        if self.met {
            self.ask(&Ask::Disconnect, Asked::Disconnect, now);
        } else {
            self.todo.push(Do::Close);
        }
    }

    /// oso quits and waits no longer: the signals are sent, so the adapter is asked for nothing more.
    pub(super) fn quit(&mut self) {
        if !self.ending() {
            self.state = State::Ending(Over::Asked);
        }
        self.waiting.clear();
        self.todo.push(Do::Close);
    }

    /// The adapter's output ended, or could not be written to or read, for `why`.
    pub(super) fn lost(&mut self, why: String) {
        if !self.ending() {
            self.state = State::Ending(Over::Failed(why));
        }
        self.waiting.clear();
        self.todo.push(Do::Close);
    }

    /// The adapter and what it started are gone.
    pub(super) fn gone(&mut self) {
        if let State::Ending(over) = &self.state {
            self.state = State::Ended(over.clone());
        }
    }

    /// Lets go of what waited too long.
    pub(super) fn tick(&mut self, now: Instant) {
        if let Some((code, until)) = self.exited
            && until <= now
        {
            self.end(Over::Program(code), now);
        }
        let late: Vec<i64> = (self.waiting.iter())
            .filter(|(_, waiting)| waiting.until.is_some_and(|until| until <= now))
            .map(|(seq, _)| *seq)
            .collect();
        for seq in late {
            let Some(waiting) = self.waiting.remove(&seq) else {
                continue;
            };
            let why = |wait: Duration| format!("no answer within {} s", wait.as_secs_f32());
            match waiting.asked {
                Asked::Disconnect => self.todo.push(Do::Close),
                Asked::Order(stop, order) => {
                    self.told(stop, order, Answer::Failed(why(self.waits.answer)));
                }
                Asked::ToPause => {
                    let failed = Answer::Failed(why(self.waits.answer));
                    self.told(self.stops, Order::Pause, failed);
                }
                _ => {
                    self.end(Over::Failed(why(self.waits.initialize)), now);
                }
            }
        }
    }

    /// Takes a message of the adapter's.
    pub(super) fn message(&mut self, message: Value, now: Instant) {
        let message = match message::classify(message) {
            Ok(message) => message,
            Err(not) => return self.end(Over::Failed(format!("the adapter sent {not}")), now),
        };
        // A program may print as much as it likes: its output is held back, not counted.
        let printed = matches!(&message, Incoming::Event { name, .. } if name == "output");
        if !printed && self.flooded(now) {
            let why = format!(
                "the adapter sent more than {FLOOD_MESSAGES_MAX} messages within {} s",
                FLOOD_WINDOW.as_secs()
            );
            return self.end(Over::Failed(why), now);
        }
        match message {
            Incoming::Answer { seq, outcome } => {
                // One that waits no more came too late.
                if let Some(waiting) = self.waiting.remove(&seq) {
                    self.answered(waiting.asked, outcome, now);
                }
            }
            Incoming::Event { name, body } => self.event(answer::event(&name, &body), now),
            Incoming::Request { seq, command } => {
                self.seq += 1;
                let no = message::refusal(self.seq, seq, &command);
                self.todo.push(Do::Send(no));
                self.tell(News::Refused(command));
            }
        }
    }

    fn flooded(&mut self, now: Instant) -> bool {
        if now.duration_since(self.flood.0) >= FLOOD_WINDOW {
            self.flood = (now, 0);
        }
        self.flood.1 += 1;
        self.flood.1 > FLOOD_MESSAGES_MAX
    }

    fn answered(&mut self, asked: Asked, outcome: Outcome, now: Instant) {
        let body = match outcome {
            Outcome::Done(body) => body,
            Outcome::Failed(why) => return self.failed(asked, why, now),
        };
        match asked {
            Asked::Initialize => {
                self.met = true;
                self.able.take(&body);
                if let Some(launch) = self.launch.take() {
                    self.ask(&Ask::Launch(launch), Asked::Launch, now);
                }
            }
            Asked::Breakpoints(placing) => {
                let placed = (placing.placed(&body))
                    .map_err(|_| "the adapter's answer has no breakpoints".to_owned());
                self.tell(News::Placed(placing.file, placed));
            }
            Asked::Panics => self.panics_placed(&body),
            Asked::Launch | Asked::ConfigurationDone | Asked::Throws => {}
            Asked::Order(stop, order) => {
                if let Some(answer) = order.answer(&body) {
                    self.told(stop, order, answer);
                }
            }
            Asked::FirstThreads => {
                let threads = answer::threads(&body).unwrap_or_default();
                self.thread = self.thread.or(threads.first().map(|thread| thread.id));
            }
            Asked::ToPause => {
                let threads = answer::threads(&body).unwrap_or_default();
                self.thread = self.thread.or(threads.first().map(|thread| thread.id));
                if self.state != State::Running {
                    return;
                }
                match threads.first() {
                    Some(thread) => self.pause(thread.id, now),
                    None => {
                        let none = Answer::Failed("the program has no thread to pause".into());
                        self.told(self.stops, Order::Pause, none);
                    }
                }
            }
            Asked::Disconnect => self.todo.push(Do::Close),
        }
        self.go_on(now);
    }

    fn failed(&mut self, asked: Asked, why: String, now: Instant) {
        match asked {
            Asked::Initialize | Asked::Launch | Asked::ConfigurationDone => {
                self.end(Over::Failed(why), now);
            }
            Asked::Breakpoints(placing) => {
                self.tell(News::Placed(placing.file, Err(why)));
                self.go_on(now);
            }
            Asked::Panics | Asked::Throws => {
                self.tell(News::NoStop(why));
                self.go_on(now);
            }
            Asked::Order(stop, order) => {
                // A step that was refused leaves the program where it stood.
                if order.moves()
                    && self.state == State::Running
                    && let Some(left) = self.left.take()
                {
                    self.state = State::Standing(left);
                }
                self.told(stop, order, Answer::Failed(why));
            }
            Asked::FirstThreads => {}
            Asked::ToPause => self.told(self.stops, Order::Pause, Answer::Failed(why)),
            Asked::Disconnect => self.todo.push(Do::Close),
        }
    }

    /// Goes on with the start as far as the answers so far allow.
    fn go_on(&mut self, now: Instant) {
        if self.ending() || !self.met {
            return;
        }
        if self.takes && !self.placed {
            self.placed = true;
            for file in self.files.clone() {
                self.place(file, now);
            }
            self.ask_for_halts(now);
        }
        let waits = |course: &Self, of: fn(&Asked) -> bool| {
            course.waiting.values().any(|waiting| of(&waiting.asked))
        };
        if self.placed
            && !self.configured
            && !waits(self, |asked| {
                matches!(asked, Asked::Breakpoints(_) | Asked::Panics | Asked::Throws)
            })
        {
            self.configured = true;
            if self.able.configuration_done {
                self.ask(&Ask::ConfigurationDone, Asked::ConfigurationDone, now);
                self.ask(&Ask::Threads, Asked::FirstThreads, now);
            }
        }
        if self.configured
            && self.state == State::Starting
            && !waits(self, |asked| {
                matches!(asked, Asked::Launch | Asked::ConfigurationDone)
            })
        {
            self.state = State::Running;
        }
    }

    fn event(&mut self, event: Event, now: Instant) {
        // At the end only what the program still says counts, and its code.
        if self.ending() && !matches!(event, Event::Output { .. } | Event::Exited { .. }) {
            return;
        }
        match event {
            Event::Initialized => {
                self.takes = true;
                self.go_on(now);
            }
            Event::Stopped(stopped) => self.stopped(stopped, now),
            Event::Continued { thread } => {
                let stands = match &self.state {
                    State::Standing(stand) => stand.stopped.thread,
                    _ => return,
                };
                if thread.is_none() || thread == stands {
                    self.left = None;
                    self.state = State::Running;
                }
            }
            Event::Exited { code } => {
                if let State::Ending(Over::Program(known)) = &mut self.state {
                    *known = known.or(code);
                } else if self.exited.is_none() && !self.ending() {
                    self.exited = Some((code, now + self.waits.end));
                }
            }
            Event::Terminated => {
                let code = self.exited.and_then(|(code, _)| code);
                self.end(Over::Program(code), now);
            }
            Event::Output { kind, text } => {
                if kind != OutputKind::Telemetry && !text.is_empty() {
                    self.tell(News::Output(kind, text));
                }
            }
            // The number is the adapter's word: what is its is looked up, and proven.
            Event::Process { pid: _ } => self.todo.push(Do::Look),
            Event::Breakpoint(placed) => self.tell(News::Moved(placed)),
            Event::Capabilities(able) => self.able.take(&able),
            Event::Other => {}
        }
    }

    fn stopped(&mut self, mut stopped: Stopped, now: Instant) {
        // Another thread that stops while the program stands does not take the person elsewhere, and
        // before `initialize` is answered there is no program.
        if !self.met || matches!(self.state, State::Standing(_)) {
            return;
        }
        self.stops += 1;
        self.left = None;
        self.thread = stopped.thread.or(self.thread);
        stopped.why = self.halts.why(&stopped);
        self.state = State::Standing(Stand {
            number: self.stops,
            stopped,
        });
        self.todo.push(Do::Look);
        self.pass_by(now);
    }

    /// Tells an answer, unless it is about a stop that is over.
    fn told(&mut self, stop: u64, order: Order, answer: Answer) {
        let stands = matches!(&self.state, State::Standing(stand) if stand.number == stop);
        if stands || order == Order::Pause {
            self.tell(News::Told(Told {
                stop,
                order,
                answer,
            }));
        }
    }

    fn tell(&mut self, news: News) {
        self.todo.push(Do::Tell(news));
    }
}

#[cfg(test)]
mod tests;
