//! The native sessions' hosts in oso's private directory, looked at and stopped (ADR 0312,
//! step 6b), for `session-hosts`, the hosts found at oso's start, and `oso hosts`.
//!
//! Must not depend on: `app` or the UI thread; [`look_all`] runs on a thread of its own, and
//! [`stop`] signals one process.
//!
//! - Each host is looked at as `oso_session_host::attach::look` proves it, at most
//!   [`AT_ONCE`] at once: a look takes no owner's place, and leaves the orphan timeout running.
//! - A host's start time is read before and after its look, and kept only where both agree:
//!   a stop then signals the process only while it is still the one that started then. A
//!   host unreachable or unverified is never stopped: the process with its ID may be another.
//! - A host's file replaced or removed since it started, as by an install, leaves it unverified
//!   too, and is said apart ([`Unseen::Replaced`]): the person then knows their own session's
//!   host in it, and oso still neither attaches nor signals it.
//! - A host whose socket takes no connection and whose process has gone is left out: its socket
//!   waits for the sweep of gone instances' files.
//! - A stop is `SIGTERM` to the host, given the person's `y`: the host ends `claude` as a stop
//!   does, then itself (ADR 0312, section 5). [`under`] says whether this process runs under a
//!   host, and so under its `claude`, which `oso hosts` refuses to stop from (section 4).

use std::collections::{HashMap, HashSet};
use std::io;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::time::{Duration, SystemTime};

use oso_platform::control::{ControlStream, descends};
use oso_platform::process::{self, Carried, Signal};
use oso_session_host::attach::{NotAttached, hosts, look};
use oso_session_host::wire::{Claude, End, Looked, Refusal, StateDir};

use crate::sessions::identity::SessionId;
use crate::sessions::registry::{self, Entry};
use crate::sessions::spaces::stored::is_plain;

pub mod cli;
pub mod restart_look;
#[cfg(test)]
mod tests;

/// What ends a host oso may not stop: its orphan timeout, at most half an hour (ADR 0312,
/// section 5). Nothing is known of the host itself, so this says only what any host does.
pub const ENDS_BY_ITSELF: &str = "a host ends at most 30 min after its oso has gone";

/// The hosts looked at at once.
pub const AT_ONCE: usize = 4;

/// A host in the private directory, as a look found it.
#[derive(Debug, Clone)]
pub struct Seen {
    pub pid: u32,
    /// When it started, if that held across its look.
    pub started: Option<SystemTime>,
    pub what: Result<Looked, Unseen>,
}

impl Seen {
    /// When it started, if it may be stopped: it was proven to be a host, and its start time
    /// held across its look.
    #[must_use]
    pub fn stoppable(&self) -> Option<SystemTime> {
        let proven = self.what.as_ref().map_or_else(|why| why.proven(), |_| true);
        self.started.filter(|_| proven)
    }
}

/// Why a host could not be looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unseen {
    /// Its socket took no connection, though its process runs.
    Unreachable,
    /// It is not the host its socket names, or does not run the host's code.
    Unverified,
    /// The file its program started from was replaced or removed since, as by an install, so
    /// it cannot be verified either.
    Replaced,
    /// A host of version 1, which refuses a look.
    Older,
    /// It shares no version with this oso.
    Unspoken,
    /// It refused this oso as unproven: another build's, or this process descends from its
    /// `claude`.
    Refused,
    /// It said nothing, or nothing that reads, within its time.
    Silent,
}

impl Unseen {
    /// Why a look found no host, from why it was not attached; `None` for one gone.
    #[must_use]
    pub fn of(why: &NotAttached, runs: bool) -> Option<Self> {
        Some(match why {
            NotAttached::Unreachable(_) if !runs => return None,
            NotAttached::Unreachable(_) => Self::Unreachable,
            NotAttached::Unproven => Self::Unverified,
            NotAttached::Replaced => Self::Replaced,
            NotAttached::Refused(Refusal::Malformed) => Self::Older,
            NotAttached::Refused(Refusal::Version) => Self::Unspoken,
            NotAttached::Refused(_) => Self::Refused,
            NotAttached::Malformed => Self::Silent,
        })
    }

    /// Whether the host was proven before it would not be looked at: the process listening
    /// on its socket is the one its name says, and runs the host's code. One unreachable or
    /// unverified may be any process that took a gone host's ID, and is never signalled.
    #[must_use]
    pub fn proven(self) -> bool {
        !matches!(self, Self::Unreachable | Self::Unverified | Self::Replaced)
    }

    /// Whether its socket took the connection, but what listens there could not be proven.
    #[must_use]
    pub fn unverified(self) -> bool {
        matches!(self, Self::Unverified | Self::Replaced)
    }

    /// What a row says of it.
    #[must_use]
    pub fn says(self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::Unverified => "unverified: not this oso's host",
            Self::Replaced => "unverified: its program was replaced or removed since it started",
            Self::Older => "from an older oso",
            Self::Unspoken => "from a newer oso",
            Self::Refused => "refused this oso",
            Self::Silent => "did not answer",
        }
    }
}

/// This oso's state directory, as a host names it.
///
/// # Errors
///
/// If the state directory is not known, or cannot be read.
pub fn state_dir() -> io::Result<StateDir> {
    let dir = oso_platform::privacy::state_dir().ok_or(io::ErrorKind::NotFound)?;
    let meta = std::fs::metadata(dir)?;
    Ok(StateDir {
        device: meta.dev(),
        inode: meta.ino(),
    })
}

