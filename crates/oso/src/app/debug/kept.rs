//! The breakpoints kept over a quit (ADR 0371): read as oso starts, and written after they change (`file`).
//!
//! Must not depend on: key presses or how a frame is drawn. The file is read and written on one thread of
//! its own, so the UI thread never waits on it, but at an exit or a restart's start, within the second that
//! `flush_records` waits for all.
//!
//! - A write waits [`QUIET`] after the last change. The marks of the lines are made on that thread too, and
//!   nothing is written if they are what was read or written last, as after most edits.
//! - What the person changed before the file was read is newer than what it holds.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oso_core::buffer::KeptLine;
use oso_core::editor::ChangedBreakpoints;

use crate::app::App;
use file::{Entry, Held};

mod file;

/// How long a write waits after the last change.
const QUIET: Duration = Duration::from_secs(1);

/// What goes to the thread.
enum Job {
    /// These changed, at that time.
    Changed(u64, Vec<ChangedBreakpoints>),
    /// Answer once what was handed over before is written.
    Flush(SyncSender<()>),
}

/// The UI thread's side.
#[derive(Default)]
pub(in crate::app) struct KeptBreakpoints {
    /// What the read at the start found, until it is taken: `None` in it if a newer oso wrote the file.
    read: Option<Receiver<Option<Vec<Entry>>>>,
    /// The files whose breakpoints changed before that.
    changed: HashSet<PathBuf>,
    jobs: Option<Sender<Job>>,
}

impl KeptBreakpoints {
    /// Starts the thread that reads and writes the file in `directory`. With no directory, nothing is kept.
    pub(in crate::app) fn start(directory: Option<PathBuf>) -> Self {
        let Some(directory) = directory else {
            return Self::default();
        };
        let (found, read) = mpsc::channel();
        let (jobs, waiting) = mpsc::channel();
        let spawned = (thread::Builder::new().name("oso-breakpoints".into()))
            .spawn(move || run(&directory, &found, &waiting));
        if let Err(e) = spawned {
            log::warn!("the breakpoints will not be kept: {e}");
            return Self::default();
        }
        Self {
            read: Some(read),
            changed: HashSet::new(),
            jobs: Some(jobs),
        }
    }
}

impl App {
    /// After an event: takes in what the read at the start found, once it is done, and hands over what
    /// changed. It never waits.
    pub(in crate::app) fn sync_kept_breakpoints(&mut self) {
        let changed = self.editor.take_changed_breakpoints();
        let kept = &mut self.debugger.kept;
        if let Some(receiver) = &kept.read {
            kept.changed
                .extend(changed.iter().map(|one| one.path().to_path_buf()));
            let read = match receiver.try_recv() {
                Ok(read) => Some(read),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Some(Vec::new())),
            };
            if let Some(read) = read {
                kept.read = None;
                let known = std::mem::take(&mut kept.changed);
                self.editor.set_breakpoints_not_kept(read.is_none());
                let read = (read.unwrap_or_default().into_iter())
                    .filter(|entry| !known.contains(&entry.path))
                    .map(|entry| (entry.path, entry.lines));
                self.editor.remember_breakpoints(read.collect());
            }
        }
        if !changed.is_empty()
            && let Some(jobs) = &self.debugger.kept.jobs
        {
            let _ = jobs.send(Job::Changed(now(), changed));
        }
    }

    /// Has what changed written now. Answers once it is, `None` if nothing is kept.
    pub(in crate::app) fn flush_kept_breakpoints(&mut self) -> Option<Receiver<()>> {
        self.sync_kept_breakpoints();
        let (done, answer) = mpsc::sync_channel(1);
        let jobs = self.debugger.kept.jobs.as_ref()?;
        jobs.send(Job::Flush(done)).ok().map(|()| answer)
    }
}

/// Now, in milliseconds since the epoch.
fn now() -> u64 {
    (SystemTime::now().duration_since(UNIX_EPOCH))
        .map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX))
}

/// The thread: reads the file, then writes what changed once [`QUIET`] has passed with nothing more, or at
/// once when asked to flush, until the app is gone.
fn run(directory: &Path, found: &Sender<Option<Vec<Entry>>>, jobs: &Receiver<Job>) {
    let read = match file::read(directory) {
        Ok(Held::Entries(entries)) => Some(file::to_keep(entries.into_iter(), now())),
        Ok(Held::Later) => None,
        Err(e) => {
            log::warn!("not reading the kept breakpoints: {e}");
            Some(Vec::new())
        }
    };
    let mut kept = Kept {
        directory,
        known: (read.iter().flatten())
            .map(|entry| (entry.path.clone(), entry.lines.clone()))
            .collect(),
        waiting: HashMap::new(),
    };
    let _ = found.send(read);
    loop {
        let job = if kept.waiting.is_empty() {
            jobs.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            jobs.recv_timeout(QUIET)
        };
        match job {
            Ok(Job::Changed(at, changed)) => {
                let changed = changed.into_iter();
                (kept.waiting).extend(changed.map(|one| (one.path().to_path_buf(), (at, one))));
            }
            Ok(Job::Flush(done)) => {
                kept.write();
                let _ = done.send(());
            }
            Err(RecvTimeoutError::Timeout) => kept.write(),
            Err(RecvTimeoutError::Disconnected) => {
                kept.write();
                return;
            }
        }
    }
}

/// The thread's state.
struct Kept<'a> {
    directory: &'a Path,
    /// Each file's lines, as they were last read or written here.
    known: HashMap<PathBuf, Vec<KeptLine>>,
    /// What changed since, each file's newest.
    waiting: HashMap<PathBuf, (u64, ChangedBreakpoints)>,
}

impl Kept<'_> {
    /// Writes what waits and differs from what is known.
    fn write(&mut self) {
        let mut ours = Vec::new();
        for (path, (at, changed)) in &self.waiting {
            let lines = changed.lines();
            let before = self.known.get(path).map_or(&[][..], Vec::as_slice);
            if before != lines {
                let (path, at) = (path.clone(), *at);
                ours.push(Entry { path, at, lines });
            }
        }
        if ours.is_empty() {
            self.waiting.clear();
            return;
        }
        match file::write(self.directory, ours.clone(), now()) {
            Ok(true) => {
                let ours = ours.into_iter();
                (self.known).extend(ours.map(|entry| (entry.path, entry.lines)));
            }
            Ok(false) => log::warn!("a newer oso wrote the breakpoints' file: not written"),
            // Another oso writes: again after [`QUIET`].
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
            Err(e) => log::warn!("could not keep the breakpoints: {e}"),
        }
        self.waiting.clear();
    }
}

#[cfg(all(test, unix))]
mod tests;
