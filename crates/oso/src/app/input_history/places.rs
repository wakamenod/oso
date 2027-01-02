//! Looks, on a thread of its own, whether something is at the places the person named at a
//! prompt (ADR 0395), so that text typed there by mistake is not kept.
//!
//! Must not depend on: the UI or the history's file. A look reads no file, and follows no link.
//!
//! - It looks [`WAIT`] after the answer, as `C-x C-w` and a copy make what they name only then,
//!   or at once when the app is about to go.
//! - A volume that does not answer holds up this thread only. What it has not said by the time
//!   the app goes is not kept.

use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// How long after an answer its place is looked for.
const WAIT: Duration = Duration::from_secs(2);

/// How many of the last looks are said again as the app goes, which may not have taken them.
const MAX_TOLD: usize = 100;

/// What goes to the thread.
pub(super) enum Look {
    /// Whether something is at this path, due [`WAIT`] after the answer.
    Place(u64, PathBuf, Instant),
    /// Look for all that wait at once, say what was found, the last looks' too, then hang up.
    Now(Sender<(u64, bool)>),
}

/// Starts the thread, which tells `report` whether something is at each place.
///
/// # Errors
///
/// If the system starts no thread.
pub(super) fn start(report: impl Fn(u64, bool) + Send + 'static) -> io::Result<Sender<Look>> {
    let (looks, asked) = mpsc::channel();
    thread::Builder::new()
        .name("oso-input-places".into())
        .spawn(move || run(&asked, WAIT, report))?;
    Ok(looks)
}

fn there(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// The thread: looks for each place in the order asked, `wait` after its answer.
fn run(asked: &Receiver<Look>, wait: Duration, report: impl Fn(u64, bool)) {
    let mut waiting: VecDeque<(u64, PathBuf, Instant)> = VecDeque::new();
    let mut told: VecDeque<(u64, bool)> = VecDeque::new();
    loop {
        let look = match waiting.front() {
            Some((_, _, since)) => match asked.recv_timeout(wait.saturating_sub(since.elapsed())) {
                Ok(look) => look,
                Err(RecvTimeoutError::Timeout) => {
                    if let Some((id, path, _)) = waiting.pop_front() {
                        let found = there(&path);
                        report(id, found);
                        told.push_back((id, found));
                        if told.len() > MAX_TOLD {
                            told.pop_front();
                        }
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match asked.recv() {
                Ok(look) => look,
                Err(_) => return,
            },
        };
        match look {
            Look::Place(id, path, since) => waiting.push_back((id, path, since)),
            Look::Now(answer) => {
                for told in told.drain(..) {
                    let _ = answer.send(told);
                }
                for (id, path, _) in waiting.drain(..) {
                    let _ = answer.send((id, there(&path)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
