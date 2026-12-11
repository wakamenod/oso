//! What a worktree job reads a repository's facts with besides the repository (ADR 0275): the
//! landing settings, and the fetch of the main lines that keeps a landed judgment fresh, at
//! most once a while per repository.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; this runs on a worktree job's thread.

use std::path::Path;
use std::sync::PoisonError;

use super::super::checks::{self, Held, Looked};
use super::super::facts::RepoFacts;
use super::super::git::Repo;
use super::super::landing::{self, Due, Fetches, Landing};
use super::super::merged::Merged;
use super::Jobs;

impl Jobs {
    /// Takes the landing settings the configuration gives now, for the jobs asked from now on.
    pub fn set_landing(&self, landing: Landing) {
        let mut now = self.landing.lock().unwrap_or_else(PoisonError::into_inner);
        if *now != landing {
            *now = landing;
        }
    }

    /// What a job reads a repository's facts with, as the settings are now.
    pub(super) fn reading(&self) -> Reading {
        Reading {
            gh_host: self.gh_host.clone(),
            landing: (self.landing.lock().unwrap_or_else(PoisonError::into_inner)).clone(),
            fetches: self.fetches.clone(),
        }
    }
}

/// What a job reads a repository's facts with besides the repository: `GH_HOST`, the landing
/// settings, and when each repository was last fetched.
#[derive(Clone, Debug)]
pub(in crate::sessions::worktree) struct Reading {
    pub(in crate::sessions::worktree) gh_host: Option<String>,
    pub(in crate::sessions::worktree) landing: Landing,
    pub(in crate::sessions::worktree) fetches: Fetches,
}

impl Reading {
    /// `repo`'s facts as its refs are now.
    pub(in crate::sessions::worktree) fn facts(
        &self,
        repo: &Repo,
        hosted: &[u32],
        registry: Option<&Path>,
    ) -> RepoFacts {
        let landing = self.landing.for_repo(repo.main());
        let settings = (self.gh_host.as_deref(), landing.as_deref());
        RepoFacts::gather(repo, settings, hosted, registry)
    }

    /// `repo`'s facts read again after a fetch of the main lines `facts` names, if one is due
    /// for `due` ([`Fetches::take`]); `None` when none ran. A fetch that fails keeps the refs,
    /// and the facts note why.
    pub(in crate::sessions::worktree) fn refetched(
        &self,
        repo: &Repo,
        facts: &RepoFacts,
        due: Due,
        (hosted, registry): (&[u32], Option<&Path>),
    ) -> Option<RepoFacts> {
        let wanted = facts.wanted();
        if wanted.is_empty() || !self.fetches.take(repo.main(), due) {
            return None;
        }
        let failed = landing::fetch(repo, &wanted).err();
        let mut facts = self.facts(repo, hosted, registry);
        facts.fetch_failed = failed;
        Some(facts)
    }

    /// The landing branches set for `repo`, `None` for the defaults.
    pub(in crate::sessions::worktree) fn landing_of(&self, repo: &Repo) -> Option<Vec<String>> {
        self.landing.for_repo(repo.main())
    }
}

/// Whether a removal's judgment of `looked` may change after a fetch: every other check held,
/// and its branch went to a remote and has not landed (ADR 0275).
pub(super) fn stale(looked: &Looked, facts: &RepoFacts, held: &Held) -> bool {
    let pushed =
        (looked.listed.branch.as_ref()).is_some_and(|branch| facts.pushed.contains(branch));
    let open = match &looked.merged {
        Some(Merged::Integrated(_)) => true,
        Some(Merged::No(_)) => pushed,
        _ => false,
    };
    open && looked.status.is_some() && checks::first(looked, held).is_none()
}
