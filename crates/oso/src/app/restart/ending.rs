//! The native sessions an `oso-restart` ends before its thread starts, for the new instance to
//! resume them (ADR 0165, part 4c): every one under the old way, as the new oso cannot take them
//! over running (ADR 0281, section 6), or only those whose host it could not attach (`hosts`)
//! and those on opencode, which no oso takes over running (ADR 0341, step 7.3).
//!
//! Must not depend on: processes; the sessions' streams stop them, and say when they ended.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use super::super::App;
use crate::carry;
use crate::sessions::worker::SessionKey;

/// A restart that waits for the native sessions it ended to end, before its thread starts.
pub(super) struct Ending {
    /// Those that have not ended yet.
    waiting: HashSet<SessionKey>,
    /// When the restart stays if one has still not ended.
    by: Instant,
    /// When they were stopped, for the log.
    since: Instant,
    /// What the restart's thread starts, once they have ended.
    start: carry::going::Start,
}

/// How long the native sessions a restart ends may take: past the stop's `SIGKILL` at 5 s.
const ENDING_TIME: Duration = Duration::from_secs(10);

impl App {
    /// Starts the restart's thread, the native sessions it ends ending first, for the new
    /// instance to resume them (ADR 0165, part 4c): every one that runs under the old way, else
    /// those whose host the new oso cannot attach and those on opencode with no host. The export pauses the others, and the new
    /// instance takes them over running (ADR 0281).
    pub(super) fn end_natives_then_start(&mut self, start: carry::going::Start) {
        let ended = match self.restart.old_way {
            true => self.end_natives_for_restart(None),
            false => {
                let mut ends = self.unattachable_natives();
                ends.extend(self.opencodes_with_no_host());
                self.end_natives_for_restart(Some(&ends))
            }
        };
        let waiting: Vec<SessionKey> = ended.iter().map(|(key, _)| *key).collect();
        // What this restart's first start ended is resumed too, but what ran since.
        self.drop_ended_that_run();
        self.restart.ended.extend(ended);
        if waiting.is_empty() {
            self.start_the_restart(start);
        } else {
            let message = match self.restart.old_way {
                true => "Restarting: the native sessions stop, to resume in the new oso…".into(),
                false => self.ending_said(&waiting),
            };
            self.restart.ending = Some(Ending {
                waiting: waiting.into_iter().collect(),
                by: Instant::now() + ending_time(),
                since: Instant::now(),
                start,
            });
            self.editor.message(message);
        }
        self.request_redraw();
    }

    /// Forgets those of the sessions this restart ended that run again, or start.
    fn drop_ended_that_run(&mut self) {
        let table = &self.hosting.table;
        (self.restart.ended).retain(|(key, _)| table.get(*key).is_some_and(|s| !s.runs()));
    }

    /// No restart waits or goes on any more: what its first start had ended resumes here.
    pub(super) fn resume_ended_of_no_restart(&mut self) {
        if self.restart.ended.is_empty() {
            return;
        }
        self.drop_ended_that_run();
        let ended = std::mem::take(&mut self.restart.ended);
        self.resume_natives_ended(ended.into_iter().map(|(key, _)| key).collect());
        self.request_redraw();
    }

    /// Native session `key` ended: once each the restart ends has, the restart's checks run
    /// again, as the person may have written meanwhile, and its thread starts.
    pub(in crate::app) fn native_ended_for_restart(&mut self, key: SessionKey) {
        let Some(ending) = &mut self.restart.ending else {
            return;
        };
        // An instance that is going starts no restart, and resumes nothing.
        if self.leaving.is_under_way() {
            self.restart.ending = None;
            return;
        }
        ending.waiting.remove(&key);
        if !ending.waiting.is_empty() {
            return;
        }
        let Some(ending) = self.restart.ending.take() else {
            return;
        };
        log::info!(
            "oso-restart: the native sessions ended in {:?}",
            ending.since.elapsed()
        );
        // A session started or resumed meanwhile would be a second writer once the new oso
        // resumes it, or would be killed part way. Those not ended here run on.
        let started = match self.restart.old_way {
            true => self.native_runs_or_starts(),
            false => {
                let ended = &self.restart.ended;
                // One on opencode that was given its first message meanwhile cannot be carried.
                let on_opencode: Vec<SessionKey> = self.opencodes_with_no_host().collect();
                self.native_of_runs_or_starts(|key| {
                    on_opencode.contains(&key) || ended.iter().any(|(ended, _)| *ended == key)
                })
            }
        };
        let checked = match started {
            true => Err("a session started while the native sessions ended".to_owned()),
            false => (self.check_handover_ending(true, true, &self.restart.ends)).map(drop),
        };
        match checked {
            Ok(()) => self.start_the_restart(ending.start),
            Err(why) => self.restart_stays(why),
        }
        self.request_redraw();
    }

    /// Before the loop waits: a restart whose native sessions have not all ended in
    /// [`ENDING_TIME`] stays here.
    pub(in crate::app) fn restart_ending_due(&mut self) {
        // Pages that have not closed in time keep a build from being swapped in: the restart's
        // thread is told, the restart stays, and the browser runs on.
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        if self
            .restart
            .browser_ending
            .as_ref()
            .is_some_and(|(by, _)| Instant::now() >= *by)
            && let Some((_, reply)) = self.restart.browser_ending.take()
        {
            let _ = reply.send(Err(pages_left(self.browser_open_pages())));
        }
        let Some(ending) = &self.restart.ending else {
            return;
        };
        if Instant::now() < ending.by {
            return;
        }
        let Some(ending) = self.restart.ending.take() else {
            return;
        };
        // Those still ending resume nothing: their end is a stop, and the person resumes them.
        let waiting = ending.waiting;
        self.restart.ended.retain(|(key, _)| !waiting.contains(key));
        for key in waiting {
            self.native_still_ending(key);
        }
        self.restart_stays(format!(
            "a native session did not end in {} s",
            ENDING_TIME.as_secs()
        ));
        self.request_redraw();
    }

    /// When the loop wakes for a restart's native sessions to have ended.
    pub(in crate::app) fn restart_ending_deadline(&self) -> Option<Instant> {
        let natives = self.restart.ending.as_ref().map(|ending| ending.by);
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        if let Some((browser, _)) = &self.restart.browser_ending {
            return Some(natives.map_or(*browser, |natives| natives.min(*browser)));
        }
        natives
    }
}

/// [`ENDING_TIME`], or 1 s for an end-to-end flow of a session that has not ended by then.
fn ending_time() -> Duration {
    #[cfg(feature = "dev")]
    if super::dev_fails_at("ending") {
        return Duration::from_secs(1);
    }
    ENDING_TIME
}

/// Why the restart stays when `open` pages have not closed for a swap: short, as what the
/// restart says around it must fit the echo area of an 800 pixel window with it.
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
fn pages_left(open: usize) -> String {
    let limit = super::super::browser::RESTART_CLOSE_LIMIT.as_secs();
    let pages = if open == 1 { "page" } else { "pages" };
    format!("{open} web {pages} did not close in {limit} s, try again")
}

#[cfg(all(
    test,
    feature = "browser",
    target_os = "macos",
    target_arch = "aarch64"
))]
mod tests {
    use super::pages_left;

    #[test]
    fn a_refusal_counts_the_pages_that_did_not_close() {
        assert_eq!(pages_left(1), "1 web page did not close in 5 s, try again");
        assert_eq!(pages_left(3), "3 web pages did not close in 5 s, try again");
    }
}
