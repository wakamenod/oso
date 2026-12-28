//! The worktrees the tree of `*Spaces*` shows (ADR 0131, step 2): one `git worktree list`
//! of a trusted repository on the pool, each worktree's path resolved, and when it was made
//! and last changed, read from the repository's own files without running anything more;
//! then, when the person asked, the repository's open pull requests through `gh` (ADR 0127,
//! step 5b-2), then the reviews and checks of those a row shows, and the state of those a
//! space's record calls open that the list left out (ADR 0243); and whether its merged ones
//! landed, after a fetch of the landing branches if one is due for the person (ADR 0275). And one
//! pull request read by number, to add it to a space's record by hand (ADR 0275, step 6a), the
//! repositories on GitHub that what the person typed for it may name, and the one a space's issue
//! `#N` is read against (section 8).
//!
//! Must not depend on: `app` or `dispatch`; the report goes back as the other jobs' do.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use super::reading::Reading;
use super::{Jobs, Report, Trust};
use crate::git::{Gh, GhRepo, ListedWorktree};
use crate::sessions::list::Worktree;
use crate::sessions::spaces::pulls::{Judged, ReadAsked, ToJudge};
use crate::sessions::worktree::git::{self, MergedPr};
use crate::sessions::worktree::landing::Due;
use crate::sessions::worktree::merged::PullJudge;
use crate::sessions::worktree::open_pulls::{self, tie};

/// What a tree's read of pull requests first found (ADR 0243): the repository asked about,
/// `HOST/OWNER/NAME`, its open pull requests, and the worktrees that those whose head branch is
/// no worktree's by name may be of.
#[derive(Clone, Debug)]
pub struct TreeRead {
    pub repo: String,
    pub open: Vec<git::OpenPull>,
    /// Whether `gh` gave as many as it was asked for, so that there may be more.
    pub full: bool,
    pub ties: Vec<tie::Tie>,
}

/// What it then found of those a space's record knows: the state of each followed up by number.
#[derive(Clone, Debug)]
pub struct TreeFollowed {
    pub repo: String,
    pub statuses: Vec<(u64, Result<crate::vcs::pr::status::PullStatus, String>)>,
    /// What the merged ones were judged, landed or not, and why a fetch first failed (ADR 0275).
    pub judged: Vec<Judged>,
    pub fetch_failed: Option<String>,
}

impl Jobs {
    /// Lists the worktrees of the repository at `root`, under `trust`, for the tree; then, if
    /// `pulls` are asked for, its open pull requests (ADR 0127, step 5b-2), so that `gh` never
    /// holds the rows back, the reviews and checks of those a row shows, what `pulls` asks of
    /// those a space's record knows (ADR 0243), and whether its merged ones landed (ADR 0275).
    /// Each part is reported as it comes.
    pub fn tree_worktrees(&self, trust: Trust, root: PathBuf, pulls: Option<ReadAsked>) {
        let failed = root.clone();
        let reading = self.reading();
        self.on_repo(
            trust,
            false,
            move |_, repo, send| {
                let result = repo.worktrees().map(|listed| {
                    (listed.into_iter())
                        .filter(|w| !w.prunable && !w.bare)
                        .enumerate()
                        .map(|(at, listed)| worktree(repo.main(), listed, at == 0))
                        .collect::<Vec<_>>()
                });
                let asked = pulls.zip(result.as_ref().ok().cloned());
                send(Report::Tree {
                    root: root.clone(),
                    result,
                });
                if let Some((asked, listed)) = asked {
                    let gh = Gh::find(repo.main());
                    read_pulls(repo, &reading, gh, (&root, &asked, &listed), send);
                }
            },
            move |why| Report::Tree {
                root: failed,
                result: Err(why),
            },
        );
    }

    /// What [`Jobs::tree_worktrees`] reads of `repo`'s pull requests, with `gh`, on this thread.
    #[cfg(all(test, unix))]
    pub(in crate::sessions::worktree) fn read_pulls_with(
        &self,
        repo: &git::Repo,
        gh: Gh,
        asked: (&Path, &ReadAsked, &[Worktree]),
        send: &dyn Fn(Report),
    ) {
        read_pulls(repo, &self.reading(), Some(gh), asked, send);
    }

