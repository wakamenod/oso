//! The hosts an earlier oso left, attached at this one's start (ADR 0312, step 4b).
//!
//! Must not depend on: `app` or the UI thread; [`find`] runs on a thread of its own.
//!
//! - Only the host of a session the record has stopped is kept: `oso_session_host::attach`
//!   proves each before it says anything, and a host lets in only an oso of its state
//!   directory. One not attached, or let go, is logged only, and left to its orphan timeout.
//!   One that refuses as another oso has it is asked again within the time the caller gives:
//!   after a restart, the instance before has gone, and its connection's close is on its way
//!   (ADR 0312, step 5).
//! - A host whose `claude` ended is told that its end was read, so that it exits: the session
//!   stays stopped, and says how it ended.
//! - A host whose `claude` runs: what it replays is read, then its stream starts at once, as a
//!   host lets go of an owner that does not read. What the stream reads waits behind a [`Gate`]
//!   until the app has drawn the session's earlier turns.

use std::collections::HashSet;
use std::fmt;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use oso_platform::process;
use oso_session_host::attach::{Attached, NotAttached, attach, hosts};
use oso_session_host::wire::{
    Attach, Claude, End, Refusal, StateDir, ToHost, VERSIONS, write_frame,
};

use super::{Connected, HOST_WRITE, Host, replay};
use crate::sessions::stream::{Deliver, Out, Stream};

/// How often a host that another oso has is asked again.
const BUSY_AGAIN: Duration = Duration::from_millis(50);

/// A host attached whose `claude` runs, its stream started.
#[derive(Debug)]
pub struct Found {
    /// The session's id, as the host's hello names it.
    pub session: String,
    pub claude: u32,
    /// When `claude` started, as its host read it.
    pub claude_started: SystemTime,
    /// What the oso before kept in the host (`carry::host_blob`).
    pub blob: Vec<u8>,
    /// How long no oso was attached.
    pub orphaned: Duration,
    /// The last request of oso's that the host's log holds: the next is asked after it.
    pub asked: Option<u64>,
    pub stream: Stream,
    /// What the stream read, until the app opens it.
    pub gate: Gate,
}

/// What became of a host of a session the record has stopped.
#[derive(Debug)]
pub enum Looked {
    Found(Box<Found>),
    /// Its `claude` ended while no oso was attached, as `end` says; the host exits.
    Ended {
        session: String,
        end: End,
    },
}

/// Attaches each host in the private directory whose session `sessions` names, as the host
/// beside oso's executable proves it, asking again within `busy` one another oso has; the
/// others are logged only.
pub fn find(sessions: &HashSet<String>, busy: Duration) -> Vec<Looked> {
    let Some(program) = super::wanted() else {
        return Vec::new();
    };
    let pids = match hosts() {
        Ok(pids) => pids,
        Err(e) => {
            log::info!("session hosts: none looked for: {e}");
            return Vec::new();
        }
    };
    let hello = match attach_hello() {
        Ok(hello) => hello,
        Err(e) => {
            log::warn!("session hosts: none attached, as the state directory was not read: {e}");
            return Vec::new();
        }
    };
    (pids.into_iter())
        .filter_map(|pid| look(pid, hello, (program.path(), busy), sessions))
        .collect()
}

/// What `attach` gives, asked again every [`BUSY_AGAIN`] within `busy` while the host
/// refuses as another oso has it.
fn attach_within<T>(
    busy: Duration,
    mut attach: impl FnMut() -> Result<T, NotAttached>,
) -> Result<T, NotAttached> {
    let until = Instant::now() + busy;
    loop {
        match attach() {
            Err(NotAttached::Refused(Refusal::Busy)) if Instant::now() < until => {
                thread::sleep(BUSY_AGAIN);
            }
            attached => return attached,
        }
    }
}

/// oso's hello to a host: its versions and its state directory.
fn attach_hello() -> std::io::Result<Attach> {
    let dir = oso_platform::privacy::state_dir().ok_or(std::io::ErrorKind::NotFound)?;
    let meta = std::fs::metadata(dir)?;
    Ok(Attach {
        versions: VERSIONS,
        state_dir: StateDir {
            device: meta.dev(),
            inode: meta.ino(),
        },
    })
}

/// Host `pid`, attached if it is one of `sessions`' and proven to run `program`, asked again
/// within `busy` if another oso has it.
fn look(
    pid: u32,
    hello: Attach,
    (program, busy): (&Path, Duration),
    sessions: &HashSet<String>,
) -> Option<Looked> {
    let Attached {
        hello,
        mut connection,
        ..
    } = attach_within(busy, || attach(pid, hello, program))
        .inspect_err(|why| log::info!("session host {pid}: not attached: {why:?}"))
        .ok()?;
    if !sessions.contains(&hello.session) {
        log::info!("session host {pid}: let go: its session is not one this oso has stopped");
        return None;
    }
    let replay = replay::read(&mut connection, hello.floor, hello.pins.clone())
        .inspect_err(|e| log::info!("session host {pid}: let go: its replay did not read: {e}"))
        .ok()?;
    let (claude, started_ns) = match hello.claude {
        Claude::Running { pid, started_ns } => (pid, started_ns),
        Claude::Ended(end) => {
            // Its end read: the host exits once it is acked.
            if let Some(last) = replay.lines.last() {
                let _ = write_frame(&mut connection, &ToHost::Ack(last.line.seq).to_bytes());
            }
            return Some(Looked::Ended {
                session: hello.session,
                end,
            });
        }
    };
    // It is ended later by its id and its start, as it is no child of this oso's.
    let Ok(Some(started)) = process::start_time(pid) else {
        log::info!("session host {pid}: let go: when it started could not be read");
        return None;
    };
    connection.set_write_timeout(Some(HOST_WRITE)).ok()?;
    let gate = Gate::default();
    let asked = replay.asked;
    let connected = Connected {
        host: Host::Attached(process::Carried::new(pid, started)),
        connection,
        claude,
    };
    let stream = Stream::start_through(connected, Some(replay), gate.deliver())
        .inspect_err(|e| log::warn!("session host {pid}: its stream did not start: {e}"))
        .ok()?;
    Some(Looked::Found(Box::new(Found {
        session: hello.session,
        claude,
        claude_started: UNIX_EPOCH + Duration::from_nanos(started_ns),
        blob: hello.blob,
        orphaned: Duration::from_millis(hello.orphaned_ms),
        asked,
        stream,
        gate,
    })))
}

/// What a stream read, held until it is opened, then handed on as it comes.
#[derive(Clone, Default)]
pub struct Gate(Arc<Mutex<Held>>);

#[derive(Default)]
struct Held {
    outs: Vec<Out>,
    deliver: Option<Deliver>,
}

impl Gate {
    /// What the stream hands what it read to.
    fn deliver(&self) -> Deliver {
        let gate = self.clone();
        Box::new(move |out| {
            let mut held = gate.0.lock().unwrap_or_else(PoisonError::into_inner);
            match held.deliver.as_mut() {
                Some(deliver) => deliver(out),
                None => held.outs.push(out),
            }
        })
    }

    /// Hands what was held to `deliver`, in order, then each thing as it comes.
    pub fn open(&self, mut deliver: Deliver) {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for out in std::mem::take(&mut held.outs) {
            deliver(out);
        }
        held.deliver = Some(deliver);
    }
}

impl fmt::Debug for Gate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Gate")
    }
}

#[cfg(test)]
mod tests;
