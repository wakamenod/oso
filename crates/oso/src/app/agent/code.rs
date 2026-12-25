//! The agent channel's `outline` in the app (ADR 0350): what the open buffers say of the file is
//! taken here, on the UI thread, and the file is opened, judged, read and parsed on a thread of
//! its own, `oso-agent-code`.
//!
//! Must not depend on: key presses or how a frame is drawn. The UI thread never touches the file
//! system or parses here.
//!
//! - One thread takes the calls in turn, at most [`MAX_WAITING`] waiting, and keeps its compiled
//!   queries. It is not one of the highlighting threads, so no agent holds up a buffer's colours.
//! - A call is answered within [`WITHIN`], or the server says it was not. One whose time has
//!   passed is dropped unread.
//! - `*Agent*` is told how each call ended, in words of oso's own, never a path or a name.
//! - A read that hangs, as on a mount gone away, holds its thread: the next call after its time
//!   starts a second one, and there are never more than [`MAX_THREADS`].

use std::collections::VecDeque;
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use oso_core::buffer::{Buffer, WhyWithheld};
use oso_syntax::Queries;
use serde_json::json;

use super::super::{App, UserEvent};
use super::sites::is_remembered_file;
use crate::channel::outline::{FILE_BYTES, outline};
use crate::channel::protocol::{NO_OUTLINE, OUTLINE_WITHIN as WITHIN};
use crate::channel::server::Reply;
use crate::channel::sight::unreadable;
use crate::loader::{NotForTheAgent, open_for_the_agent};

/// The most calls that wait for the thread.
const MAX_WAITING: usize = 8;

/// The most threads, the second only while the first hangs.
const MAX_THREADS: usize = 2;

/// Each thread's stack, as the highlighting threads' (ADR 0111, as built).
const STACK: usize = 8 << 20;

const WAITING: &str = "other agents' calls are waiting; try again in a moment";
const SECRET: &str = "the file may hold secrets, so nothing of it is given; ask the person";
const LOADING: &str = "the file is open and still loading; try again";
const PERSONS: &str = "only the person reads that file";
const KEPT: &str = "that file is one the person keeps for themselves";
const SEVERAL_NAMES: &str = "the file has more than one name; ask the person";
const NO_PROJECT: &str = "the file is in no project: read it with your own tools";
const UNREADABLE: &str = "the file could not be read";

/// A file an open buffer holds, by each path known of it and its device and inode.
#[derive(Debug)]
struct Held {
    paths: Vec<PathBuf>,
    identity: Option<(u64, u64)>,
}

impl Held {
    fn of(buffer: &Buffer) -> Option<Self> {
        let baseline = buffer.baseline();
        let paths: Vec<PathBuf> = (buffer.path().map(Path::to_path_buf).into_iter())
            .chain(baseline.map(|baseline| baseline.location.clone()))
            .collect();
        let identity = baseline.and_then(|baseline| baseline.file?.identity);
        (!paths.is_empty()).then_some(Self { paths, identity })
    }

    /// Whether it is the file asked for at `asked`, whose path led through `names`.
    fn is(&self, asked: &Path, names: &[PathBuf], identity: Option<(u64, u64)>) -> bool {
        (self.identity.is_some() && self.identity == identity)
            || (self.paths.iter()).any(|path| path == asked || names.contains(path))
    }
}

/// What a call asks, with what the open buffers say, as the UI thread found them.
#[derive(Debug)]
struct Ask {
    path: PathBuf,
    /// The files of buffers that may hold secrets.
    secret: Vec<Held>,
    /// The files of buffers still loading, not judged yet.
    loading: Vec<Held>,
    /// The files of buffers withheld from agents.
    persons: Vec<Held>,
    /// The files of buffers with edits that are not on disk.
    unsaved: Vec<Held>,
}

