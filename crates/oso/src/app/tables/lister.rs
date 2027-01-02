//! Sorting and filtering tables off the UI thread (ADR 0384, step 7): which work is under way, and which answer is
//! still wanted.
//!
//! Must not depend on: files, the editor's state or how a frame is drawn; it is given a copy of a text, and gives
//! back finished rows.
//!
//! - One thing is wanted for a list at a time: asking anew drops what was asked before, and so does killing its
//!   buffer. Work that is dropped stops at its next look, and an answer that comes all the same is not taken.
//! - Each job has a thread named `oso-tables`, which first waits for the one before to end. So no two hold their
//!   memory at once, however fast one asks.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use oso_core::buffer::BufferId;
use oso_core::csv::NotListed;
use oso_core::editor::{ListAsk, TableRows};

/// What came of a job.
#[derive(Debug)]
pub(crate) struct Answer {
    /// The list's buffer.
    pub(crate) list: BufferId,
    asked: u64,
    pub(crate) rows: Result<TableRows, NotListed>,
}

/// A job whose answer is wanted.
struct Job {
    list: BufferId,
    asked: u64,
    stop: Arc<AtomicBool>,
}

/// The jobs under way.
#[derive(Default)]
pub(crate) struct Lister {
    jobs: Vec<Job>,
    /// How many were asked so far, which tells one from another.
    asked: u64,
    /// The thread started last, which waits for those before it.
    last: Option<JoinHandle<()>>,
}

impl Lister {
    /// Does `ask` for the buffer `list` on a thread, in place of what was asked for it before, and gives the answer to
    /// `send` there.
    ///
    /// # Errors
    ///
    /// No thread could be started. What was asked before is dropped all the same.
    pub(crate) fn ask(
        &mut self,
        list: BufferId,
        ask: ListAsk,
        send: impl FnOnce(Answer) + Send + 'static,
    ) -> io::Result<()> {
        self.ask_work(list, move |stop| ask.run(stop), send)
    }

    fn ask_work(
        &mut self,
        list: BufferId,
        work: impl FnOnce(&dyn Fn() -> bool) -> Result<TableRows, NotListed> + Send + 'static,
        send: impl FnOnce(Answer) + Send + 'static,
    ) -> io::Result<()> {
        self.drop_of(list);
        self.asked += 1;
        let (asked, stop) = (self.asked, Arc::new(AtomicBool::new(false)));
        let (stopped, before) = (Arc::clone(&stop), self.last.take());
        let spawned = thread::Builder::new()
            .name("oso-tables".into())
            .spawn(move || {
                // One that panicked ended too.
                let _ = before.map(JoinHandle::join);
                let stop = || stopped.load(Ordering::Relaxed);
                let rows = if stop() {
                    Err(NotListed::Stopped)
                } else {
                    work(&stop)
                };
                send(Answer { list, asked, rows });
            })?;
        self.last = Some(spawned);
        self.jobs.push(Job { list, asked, stop });
        Ok(())
    }

    /// Drops what was asked for `list`, as its buffer is killed or the person stops it.
    pub(crate) fn drop_of(&mut self, list: BufferId) {
        self.jobs.retain(|job| {
            let keep = job.list != list;
            if !keep {
                job.stop.store(true, Ordering::Relaxed);
            }
            keep
        });
    }

    /// Takes `answer` if it is still wanted, and then no more.
    pub(crate) fn take(&mut self, answer: Answer) -> Option<Answer> {
        let at = self.jobs.iter().position(|job| job.asked == answer.asked)?;
        self.jobs.remove(at);
        Some(answer)
    }
}

impl Drop for Lister {
    /// Lets no work go on once nothing can take it.
    fn drop(&mut self) {
        for job in &self.jobs {
            job.stop.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests;