    /// Reads pull request `number` of the repository `trust` names, by number, to add it to a
    /// space's record by hand (ADR 0275, step 6a): one `gh pr view`, bounded as the tree's.
    pub fn pull_view(&self, token: u64, trust: Trust, number: u64) {
        let reading = self.reading();
        self.on_repo(
            trust,
            false,
            move |_, repo, send| {
                let read = view_pull(repo, &reading, number);
                send(Report::PullViewed { token, read });
            },
            move |why| Report::PullViewed {
                token,
                read: Err(why),
            },
        );
    }
}

impl Jobs {
    /// `GH_HOST` in oso's environment as the jobs read it: the one host besides `github.com`
    /// whose addresses oso builds.
    pub fn gh_host(&self) -> Option<&str> {
        self.gh_host.as_deref()
    }

    /// Reads the repositories on GitHub that the remotes of those at the roots of `repos` name,
    /// each under its trust, for what the person typed at `+`'s prompt (ADR 0243, as amended):
    /// `git` alone, ahead of other jobs, as a person waits. One that cannot be run in names none.
    pub fn remotes_named(&self, token: u64, repos: Vec<(PathBuf, Trust)>) {
        let reading = self.reading();
        let (send, state) = (Arc::clone(&self.send), self.state.clone());
        let job = move || {
            let gh_host = reading.gh_host.as_deref();
            let named = |trust: &Trust| {
                trust.root.check()?;
                let repo = super::repo(trust, state.as_deref())?;
                let found = git::github_of(&repo, &repo.remotes(), gh_host);
                Ok(found.map(|(_, github)| github.as_str().to_owned()))
            };
            let found = (repos.into_iter())
                .map(|(root, trust)| {
                    let named = named(&trust).unwrap_or_else(|why: String| {
                        log::info!("a repository's remotes were not read: {why}");
                        None
                    });
                    (root, named)
                })
                .collect();
            send(Report::RemotesNamed { token, found });
        };
        if !self.pool.run_first(job) {
            log::warn!("a worktree job was dropped: no thread could start");
        }
    }

    /// Reads the repository on GitHub that the remotes of the repository `trust` names name,
    /// for a space's issue `#N` (ADR 0275, section 8): `git` alone, nothing fetched.
    pub fn github_of(&self, token: u64, trust: Trust) {
        let reading = self.reading();
        self.on_repo(
            trust,
            false,
            move |_, repo, send| {
                let gh_host = reading.gh_host.as_deref();
                let found = git::github_of(repo, &repo.remotes(), gh_host);
                let repo = found.map(|(_, github)| github.as_str().to_owned());
                send(Report::GithubOf { token, repo });
            },
            move |_| Report::GithubOf { token, repo: None },
        );
    }
}

/// What `gh` says of `repo`'s pull request `number`, with the repository on GitHub.
fn view_pull(
    repo: &git::Repo,
    reading: &Reading,
    number: u64,
) -> Result<(String, crate::vcs::pr::status::PullStatus), String> {
    let gh = Gh::find(repo.main()).ok_or("gh is not found")?;
    let gh_host = reading.gh_host.as_deref();
    let (_, github) =
        git::github_of(repo, &repo.remotes(), gh_host).ok_or("no remote on GitHub")?;
    let (_, status) = (git::pull_statuses(&gh, &github, &[number], repo.hooks()).pop())
        .ok_or("gh gave no answer")?;
    Ok((github.as_str().to_owned(), status?))
}

/// Reads the open pull requests of `repo`'s GitHub repository with `gh` and sends them, or why
/// `gh` gave none; then the reviews and checks of those a row shows, with the worktrees `listed`; then the
/// state of those `asked` follows up ([`ReadAsked::followed`]) and whether its merged ones landed.
fn read_pulls(
    repo: &git::Repo,
    reading: &Reading,
    gh: Option<Gh>,
    (root, asked, listed): (&Path, &ReadAsked, &[Worktree]),
    send: &dyn Fn(Report),
) {
    let root = || root.to_owned();
    let Listed {
        gh,
        remote,
        github,
        open,
        full,
    } = match list_pulls(repo, reading, gh) {
        Ok(read) => read,
        Err(why) => {
            return send(Report::TreePulls {
                root: root(),
                read: Err(why),
            });
        }
    };
    let cwd = repo.hooks();
    let name = github.as_str().to_owned();
    let landing = reading.landing_of(repo);
    let landing = landing.as_deref();
    let tied = |open: &[git::OpenPull]| tie::read(repo, (&remote, landing), asked, open, listed);
    let mut read = TreeRead {
        repo: name.clone(),
        ties: tied(&open),
        open,
        full,
    };
    let report = |read: &TreeRead| Report::TreePulls {
        root: root(),
        read: Ok(read.clone()),
    };
    send(report(&read));
    // A list cut short may have left out a worktree's: the person's own are asked for too.
    if full && tie::lacks_one(repo, landing, asked, (&read.open, &read.ties), listed) {
        match open_pulls::add_mine(&gh, &github, cwd, &mut read.open) {
            Ok(false) => {}
            Ok(true) => {
                read.ties = tied(&read.open);
                send(report(&read));
            }
            Err(why) => log::info!("only the newest open pull requests were read: {why}"),
        }
    }
    let TreeRead { open, ties, .. } = read;
    let numbers: Vec<u64> = open.iter().map(|pull| pull.number).collect();
    let check = open_pulls::to_check(asked, &open, &ties, listed);
    let checks = open_pulls::read_all_checks(&gh, &github, &check, cwd, open_pulls::CHECKS_LIMIT);
    send(Report::TreeChecks {
        root: root(),
        checks,
    });
    let statuses = git::pull_statuses(&gh, &github, &asked.followed(&numbers), cwd);
    let (judged, fetch_failed) = judge(repo, reading, &gh, &asked.to_judge(&statuses));
    send(Report::TreeFollowed {
        read: TreeFollowed {
            repo: name,
            statuses,
            judged,
            fetch_failed,
        },
    });
}

