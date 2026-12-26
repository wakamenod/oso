//! The sessions' sockets this oso has beside its own: each under the name of an oso that has gone, for the
//! plugins of the sessions taken over from it (ADR 0341, step 7.4). A plugin connects again to the path it was
//! given as its opencode started, and to no other.
//!
//! Must not depend on: the sockets' threads, which stay behind the channel's requests.
//!
//! - A name is taken only once no process with its number runs (`ControlDir::listen_for_gone`), off the UI
//!   thread. One that cannot be taken leaves its session with nobody to ask: its opencode is told to
//!   end, and it resumes.
//! - A name stays as long as a session that knows it runs here, or hosts are looked for, and its host says it to the next oso.
//! - What comes there is heard as on this oso's own socket, and proven the same.

use std::collections::HashSet;
#[cfg(unix)]
use std::io::ErrorKind;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
#[cfg(unix)]
use std::time::{Duration, Instant};

use crate::app::App;
#[cfg(unix)]
use crate::app::UserEvent;
#[cfg(unix)]
use crate::channel;
use crate::channel::Channel;
#[cfg(unix)]
use crate::sessions::driver::Driver;
#[cfg(unix)]
use crate::sessions::stream::host::found::{Found, Hosts, Looked};
use crate::sessions::worker::SessionKey;

/// How often a name whose process still runs is asked for again.
#[cfg(unix)]
const AGAIN: Duration = Duration::from_millis(50);

/// How long a listener of this oso's own may take to close, whose name is taken again at once.
#[cfg(unix)]
const CLOSES: Duration = Duration::from_millis(500);

/// One name asked for: the number in it, and its listener with its run, or why there is none.
#[cfg(unix)]
#[derive(Debug)]
pub(crate) struct Asked {
    pid: u32,
    got: Result<(u64, Channel), String>,
}

/// The names this oso has.
#[derive(Debug, Default)]
pub(super) struct Names {
    /// Each with its listener's run.
    held: Vec<(u32, u64, Channel)>,
    /// The looks for hosts under way: none is let go meanwhile, as a look may count on it.
    looks: usize,
    known: Arc<Known>,
}

/// What the looks share, so that two at once never ask for one name twice.
#[derive(Debug, Default)]
struct Known {
    /// Held by the look that takes names now. Never locked on the UI thread.
    #[cfg(unix)]
    taking: Mutex<()>,
    /// The names listened at.
    names: Mutex<HashSet<u32>>,
}

impl Known {
    fn names(&self) -> MutexGuard<'_, HashSet<u32>> {
        self.names.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has `get` listen at each of `needed` that is not listened at yet, one look at a time: what came of
    /// each. Another look waits meanwhile, and then finds the names this one got.
    #[cfg(unix)]
    fn take<T, E>(
        &self,
        needed: HashSet<u32>,
        mut get: impl FnMut(u32) -> Result<T, E>,
    ) -> Vec<(u32, Result<T, E>)> {
        let _taking = self.taking.lock().unwrap_or_else(PoisonError::into_inner);
        let mut asked = Vec::new();
        for pid in needed {
            if self.names().contains(&pid) {
                continue;
            }
            let got = get(pid);
            if got.is_ok() {
                self.names().insert(pid);
            }
            asked.push((pid, got));
        }
        asked
    }
}

impl Names {
    pub(super) fn hears(&self, run: u64) -> bool {
        self.held.iter().any(|(_, known, _)| *known == run)
    }
}

/// What takes names on another thread than the UI's.
#[cfg(unix)]
pub(in crate::app) struct Taker {
    waker: crate::app::Waker,
    /// The first run that is free, as each listener has its own.
    run: u64,
    known: Arc<Known>,
    /// How long a name whose process still runs is waited for.
    patience: Duration,
}

#[cfg(unix)]
impl Taker {
    /// Takes the names that the sessions of `found` on opencode need, each once.
    /// One whose name cannot be taken has nobody to ask, so it is told to end.
    pub(in crate::app) fn take(mut self, found: &mut Hosts) -> Vec<Asked> {
        let needed = (found.looked.iter()).filter_map(|looked| match looked {
            Looked::Found(found) => name_of(found),
            Looked::Ended { .. } | Looked::Unfinished(_) => None,
        });
        let needed = needed.filter(|pid| *pid != std::process::id()).collect();
        let known = Arc::clone(&self.known);
        // From when it is this look's turn.
        let mut since = None;
        let asked = known.take(needed, |pid| {
            let since = *since.get_or_insert_with(Instant::now);
            self.run += 1;
            let run = self.run;
            self.at_name(pid, run, since).map(|channel| (run, channel))
        });
        let asked: Vec<Asked> = (asked.into_iter())
            .map(|(pid, got)| Asked { pid, got })
            .collect();
        let refused = |pid| {
            asked
                .iter()
                .any(|asked: &Asked| asked.pid == pid && asked.got.is_err())
        };
        found.end_unless(|found| match found.stream.driver() {
            Driver::Claude => true,
            Driver::Opencode => name_of(found).is_some_and(|pid| !refused(pid)),
        });
        asked
    }

