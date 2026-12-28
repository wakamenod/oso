//! What oso keeps for each package (ADR 0343, What is kept for each project), in the app: the
//! device last chosen and the extra arguments last given, held here and kept by
//! `oso-flutter-kept`, a thread of its own, in oso's state directory. `file` has the file's
//! rules, `entries` what is kept.
//!
//! Must not depend on: key presses or how a frame is drawn. The file is read and written on the
//! thread only; the UI thread waits for it but at an exit or a restart's start (`flush_records`).
//!
//! - The file is read once, at the first Flutter command, never at a start or at opening a
//!   project. What is chosen before it is read is merged with it.
//! - A choice, arguments and a clear are written at once: each is one act of the person's.
//! - Nothing of a path, a device or an argument reaches a log.

mod entries;
mod file;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::super::{App, UserEvent};
use entries::Entries;
pub(super) use entries::{Arguments, Chosen, Given, Package};
use file::Clears;

/// How long until a file that another instance held is tried again.
const RETRY: Duration = Duration::from_secs(1);

/// What goes to the thread.
#[derive(Debug)]
enum Job {
    Read,
    /// What this instance knows, and what goes out of the file.
    Write {
        entries: Entries,
        clears: Clears,
    },
    /// Answer once what was handed over before is written, or could not be: whether it was.
    Flush(SyncSender<bool>),
}

/// What the thread did.
#[derive(Debug)]
pub(crate) enum KeptEvent {
    /// The file as read, or as a write left it.
    Known(Entries),
    NotRead(String),
    NotWritten(String),
    /// What was to be cleared is still in the file.
    NotCleared(String),
}

/// What is kept, and what keeps it.
#[derive(Debug, Default)]
pub(super) struct Kept {
    entries: Entries,
    /// The file was asked for.
    asked: bool,
    /// The file was read, or could not be.
    read: bool,
    /// That it is not kept was said once.
    said: bool,
    jobs: Option<Sender<Job>>,
}

/// Now, in milliseconds since the epoch.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX))
}

impl App {
    /// Reads the file, if no Flutter command has yet.
    pub(super) fn read_flutter_projects(&mut self) {
        if !std::mem::replace(&mut self.flutter.kept.asked, true) {
            self.send_kept(Job::Read);
        }
    }

    /// Whether what the file holds is known: it was read, or cannot be, or there is none.
    pub(super) fn kept_is_known(&self) -> bool {
        self.flutter.kept.read || self.flutter.kept.jobs.is_none()
    }

    /// The device kept for `package`.
    pub(super) fn kept_device(&self, package: &Package) -> Option<&Chosen> {
        self.flutter.kept.entries.device(package)
    }

    /// Keeps `device` as the one chosen for `package`; whether it may be kept.
    pub(super) fn keep_device(&mut self, package: &Package, device: Chosen) -> bool {
        let kept = self.flutter.kept.entries.choose(package, device, now());
        if kept {
            self.write_kept(Clears::Nothing);
        }
        kept
    }

    /// The extra arguments last given for `package`.
    pub(super) fn kept_arguments(&self, package: &Package) -> Arguments {
        self.flutter.kept.entries.arguments(package)
    }

    /// Keeps `words` as the arguments given for `package`, `secret` if one was yanked into them;
    /// what became of them.
    pub(super) fn keep_arguments(
        &mut self,
        package: &Package,
        words: Vec<String>,
        secret: bool,
    ) -> Given {
        let entries = &mut self.flutter.kept.entries;
        let given = entries.give(package, words, secret, now());
        if given != Given::Refused {
            self.write_kept(Clears::Nothing);
        }
        given
    }

    /// Takes out what is kept for `package`, here and in the file, which other instances' next
    /// writes follow; whether this instance knew of anything.
    pub(super) fn forget_package(&mut self, package: &Package) -> bool {
        let known = self.flutter.kept.entries.clear(package, now());
        self.write_kept(Clears::Package(package.clone()));
        known
    }

    /// Takes out what is kept for every package, as [`App::forget_package`] does for one; how
    /// many this instance knew of.
    pub(super) fn forget_every_package(&mut self) -> usize {
        let count = self.flutter.kept.entries.clear_all(now());
        self.write_kept(Clears::Everything);
        count
    }

    fn write_kept(&mut self, clears: Clears) {
        let entries = self.flutter.kept.entries.clone();
        self.send_kept(Job::Write { entries, clears });
    }

