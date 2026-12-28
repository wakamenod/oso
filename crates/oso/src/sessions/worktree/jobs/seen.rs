//! What oso sees of a worker's files, asked by the app as a report is filed and as it is read (ADR 0352, section 3).
//!
//! Must not depend on: `app` or `dispatch`; the answer goes back as the other jobs' do.
//!
//! In a project that is not trusted, or no longer, no git runs, and all of it is not known.

use std::path::PathBuf;

use super::{Jobs, Report, Trust};
use crate::sessions::report::reply::Since;
use crate::sessions::worktree::facts::RepoFacts;
use crate::sessions::worktree::seen::{self, Files, Place, Seen};

/// Why nothing is known where a job's repository was not opened.
const NOT_READ: &str = "the project is not trusted, or is no repository oso can read";

/// What a job read of a worker's files.
#[derive(Debug)]
#[cfg_attr(
    not(all(test, unix)),
    expect(dead_code, reason = "used once the tools are there")
)]
pub enum Read {
    /// As the report is filed, or why nothing is known.
    Seen(Result<Seen, &'static str>),
    /// Whether they are as they were then.
    Since(Since),
}

// Step 4 of ADR 0352 brings the tools that ask.
#[cfg_attr(
    not(all(test, unix)),
    expect(dead_code, reason = "used once the tools are there")
)]
impl Jobs {
    /// Reads the work tree at `directory`, a session's, as its report is filed.
    pub fn see(&self, token: u64, trust: Trust, directory: PathBuf) {
        let (state, reading) = (self.state.clone(), self.reading());
        self.on_repo(
            trust,
            false,
            move |_, repo, send| {
                let landing = reading.landing_of(repo);
                let settings = (reading.gh_host.as_deref(), landing.as_deref());
                let facts = RepoFacts::gather(repo, settings, &[], None);
                let result = state.as_deref().ok_or(NOT_READ).and_then(|state| {
                    let place = Place {
                        repo,
                        directory: &directory,
                        state,
                    };
                    seen::look(place, &facts, landing.as_deref())
                });
                send(Report::Files {
                    token,
                    read: Read::Seen(result),
                });
            },
            move |_| Report::Files {
                token,
                read: Read::Seen(Err(NOT_READ)),
            },
        );
    }

    /// Whether the files at `directory` are as they were `then`, ahead of other jobs: a read of the report waits.
    pub fn since(&self, token: u64, trust: Trust, directory: PathBuf, then: Files) {
        let state = self.state.clone();
        self.on_repo(
            trust,
            true,
            move |_, repo, send| {
                let since = state.as_deref().map_or(Since::NotKnown(NOT_READ), |state| {
                    let place = Place {
                        repo,
                        directory: &directory,
                        state,
                    };
                    seen::since(place, &then)
                });
                send(Report::Files {
                    token,
                    read: Read::Since(since),
                });
            },
            move |_| Report::Files {
                token,
                read: Read::Since(Since::NotKnown(NOT_READ)),
            },
        );
    }
}
