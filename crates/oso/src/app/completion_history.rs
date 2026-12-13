//! The items the person chose from the completion popup (ADR 0295), in the app: held here with
//! their stamps, handed to the editor, which orders the popup by them, and kept by
//! `oso-completion-history`, a thread of its own, in oso's state directory. `file` has the
//! file's rules, `history` the history's.
//!
//! Must not depend on: key presses or how a frame is drawn. The file is read and written on
//! the thread only; the UI thread waits for it but at an exit or a restart's start
//! (`flush_records`).
//!
//! - The file is read once, after the first event. Until then the popup orders by what this
//!   instance chose; once read, the two are merged.
//! - A write waits [`QUIET`] after the last choice, so that a run of choices writes once, and
//!   takes in what other instances wrote.
//! - `completion-history-clear` takes every choice out, here and in the file, at once.
//! - Nothing of a label reaches a log or a message of oso's.

mod file;
mod history;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{App, UserEvent};
use history::History;

/// How long a write waits after the last choice, so that a run of choices writes once.
const QUIET: Duration = Duration::from_secs(2);

/// What goes to the thread.
#[derive(Debug)]
enum Job {
    Read,
    /// The history as this instance knows it; with `clears`, at once.
    Write {
        history: History,
        clears: bool,
    },
    /// Answer once what was handed over before is written, or could not be: whether it was.
    Flush(SyncSender<bool>),
}

/// What the thread did.
#[derive(Debug)]
pub(crate) enum CompletionHistoryEvent {
    /// The file as read, or as a write left it.
    Known(History),
    /// The file as a clear left it.
    Cleared(History),
    NotRead(String),
    NotWritten(String),
    NotCleared(String),
}

/// The choices, and what keeps them.
#[derive(Debug, Default)]
pub(in crate::app) struct Chosen {
    history: History,
    /// The file was asked for.
    asked: bool,
    /// Something was chosen since the thread was last handed the history.
    unsaved: bool,
    /// How many choices the clear under way took out.
    clearing: usize,
    /// That it is not written was said once.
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
    /// The state directory's `completion/`, where the file is: none in tests.
    fn completion_directory(&self) -> Option<PathBuf> {
        (self.hosting.directory.as_ref()).map(|state| state.join(file::DIRECTORY))
    }

    /// After an event: asks for the file once, takes what the person chose from the popup, and
    /// hands the history to the thread if it changed.
    pub(in crate::app) fn sync_completion_history(&mut self) {
        if !std::mem::replace(&mut self.chosen.asked, true) {
            self.send_chosen(Job::Read);
        }
        for chosen in self.editor.take_completion_chosen() {
            (self.chosen.history).note(&chosen.mode, &chosen.label, now());
            self.chosen.unsaved = true;
        }
        if std::mem::take(&mut self.chosen.unsaved) {
            let job = Job::Write {
                history: self.chosen.history.clone(),
                clears: false,
            };
            self.send_chosen(job);
        }
    }

    /// `completion-history-clear`: takes every choice out, here and in the file, which other
    /// instances' next writes follow.
    pub(in crate::app) fn clear_completion_history(&mut self) {
        // What the editor holds and has not handed over goes too.
        drop(self.editor.take_completion_chosen());
        self.chosen.clearing += self.chosen.history.clear(now());
        self.chosen.unsaved = false;
        self.give_completion_history();
        let job = Job::Write {
            history: self.chosen.history.clone(),
            clears: true,
        };
        // With no directory there is no file.
        if !self.send_chosen(job) {
            match self.completion_directory() {
                None => self.completion_history_cleared(),
                Some(_) => self.editor.message(
                    "The completion history's file is not cleared: its thread could not start",
                ),
            }
        }
    }

    /// Says that a clear is done, in memory and in the file, if there is one.
    fn completion_history_cleared(&mut self) {
        let count = std::mem::take(&mut self.chosen.clearing);
        let s = if count == 1 { "" } else { "s" };
        self.editor
            .message(format!("Cleared {count} completion{s} chosen before"));
    }

