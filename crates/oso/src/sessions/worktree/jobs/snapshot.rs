//! What the UI thread holds when a worktree job is asked for (ADR 0121): buffers with unsaved
//! changes, unsent briefs and hosted sessions, by path, and what of it concerns one worktree.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; the app makes it, and a job reads it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::super::checks::{self, Held, HostedSession};
use super::super::foreign::{ForeignSession, foreign_in};

/// What the UI thread holds when a job is asked for, for every worktree it may meet: buffers
/// with unsaved changes, unsent briefs and hosted sessions, by path.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// The files of buffers with unsaved changes.
    pub unsaved: Vec<PathBuf>,
    /// The worktree paths unsent briefs are for.
    pub briefs: Vec<PathBuf>,
    /// The hosted sessions that run, neither failed nor stopped, with their screen's half of
    /// check 4.
    pub sessions: Vec<HostedSession>,
    /// The process ids of the `claude`s oso hosts.
    pub hosted: Vec<u32>,
    /// The sessions of drivers this oso does not know (ADR 0341, step 4).
    pub foreign: Vec<ForeignSession>,
}

impl Snapshot {
    /// What it holds about the worktree at `path`, with `idle` the process ids the registry
    /// calls idle and `shell` those it says run a background shell: a hosted session is busy
    /// unless both halves say it is not, and one settled on screen whose registry says `shell`
    /// is named apart, so that the refusal says why (ADR 0179).
    pub fn held(&self, path: &Path, (idle, shell): (&HashSet<u32>, &HashSet<u32>)) -> Held {
        let (shells, busy): (Vec<&HostedSession>, Vec<&HostedSession>) = self
            .sessions
            .iter()
            .filter(|session| session.directory.starts_with(path))
            .filter(|session| {
                let registry_idle = session.pid.is_some_and(|pid| idle.contains(&pid));
                checks::busy(session, registry_idle)
            })
            .partition(|session| {
                session.settled && session.pid.is_some_and(|p| shell.contains(&p))
            });
        let names = |sessions: Vec<&HostedSession>| sessions.iter().map(|s| s.shown()).collect();
        let review = (self.sessions.iter())
            .filter(|session| session.review && session.directory.starts_with(path))
            .filter(|session| {
                !busy
                    .iter()
                    .chain(&shells)
                    .any(|b| std::ptr::eq(*b, *session))
            })
            .map(|session| session.name.clone())
            .collect();
        Held {
            unsaved: self.unsaved.iter().filter(|f| f.starts_with(path)).count(),
            unsent: self.briefs.iter().any(|b| b.starts_with(path)),
            busy: names(busy),
            shell: names(shells),
            review,
            foreign: foreign_in(&self.foreign, path),
        }
    }
}
