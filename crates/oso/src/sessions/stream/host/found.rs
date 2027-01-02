//! The hosts an earlier oso left, attached at this one's start (ADR 0312, step 4b).
//!
//! Must not depend on: `app` or the UI thread; [`find`] runs on a thread of its own.
//!
//! - Each host is looked at first (step 6b), as `crate::sessions::hosts` looks: a host of
//!   another state directory is left alone, and only an orphaned host of this one whose session
//!   the record has stopped is attached. `oso_session_host::attach` proves each before it says
//!   anything, and a host lets in only an oso of its state directory. A host of version 1,
//!   which refuses a look, is attached as step 4b attached it, and kept only if its session is
//!   one stopped here.
//! - Another oso's host is left to it; within the time the caller gives, it is asked again:
//!   after a restart, the instance before has gone, and its connection's close is on its way
//!   (ADR 0312, step 5).
//! - Each host of this state directory not attached, and each that could not be looked at, is
//!   [`Left`], with why: the app's echo counts them, and a stopped session's row says why its
//!   host was not attached. Each is left to its orphan timeout.
//! - A host whose blob names a driver this oso does not know (ADR 0341) is let go before
//!   anything it replays is read or acked, whether its process runs or ended: nothing is lost,
//!   and it goes back to its orphan timeout, which starts again.
//! - A host whose `claude` ended is told that its end was read, so that it exits: the session
//!   stays stopped, and says how it ended.
//! - One whose opencode was still starting is told to end, and its session resumes once it has gone: no line
//!   of it says how to go on (ADR 0341, step 7.4). The caller hands on the others first, then waits once for
//!   all of these ([`wait_gone`]).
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

use crate::sessions::driver::Driver;
use oso_platform::process;
use oso_session_host::attach::{Attached, NotAttached, attach, hosts};
use oso_session_host::wire::{Attach, Claude, End, Refusal, StateDir, ToHost, write_frame};

use super::again::Read;
use super::{Connected, HOST_WRITE, Host};
use crate::carry::host_blob;
use crate::sessions::hosts::{Seen, Unseen, look_one, session_under};
use crate::sessions::registry;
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
    /// What names each turn's end its host replays that has a name.
    pub results: Vec<String>,
    /// What names each message its host replays that Claude Code says it took.
    pub taken: Vec<String>,
    /// Of one on opencode, whether a message went to it.
    pub prompted: bool,
    /// The conversation its host's log names, of one on opencode.
    pub conversation: Option<String>,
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
        /// The conversation its host's log names, of one on opencode.
        conversation: Option<String>,
        /// Whether its host's log shows that opencode never opened one.
        never_opened: bool,
    },
    /// Its opencode cannot go on with this oso, and was told to end: the session resumes once it has gone
    /// (ADR 0341, step 7.4).
    Unfinished(Unfinished),
}

/// A session whose opencode was still starting as the oso before went, or whose plugin cannot find this
/// one.
#[derive(Debug, Clone)]
pub struct Unfinished {
    pub session: String,
    /// The opencode told to end, and when it started.
    pub pid: u32,
    pub started: SystemTime,
    /// What the oso before kept in the host.
    pub blob: Vec<u8>,
    /// Whether a message went to it.
    pub prompted: bool,
    /// The conversation its host's log names. The record may have none: the oso before wrote it a moment after
    /// opencode opened it, and may have crashed first.
    pub conversation: Option<String>,
    /// Whether its host's log shows that it never opened a conversation.
    pub never_opened: bool,
}

/// How long the opencodes that were told to end are waited for, all together: longer than a host's grace
/// before `SIGKILL`.
const GONE_WITHIN: Duration = Duration::from_secs(6);

impl Unfinished {
    /// Whether its opencode may still run: then nothing else may work in its conversation.
    fn runs(&self) -> bool {
        process::Carried::new(self.pid, self.started)
            .runs()
            .unwrap_or(true)
    }
}

/// Waits until each of `ending` has gone, for [`GONE_WITHIN`] at most over all.
pub fn wait_gone(ending: &[Unfinished]) {
    wait_gone_within(ending, GONE_WITHIN);
}

