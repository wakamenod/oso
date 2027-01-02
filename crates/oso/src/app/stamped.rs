//! Histories of what the person chose, each choice with a stamp, which a thread of its own
//! keeps in a file of oso's state directory: the completion history (ADR 0295) and the prompts'
//! (ADR 0395). What a history
//! holds, its file's names and its bounds are its [`Entry`]'s; `history` has the rules of a
//! merge and a clear, `file` the file's, `thread` when it is read and written.
//!
//! Must not depend on: key presses, how a frame is drawn, or what any one history is for.
//!
//! - The file is read once, when it is first asked for. What was chosen before it is read is
//!   merged with it.
//! - A write waits `thread::QUIET` after the last choice, so that a run of choices writes once,
//!   and takes in what other instances wrote. A clear and a flush are written at once.
//! - The UI thread hands over jobs and takes events, and waits for the thread in a flush only.
//! - Nothing that was chosen reaches a log or a message of oso's.

mod file;
mod history;
mod thread;

use std::fmt;
use std::hash::Hash;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

use super::agent::sites::Names;
use super::{UserEvent, Waker};
#[cfg(test)]
pub(in crate::app) use file::parse;
#[cfg(test)]
pub(in crate::app) use file::text;
#[cfg(all(test, unix))]
pub(in crate::app) use file::{read, write};
pub(in crate::app) use history::{History, MAX_STAMP};
pub(crate) use thread::Event;
use thread::Job;

/// Where a history is kept, how its lines read, and how much of it there may be.
pub(crate) struct Store {
    /// What oso calls it, as `completion history`.
    pub(crate) called: &'static str,
    /// The file, its directory and its part, as the list of files no agent opens names them.
    pub(in crate::app) names: &'static Names,
    /// Held while a write reads, merges and replaces the file; it holds nothing.
    pub(crate) lock: &'static str,
    /// The thread's name.
    pub(crate) thread: &'static str,
    pub(crate) version: u64,
    /// What a line calls an entry's group and its text.
    pub(crate) keys: (&'static str, &'static str),
    /// A text chosen again in its group is there again, and not once at its latest stamp.
    pub(crate) repeats: bool,
    /// The most entries of a group, and the most groups.
    pub(crate) bounds: (usize, usize),
    /// The most bytes read or written of the file.
    pub(crate) max_bytes: u64,
}

/// One choice of a history: a text in a group, and when it was chosen. Its `Debug` never gives
/// the text.
pub(crate) trait Entry: Clone + fmt::Debug + Eq + Hash + Send + 'static {
    const STORE: Store;

    fn new(group: &str, text: &str, at: u64) -> Self;
    fn group(&self) -> &str;
    fn text(&self) -> &str;
    /// Its stamp, in milliseconds since the epoch.
    fn at(&self) -> u64;
    /// Whether it may be kept.
    fn kept(&self) -> bool;
}

/// Where the thread of a history reads and writes, and what it wakes.
pub(in crate::app) struct Place<E> {
    /// The directory the file is in: none in tests, and then no thread starts.
    pub(in crate::app) directory: Option<PathBuf>,
    pub(in crate::app) waker: Waker,
    pub(in crate::app) event: fn(Event<E>) -> UserEvent,
}

/// What the person should be told.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::app) enum Told {
    /// A clear is done, in memory and in the file, if there is one: how many it took out.
    Cleared(usize),
    Error(String),
}

/// A history in the app, and what keeps it.
#[derive(Debug)]
pub(in crate::app) struct Kept<E> {
    history: History<E>,
    /// The file was asked for.
    asked: bool,
    /// Something was chosen since the thread was last handed the history.
    unsaved: bool,
    /// How many choices the clear under way took out.
    clearing: usize,
    /// That it is not written was said once.
    said: bool,
    jobs: Option<Sender<Job<E>>>,
}

impl<E> Default for Kept<E> {
    fn default() -> Self {
        Self {
            history: History::default(),
            asked: false,
            unsaved: false,
            clearing: 0,
            said: false,
            jobs: None,
        }
    }
}

