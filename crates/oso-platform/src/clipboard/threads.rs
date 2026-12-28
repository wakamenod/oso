//! The clipboard's two threads: a worker that owns the system's clipboard, and the front,
//! which answers the host in time (ADR 0074).
//!
//! Must not depend on: the backends' own modules; a worker gets its backend from the
//! factory it is given.
//!
//! The worker does what it is given in order, and may wait on another process. The front
//! hands it one job at a time: a write while no read is out, or the newest write held
//! until the read is answered, so writes never queue behind a stuck read. A read gets an
//! answer within the answer time, [`Contents::NoAnswer`] if the worker has none. A worker
//! still on a read after the give-up time is left to finish on its own, and a new one
//! takes over, so one read that never returns costs one [`Event::NotAnswering`], not the
//! clipboard for the rest of the session. What a worker left behind says afterwards is
//! dropped. An image read is a read too, but nothing waits on it: it gets its answer when the
//! worker has one, or [`ImageContents::NoAnswer`] at the give-up time, when its worker is left
//! behind in the same way. A look at the types alone ([`Event::HasType`]) is a read too, answered
//! within its own, shorter time, as a held key waits on it.
//!
//! A write that asks to be cleared leaves the front a clear: the write's id, the change count
//! after it and when it is due (ADR 0283). A newer write that reaches the clipboard drops it.
//! When it is due, the front hands the worker the count, which empties the clipboard only if
//! its count is still that one, so a worker that takes over from one left behind can do it
//! too. A clear waits in the front while a read is out, after the write held there, as a
//! write does. An exit's clear goes to the worker in order behind the writes before it, so it
//! finds the last of them on the clipboard.

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use super::{Backend, Contents, Event, Fingerprint, Found, ImageContents, MAX_IMAGE, MakeText};

/// A write the host asked for.
pub(super) struct WriteJob {
    pub(super) id: u64,
    pub(super) concealed: bool,
    pub(super) clear_after: Option<Duration>,
    pub(super) text: MakeText,
}