    /// Hands `job` to the thread, started at the first; with no directory, to none. Whether a
    /// thread has it.
    fn send_chosen(&mut self, job: Job) -> bool {
        let Some(directory) = self.completion_directory() else {
            return false;
        };
        if self.chosen.jobs.is_none() {
            let (jobs, waiting) = mpsc::channel();
            let waker = self.waker.clone();
            let spawned = thread::Builder::new()
                .name("oso-completion-history".into())
                .spawn(move || {
                    run(&directory, &waiting, |event| {
                        let _ = waker.send(UserEvent::CompletionHistory(event));
                    });
                });
            match spawned {
                Ok(_) => self.chosen.jobs = Some(jobs),
                Err(e) => log::warn!("the completion history will not be kept: {e}"),
            }
        }
        let jobs = &self.chosen.jobs;
        jobs.as_ref().is_some_and(|jobs| jobs.send(job).is_ok())
    }

    /// The thread did something.
    pub(in crate::app) fn completion_history_event(&mut self, event: CompletionHistoryEvent) {
        if let CompletionHistoryEvent::Known(history) | CompletionHistoryEvent::Cleared(history) =
            &event
        {
            self.chosen.history.merge(history);
            self.give_completion_history();
        }
        match event {
            CompletionHistoryEvent::Known(_) => {}
            CompletionHistoryEvent::Cleared(_) => self.completion_history_cleared(),
            CompletionHistoryEvent::NotRead(why) => {
                // Its writes fail for the same reason: said once.
                self.chosen.said = true;
                self.editor.message(format!(
                    "The completion history is not read, and its file is left as it is: {why}"
                ));
            }
            CompletionHistoryEvent::NotCleared(why) => {
                self.chosen.clearing = 0;
                self.editor.message(format!(
                    "The completion history is cleared here, but its file is left as it is: {why}"
                ));
            }
            CompletionHistoryEvent::NotWritten(why) => {
                if !std::mem::replace(&mut self.chosen.said, true) {
                    self.editor
                        .message(format!("The completion history is not kept: {why}"));
                }
            }
        }
    }

    /// Asks the thread to say whether all it was handed is written, what is unsaved among it, if
    /// it was handed any.
    pub(in crate::app) fn flush_completion_history(&mut self) -> Option<Receiver<bool>> {
        self.sync_completion_history();
        let (done, answer) = mpsc::sync_channel(1);
        let jobs = self.chosen.jobs.as_ref()?;
        jobs.send(Job::Flush(done)).ok().map(|()| answer)
    }

    /// Gives the editor each mode's labels, to order the popup by.
    fn give_completion_history(&mut self) {
        self.editor
            .set_completion_history(self.chosen.history.by_mode());
    }
}

/// What waits to be written.
struct Waiting {
    history: History,
    clears: bool,
    /// That another instance holds it up was told.
    told: bool,
}

/// The thread: reads the file as asked, and writes the newest history once [`QUIET`] has passed
/// with no other, or at once for a clear or a flush, until the app is gone. A file another
/// instance holds is tried again.
fn run(directory: &Path, jobs: &Receiver<Job>, report: impl Fn(CompletionHistoryEvent)) {
    let mut waiting: Option<Waiting> = None;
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
                Ok(history) => CompletionHistoryEvent::Known(history),
                Err(e) => CompletionHistoryEvent::NotRead(e.to_string()),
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
fn write_waiting(
    directory: &Path,
    waiting: &mut Option<Waiting>,
    report: &impl Fn(CompletionHistoryEvent),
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
        Ok(known) if clears => return report(CompletionHistoryEvent::Cleared(known)),
        Ok(known) => return report(CompletionHistoryEvent::Known(known)),
        Err(e) => e,
    };
    if !told {
        log::warn!("could not write the completion history: {failed}");
        report(match clears {
            true => CompletionHistoryEvent::NotCleared(failed.to_string()),
            false => CompletionHistoryEvent::NotWritten(failed.to_string()),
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
