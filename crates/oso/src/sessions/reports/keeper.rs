//! The thread that writes and reads the reports' files, so that the UI thread and the hooks' socket wait for no disk
//! (ADR 0352, section 11).
//!
//! Must not depend on: the app, the channel or the UI thread.
//!
//! - One thread does every job, in the order they were asked: what a file kept is read before anything new is written
//!   to it.
//! - A TUI worker's commands are written [`GATHER`] after the first one new, many of them at once. What a crash takes
//!   with it lies in the gap that the record says it has.
//! - What goes wrong is logged with no path.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{Filed, Kept};
use crate::sessions::identity::SessionId;

/// How long new commands gather before they are written.
const GATHER: Duration = Duration::from_secs(2);

/// Gives a worker's commands as they are now; none if it has no record any more.
type Commands = Box<dyn Fn() -> Option<Value> + Send>;
/// Is told what each session asked for has, on the keeper's thread.
type Done = Box<dyn FnOnce(Vec<(SessionId, Option<Kept>)>) + Send>;

#[derive(Default)]
pub struct Keeper(Option<Sender<Work>>);

/// Tells the keeper from another thread that a worker's commands changed.
#[derive(Clone, Debug)]
pub struct Hears {
    jobs: Sender<Work>,
    state: PathBuf,
}

/// The sessions whose files are to be read, under a state directory.
#[derive(Debug)]
pub struct Asked {
    pub state: PathBuf,
    pub ids: Vec<SessionId>,
}

enum Work {
    Read(Asked, Done),
    Filed(PathBuf, SessionId, Box<Filed>),
    Heard(PathBuf, SessionId, Commands),
    Remove(PathBuf, SessionId),
    Flush(Sender<()>),
}

impl std::fmt::Debug for Keeper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keeper").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Work {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Work").finish_non_exhaustive()
    }
}

impl Hears {
    /// The commands of session `id` changed; `commands` gives them once they are written.
    pub fn heard(&self, id: SessionId, commands: impl Fn() -> Option<Value> + Send + 'static) {
        let work = Work::Heard(self.state.clone(), id, Box::new(commands));
        let _ = self.jobs.send(work);
    }
}

impl Keeper {
    /// Reads what `asked` names, then tells `done`. Whether a thread does it.
    pub fn read(
        &mut self,
        asked: Asked,
        done: impl FnOnce(Vec<(SessionId, Option<Kept>)>) + Send + 'static,
    ) -> bool {
        self.send(Work::Read(asked, Box::new(done)))
    }

    /// Writes `filed` as the report of session `id`, and leaves its commands as they are kept.
    pub fn filed(&mut self, state: PathBuf, id: SessionId, filed: Filed) {
        self.send(Work::Filed(state, id, Box::new(filed)));
    }

    /// Removes what is kept of session `id`: it was archived.
    pub fn remove(&mut self, state: PathBuf, id: SessionId) {
        self.send(Work::Remove(state, id));
    }

    /// Has everything asked of it written now, and tells what it returns once that is done; none if it was asked nothing.
    pub fn flush(&self) -> Option<Receiver<()>> {
        let (done, written) = mpsc::channel();
        self.0.as_ref()?.send(Work::Flush(done)).ok()?;
        Some(written)
    }

    /// What tells it of commands from another thread; none if it has no thread.
    pub fn hears(&mut self, state: PathBuf) -> Option<Hears> {
        let jobs = self.jobs()?.clone();
        Some(Hears { jobs, state })
    }

    fn send(&mut self, work: Work) -> bool {
        self.jobs().is_some_and(|jobs| jobs.send(work).is_ok())
    }

    /// Its thread, started with the first job.
    fn jobs(&mut self) -> Option<&Sender<Work>> {
        if self.0.is_none() {
            let (jobs, inbox) = mpsc::channel();
            let started = thread::Builder::new()
                .name("oso-reports".into())
                .spawn(move || run(&inbox));
            match started {
                Ok(_) => self.0 = Some(jobs),
                Err(e) => log::warn!("could not start the thread that keeps reports: {e}"),
            }
        }
        self.0.as_ref()
    }
}

/// Does the jobs of `inbox` until nobody can send one, and writes what gathered then.
fn run(inbox: &Receiver<Work>) {
    let mut heard: HashMap<SessionId, (PathBuf, Commands)> = HashMap::new();
    let mut due: Option<Instant> = None;
    loop {
        let work = match due {
            None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(due) => inbox.recv_timeout(due.saturating_duration_since(Instant::now())),
        };
        let over = matches!(work, Err(RecvTimeoutError::Disconnected));
        let mut flushed = None;
        match work {
            Ok(Work::Heard(state, id, commands)) => {
                heard.insert(id, (state, commands));
                due.get_or_insert_with(|| Instant::now() + GATHER);
            }
            Ok(Work::Read(asked, done)) => {
                let kept = asked.ids.into_iter().map(|id| {
                    let kept = super::read(&asked.state, &id).unwrap_or_else(|e| {
                        log::warn!("a kept report was not read: {}", e.kind());
                        None
                    });
                    (id, kept)
                });
                done(kept.collect());
            }
            Ok(Work::Filed(state, id, filed)) => change(&state, &id, |kept| {
                kept.filed = Some(*filed);
            }),
            Ok(Work::Remove(state, id)) => {
                heard.remove(&id);
                if let Err(e) = super::remove(&state, &id) {
                    log::warn!("a kept report was not removed: {}", e.kind());
                }
            }
            Ok(Work::Flush(done)) => flushed = Some(done),
            Err(_) => {}
        }
        if over || flushed.is_some() || due.is_some_and(|due| due <= Instant::now()) {
            due = None;
            for (id, (state, commands)) in heard.drain() {
                if let Some(commands) = commands() {
                    change(&state, &id, |kept| kept.commands = Some(commands));
                }
            }
        }
        if let Some(done) = flushed {
            let _ = done.send(());
        }
        if over {
            return;
        }
    }
}

/// Writes what is kept of session `id` as `change` makes it.
fn change(state: &std::path::Path, id: &SessionId, change: impl FnOnce(&mut Kept)) {
    let written = super::read(state, id).and_then(|kept| {
        let mut kept = kept.unwrap_or_default();
        change(&mut kept);
        super::write(state, id, &kept)
    });
    if let Err(e) = written {
        log::warn!("a report was not kept: {}", e.kind());
    }
}