/// Now, in milliseconds since the epoch.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX))
}

impl<E: Entry> Kept<E> {
    pub(in crate::app) fn history(&self) -> &History<E> {
        &self.history
    }

    /// Notes that the person chose `text` in `group` now.
    pub(in crate::app) fn note(&mut self, group: &str, text: &str) {
        self.history.note(group, text, now());
        self.unsaved = true;
    }

    /// Whether [`Kept::sync`] has something for the thread.
    pub(in crate::app) fn waits(&self) -> bool {
        !self.asked || self.unsaved
    }

    /// Asks for the file once, and hands the history to the thread if it changed.
    pub(in crate::app) fn sync(&mut self, place: Place<E>) {
        let reads = !std::mem::replace(&mut self.asked, true);
        let writes = std::mem::take(&mut self.unsaved);
        let write = writes.then(|| Job::Write {
            history: self.history.clone(),
            clears: false,
        });
        let jobs = (reads.then_some(Job::Read).into_iter()).chain(write);
        self.send(place, jobs);
    }

    /// Takes every choice out, here and in the file, which other instances' next writes follow.
    /// What to tell now, if the thread will not say it.
    pub(in crate::app) fn clear(&mut self, place: Place<E>) -> Option<Told> {
        self.clearing += self.history.clear(now());
        self.unsaved = false;
        let job = Job::Write {
            history: self.history.clone(),
            clears: true,
        };
        // With no directory there is no file.
        let filed = place.directory.is_some();
        if self.send(place, [job]) {
            return None;
        }
        Some(match filed {
            false => self.cleared(),
            true => Told::Error(format!(
                "The {}'s file is not cleared: its thread could not start",
                E::STORE.called
            )),
        })
    }

    fn cleared(&mut self) -> Told {
        Told::Cleared(std::mem::take(&mut self.clearing))
    }

    /// Hands `jobs` to the thread, started at the first; with no directory, to none. Whether a
    /// thread has them.
    fn send(&mut self, place: Place<E>, jobs: impl IntoIterator<Item = Job<E>>) -> bool {
        let Some(directory) = place.directory else {
            return false;
        };
        if self.jobs.is_none() {
            let (waker, event) = (place.waker, place.event);
            let started = thread::start(directory, move |done| {
                let _ = waker.send(event(done));
            });
            match started {
                Ok(jobs) => self.jobs = Some(jobs),
                Err(e) => log::warn!("the {} will not be kept: {e}", E::STORE.called),
            }
        }
        let thread = &self.jobs;
        (jobs.into_iter())
            .all(|job| (thread.as_ref()).is_some_and(|thread| thread.send(job).is_ok()))
    }

    /// The thread did something: whether the history here may have changed with it, and what to
    /// tell.
    pub(in crate::app) fn took(&mut self, event: Event<E>) -> (bool, Option<Told>) {
        let called = E::STORE.called;
        match event {
            Event::Known(history) => {
                self.history.merge(&history);
                (true, None)
            }
            Event::Cleared(history) => {
                self.history.merge(&history);
                (true, Some(self.cleared()))
            }
            Event::NotRead(why) => {
                // Its writes fail for the same reason: said once.
                self.said = true;
                let told =
                    format!("The {called} is not read, and its file is left as it is: {why}");
                (false, Some(Told::Error(told)))
            }
            Event::NotCleared(why) => {
                self.clearing = 0;
                let told =
                    format!("The {called} is cleared here, but its file is left as it is: {why}");
                (false, Some(Told::Error(told)))
            }
            Event::NotWritten(why) => {
                let said = std::mem::replace(&mut self.said, true);
                let told = Told::Error(format!("The {called} is not kept: {why}"));
                (false, (!said).then_some(told))
            }
        }
    }

    /// Asks the thread to say whether all it was handed is written, if it was handed any.
    pub(in crate::app) fn flush(&self) -> Option<Receiver<bool>> {
        let (done, answer) = mpsc::sync_channel(1);
        let jobs = self.jobs.as_ref()?;
        jobs.send(Job::Flush(done)).ok().map(|()| answer)
    }
}
