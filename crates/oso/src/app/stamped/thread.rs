//! The thread that reads and writes a history's file, one for each history.
//!
//! Must not depend on: the UI, or what any one history is for; it takes jobs and reports what
//! it did.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread;
use std::time::Duration;

use super::{Entry, History, file};

/// How long a write waits after the last choice, so that a run of choices writes once.
const QUIET: Duration = Duration::from_secs(2);

/// What goes to the thread.
#[derive(Debug)]
pub(super) enum Job<E> {
    Read,
    /// The history as this instance knows it; with `clears`, at once.
    Write {
        history: History<E>,
        clears: bool,
    },
    /// Answer once what was handed over before is written, or could not be: whether it was.
    Flush(SyncSender<bool>),
}

/// What the thread did.
#[derive(Debug)]
pub(crate) enum Event<E> {
    /// The file as read, or as a write left it.
    Known(History<E>),
    /// The file as a clear left it.
    Cleared(History<E>),
    NotRead(String),
    NotWritten(String),
    NotCleared(String),
}

/// Starts the thread of the file in `directory`, which tells `report` what it did until its jobs
/// end.
///
/// # Errors
///
/// If the system starts no thread.
pub(super) fn start<E: Entry>(
    directory: PathBuf,
    report: impl Fn(Event<E>) + Send + 'static,
) -> io::Result<Sender<Job<E>>> {
    let (jobs, waiting) = mpsc::channel();
    thread::Builder::new()
        .name(E::STORE.thread.into())
        .spawn(move || run(&directory, &waiting, report))?;
    Ok(jobs)
}

/// What waits to be written.
struct Waiting<E> {
    history: History<E>,
    clears: bool,
    /// That another instance holds it up was told.
    told: bool,
}

/// The thread: reads the file as asked, and writes the newest history once [`QUIET`] has passed
/// with no other, or at once for a clear or a flush, until the app is gone. A file another
/// instance holds is tried again.
fn run<E: Entry>(directory: &Path, jobs: &Receiver<Job<E>>, report: impl Fn(Event<E>)) {
    let mut waiting: Option<Waiting<E>> = None;
    loop {
        let job = match &waiting {
            Some(_) => match jobs.recv_timeout(QUIET) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => {
                    write_waiting(directory, &mut waiting, &report);
                    return;
                }
            },
            None => match jobs.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            },
        };
        match job {
            Some(Job::Read) => report(match file::read(directory) {
                Ok(history) => Event::Known(history),
                Err(e) => Event::NotRead(e.to_string()),
            }),
            Some(Job::Write { history, clears }) => {
                let cleared = waiting.as_ref().is_some_and(|waiting| waiting.clears);
                waiting = Some(Waiting {
                    history,
                    clears: clears || cleared,
                    told: false,
                });
                if clears {
                    write_waiting(directory, &mut waiting, &report);
                }
            }
            Some(Job::Flush(done)) => {
                write_waiting(directory, &mut waiting, &report);
                let _ = done.send(waiting.is_none());
            }
            None => write_waiting(directory, &mut waiting, &report),
        }
    }
}

/// Writes what waits, if anything does; it waits on while another instance holds the file.
fn write_waiting<E: Entry>(
    directory: &Path,
    waiting: &mut Option<Waiting<E>>,
    report: &impl Fn(Event<E>),
) {
    let Some(Waiting {
        history,
        clears,
        told,
    }) = waiting.take()
    else {
        return;
    };
    let failed = match file::write(directory, &history, clears) {
        Ok(known) if clears => return report(Event::Cleared(known)),
        Ok(known) => return report(Event::Known(known)),
        Err(e) => e,
    };
    if !told {
        log::warn!("could not write the {}: {failed}", E::STORE.called);
        report(match clears {
            true => Event::NotCleared(failed.to_string()),
            false => Event::NotWritten(failed.to_string()),
        });
    }
    if failed.kind() == io::ErrorKind::WouldBlock {
        *waiting = Some(Waiting {
            history,
            clears,
            told: true,
        });
    }
}

// The private directory these tests use is a Unix one.
#[cfg(all(test, unix))]
mod tests;