fn wait_gone_within(ending: &[Unfinished], limit: Duration) {
    let until = Instant::now() + limit;
    while ending.iter().any(Unfinished::runs) && Instant::now() < until {
        thread::sleep(BUSY_AGAIN);
    }
}

impl Hosts {
    /// Tells each session found that this oso cannot take over, as `takes` says, to end. Nothing is waited
    /// for.
    pub fn end_unless(&mut self, takes: impl Fn(&Found) -> bool) {
        for looked in &mut self.looked {
            if let Looked::Found(found) = looked
                && !takes(found)
            {
                found.stream.kill();
                *looked = Looked::Unfinished(Unfinished {
                    session: std::mem::take(&mut found.session),
                    pid: found.claude,
                    started: found.claude_started,
                    blob: std::mem::take(&mut found.blob),
                    prompted: found.prompted,
                    conversation: found.conversation.take(),
                    never_opened: false,
                });
            }
        }
    }

    /// Those told to end.
    pub fn unfinished(&self) -> Vec<Unfinished> {
        (self.looked.iter())
            .filter_map(|looked| match looked {
                Looked::Unfinished(unfinished) => Some(unfinished.clone()),
                _ => None,
            })
            .collect()
    }
}

/// A host not attached: one of this state directory, or one that could not be looked at.
#[derive(Debug, Clone)]
pub struct Left {
    pub pid: u32,
    /// When it started, if it was proven a host and that held across its look: it may be
    /// stopped then.
    pub started: Option<SystemTime>,
    /// When it started, if that held across its look, proven or not: whether it still runs is
    /// told by it.
    pub began: Option<SystemTime>,
    /// Its session, if its look or its hello said; of one not verified, the session whose
    /// `claude` runs under it (`session_under`), for what oso says alone.
    pub session: Option<String>,
    pub why: Why,
}

/// Why a host was not attached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Another oso has it, the one with this ID if its look said.
    Owned(Option<u32>),
    /// Its session is not one this oso has stopped.
    NotStopped,
    /// It could not be looked at.
    Unseen(Unseen),
    /// Its blob names a driver this oso does not know (ADR 0341).
    Driver,
    /// Its look read, but it was not attached, or its replay or stream did not start.
    NotAttached,
}

impl Why {
    /// Why the person's `a` did not attach the host.
    #[must_use]
    pub fn not_attached(self) -> &'static str {
        match self {
            Self::Owned(_) => "another oso has it",
            Self::NotStopped => "its session is not one stopped here",
            Self::Unseen(unseen) => unseen.says(),
            Self::Driver => "this oso does not know its driver",
            Self::NotAttached => "it could not be attached",
        }
    }

    /// What a stopped session's row says of its host, if it is this session's.
    #[must_use]
    pub fn says(self) -> Option<&'static str> {
        match self {
            Self::Owned(_) => Some("its host runs it for another oso"),
            Self::Driver => Some("its host runs a driver this oso does not know"),
            Self::NotAttached => Some("its host could not be attached"),
            Self::Unseen(unseen) if unseen.unverified() => {
                Some("its host could not be verified when oso started")
            }
            Self::NotStopped | Self::Unseen(_) => None,
        }
    }
}

/// What [`find`] found: the hosts attached, and those left.
#[derive(Debug, Default)]
pub struct Hosts {
    pub looked: Vec<Looked>,
    pub left: Vec<Left>,
}

/// Looks at each host in the private directory, as the host beside oso's executable proves
/// it, then attaches each orphaned one of this state directory whose session `sessions`
/// names, asking again within `busy` one another oso has.
pub fn find(sessions: &HashSet<String>, busy: Duration) -> Hosts {
    let mut found = Hosts::default();
    let Some(program) = super::present() else {
        return found;
    };
    let pids = match hosts() {
        Ok(pids) => pids,
        Err(e) => {
            log::info!("session hosts: none looked for: {e}");
            return found;
        }
    };
    let hello = match attach_hello() {
        Ok(hello) => hello,
        Err(e) => {
            log::warn!("session hosts: none attached, as the state directory was not read: {e}");
            return found;
        }
    };
    for pid in pids {
        match one(pid, hello, (program.path(), busy), sessions) {
            Some(Ok(looked)) => found.looked.push(looked),
            Some(Err(left)) => {
                log::info!("session host {pid}: not attached: {:?}", left.why);
                found.left.push(left);
            }
            None => {}
        }
    }
    name_unverified(&mut found.left, sessions);
    found
}

