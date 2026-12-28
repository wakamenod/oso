//! What the hooks of the workers in Claude Code's own interface told, a record for each worker, and whose word
//! is taken (ADR 0352, section 5).
//!
//! Must not depend on: `app`, the channel, sockets or files; the app hands it who connected and each line.
//!
//! - **Who tells is judged by processes alone:** it runs this program, and its parent is the `claude` of a
//!   worker that runs now, by process id and start. The hook names no session. A worker's own shell can pass
//!   for the hook with `exec`, so the record is that worker's word and never another's.
//! - What reaches a limit is dropped, and that worker's record has a gap from then on.
//! - The socket's threads write here, and no line wakes the UI thread. The lock is held for a moment only, never
//!   while a line is read or parsed.

pub mod hook;
mod line;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use oso_platform::control::Peer;
use serde_json::Value;

use super::hosted::TuiProcess;
use super::identity::SessionId;
use super::report::record::Record;
use super::report::reply::From;
use super::start::gone::same_start;
use super::worker::SessionKey;

/// The most lines served at once, and of one worker.
const MAX_SERVED: usize = 64;
const MAX_SERVED_OF_ONE: usize = 16;
/// The most lines of one worker in one [`LINES_WINDOW`].
const MAX_LINES: u32 = 2000;
const LINES_WINDOW: Duration = Duration::from_secs(10);
/// The most connections of others in one [`STRANGERS_WINDOW`]. Past it, hooks may have been turned away.
const MAX_STRANGERS: u32 = 600;
const STRANGERS_WINDOW: Duration = Duration::from_secs(60);

/// A worker that runs now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worker {
    pub key: SessionKey,
    pub id: SessionId,
    pub process: TuiProcess,
    /// Its session's directory.
    pub home: String,
    /// Its session began with this process, in this oso.
    pub whole: bool,
    /// Its session is archived, as one may be whose process a restart took over.
    pub archived: bool,
}

/// The records, shared with the socket's threads.
#[derive(Clone, Debug, Default)]
pub struct Workers(Arc<Mutex<Heard>>);

#[derive(Debug, Default)]
struct Heard {
    of: HashMap<SessionKey, One>,
    strangers: Rate,
}

#[derive(Debug)]
struct One {
    id: SessionId,
    /// `None` once it does not run.
    process: Option<TuiProcess>,
    record: Record,
    /// Its session is archived: nothing of it is written.
    archived: bool,
    served: usize,
    lines: Rate,
}

/// How many came since when.
#[derive(Debug, Default)]
struct Rate {
    since: Option<Instant>,
    count: u32,
}

impl Rate {
    /// Counts one more, and says whether that is within `most` in `window`.
    fn takes(&mut self, now: Instant, most: u32, window: Duration) -> bool {
        if (self.since).is_none_or(|since| now.duration_since(since) >= window) {
            *self = Self {
                since: Some(now),
                count: 0,
            };
        }
        self.count = self.count.saturating_add(1);
        self.count <= most
    }
}

impl Workers {
    fn heard(&self) -> MutexGuard<'_, Heard> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The workers that run now are `running`. A record stays while `kept` says so of its session; one of a
    /// session that runs again goes on, with a gap, as what it did meanwhile was not heard.
    pub fn run(&self, running: &[Worker], kept: impl Fn(SessionKey) -> bool) {
        let mut heard = self.heard();
        heard.of.retain(|key, _| kept(*key));
        for (key, one) in &mut heard.of {
            if !running.iter().any(|worker| worker.key == *key) {
                one.process = None;
            }
        }
        for worker in running {
            match heard.of.get_mut(&worker.key) {
                Some(one) if one.process == Some(worker.process) => {}
                Some(one) => {
                    one.process = Some(worker.process);
                    one.record.lost();
                }
                None => {
                    let record = Record::new(From::Hooks, worker.home.clone(), worker.whole);
                    let one = One {
                        id: worker.id.clone(),
                        process: Some(worker.process),
                        record,
                        archived: worker.archived,
                        served: 0,
                        lines: Rate::default(),
                    };
                    heard.of.insert(worker.key, one);
                }
            }
        }
    }

