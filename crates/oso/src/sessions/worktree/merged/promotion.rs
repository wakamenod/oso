//! Whether work merged into an integration branch landed through it (ADR 0275): by a merged
//! pull request from that branch into a landing branch, which `gh` is asked for; and whether a
//! space's merged pull request landed, its worktree there or not ([`PullJudge`]).
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; this runs on a worktree job's
//! thread.
//!
//! `gh` is asked once per integration branch for one judge, however many pull requests went
//! into it, and only for a branch that is not itself a landing branch.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use super::super::facts::RepoFacts;
use super::super::git::{MergedPr, Repo, merged_pulls};
use super::{Merged, Promoted, containing, integrated};
use crate::git::{Gh, GhRepo};

/// Landed through the integration branch `into`, merged there by `pull` if one did, brought
/// on by pull request `by` if that is how it was found.
pub(super) fn promoted(pull: Option<&MergedPr>, into: String, by: Option<u64>) -> Merged {
    Merged::Promoted(Box::new(Promoted {
        pull: pull.cloned(),
        into,
        by,
    }))
}

/// What asks `gh` whether an integration branch was brought into a landing branch.
pub(super) struct Promoting<'a> {
    repo: &'a Repo,
    gh: &'a Gh,
    github: &'a GhRepo,
    /// The landing branches, by their names on the remote `github` is.
    landing: HashSet<String>,
    /// What `gh` said of each integration branch asked about, `None` when it gave nothing.
    asked: RefCell<HashMap<String, Option<Vec<MergedPr>>>>,
}

impl<'a> Promoting<'a> {
    pub(super) fn new(
        repo: &'a Repo,
        gh: &'a Gh,
        github: &'a GhRepo,
        landing: HashSet<String>,
    ) -> Self {
        Self {
            repo,
            gh,
            github,
            landing,
            asked: RefCell::new(HashMap::new()),
        }
    }

    /// The number of a merged pull request from `base`, an integration branch, into a landing
    /// branch whose head `commit` leads to, if `gh` knows one: `commit` landed with it, by a
    /// merge or a squash. Its head must be a commit here, as a fetch of `base` brings.
    pub(super) fn by(&self, base: &str, commit: &str) -> Option<u64> {
        if self.landing.contains(base) {
            return None;
        }
        let mut asked = self.asked.borrow_mut();
        let pulls = asked
            .entry(base.to_owned())
            .or_insert_with(|| merged_pulls(self.gh, self.github, base, self.repo.hooks()).ok());
        (pulls.iter().flatten())
            .filter(|pull| self.landing.contains(&pull.base))
            .find(|pull| pull.head == commit || leads_to(self.repo, commit, &pull.head))
            .map(|pull| pull.number)
    }
}

/// Judges whether a repository's merged pull requests landed, as a space's record keeps them
/// (ADR 0275): one whose base is a landing branch has; else one whose merge commit is in a
/// landing branch, or that a later pull request from its base brought into one, has. The
/// rest are merged into an integration branch, not landed.
pub struct PullJudge<'a> {
    repo: &'a Repo,
    facts: &'a RepoFacts,
    /// The remote the GitHub repository is.
    remote: &'a str,
    promoting: Option<Promoting<'a>>,
}

impl<'a> PullJudge<'a> {
    /// A judge for `repo` as `facts` read it, asking `gh` if there is one; none when no remote
    /// names a GitHub repository.
    pub fn new(repo: &'a Repo, gh: Option<&'a Gh>, facts: &'a RepoFacts) -> Option<Self> {
        let (remote, github) = facts.github.as_ref()?;
        let landing = facts.landing_of(remote);
        Some(Self {
            repo,
            facts,
            remote,
            promoting: gh.map(|gh| Promoting::new(repo, gh, github, landing)),
        })
    }

    /// Whether `pull`, merged, landed.
    pub fn pull(&self, pull: &MergedPr) -> Merged {
        if self.facts.landing_of(self.remote).contains(&pull.base) {
            return Merged::PullRequest(Box::new(pull.clone()));
        }
        let into = format!("{}/{}", self.remote, pull.base);
        let merge = pull.merge.as_deref().filter(|merge| full_id(merge));
        if let Some(merge) = merge
            && containing(self.repo, merge, &self.facts.landing).is_some()
        {
            return promoted(Some(pull), into, None);
        }
        let Some(promoting) = &self.promoting else {
            return integrated(self.facts, into, Some(pull.clone())).noted(Some("gh is not found"));
        };
        match promoting.by(&pull.base, merge.unwrap_or(&pull.head)) {
            Some(by) => promoted(Some(pull), into, Some(by)),
            None => integrated(self.facts, into, Some(pull.clone())),
        }
    }
}

/// Whether `id` is a full commit id.
pub(super) fn full_id(id: &str) -> bool {
    id.len() >= 40 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether `tip` is an ancestor of `head`, a commit this repository has.
pub(super) fn leads_to(repo: &Repo, tip: &str, head: &str) -> bool {
    if !head.bytes().all(|b| b.is_ascii_hexdigit()) || head.len() < 40 {
        return false;
    }
    repo.git().is_ancestor(tip, head).unwrap_or(false)
}
