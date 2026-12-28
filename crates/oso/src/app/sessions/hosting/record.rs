//! Remembering the hosted sessions and the spaces (ADR 0121, ADR 0136): what changed is handed
//! to the sessions worker after each event, and an exit, or a restart's start, waits for its
//! write ("The record at an exit, as built"). As oso starts, the sessions a removed worktree
//! left behind are archived before they come back (ADR 0121, "Removal archives its
//! sessions").
//!
//! Must not depend on: key presses or how a frame is drawn; the worker writes the files.

use crate::app::App;
use crate::sessions::identity::SessionId;
use crate::sessions::record::Remembered;
use crate::sessions::record::foreign::{self, Foreign};
use crate::sessions::worker::Job;
use crate::sessions::worktree::foreign::ForeignSession;

/// How long an exit, or a restart's start, waits for the sessions worker to write the records:
/// a write takes some milliseconds; a worker that is stuck must not hold the exit.
const FLUSH_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

impl App {
    /// Says, once as oso starts, how many sessions of drivers this oso does not know it leaves
    /// alone (ADR 0341, step 4), and keeps their ids for their hosts' rows, and where those not
    /// archived run, as a worktree that holds one is not removed.
    pub(super) fn say_left_alone(&mut self, foreign: &[Foreign]) {
        #[cfg(unix)]
        {
            self.hosting.hosts.foreign = (foreign.iter())
                .map(|one| (one.id.as_str().to_owned(), one.driver.clone()))
                .collect();
        }
        self.hosting.worktrees.foreign = (foreign.iter())
            .filter(|one| !one.archived)
            .filter_map(|one| {
                Some(ForeignSession {
                    directory: one.directory.clone()?,
                    driver: one.driver.clone(),
                })
            })
            .collect();
        if let Some(said) = foreign::left_alone(foreign) {
            self.editor.message(said);
        }
    }

    /// Archives the `remembered` sessions the worker found `stranded`, in a directory gone
    /// under a repository's main checkout (ADR 0121, "Removal archives its sessions"), before
    /// they come back; not one carried over a restart, which runs. Their images stay, to go
    /// with the week's sweep: the disk may only have changed under them. `*Messages*` says how
    /// many. Gives that count.
    pub(super) fn archive_stranded(
        &mut self,
        remembered: &mut [Remembered],
        stranded: &[SessionId],
    ) -> usize {
        if stranded.is_empty() {
            return 0;
        }
        let mut archived = 0;
        for session in remembered.iter_mut() {
            if session.archived || !stranded.contains(&session.id) {
                continue;
            }
            let held = self.hosting.table.iter().any(|held| held.id == session.id);
            if !held {
                session.archived = true;
                archived += 1;
            }
        }
        let count = archived;
        if count > 0 {
            self.editor.message(format!(
                "Archived {}: {} gone from under a repository",
                super::super::worktrees::sessions_counted(count),
                if count == 1 {
                    "its directory is"
                } else {
                    "their directories are"
                },
            ));
        }
        count
    }

    /// Hands the sessions and spaces to the worker to remember, if they changed, and waits at
    /// most [`FLUSH_WAIT`] until it has written them: before the process goes, or a restart's new
    /// instance reads them (ADR 0121, "The record at an exit, as built"). Past the wait it goes
    /// on, and says so in the log. What must not outlive this instance is stopped first: a
    /// space's naming run, a dictation's fixes and the composer sends that wait for them.
    pub(in crate::app) fn flush_sessions(&mut self) {
        // A space's naming does not outlive this instance: its run is stopped, and the space
        // keeps oso's own names (ADR 0159).
        if let Some(running) = self.hosting.spaces.summary_run.take() {
            crate::sessions::oneshot::stop(&running);
        }
        // Nor does a dictation's fix, which would edit the buffer the next oso takes over
        // (ADR 0175, step 2).
        self.leave_dictation_fixes();
        // Nor does an enghi capture's tidy, whose capture stays as typed (ADR 0191).
        self.leave_enghi_tidies();
        // Nor does a question about the plan's usage (ADR 0208).
        self.leave_usage_probe();
        // Nor does a native session's `claude`: it is stopped, and resumed by the next oso
        // (ADR 0165, Q8).
        self.kill_native_sessions();
        self.save_sessions();
        // The workers' reports, written at once with the sessions, in the same time (ADR 0352).
        let (reports, started) = (self.hosting.flush_reports(), std::time::Instant::now());
        self.flush_sessions_worker();
        let left = FLUSH_WAIT.saturating_sub(started.elapsed());
        if reports.is_some_and(|written| written.recv_timeout(left).is_err()) {
            log::warn!("the workers' reports were not written within {FLUSH_WAIT:?}");
        }
    }

    fn flush_sessions_worker(&self) {
        let Some(worker) = &self.sessions else {
            return;
        };
        if !worker.flush(FLUSH_WAIT) {
            log::warn!(
                "the sessions worker did not say within {FLUSH_WAIT:?} that the sessions and spaces are written"
            );
        }
    }

    /// After an event: hands the sessions to the worker to remember, keeping another
    /// instance's, if they changed, and the spaces to keep, if they did (ADR 0136). Neither names
    /// a session a restart leaves out (`natives_left_out`).
    pub(in crate::app) fn save_sessions(&mut self) {
        let (Some(worker), Some(directory)) = (&self.sessions, &self.hosting.directory) else {
            return;
        };
        let left_out = self.natives_left_out();
        if std::mem::take(&mut self.hosting.unsaved) {
            let mut sessions = self.hosting.table.remembered();
            sessions.retain(|session| !left_out.contains(&session.id));
            worker.send(Job::Remember {
                directory: directory.clone(),
                sessions,
                known: self.hosting.table.known().clone(),
            });
        }
        if let Some((mut spaces, deleted, known)) = self.watch.spaces_mut().take_unsaved() {
            // As changed as before, so that a restart that stays writes its own over them.
            for space in &mut spaces {
                for id in &left_out {
                    space.forget_orchestrator(id);
                }
            }
            worker.send(Job::Space(crate::sessions::worker::SpaceJob::Remember {
                directory: directory.clone(),
                spaces,
                deleted,
                known,
            }));
        }
        // The spaces' pull requests (ADR 0243), keeping those of spaces this oso does not know.
        if let Some(pulls) = self.watch.pulls_mut().take_unsaved() {
            // Deleted spaces' ids too, so that their pull requests leave the file (ADR 0275).
            let known = self.watch.spaces().known_ids().clone();
            worker.send(Job::Space(
                crate::sessions::worker::SpaceJob::RememberPulls {
                    directory: directory.clone(),
                    pulls,
                    known,
                },
            ));
        }
    }
}