/// A repository's open pull requests as they were listed, and what to ask further with: the
/// `gh`, the remote that names the repository on GitHub, and that repository.
struct Listed {
    gh: Gh,
    remote: String,
    github: GhRepo,
    open: Vec<git::OpenPull>,
    full: bool,
}

/// The open pull requests of `repo`'s GitHub repository, without their reviews and checks, with
/// the `gh`, the repository to ask further and the remote that names it; or why `gh` gave none.
fn list_pulls(repo: &git::Repo, reading: &Reading, gh: Option<Gh>) -> Result<Listed, String> {
    let gh = gh.ok_or("gh is not found")?;
    let gh_host = reading.gh_host.as_deref();
    let (remote, github) =
        git::github_of(repo, &repo.remotes(), gh_host).ok_or("no remote on GitHub")?;
    let (open, full) = open_pulls::light_list(&gh, &github, repo.hooks())?;
    Ok(Listed {
        gh,
        remote,
        github,
        open,
        full,
    })
}

/// Whether each of `merged` landed, after a fetch of `repo`'s landing branches if one is due
/// for the person; and why that fetch failed, if it did.
fn judge(
    repo: &git::Repo,
    reading: &Reading,
    gh: &Gh,
    merged: &[ToJudge],
) -> (Vec<Judged>, Option<String>) {
    if merged.is_empty() {
        return (Vec::new(), None);
    }
    let mut facts = reading.facts(repo, &[], None);
    if let Some(fresh) = reading.refetched(repo, &facts, Due::Person, (&[], None)) {
        facts = fresh;
    }
    let Some(judge) = PullJudge::new(repo, Some(gh), &facts) else {
        return (Vec::new(), facts.fetch_failed);
    };
    let judged = (merged.iter())
        .filter_map(|one| {
            let pull = MergedPr {
                number: one.number,
                head: one.head.clone()?,
                base: one.base.clone()?,
                title: String::new(),
                created: None,
                merged_at: None,
                merge: one.merge.clone(),
            };
            Some(Judged {
                number: one.number,
                landed: judge.pull(&pull).is_landed(),
                base: pull.base,
                head: pull.head,
                merge: pull.merge,
            })
        })
        .collect();
    (judged, facts.fetch_failed)
}

/// One listed worktree of the repository at `main`, the main checkout if `primary`: its path
/// resolved where it can be, when it was made (its `.git` file's change) and when git last
/// wrote its index.
fn worktree(main: &Path, listed: ListedWorktree, primary: bool) -> Worktree {
    let path = std::fs::canonicalize(&listed.path).unwrap_or(listed.path);
    let changed = |file: &Path| -> Option<SystemTime> {
        std::fs::symlink_metadata(file)
            .and_then(|m| m.modified())
            .ok()
    };
    let (made, active) = if primary {
        (None, changed(&main.join(".git").join("index")))
    } else {
        let admin = path
            .file_name()
            .map(|name| main.join(".git").join("worktrees").join(name));
        (
            changed(&path.join(".git")),
            admin.and_then(|admin| changed(&admin.join("index"))),
        )
    };
    Worktree {
        path,
        branch: listed.branch,
        commit: listed.head,
        primary,
        made,
        active,
        pull: None,
    }
}