/// What the front gives a worker.
enum Job {
    Write(WriteJob),
    /// Text of at most this many bytes.
    Read(usize),
    ReadImage,
    HasType(&'static str),
    /// Empty the clipboard if its count is still `count`, the write `id`'s.
    ClearIf {
        id: u64,
        count: i64,
    },
    /// Empty the clipboard now if it still holds the write `id`: the worker's own last write
    /// if that is the one, else `count`, the front's due clear for it, if any.
    ClearNow {
        id: u64,
        count: Option<i64>,
    },
}

/// A clear a write asked for, due `at`.
struct Clear {
    at: Instant,
    id: u64,
    count: i64,
}

/// What reaches the front: from the host, or from a worker of a given generation.
pub(super) enum Message {
    Write(WriteJob),
    Read(usize),
    ReadImage,
    HasType(&'static str),
    ClearNow(u64),
    Written {
        id: u64,
        fingerprint: Fingerprint,
        /// The change count after it, if the system has one.
        count: Option<i64>,
        clear_after: Option<Duration>,
    },
    Cleared {
        id: u64,
        cleared: bool,
    },
    Found {
        worker: u64,
        contents: Contents,
    },
    FoundImage {
        worker: u64,
        contents: ImageContents,
    },
    FoundType {
        worker: u64,
        present: Option<bool>,
    },
    /// The host's handle went: end once the worker has done its work.
    Close,
}

/// How long the front waits before it answers for a read, and for a look at the types, and
/// before it leaves a worker behind.
#[derive(Clone, Copy)]
pub(super) struct Timing {
    pub(super) answer: Duration,
    pub(super) types: Duration,
    pub(super) give_up: Duration,
}

/// Makes a backend for each new worker.
pub(super) type Factory = Box<dyn FnMut() -> Box<dyn Backend + Send> + Send>;

/// Starts the front's thread, which starts the first worker. Returns where messages go.
pub(super) fn start(
    make: Factory,
    max_read: usize,
    timing: Timing,
    report: impl Fn(Event) + Send + 'static,
) -> io::Result<Sender<Message>> {
    let (messages, inbox) = mpsc::channel();
    let mut front = Front {
        make,
        max_read,
        timing,
        keys: RandomState::new(),
        messages: messages.clone(),
        jobs: None,
        worker: 0,
        reading: None,
        pending: None,
        clear: None,
        pending_clear: None,
    };
    front.new_worker()?;
    thread::Builder::new()
        .name("clipboard answers".into())
        .spawn(move || front.run(&inbox, &report))?;
    Ok(messages)
}

/// What a read the worker is on reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reads {
    Text,
    Image,
    Types,
}

/// A read the worker is on: when it began, whether the host has had its answer, and what it
/// reads.
struct Reading {
    since: Instant,
    answered: bool,
    reads: Reads,
}

struct Front {
    make: Factory,
    max_read: usize,
    timing: Timing,
    keys: RandomState,
    messages: Sender<Message>,
    /// Where the current worker takes jobs.
    jobs: Option<Sender<Job>>,
    /// The current worker's generation.
    worker: u64,
    reading: Option<Reading>,
    /// The newest write, held while the worker is on a read.
    pending: Option<WriteJob>,
    /// The clear the last write that reached the clipboard asked for, until it is due.
    clear: Option<Clear>,
    /// A clear held while the worker is on a read, to go after `pending`.
    pending_clear: Option<Job>,
}

impl Front {
    /// Starts a worker over a new backend. The one before, if any, ends once its jobs are
    /// done, and what it says is dropped.
    fn new_worker(&mut self) -> io::Result<()> {
        self.worker += 1;
        let (jobs, work) = mpsc::channel();
        let worker = self.worker;
        let backend = (self.make)();
        let (max_read, keys, answers) = (self.max_read, self.keys.clone(), self.messages.clone());
        thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || run_worker(backend, worker, max_read, &keys, &work, &answers))?;
        self.jobs = Some(jobs);
        Ok(())
    }

    /// When the front must act next with no message: answer for a read, or give up on it.
    fn read_deadline(&self) -> Option<Instant> {
        self.reading.as_ref().map(|reading| {
            reading.since
                + match reading.reads {
                    _ if reading.answered => self.timing.give_up,
                    Reads::Image => self.timing.give_up,
                    Reads::Text => self.timing.answer,
                    Reads::Types => self.timing.types,
                }
        })
    }

    /// When the front must act next with no message: for a read, or a clear that is due.
    fn deadline(&self) -> Option<Instant> {
        let clear = self.clear.as_ref().map(|clear| clear.at);
        [self.read_deadline(), clear].into_iter().flatten().min()
    }

    /// The time has come for a read or a clear, or both.
    fn tick(&mut self, report: &impl Fn(Event)) {
        let now = Instant::now();
        if self.clear.as_ref().is_some_and(|clear| clear.at <= now)
            && let Some(Clear { id, count, .. }) = self.clear.take()
        {
            self.send_clear(Job::ClearIf { id, count });
        }
        if self.read_deadline().is_some_and(|at| at <= now) {
            self.late(report);
        }
    }

    /// The write `id` reached the clipboard, which counts `count` after it: it replaces the
    /// clear before it, and leaves one of its own if it asked to be cleared.
    fn written(
        &mut self,
        id: u64,
        count: Option<i64>,
        clear_after: Option<Duration>,
        report: &impl Fn(Event),
    ) {
        self.clear = None;
        match (clear_after, count) {
            (Some(after), Some(count)) => {
                self.clear = Some(Clear {
                    at: Instant::now() + after,
                    id,
                    count,
                });
            }
            // No clipboard to clear.
            (Some(_), None) => report(Event::Cleared { id, cleared: false }),
            (None, _) => {}
        }
    }

