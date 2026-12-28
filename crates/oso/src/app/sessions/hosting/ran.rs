//! The socket on which the hooks of the workers in Claude Code's own interface tell of their commands, while such
//! a worker runs or starts, and which workers' word is taken there (ADR 0352, section 5).
//!
//! Must not depend on: the lines the hooks send, or who sends them; the session side keeps the records and judges that.
//!
//! - **Only a session that another session started has these hooks.** One the person started tells nothing.
//! - A worker that came over a restart, or runs again, has a gap in its record, as what it did before was not
//!   heard here.

use std::collections::HashSet;
use std::time::Instant;

use super::Hosting;
use super::reports::started_by_another;
use crate::app::{App, UserEvent};
use crate::channel::{self, Channel};
use crate::sessions::hosted::Run;
use crate::sessions::ran::{Worker, Workers};
use crate::sessions::worker::SessionKey;

/// What oso hears of its workers' commands.
#[derive(Debug, Default)]
pub(super) struct Ran {
    workers: Workers,
    /// Those `workers` was last told of.
    running: Vec<Worker>,
    /// The sessions whose first process is still to run.
    new: HashSet<SessionKey>,
    socket: Socket,
}

#[derive(Debug, Default)]
enum Socket {
    #[default]
    Off,
    Starting,
    On(#[expect(dead_code, reason = "held: it listens until it is dropped")] Channel),
    /// It could not start: not tried again until no worker needs it.
    Failed,
}

impl Ran {
    pub(super) fn workers(&self) -> &Workers {
        &self.workers
    }

    /// Session `key` is a new one, whose record is whole from its first command on.
    pub(super) fn begins(&mut self, key: SessionKey) {
        self.new.insert(key);
    }
}

impl Hosting {
    /// Whether another session started session `key`, or is starting it: its hooks tell of its commands.
    pub(super) fn tells(&self, key: SessionKey) -> bool {
        // Only what no person started has an origin while it starts.
        (self.parents.contains_key(&key) && self.origins.contains_key(&key))
            || self.table.get(key).is_some_and(started_by_another)
    }

    /// The workers that run in Claude Code's own interface now.
    fn telling(&self) -> Vec<Worker> {
        (self.table.iter())
            .filter(|session| started_by_another(session))
            .filter(|session| matches!(session.run, Run::Running { .. }))
            .filter(|session| !self.natives.has(session.key))
            .filter_map(|session| {
                Some(Worker {
                    key: session.key,
                    id: session.id.clone(),
                    process: session.tui_process?,
                    home: session.directory.to_string_lossy().into_owned(),
                    whole: self.ran.new.contains(&session.key),
                    archived: session.archived,
                })
            })
            .collect()
    }
}

impl App {
    /// After each event: which workers run now, and the socket on while one does or starts.
    pub(super) fn sync_ran(&mut self) {
        let running = self.hosting.telling();
        let needed = !running.is_empty()
            || (self.hosting.starting.keys())
                .any(|key| self.hosting.tells(*key) && !self.hosting.natives.has(*key));
        let same = running.len() == self.hosting.ran.running.len()
            && (running.iter().zip(&self.hosting.ran.running))
                .all(|(now, then)| (now.key, now.process) == (then.key, then.process));
        if !same {
            let table = &self.hosting.table;
            let ran = &mut self.hosting.ran;
            ran.workers.run(&running, |key| table.get(key).is_some());
            for worker in &running {
                ran.new.remove(&worker.key);
            }
            ran.running = running;
        }
        match (&self.hosting.ran.socket, needed) {
            (Socket::Off, true) => self.start_ran_socket(),
            // One that starts is let go once it has.
            (Socket::On(_) | Socket::Failed, false) => self.hosting.ran.socket = Socket::Off,
            _ => {}
        }
    }