    /// `earlier` is what a file kept of session `key`, `id`, from before oso started: it goes before what was heard.
    pub fn earlier(&self, key: SessionKey, id: &SessionId, mut earlier: Record) {
        let mut heard = self.heard();
        match heard.of.get_mut(&key) {
            Some(one) => one.record.follows(earlier),
            None => {
                earlier.lost();
                let one = One {
                    id: id.clone(),
                    process: None,
                    record: earlier,
                    archived: false,
                    served: 0,
                    lines: Rate::default(),
                };
                heard.of.insert(key, one);
            }
        }
    }

    /// Whether session `id` is archived, and nothing of it is written then.
    pub fn archived(&self, id: &SessionId, archived: bool) {
        for one in self.heard().of.values_mut().filter(|one| one.id == *id) {
            one.archived = archived;
        }
    }

    /// The commands of session `key` as a file keeps them; none of one that is gone or archived.
    pub fn to_keep(&self, key: SessionKey) -> Option<Value> {
        let heard = self.heard();
        let one = heard.of.get(&key).filter(|one| !one.archived)?;
        Some(one.record.kept())
    }

    /// Something of every worker's may have been lost, as with no socket.
    pub fn lost(&self) {
        self.heard().lost();
    }

    /// Whose hook `peer` is, whose parent started at `parent_started`: its place for one line, or `None` if it is
    /// to be turned away.
    pub fn judge(
        &self,
        peer: &Peer,
        parent_started: Option<SystemTime>,
        now: Instant,
    ) -> Option<Place> {
        let mut heard = self.heard();
        let served: usize = heard.of.values().map(|one| one.served).sum();
        let own = |one: &One| {
            one.process.is_some_and(|process| {
                peer.parent.as_ref().map(|parent| parent.pid()) == Some(process.pid)
                    // With a start not known, a later process could have its id.
                    && matches!((parent_started, process.started), (Some(a), Some(b)) if same_start(a, b))
            })
        };
        let Some((key, one)) = heard.of.iter_mut().find(|(_, one)| own(one)) else {
            if !(heard.strangers).takes(now, MAX_STRANGERS, STRANGERS_WINDOW) {
                heard.lost();
            }
            return None;
        };
        // Its own hook where oso was replaced on disk as it runs (Linux tells by the file), so a line of it is lost.
        if !peer.runs_this_program {
            one.record.lost();
            return None;
        }
        let takes = one.lines.takes(now, MAX_LINES, LINES_WINDOW);
        if !takes || served >= MAX_SERVED || one.served >= MAX_SERVED_OF_ONE {
            one.record.lost();
            return None;
        }
        one.served += 1;
        Some(Place {
            workers: self.clone(),
            key: *key,
            told: false,
        })
    }

    /// Reads the record of session `key`, if it has one.
    pub fn with<T>(&self, key: SessionKey, read: impl FnOnce(&Record) -> T) -> Option<T> {
        self.heard().of.get(&key).map(|one| read(&one.record))
    }
}

impl Heard {
    fn lost(&mut self) {
        for one in self.of.values_mut() {
            one.record.lost();
        }
    }
}

/// A worker's place for one line. Given back with no line that could be read, its record has a gap.
#[derive(Debug)]
pub struct Place {
    workers: Workers,
    key: SessionKey,
    told: bool,
}

impl Place {
    /// Takes the line, `None` if none came whole. Whose record changed.
    pub fn take(mut self, line: Option<&str>) -> Option<(SessionKey, SessionId)> {
        let told = line.and_then(line::read)?;
        self.told = true;
        let mut heard = self.workers.heard();
        let one = heard.of.get_mut(&self.key)?;
        one.record.told(told);
        Some((self.key, one.id.clone()))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if let Some(one) = self.workers.heard().of.get_mut(&self.key) {
            one.served = one.served.saturating_sub(1);
            if !self.told {
                one.record.lost();
            }
        }
    }
}

#[cfg(test)]
mod tests;