    /// The host asks to clear the write `id` now. The due clear goes with it: its count is the
    /// one to look for, if it is this write's.
    fn clear_now(&mut self, id: u64) {
        let count = self
            .clear
            .take()
            .filter(|clear| clear.id == id)
            .map(|clear| clear.count);
        self.send_clear(Job::ClearNow { id, count });
    }

    /// Hands the worker a clear, or holds it while a read is out.
    fn send_clear(&mut self, job: Job) {
        if self.reading.is_some() {
            self.pending_clear = Some(job);
        } else {
            self.send(job);
        }
    }

    fn run(mut self, inbox: &Receiver<Message>, report: &impl Fn(Event)) {
        loop {
            let message = match self.deadline() {
                Some(at) => {
                    match inbox.recv_timeout(at.saturating_duration_since(Instant::now())) {
                        Ok(message) => message,
                        Err(RecvTimeoutError::Timeout) => {
                            self.tick(report);
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                None => match inbox.recv() {
                    Ok(message) => message,
                    Err(_) => return,
                },
            };
            match message {
                Message::Write(write) if self.reading.is_some() => self.pending = Some(write),
                Message::Write(write) => self.send(Job::Write(write)),
                Message::Read(_) if self.reading.is_some() => {
                    report(Event::Read(Contents::NoAnswer));
                }
                Message::Read(max) => self.start_read(Job::Read(max), Reads::Text),
                Message::ReadImage if self.reading.is_some() => {
                    report(Event::Image(ImageContents::NoAnswer));
                }
                Message::ReadImage => self.start_read(Job::ReadImage, Reads::Image),
                Message::HasType(_) if self.reading.is_some() => report(Event::HasType(None)),
                Message::HasType(name) => self.start_read(Job::HasType(name), Reads::Types),
                Message::ClearNow(id) => self.clear_now(id),
                Message::Written {
                    id,
                    fingerprint,
                    count,
                    clear_after,
                } => {
                    report(Event::Written { id, fingerprint });
                    self.written(id, count, clear_after, report);
                }
                // From any worker, as one left behind may still have cleared.
                Message::Cleared { id, cleared } => report(Event::Cleared { id, cleared }),
                Message::Found { worker, contents } if worker == self.worker => {
                    if self.reading.take().is_some_and(|reading| !reading.answered) {
                        report(Event::Read(contents));
                    }
                    self.send_pending();
                }
                Message::FoundImage { worker, contents } if worker == self.worker => {
                    if self.reading.take().is_some_and(|reading| !reading.answered) {
                        report(Event::Image(contents));
                    }
                    self.send_pending();
                }
                Message::FoundType { worker, present } if worker == self.worker => {
                    if self.reading.take().is_some_and(|reading| !reading.answered) {
                        report(Event::HasType(present));
                    }
                    self.send_pending();
                }
                // From a worker left behind.
                Message::Found { .. } | Message::FoundImage { .. } | Message::FoundType { .. } => {}
                Message::Close => return,
            }
        }
    }

    /// Hands the worker `job`, a read of what `reads` says.
    fn start_read(&mut self, job: Job, reads: Reads) {
        self.send(job);
        self.reading = Some(Reading {
            since: Instant::now(),
            answered: false,
            reads,
        });
    }

    /// A read's time has come: answer for it, or, past the give-up time, leave its worker
    /// behind.
    fn late(&mut self, report: &impl Fn(Event)) {
        let Some(reading) = &mut self.reading else {
            return;
        };
        if reading.reads == Reads::Image {
            // Its one answer, at the give-up time.
            report(Event::Image(ImageContents::NoAnswer));
        } else if !reading.answered {
            reading.answered = true;
            report(if reading.reads == Reads::Types {
                Event::HasType(None)
            } else {
                Event::Read(Contents::NoAnswer)
            });
            return;
        } else {
            report(Event::NotAnswering);
        }
        self.reading = None;
        if self.new_worker().is_err() {
            // No thread to replace it: writes go to the stuck one, behind its read.
            return;
        }
        self.send_pending();
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            // A worker ends only when its channel goes, so a send does not fail.
            let _ = jobs.send(job);
        }
    }

    fn send_pending(&mut self) {
        if let Some(write) = self.pending.take() {
            self.send(Job::Write(write));
        }
        if let Some(clear) = self.pending_clear.take() {
            self.send(clear);
        }
    }
}

/// A worker: does each job in order, and sends what came of it.
fn run_worker(
    mut backend: Box<dyn Backend + Send>,
    worker: u64,
    max_read: usize,
    keys: &RandomState,
    work: &Receiver<Job>,
    answers: &Sender<Message>,
) {
    let fingerprint = |text: &str| Fingerprint {
        len: text.len(),
        hash: keys.hash_one(text),
    };
    let mut own = None;
    // The last write, if it asked to be cleared: its id and the change count after it.
    let mut own_clear: Option<(u64, i64)> = None;
    // A job taken from the queue while looking for a newer write.
    let mut next = None;
    loop {
        let Some(job) = next.take().or_else(|| work.recv().ok()) else {
            return;
        };
        let message = match job {
            Job::Write(mut write) => {
                // A newer write replaces one not yet done, so kills in a row cost one
                // write, and a read waits behind one at most.
                while let Ok(later) = work.try_recv() {
                    match later {
                        Job::Write(newer) => write = newer,
                        other => {
                            next = Some(other);
                            break;
                        }
                    }
                }
                let text = (write.text)();
                own = backend.write(&text, write.concealed);
                own_clear = write.clear_after.and(own).map(|count| (write.id, count));
                Message::Written {
                    id: write.id,
                    fingerprint: fingerprint(&text),
                    count: own,
                    clear_after: write.clear_after,
                }
            }
            Job::ClearIf { id, count } => Message::Cleared {
                id,
                cleared: clear_if(&mut *backend, Some(count), &mut own, &mut own_clear),
            },
            Job::ClearNow { id, count } => {
                // The worker's own last write, if it is that one, else the front's count.
                let mine = own_clear
                    .filter(|&(of, _)| of == id)
                    .map(|(_, count)| count);
                Message::Cleared {
                    id,
                    cleared: clear_if(&mut *backend, mine.or(count), &mut own, &mut own_clear),
                }
            }
            Job::Read(max) => Message::Found {
                worker,
                contents: match backend.change_count() {
                    Some(count) if Some(count) == own => Contents::Own,
                    _ => match backend.read(max.min(max_read)) {
                        Found::Text { text, concealed } => Contents::Text {
                            fingerprint: fingerprint(&text),
                            text,
                            concealed,
                        },
                        Found::Nothing => Contents::Nothing,
                        Found::TooLarge => Contents::TooLarge,
                    },
                },
            },
            // oso writes only text, so its own write holds no image to skip.
            Job::ReadImage => Message::FoundImage {
                worker,
                contents: backend.read_image(MAX_IMAGE),
            },
            // Nor a type another app marks its text with: its own write is never one.
            Job::HasType(name) => Message::FoundType {
                worker,
                present: match backend.change_count() {
                    Some(count) if Some(count) == own => Some(false),
                    _ => backend.has_type(name),
                },
            },
        };
        if answers.send(message).is_err() {
            return;
        }
    }
}

/// Empties the clipboard if its change count is still `count`, and says whether it did. What
/// the clipboard holds then, nothing, counts as its own, so a read after it reads no text, and
/// no write of its own is left to clear.
fn clear_if(
    backend: &mut (dyn Backend + Send),
    count: Option<i64>,
    own: &mut Option<i64>,
    own_clear: &mut Option<(u64, i64)>,
) -> bool {
    if count.is_none() || backend.change_count() != count {
        return false;
    }
    *own = backend.clear();
    *own_clear = None;
    true
}