    fn start_ran_socket(&mut self) {
        let workers = self.hosting.ran.workers.clone();
        let hears = self.hosting.hears();
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-ran-socket-start".into())
            .spawn(move || {
                let started = channel::start_ran(move |caller| {
                    let place =
                        workers.judge(&caller.peer, caller.parent_started, Instant::now())?;
                    let (hears, workers) = (hears.clone(), workers.clone());
                    Some(Box::new(move |line: Option<&str>| {
                        if let (Some((key, id)), Some(hears)) = (place.take(line), hears) {
                            hears.heard(id, move || workers.to_keep(key));
                        }
                    }) as channel::ran::Take)
                });
                waker.send(UserEvent::RanSocketStarted(started));
            });
        self.hosting.ran.socket = match spawned {
            Ok(_) => Socket::Starting,
            Err(e) => {
                log::warn!("the hooks' socket: cannot start its thread: {e}");
                self.hosting.ran.workers.lost();
                Socket::Failed
            }
        };
    }

    /// The hooks' socket started, or could not: then no command of theirs can be checked.
    pub(in crate::app) fn ran_socket_started(&mut self, started: std::io::Result<Channel>) {
        self.hosting.ran.socket = match started {
            Ok(socket) => Socket::On(socket),
            Err(e) => {
                log::warn!("the hooks' socket did not start: {e}");
                self.hosting.ran.workers.lost();
                Socket::Failed
            }
        };
        self.sync_ran();
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::SystemTime;

    use super::{Hosting, Run, SessionKey};
    use crate::sessions::driver::Driver;
    use crate::sessions::hosted::{New, TuiProcess};
    use crate::sessions::identity::{Origin, SessionId};

    fn id(n: u8) -> SessionId {
        SessionId::from_random([n; 16])
    }

    /// A session that runs, which `origin` started.
    fn runs(hosting: &mut Hosting, n: u8, origin: Origin, parent: Option<SessionId>) -> SessionKey {
        let (key, _) = hosting.table.reserve(Path::new("/work"), "s");
        let new = New {
            native: false,
            driver: Driver::Claude,
            model: None,
            id: id(n),
            root: None,
            parent,
            origin,
            unasked_brief: None,
            changed: 1,
        };
        let session = hosting.table.add(key, new).unwrap();
        session.run = Run::Running { child: Some(77) };
        session.tui_process = Some(TuiProcess {
            pid: 77,
            started: Some(SystemTime::UNIX_EPOCH),
        });
        key
    }

    #[test]
    fn only_a_session_another_session_started_tells_and_only_while_it_runs() {
        let mut hosting = Hosting::default();
        let parent = runs(&mut hosting, 1, Origin::Person, None);
        // The person's own hand-off has a parent too.
        let handed = runs(&mut hosting, 2, Origin::Person, Some(id(1)));
        let worker = runs(&mut hosting, 3, Origin::Answered, Some(id(1)));
        let unasked = runs(&mut hosting, 4, Origin::Unasked, Some(id(1)));
        assert_eq!(
            [parent, handed, worker, unasked].map(|key| hosting.tells(key)),
            [false, false, true, true]
        );
        hosting.ran.begins(worker);
        let telling = |hosting: &Hosting| -> Vec<(SessionKey, bool)> {
            (hosting.telling().iter())
                .map(|worker| (worker.key, worker.whole))
                .collect()
        };
        assert_eq!(telling(&hosting), [(worker, true), (unasked, false)]);
        hosting.table.ended(unasked, Some(0), 2);
        assert_eq!(telling(&hosting), [(worker, true)]);
        assert!(hosting.tells(unasked), "a resume gets the hooks again");
    }

    #[test]
    fn a_session_being_started_by_another_tells_before_it_is_in_the_table() {
        let mut hosting = Hosting::default();
        hosting.parents.extend([(5, id(1)), (6, id(1))]);
        hosting.origins.insert(6, (Origin::Unasked, None));
        assert!(!hosting.tells(5), "the person's hand-off");
        assert!(hosting.tells(6));
        assert!(!hosting.tells(7));
    }
}