/// Names the session of each host of `left` not verified, whose look said none: the one of
/// `sessions` whose `claude` runs under it.
fn name_unverified(left: &mut [Left], sessions: &HashSet<String>) {
    let unnamed = |left: &Left| matches!(left.why, Why::Unseen(why) if why.unverified());
    if !left.iter().any(unnamed) {
        return;
    }
    let entries = registry::directory().map_or_else(Vec::new, |dir| registry::read(&dir));
    for left in left.iter_mut().filter(|left| unnamed(left)) {
        left.session = session_under(left.pid, sessions, &entries);
    }
}

/// Host `pid` alone, for the person's `a` in `*Session Hosts*` (step 7a): looked at, then
/// attached as [`find`] attaches one, only if it is an orphaned host of this state directory
/// whose session is `session`, one this oso has stopped. Another oso's is not waited for. Both
/// lists are empty when it is gone or another state directory's.
pub fn attach_one(pid: u32, session: String) -> Hosts {
    let mut found = Hosts::default();
    let Some(program) = super::present() else {
        return found;
    };
    let hello = match attach_hello() {
        Ok(hello) => hello,
        Err(e) => {
            log::warn!(
                "session host {pid}: not attached, as the state directory was not read: {e}"
            );
            return found;
        }
    };
    let sessions = HashSet::from([session]);
    match one(pid, hello, (program.path(), Duration::ZERO), &sessions) {
        Some(Ok(looked)) => found.looked.push(looked),
        Some(Err(left)) => {
            log::info!("session host {pid}: not attached: {:?}", left.why);
            found.left.push(left);
        }
        None => {}
    }
    found
}

/// Host `pid`, looked at, then attached if it is an orphaned one of this state directory and
/// one of `sessions`'; `None` for one gone, or of another state directory.
fn one(
    pid: u32,
    hello: Attach,
    (program, busy): (&Path, Duration),
    sessions: &HashSet<String>,
) -> Option<Result<Looked, Left>> {
    let seen = look_one(pid, super::versions(), program)?;
    let left = |session: Option<String>, why| {
        Err(Left {
            pid,
            started: seen.stoppable(),
            began: seen.started,
            session,
            why,
        })
    };
    let session = match choose(&seen, hello.state_dir, sessions, busy) {
        Choice::Skip => return None,
        Choice::Leave(session, why) => return Some(left(session, why)),
        Choice::Attach(session) => session,
    };
    match look(pid, hello, (program, busy), sessions) {
        Ok(looked) => Some(Ok(looked)),
        Err(Taken::Elsewhere) => None,
        // The owner its look said, if it still had one after the time given.
        Err(Taken::Not(said, Why::Owned(None))) => {
            let owner = seen.what.as_ref().ok().and_then(|looked| looked.owner);
            Some(left(said.or(session), Why::Owned(owner)))
        }
        Err(Taken::Not(said, why)) => Some(left(said.or(session), why)),
    }
}

/// What to do with a host, from its look.
#[derive(Debug, PartialEq, Eq)]
enum Choice {
    /// Another state directory's: left alone, and not counted.
    Skip,
    /// Attach it; its session, if its look said.
    Attach(Option<String>),
    /// Leave it, with its session if its look said, and why.
    Leave(Option<String>, Why),
}

/// What to do with host `seen`, for an oso of `ours` that has stopped `sessions`, asking
/// again within `busy` one another oso has.
fn choose(seen: &Seen, ours: StateDir, sessions: &HashSet<String>, busy: Duration) -> Choice {
    match &seen.what {
        Ok(looked) if looked.state_dir != ours => Choice::Skip,
        Ok(looked) if !sessions.contains(&looked.session) => {
            Choice::Leave(Some(looked.session.clone()), Why::NotStopped)
        }
        Ok(looked) if looked.owner.is_some() && busy.is_zero() => {
            Choice::Leave(Some(looked.session.clone()), Why::Owned(looked.owner))
        }
        Ok(looked) => Choice::Attach(Some(looked.session.clone())),
        // A host of version 1 refuses a look: it is attached as step 4b attached it.
        Err(Unseen::Older) => Choice::Attach(None),
        Err(why) => Choice::Leave(None, Why::Unseen(*why)),
    }
}