/// Every host in the private directory, looked at speaking `versions`, each proven to run
/// `program`, the host's executable beside oso's; by process ID.
///
/// # Errors
///
/// If the private directory is not there, or cannot be read.
pub fn look_all(versions: (u32, u32), program: &Path) -> io::Result<Vec<Seen>> {
    let mut pids = hosts()?;
    pids.sort_unstable();
    let mut seen = Vec::with_capacity(pids.len());
    for some in pids.chunks(AT_ONCE) {
        std::thread::scope(|scope| {
            let looks: Vec<_> = (some.iter())
                .map(|&pid| scope.spawn(move || look_one(pid, versions, program)))
                .collect();
            seen.extend(
                looks
                    .into_iter()
                    .filter_map(|look| look.join().ok().flatten()),
            );
        });
    }
    Ok(seen)
}

/// Host `pid`, looked at; `None` if it has gone.
#[must_use]
pub fn look_one(pid: u32, versions: (u32, u32), program: &Path) -> Option<Seen> {
    let before = process::start_time(pid).ok().flatten();
    let looked = look(pid, versions, program);
    let after = process::start_time(pid).ok().flatten();
    let started = before.filter(|_| before == after);
    let what = match looked {
        Ok(looked) => Ok(looked),
        Err(why) => Err(Unseen::of(&why, after.is_some())?),
    };
    Some(Seen { pid, started, what })
}

/// The session of `sessions` whose `claude` runs under process `host`, by Claude Code's registry
/// `entries` and the parents the system names. It names a host that is not proven in what oso
/// says, and proves nothing: such a host is neither attached nor signalled for it.
#[must_use]
pub fn session_under(host: u32, sessions: &HashSet<String>, entries: &[Entry]) -> Option<String> {
    let id = |entry: &Entry| {
        entry
            .session_id
            .as_ref()
            .map(SessionId::as_str)
            .map(str::to_owned)
    };
    (entries.iter())
        .filter(|entry| id(entry).is_some_and(|id| sessions.contains(&id)))
        .filter(|entry| registry::liveness(entry, process::start_time) == registry::Live::Yes)
        .find(|entry| descends(entry.pid, host))
        .and_then(id)
}

/// Stops host `pid`, which started at `started`, with `SIGTERM`, if it is still that process:
/// it ends its `claude` as a stop does, then itself. Only at the person's `y`.
///
/// # Errors
///
/// `NotFound` once it has ended, or why the system did not send it.
pub fn stop(pid: u32, started: SystemTime) -> io::Result<()> {
    Carried::new(pid, started).signal(Signal::Terminate)
}

/// Whether this process runs under host `pid`: then also under its `claude`, the host's only
/// child, which may not stop it (ADR 0312, section 4). The far end of a pair this process made
/// is this process itself.
#[must_use]
pub fn under(pid: u32) -> bool {
    ControlStream::pair().is_ok_and(|(ours, _theirs)| ours.peer().descends_from(pid))
}

/// What a row of the hosts needs besides the host: this oso's state directory, the hosts it
/// has attached, the names of the sessions its record has, by id, and which of them have a driver
/// this oso does not know, with its name if that may be said (ADR 0341).
#[derive(Debug, Default)]
pub struct Known {
    pub state_dir: Option<StateDir>,
    pub here: HashSet<u32>,
    pub names: HashMap<String, String>,
    pub foreign: HashMap<String, Option<String>>,
}

impl Known {
    /// What the process of `seen`'s session is called: `claude`, unless its driver is not known.
    #[must_use]
    pub fn agent(&self, seen: &Seen) -> &'static str {
        let foreign = (seen.what.as_ref()).is_ok_and(|l| self.foreign.contains_key(&l.session));
        if foreign { "agent" } else { "claude" }
    }
}

/// One host's row: its process ID, then what [`about`] says.
#[must_use]
pub fn row(seen: &Seen, known: &Known) -> String {
    format!("{:>7}  {}", seen.pid, about(seen, known))
}

/// What a row says of a host after its process ID: its session, whose state directory, who
/// has it, and its `claude`; or why it could not be looked at.
#[must_use]
pub fn about(seen: &Seen, known: &Known) -> String {
    let looked = match &seen.what {
        Ok(looked) => looked,
        Err(why) => return why.says().to_owned(),
    };
    let session = (known.names.get(&looked.session)).unwrap_or(&looked.session);
    let session: String = session.chars().filter(|&c| is_plain(c)).collect();
    let place = if known.state_dir == Some(looked.state_dir) {
        "this state directory"
    } else {
        "another state directory"
    };
    let owner = match looked.owner {
        _ if known.here.contains(&seen.pid) => "attached here".to_owned(),
        Some(pid) => format!("another oso's ({pid})"),
        None => format!(
            "orphaned {}",
            ago(Duration::from_millis(looked.orphaned_ms))
        ),
    };
    let driver = match known.foreign.get(&looked.session) {
        None => String::new(),
        Some(None) => "  its driver is not known here".to_owned(),
        Some(Some(name)) => format!("  its driver is not known here ({name})"),
    };
    let ran = ran(looked.claude, known.agent(seen));
    format!("{session}  {place}  {owner}  {ran}{driver}")
}

/// How long, in whole minutes, or seconds under one.
fn ago(time: Duration) -> String {
    match time.as_secs() {
        s if s < 60 => format!("{s} s"),
        s => format!("{} min", s / 60),
    }
}

/// What a row says of a host's `claude`, called `agent`.
fn ran(claude: Claude, agent: &str) -> String {
    match claude {
        Claude::Running { .. } => format!("{agent} running"),
        Claude::Ended(End::Code(code)) => format!("{agent} ended, exit code {code}"),
        Claude::Ended(End::Signal(signal)) => format!("{agent} ended by signal {signal}"),
        Claude::Ended(End::Unknown) => format!("{agent} ended"),
    }
}