    /// The listener `run` at the name with `pid` in it, asked for again until `since` is too long ago.
    fn at_name(&self, pid: u32, run: u64, since: Instant) -> Result<Channel, String> {
        let (gone, free) = (since + self.patience, since + self.patience.max(CLOSES));
        loop {
            let waker = self.waker.clone();
            let send = move |request| waker.send(UserEvent::SessionSocket(request));
            match channel::start_sessions_of(pid, run, send) {
                Err(e) if e.kind() == ErrorKind::AddrInUse && Instant::now() < gone => {}
                Err(e) if e.kind() == ErrorKind::AlreadyExists && Instant::now() < free => {}
                got => return got.map_err(|e| e.to_string()),
            }
            std::thread::sleep(AGAIN);
        }
    }
}

/// The number in the name of the socket that the plugin of `found`'s session knows, if it has one.
#[cfg(unix)]
fn name_of(found: &Found) -> Option<u32> {
    let on_opencode = found.stream.driver() == Driver::Opencode;
    on_opencode.then(|| crate::carry::host_blob::read(&found.blob).oso)?
}

#[cfg(unix)]
impl App {
    /// What takes the names a look for hosts needs until [`App::names_taken`] ends that look, waiting `patience` for one whose process still runs.
    pub(in crate::app) fn names_taker(&mut self, patience: Duration) -> Taker {
        /// More listeners than a look can need.
        const RUNS: u64 = 1 << 16;
        let permissions = &mut self.hosting.natives.permissions;
        let run = permissions.runs;
        permissions.runs += RUNS;
        permissions.names.looks += 1;
        Taker {
            waker: self.waker.clone(),
            run,
            known: Arc::clone(&permissions.names.known),
            patience,
        }
    }

    /// A look ended that asked for the names `asked`: each got is this oso's now.
    pub(in crate::app) fn names_taken(&mut self, asked: Vec<Asked>) {
        let names = &mut self.hosting.natives.permissions.names;
        names.looks = names.looks.saturating_sub(1);
        for Asked { pid, got } in asked {
            match got {
                Ok((run, channel)) => names.held.push((pid, run, channel)),
                Err(e) => log::warn!("the sessions' socket of oso {pid} is not taken: {e}"),
            }
        }
    }
}

impl App {
    /// After each event: a name that no session here knows any more goes.
    pub(super) fn sync_names(&mut self) {
        let natives = &mut self.hosting.natives;
        let names = &mut natives.permissions.names;
        if names.held.is_empty() || names.looks > 0 {
            return;
        }
        let adopting = &natives.resuming.adopting;
        let known: HashSet<u32> = (natives.map.iter())
            .filter(|(key, native)| native.stream.is_some() || adopting.takes(**key))
            .filter_map(|(_, native)| native.opencode.as_ref()?.name)
            .collect();
        // Dropping one closes its connections and removes the socket, on a thread.
        names.held.retain(|(pid, ..)| known.contains(pid));
        names.known.names().retain(|pid| known.contains(pid));
    }

    /// The number in the socket's name that the plugin of session `key` knows: what its host says to the
    /// next oso.
    pub(in crate::app::sessions::hosting::native) fn name_known_to(&self, key: SessionKey) -> u32 {
        let native = self.hosting.natives.map.get(&key);
        let name = native.and_then(|native| native.opencode.as_ref()?.name);
        name.unwrap_or_else(std::process::id)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::collections::HashSet;
    use std::sync::TryLockError;
    use std::sync::mpsc::channel;

    use super::Known;

    type Got = Result<(), &'static str>;

    #[test]
    fn a_look_that_comes_while_another_takes_a_name_does_not_ask_for_it_again() {
        let known = Known::default();
        let (starts, started) = channel();
        std::thread::scope(|scope| {
            let mut second = None;
            let first = known.take(HashSet::from([7]), |pid| -> Got {
                let starts = starts.clone();
                let known = &known;
                second = Some(scope.spawn(move || {
                    starts.send(()).unwrap();
                    known.take(HashSet::from([7, 8]), |pid| -> Got {
                        assert_eq!(pid, 8, "asked for twice");
                        Ok(())
                    })
                }));
                started.recv().unwrap();
                // The second has to wait for this one, wherever it is by now.
                assert!(matches!(
                    known.taking.try_lock(),
                    Err(TryLockError::WouldBlock)
                ));
                assert!(!known.names().contains(&pid));
                Ok(())
            });
            assert_eq!(first, [(7, Ok(()))]);
            assert_eq!(second.unwrap().join().unwrap(), [(8, Ok(()))]);
        });
        assert_eq!(*known.names(), HashSet::from([7, 8]));
    }

    #[test]
    fn a_name_that_was_not_got_is_asked_for_by_the_next_look() {
        let known = Known::default();
        let refused = known.take(HashSet::from([7]), |_| -> Got { Err("in use") });
        assert_eq!(refused, [(7, Err("in use"))]);
        assert!(known.names().is_empty());
        let got = known.take(HashSet::from([7]), |_| -> Got { Ok(()) });
        assert_eq!(got, [(7, Ok(()))]);
        // Listened at now.
        assert_eq!(
            known.take(HashSet::from([7]), |_| -> Got { Err("asked") }),
            []
        );
    }
}