/// Why a host proven was not taken.
enum Taken {
    /// It is another state directory's.
    Elsewhere,
    /// Why not, and its session if its hello said.
    Not(Option<String>, Why),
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
        versions: super::versions(),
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
) -> Result<Looked, Taken> {
    let attached =
        attach_within(busy, || attach(pid, hello, program)).map_err(|why| match why {
            NotAttached::Refused(Refusal::StateDir) => Taken::Elsewhere,
            NotAttached::Refused(Refusal::Busy) => Taken::Not(None, Why::Owned(None)),
            why => Taken::Not(
                None,
                Unseen::of(&why, true).map_or(Why::NotAttached, Why::Unseen),
            ),
        })?;
    taken(attached, sessions)
}

/// The host of `attached`, which said its hello, taken if it is one of `sessions`' and of a driver
/// this oso knows; else let go, nothing acked.
fn taken(attached: Attached, sessions: &HashSet<String>) -> Result<Looked, Taken> {
    let not = |session: &str| Taken::Not(Some(session.to_owned()), Why::NotAttached);
    let Attached {
        pid,
        hello,
        mut connection,
    } = attached;
    if !sessions.contains(&hello.session) {
        log::info!("session host {pid}: let go: its session is not one this oso has stopped");
        return Err(Taken::Not(Some(hello.session), Why::NotStopped));
    }
    let Some(driver) = Driver::of(host_blob::driver(&hello.blob).as_ref()) else {
        log::info!("session host {pid}: let go: this oso does not know its session's driver");
        return Err(Taken::Not(Some(hello.session), Why::Driver));
    };
    let hooked = !host_blob::read(&hello.blob).own_permissions;
    let log = (hello.floor, hello.pins.clone());
    let replay = Read::of(driver, &mut connection, log, hooked)
        .inspect_err(|e| log::info!("session host {pid}: let go: its replay did not read: {e}"))
        .map_err(|_| not(&hello.session))?;
    let (claude, started_ns) = match hello.claude {
        Claude::Running { pid, started_ns } => (pid, started_ns),
        Claude::Ended(end) => {
            // Its end read: the host exits once it is acked.
            if let Some(last) = replay.last {
                let _ = write_frame(&mut connection, &ToHost::Ack(last).to_bytes());
            }
            return Ok(Looked::Ended {
                session: hello.session,
                end,
                conversation: replay.conversation,
                never_opened: replay.never_opened,
            });
        }
    };
    // It is ended later by its id and its start, as it is no child of this oso's.
    let Ok(Some(started)) = process::start_time(pid) else {
        log::info!("session host {pid}: let go: when it started could not be read");
        return Err(not(&hello.session));
    };
    let host = Host::Attached(process::Carried::new(pid, started));
    let claude_started = UNIX_EPOCH + Duration::from_nanos(started_ns);
    let Some(talk) = replay.talk else {
        log::info!("session host {pid}: ended: its opencode was still starting");
        host.terminate();
        return Ok(Looked::Unfinished(Unfinished {
            session: hello.session,
            pid: claude,
            started: claude_started,
            blob: hello.blob,
            prompted: replay.prompted,
            conversation: replay.conversation,
            never_opened: replay.never_opened,
        }));
    };
    (connection.set_write_timeout(Some(HOST_WRITE))).map_err(|_| not(&hello.session))?;
    let gate = Gate::default();
    let connected = Connected {
        host,
        connection,
        claude,
        claude_started,
    };
    let stream = Stream::start_through(talk, connected, replay.before, gate.deliver())
        .inspect_err(|e| log::warn!("session host {pid}: its stream did not start: {e}"))
        .map_err(|_| not(&hello.session))?;
    Ok(Looked::Found(Box::new(Found {
        session: hello.session,
        claude,
        claude_started,
        blob: hello.blob,
        orphaned: Duration::from_millis(hello.orphaned_ms),
        asked: replay.asked,
        results: replay.results,
        taken: replay.taken,
        prompted: replay.prompted,
        conversation: replay.conversation,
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