/// Takes how a call ended to `*Agent*`.
type Ended = Box<dyn FnOnce(&'static str) + Send>;

/// How a call ended, for `*Agent*`.
const GIVEN: &str = "outline";
const REFUSED: &str = "outline: refused";
const LATE: &str = "outline: not done in time";

/// A call that waits, and since when.
struct Call {
    ask: Ask,
    asked: Instant,
    reply: Sender<Reply>,
    ended: Ended,
}

impl Call {
    /// Whether its time has passed by `now`.
    fn is_late(&self, now: Instant) -> bool {
        now.duration_since(self.asked) >= WITHIN
    }

    /// Ends it once its time has passed. The server may have said so already, in these words.
    fn end_late(self) {
        let _ = self.reply.send(Err(NO_OUTLINE.into()));
        (self.ended)(LATE);
    }

    /// Refuses it with `why`.
    fn refuse(self, why: &str) {
        let _ = self.reply.send(Err(why.into()));
        (self.ended)(REFUSED);
    }
}

/// The threads that read code for agents, through what they share. Dropping it ends them at
/// their next wait.
#[derive(Default)]
pub(super) struct Readers {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Readers {
    /// Never the paths asked for.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Readers").finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// Wakes a thread when a call waits, or when the threads are to end.
    ready: Condvar,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Call>,
    threads: usize,
    /// When each call that runs was taken.
    running: Vec<Instant>,
    stopped: bool,
}

impl State {
    /// Whether a call that comes now needs a new thread: there is none, or each hangs.
    fn needs_a_thread(&self, now: Instant) -> bool {
        self.threads == self.running.len()
            && self.threads < MAX_THREADS
            && (self.running.iter()).all(|&taken| now.duration_since(taken) >= WITHIN)
    }
}

fn lock(shared: &Shared) -> MutexGuard<'_, State> {
    shared.state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Readers {
    fn drop(&mut self) {
        lock(&self.shared).stopped = true;
        self.shared.ready.notify_all();
    }
}

impl Readers {
    /// Has `call` answered on the thread, started at the first call, or refuses it when too many
    /// wait.
    fn send(&self, call: Call) {
        let now = Instant::now();
        let mut state = lock(&self.shared);
        // Those nobody waits for any more take no place, though the thread they wait for hangs.
        while let Some(late) = state.waiting.pop_front_if(|call| call.is_late(now)) {
            late.end_late();
        }
        if state.waiting.len() >= MAX_WAITING {
            drop(state);
            return call.refuse(WAITING);
        }
        if state.needs_a_thread(now) {
            match start(&self.shared) {
                Ok(()) => state.threads += 1,
                Err(e) => log::warn!("agent channel: cannot start the code thread: {e}"),
            }
        }
        state.waiting.push_back(call);
        drop(state);
        self.shared.ready.notify_one();
    }
}

fn start(shared: &Arc<Shared>) -> io::Result<()> {
    let shared = Arc::clone(shared);
    thread::Builder::new()
        .name("oso-agent-code".into())
        .stack_size(STACK)
        .spawn(move || work(&shared))
        .map(|_| ())
}

/// Takes calls in turn, until the app goes or another thread has nothing to do.
fn work(shared: &Shared) {
    let mut queries = Queries::new();
    let mut state = lock(shared);
    loop {
        if state.stopped {
            return;
        }
        let Some(call) = state.waiting.pop_front() else {
            // One idle thread is enough: the other was started while this one hung.
            if state.threads > state.running.len() + 1 {
                state.threads -= 1;
                return;
            }
            state = (shared.ready.wait(state)).unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        let taken = Instant::now();
        state.running.push(taken);
        drop(state);
        let answered = panic::catch_unwind(AssertUnwindSafe(|| answer(call, &mut queries)));
        if answered.is_err() {
            log::warn!("an agent's outline panicked; it gets no answer");
            queries = Queries::new();
        }
        state = lock(shared);
        if let Some(at) = state.running.iter().position(|&other| other == taken) {
            state.running.swap_remove(at);
        }
    }
}

/// Answers `call`, unless its time has passed: the server has answered then.
fn answer(call: Call, queries: &mut Queries) {
    let until = call.asked + WITHIN;
    let outline = if call.is_late(Instant::now()) {
        None
    } else {
        outline_of(&call.ask, queries, until)
    };
    match outline {
        Some(Ok(text)) => {
            let _ = call.reply.send(Ok(json!({ "text": text })));
            (call.ended)(GIVEN);
        }
        Some(Err(why)) => call.refuse(&why),
        None => call.end_late(),
    }
}

/// The outline of the file `ask` names, or what the agent is told; `None` once `until` passed.
/// Nothing is read before the file opened is judged.
fn outline_of(ask: &Ask, queries: &mut Queries, until: Instant) -> Option<Result<String, String>> {
    let refused = |why: &str| Some(Err(why.to_owned()));
    let file = match open_for_the_agent(&ask.path) {
        Ok(file) => file,
        Err(why) => return Some(Err(said(why))),
    };
    let is = |held: &Held| held.is(&ask.path, file.names(), file.identity());
    if ask.secret.iter().any(is) {
        return refused(SECRET);
    }
    if ask.loading.iter().any(is) {
        return refused(LOADING);
    }
    if ask.persons.iter().any(is) {
        return refused(PERSONS);
    }
    if file.names().iter().any(|name| is_remembered_file(name)) {
        return refused(KEPT);
    }
    let home = oso_platform::privacy::home().and_then(|home| std::fs::canonicalize(home).ok());
    // Trust does not matter: nothing of the project runs (ADR 0350).
    let project =
        (file.names().last()).and_then(|real| crate::project::detect(real, home.as_deref(), &[]));
    if project.is_none() {
        return refused(NO_PROJECT);
    }
    let unsaved = ask.unsaved.iter().any(is);
    match file.read(FILE_BYTES) {
        Ok(bytes) => outline((&ask.path, &bytes), unsaved, queries, until),
        Err(why) => Some(Err(said(why))),
    }
}

/// What the agent is told of a file nothing is given of.
fn said(why: NotForTheAgent) -> String {
    match why {
        NotForTheAgent::Secret => SECRET.into(),
        NotForTheAgent::SeveralNames => SEVERAL_NAMES.into(),
        NotForTheAgent::TooLarge => {
            format!("the file is larger than {} MiB", FILE_BYTES >> 20)
        }
        NotForTheAgent::Unreadable => UNREADABLE.into(),
    }
}

impl App {
    /// The agent channel's `outline` of the file at `path`: what the buffers say of it is taken
    /// here, and the rest is done on the thread.
    pub(in crate::app) fn agent_outline(&mut self, path: PathBuf, reply: Sender<Reply>) {
        let held = |which: &dyn Fn(&Buffer) -> bool| -> Vec<Held> {
            (self.editor.buffers())
                // One the channel is still opening is judged as any file, on the thread.
                .filter(|(_, buffer)| !buffer.agent_pending() && which(buffer))
                .filter_map(|(_, buffer)| Held::of(buffer))
                .collect()
        };
        let kept = is_remembered_file(&path);
        let ask = Ask {
            path,
            secret: held(&|buffer| buffer.why_withheld() == Some(WhyWithheld::Secret)),
            loading: held(&|buffer| buffer.why_withheld() == Some(WhyWithheld::Loading)),
            persons: held(&|buffer| unreadable(buffer) && !buffer.is_secret()),
            unsaved: held(&Buffer::is_modified),
        };
        let call = Call {
            ask,
            asked: Instant::now(),
            reply,
            ended: Box::new({
                let waker = self.waker.clone();
                move |row| {
                    let _ = waker.send(UserEvent::AgentOutline(row));
                }
            }),
        };
        if kept {
            call.refuse(KEPT);
        } else {
            self.agent.readers.send(call);
        }
    }
}

// Its files are Unix ones, as the channel has no transport elsewhere yet (ADR 0032).
#[cfg(all(test, unix))]
mod tests;
