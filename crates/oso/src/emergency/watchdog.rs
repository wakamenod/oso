//! The watchdog: a thread that writes the emergency copies when the UI thread has not come back
//! from an event for a while, and what the UI thread does once it is back (ADR 0279).
//!
//! Must not depend on: `app`, `dispatch` or winit; it reads only the busy mark and what was
//! published, as the hook does.
//!
//! This is not auto-save (ADR 0013): it writes only when the UI thread is stuck, which is
//! always a bug, and never because time passed since a save. What it writes is what was
//! published after the last command that ended, through the hook's own selection, so a
//! buffer whose verdict forbids a copy gets none. It never waits on a lock the UI thread may
//! hold. Once the UI thread is back, the copies of that hang are removed, as the text is live
//! again, and the person is told. A copy stays only if the UI thread never comes back.
//! Each hang also leaves a crash record (`record`), which says when it ended once it has, and
//! which the next start announces only if it never did.
//!
//! The hook and the ending write copies themselves and wait on purpose, so they stand the
//! watchdog down first. Then it never writes again.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use oso_core::buffer::{BufferId, ContentId};

use super::copies::remove_copy;
use super::{Emergency, LIMITS, Report, Shared, Why, Written, hook, record, write};

/// How long the UI thread may be in one event before the watchdog writes copies.
pub const HANG: Duration = Duration::from_secs(5);

/// How often the watchdog looks at most: a hang is written at most this long after its limit.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// A hang the watchdog wrote copies for.
pub(super) struct Hang {
    /// The event's [`super::busy::Busy::since`], which tells it from the next.
    since: u64,
    /// The kind of event and the command, as a line names them.
    what: String,
    /// The states it wrote, and their stems.
    written: Vec<Written>,
    /// Its crash records, which say when it ended once it has.
    records: Vec<PathBuf>,
}

impl Emergency {
    /// Starts the watchdog on a thread of its own, writing copies once the UI thread has been
    /// in one event for `limit`. Only in the running app, once the hook is installed.
    pub fn start_watchdog(&self, limit: Duration) {
        let shared = Arc::clone(&self.shared);
        let every = (limit / 5).clamp(Duration::from_millis(50), LOOK_EVERY);
        let started = thread::Builder::new()
            .name("oso-watchdog".into())
            .spawn(move || watch(&shared, limit, every));
        if let Err(e) = started {
            log::warn!("the watchdog did not start, so a hang writes no emergency copy: {e}");
        }
    }

    /// The UI thread is back from a hang the watchdog wrote copies for: removes them off this
    /// thread, as the text is live again, and returns what to tell the person. On the UI thread,
    /// outside the event that hung.
    pub fn hang_ended(&self) -> Option<String> {
        let shared = &self.shared;
        let hang = {
            let mut hang = shared.hang.lock().unwrap_or_else(PoisonError::into_inner);
            if hang.as_ref()?.since == shared.busy.since() {
                return None;
            }
            hang.take()?
        };
        let took = shared.busy.ran_for(hang.since, Instant::now());
        let states: Vec<(BufferId, ContentId)> = (hang.written.iter())
            .map(|w| (w.buffer, w.content))
            .collect();
        // A later panic writes these states again.
        (shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .written)
            .retain(|state| !states.contains(state));
        let mut said = format!(
            "oso was stuck for {} s in {}. Please report it.",
            took.as_secs(),
            hang.what
        );
        if let Some(seen) = hang.records.last().and_then(|path| record::seen_path(path)) {
            said.push_str(&format!(" Record: {}", seen.display()));
        }
        let directory = shared.directory.clone();
        let stems: Vec<String> = hang.written.into_iter().map(|w| w.stem).collect();
        let records = hang.records;
        if !stems.is_empty() || !records.is_empty() {
            let ending = thread::Builder::new()
                .name("oso-copies".into())
                .spawn(move || end_hang(directory.as_deref(), &stems, &records));
            if let Err(e) = ending {
                log::warn!("cannot start a thread to remove a hang's emergency copies: {e}");
            }
        }
        Some(said)
    }
}

impl Shared {
    /// The hook or the ending writes the copies now, and may wait for them: the watchdog writes
    /// no more.
    pub(super) fn stand_down(&self) {
        self.standing_down.store(true, Ordering::Relaxed);
    }

    fn standing_down(&self) -> bool {
        self.standing_down.load(Ordering::Relaxed)
    }
}

/// Looks at the busy mark every `every`, and writes the copies once an event has run for
/// `limit`, once for each event, until the watchdog stands down.
fn watch(shared: &Shared, limit: Duration, every: Duration) {
    let mut done_for = 0;
    loop {
        thread::sleep(every);
        if shared.standing_down() {
            return;
        }
        let hung = shared.busy.hung(Instant::now(), limit);
        if let Some(since) = hung.filter(|&since| since != done_for)
            && on_hang(shared, since)
        {
            done_for = since;
        }
    }
}

/// Writes the copies for the event that began at `since`, and says so. `false` if the state
/// was being published, so that the next look tries again.
fn on_hang(shared: &Shared, since: u64) -> bool {
    let what = shared.busy.try_describe();
    let now = SystemTime::now();
    let Some((report, written)) = shared.write_listed(LIMITS, move |directory, entry, ticks| {
        write::write_copy(directory, entry, Why::Hang, now, ticks)
    }) else {
        return false;
    };
    let seconds = shared.busy.ran_for(since, Instant::now()).as_secs();
    let mut line = hang_line(seconds, &what, &report);
    let record = (shared.records.as_deref())
        .map(|records| record::write_hang(records, &what, seconds, SystemTime::now()));
    let record = match record {
        Some(Ok(path)) => {
            line.push_str(&format!("\noso: the crash record is {}", path.display()));
            Some(path)
        }
        Some(Err(e)) => {
            line.push_str(&format!("\noso: wrote no crash record: {e}"));
            None
        }
        None => None,
    };
    // A hang before the UI thread came back from an earlier one keeps that one's copies listed,
    // to be removed with these.
    let mut hang = shared.hang.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut all, mut records) = hang.take().map_or_else(Default::default, |earlier| {
        (earlier.written, earlier.records)
    });
    all.extend(written);
    records.extend(record);
    *hang = Some(Hang {
        since,
        what,
        written: all,
        records,
    });
    drop(hang);
    hook::say_to(io::stderr(), move || line, hook::SAY_LIMIT);
    true
}

/// What the watchdog prints of a hang: the event, how long so far, and the copies.
pub(super) fn hang_line(seconds: u64, what: &str, report: &Report) -> String {
    let mut line = format!("oso: the UI thread has been stuck for {seconds} s in {what}");
    if !report.is_empty() {
        line.push('\n');
        line.push_str(&report.to_string());
    }
    if report.wrote > 0 {
        line.push_str("\noso removes them if it comes back");
    }
    line
}

/// Removes the copies under `stems` in `directory`, each one's metadata first, so that one cut
/// short is never taken for whole, and says in each of `records` when the hang ended.
fn end_hang(directory: Option<&Path>, stems: &[String], records: &[PathBuf]) {
    let now = SystemTime::now();
    for path in records {
        if let Err(e) = record::hang_ended(path, now) {
            log::warn!("cannot mark the crash record of a hang that ended: {e}");
        }
    }
    let Some(directory) = directory else {
        return;
    };
    for stem in stems {
        let text = directory.join(format!("{stem}.txt"));
        let meta = directory.join(format!("{stem}.meta"));
        if let Err(e) = remove_copy(&text, Some(&meta)) {
            log::warn!("cannot remove the emergency copy {stem} of a hang that ended: {e}");
        }
    }
}