    /// Hands `job` to the thread, started at the first; with no state directory, as in tests, to
    /// none.
    fn send_kept(&mut self, job: Job) {
        let Some(state) = self.hosting.directory.as_ref() else {
            return;
        };
        if self.flutter.kept.jobs.is_none() {
            let directory: PathBuf = state.join(file::DIRECTORY);
            let (jobs, waiting) = mpsc::channel();
            let waker = self.waker.clone();
            let spawned = thread::Builder::new()
                .name("oso-flutter-kept".into())
                .spawn(move || {
                    run(&directory, &waiting, |event| {
                        let _ = waker.send(UserEvent::Flutter(super::Done::Kept(event)));
                    });
                });
            match spawned {
                Ok(_) => self.flutter.kept.jobs = Some(jobs),
                Err(e) => log::warn!("what is chosen for Flutter will not be kept: {e}"),
            }
        }
        if let Some(jobs) = &self.flutter.kept.jobs {
            let _ = jobs.send(job);
        }
    }

    /// The thread did something.
    pub(super) fn kept_event(&mut self, event: KeptEvent) {
        // The read is the first job, so whatever comes, it is over.
        self.flutter.kept.read = true;
        let said = match event {
            KeptEvent::Known(entries) => {
                self.flutter.kept.entries.merge(&entries);
                self.settle_run();
                #[cfg(target_os = "macos")]
                self.put_kept_simulator_first();
                return self.say_kept_device();
            }
            KeptEvent::NotRead(why) => {
                format!("Flutter's projects are not read, and their file is left as it is: {why}")
            }
            KeptEvent::NotCleared(why) => {
                // Each clear that failed is said: the person counts on it.
                return self.editor.error(format!(
                    "Forgotten here, but its file is left as it is: {why}"
                ));
            }
            KeptEvent::NotWritten(why) => format!("What is chosen for Flutter is not kept: {why}"),
        };
        self.settle_run();
        // Its writes fail for the reason its read did: said once.
        if !std::mem::replace(&mut self.flutter.kept.said, true) {
            self.editor.error(said);
        }
    }

    /// Asks the thread to say whether all it was handed is written, if it was handed any.
    pub(in crate::app) fn flush_flutter_projects(&mut self) -> Option<Receiver<bool>> {
        let (done, answer) = mpsc::sync_channel(1);
        let jobs = self.flutter.kept.jobs.as_ref()?;
        jobs.send(Job::Flush(done)).ok().map(|()| answer)
    }
}

/// What another instance held up.
struct Waiting {
    entries: Entries,
    /// What goes out of the file, each clear in turn.
    clears: Vec<Clears>,
}

/// The thread: reads and writes the file as asked, until the app is gone. What another instance
/// held up is tried again with the next job, or after [`RETRY`].
fn run(directory: &Path, jobs: &Receiver<Job>, report: impl Fn(KeptEvent)) {
    let mut waiting: Option<Waiting> = None;
    loop {
        let job = if waiting.is_some() {
            match jobs.recv_timeout(RETRY) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => {
                    write_waiting(directory, &mut waiting, &report);
                    return;
                }
            }
        } else {
            match jobs.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            }
        };
        let done = match job {
            Some(Job::Read) => {
                report(match file::read(directory) {
                    Ok(entries) => KeptEvent::Known(entries),
                    Err(e) => KeptEvent::NotRead(e.to_string()),
                });
                continue;
            }
            Some(Job::Write { entries, clears }) => {
                let mut before = waiting.take().map_or_else(Vec::new, |old| old.clears);
                before.push(clears);
                waiting = Some(Waiting {
                    entries,
                    clears: before,
                });
                None
            }
            Some(Job::Flush(done)) => Some(done),
            None => None,
        };
        write_waiting(directory, &mut waiting, &report);
        if let Some(done) = done {
            let _ = done.send(waiting.is_none());
        }
    }
}

/// Writes what waits, if anything does; it waits on while another instance holds the file.
fn write_waiting(directory: &Path, waiting: &mut Option<Waiting>, report: &impl Fn(KeptEvent)) {
    let Some(due) = waiting.take() else {
        return;
    };
    match file::write(directory, &due.entries, &due.clears) {
        Ok(known) => report(KeptEvent::Known(known)),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => *waiting = Some(due),
        Err(e) => {
            log::warn!("could not write what is kept for Flutter's projects: {e}");
            let cleared = due.clears.iter().any(|clears| *clears != Clears::Nothing);
            report(if cleared {
                KeptEvent::NotCleared(e.to_string())
            } else {
                KeptEvent::NotWritten(e.to_string())
            });
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
