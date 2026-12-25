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

/// One name asked for: the number in it, its listener's run, and the listener or why there is none.
#[cfg(unix)]
#[derive(Debug)]
pub(crate) struct Asked {
    pid: u32,
    run: u64,
    got: Result<Channel, String>,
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
        let known = Arc::clone(&self.known);
        let _taking = (known.taking.lock()).unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        let (gone, free) = (now + self.patience, now + self.patience.max(CLOSES));
        let needed = (found.looked.iter()).filter_map(|looked| match looked {
            Looked::Found(found) => name_of(found),
            Looked::Ended { .. } | Looked::Unfinished(_) => None,
        });
        let needed: HashSet<u32> = needed.collect();
        let mut asked = Vec::new();
        for pid in needed {
            if pid == std::process::id() || known.names().contains(&pid) {
                continue;
            }
            self.run += 1;
            let run = self.run;
            let got = loop {
                let waker = self.waker.clone();
                let send = move |request| waker.send(UserEvent::SessionSocket(request));
                match channel::start_sessions_of(pid, run, send) {
                    Err(e) if e.kind() == ErrorKind::AddrInUse && Instant::now() < gone => {}
                    Err(e) if e.kind() == ErrorKind::AlreadyExists && Instant::now() < free => {}
                    got => break got.map_err(|e| e.to_string()),
                }
                std::thread::sleep(AGAIN);
            };
            if got.is_ok() {
                known.names().insert(pid);
            }
            asked.push(Asked { pid, run, got });
        }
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
        for Asked { pid, run, got } in asked {
            match got {
                Ok(channel) => names.held.push((pid, run, channel)),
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
