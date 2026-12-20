//! `git` and `gh` for worktree sessions (ADR 0121): a repository's main checkout, its linked
//! worktrees, and the pull requests `gh` knows of, each run bounded as ADR 0122's runner bounds
//! it, but a removal's `git worktree remove`.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; this runs on a worktree
//! job's thread and waits for git.
//!
//! - Every git run is [`git`](crate::git)'s runner's: oso's own arguments and environment,
//!   no hook and no file system monitor of the repository's (the author's choice, ADR 0121
//!   step 4), `GIT_TERMINAL_PROMPT=0`, output bounded, killed after 10 s; a removal's
//!   `git worktree remove` alone runs with no time limit (`checks::remove`). Nothing here
//!   fetches: a landed judgment's fetch is [`super::landing`]'s.
//! - A linked worktree is run in only once its claim and the main repository's record of it
//!   are checked, and then with `GIT_DIR` and `GIT_WORK_TREE` given, so git looks for no
//!   repository of its own.
//! - `gh` is [`git::Gh`](crate::git::Gh)'s, run in the repository's empty private directory,
//!   asked about the merged pull requests of a branch, and from ADR 0127 step 5b-2 about the
//!   repository's open ones, a fork's left out.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::porcelain;
use crate::git::ListedWorktree;
use crate::git::{Gh, GhRepo, Git, GitError, MAX_GH, MAX_SHORT, RUN_LIMIT};
use crate::project::linked_worktree;
use crate::vcs::pr::status::{PullChecks, PullStatus};
use crate::vcs::pr::write::open_summary;
use crate::vcs::pr::{Counts, Review};

/// The most bytes of a listing read: worktrees, branches, refs, paths.
pub const MAX_LISTING: usize = 4 * 1024 * 1024;
/// The most names a listing of branches or refs keeps.
pub const MAX_NAMES: usize = 10_000;
/// How many merged pull requests of a branch `gh` is asked for.
const MERGED_ASKED: &str = "30";
/// The fields of a branch's merged pull requests: what the merged test reads, with the merge
/// commit a landed judgment follows (ADR 0275), and what a space's record keeps of one (ADR
/// 0243).
const MERGED_FIELDS: &str = "number,headRefOid,baseRefName,mergeCommit,title,createdAt,mergedAt";
/// What `gh` exits with when it is not logged in.
const GH_NOT_LOGGED_IN: i32 = 4;
/// Why `gh` gave no answer when it is not logged in.
pub const NOT_LOGGED_IN: &str = "gh is not logged in (gh auth login)";

/// A repository's main checkout, run in by git.
#[derive(Clone, Debug)]
pub struct Repo {
    git: Git,
    main: PathBuf,
    /// The empty private directory git takes for hooks, where `gh` runs.
    hooks: PathBuf,
}

/// Text for the echo area from a failed git run.
pub fn said(error: &GitError) -> String {
    crate::git::printable(&error.to_string(), 400)
}

impl Repo {
    /// git in the main checkout at `main`, a trusted project's root, taking `hooks`, an empty
    /// private directory, for its hooks.
    ///
    /// # Errors
    ///
    /// If git cannot be found, or kept from looking above `main`.
    pub fn open(main: &Path, hooks: &Path) -> Result<Repo, String> {
        let git = Git::new(main, hooks).map_err(|e| said(&e))?;
        Ok(Repo {
            git,
            main: main.to_owned(),
            hooks: hooks.to_owned(),
        })
    }

    /// The same repository, whose bounded git runs are killed after `limit`.
    #[cfg(all(test, unix))]
    pub fn with_limit(mut self, limit: std::time::Duration) -> Repo {
        self.git = self.git.with_limit(limit);
        self
    }

    /// The main checkout's root.
    pub fn main(&self) -> &Path {
        &self.main
    }

    /// git in the main checkout.
    pub fn git(&self) -> &Git {
        &self.git
    }

    /// The empty private directory.
    pub fn hooks(&self) -> &Path {
        &self.hooks
    }

    /// Runs git in the main checkout with `args`, keeping at most `limit` bytes.
    ///
    /// # Errors
    ///
    /// As [`Git::run`].
    pub fn run(&self, args: &[&str], limit: usize) -> Result<Vec<u8>, GitError> {
        run(&self.git, args, limit)
    }

    /// The repository's worktrees, the main one first, as git lists them.
    ///
    /// # Errors
    ///
    /// If git cannot list them.
    pub fn worktrees(&self) -> Result<Vec<ListedWorktree>, String> {
        crate::git::list_worktrees(&self.git).map_err(|e| said(&e))
    }

    /// git in the linked worktree at `path`, if it is one of this repository's whose claim
    /// holds: its `.git` names this repository, which records it back.
    pub fn in_worktree(&self, path: &Path) -> Option<Git> {
        let entry = linked_worktree(&self.main, path)?;
        Some(self.git.for_worktree(&entry, path))
    }

    /// The local branches' short names.
    ///
    /// # Errors
    ///
    /// If git cannot list them.
    pub fn branches(&self) -> Result<Vec<String>, String> {
        let args = [
            "for-each-ref",
            "--format=%(refname:short)%00",
            "refs/heads/",
        ];
        let out = self.run(&args, MAX_LISTING).map_err(|e| said(&e))?;
        Ok(porcelain::names(&out, MAX_NAMES))
    }

    /// The remotes' names, `origin` first.
    pub fn remotes(&self) -> Vec<String> {
        let Ok(out) = self.run(&["remote"], MAX_SHORT * 4) else {
            return Vec::new();
        };
        let mut remotes: Vec<String> = String::from_utf8_lossy(&out)
            .lines()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        remotes.sort_by_key(|name| name != "origin");
        remotes
    }

    /// The address of `remote`, as its configuration gives it.
    pub fn remote_url(&self, remote: &str) -> Option<String> {
        let out = self
            .run(&["remote", "get-url", "--", remote], MAX_SHORT)
            .ok()?;
        let url = String::from_utf8(out).ok()?;
        Some(url.trim().to_owned())
    }
}

/// Runs `git` with `args`, keeping at most `limit` bytes of its output.
///
/// # Errors
///
/// As [`Git::run`].
pub fn run(git: &Git, args: &[&str], limit: usize) -> Result<Vec<u8>, GitError> {
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    git.run(&args, &[], limit)
}

/// A merged pull request of a branch, as `gh` gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergedPr {
    pub number: u64,
    /// Its head commit when it was merged.
    pub head: String,
    /// The branch it was merged into.
    pub base: String,
    /// Its title, anyone's words (ADR 0127, Q13), for a space's record (ADR 0243).
    pub title: String,
    /// When it was made and merged, in seconds since 1970.
    pub created: Option<u64>,
    pub merged_at: Option<u64>,
    /// The commit its merge made in the base branch, a squash's or a merge's, if `gh` gave one.
    pub merge: Option<String>,
}

/// The merged pull requests whose head is `branch` in `repo`, `gh` run in `cwd`, an empty
/// private directory.
///
/// # Errors
///
/// Why `gh` gave no answer: it could not run, failed, ran past 10 s, or said something that is
/// not the JSON asked for.
pub fn merged_pulls(
    gh: &Gh,
    repo: &GhRepo,
    branch: &str,
    cwd: &Path,
) -> Result<Vec<MergedPr>, String> {
    let args = [
        "pr",
        "list",
        "--repo",
        repo.as_str(),
        "--head",
        branch,
        "--state",
        "merged",
        "--json",
        MERGED_FIELDS,
        "--limit",
        MERGED_ASKED,
    ];
    let out = answered(gh.run(repo, &args, cwd, MAX_GH, RUN_LIMIT)?)?;
    parse_merged(&out).ok_or_else(|| "gh gave an unexpected answer".to_owned())
}

/// What `gh` wrote, if it succeeded; else why not, a `gh` that is not logged in said as such
/// (its exit code 4).
pub(super) fn answered(answer: crate::git::GhAnswer) -> Result<Vec<u8>, String> {
    if answer.code == Some(GH_NOT_LOGGED_IN) {
        return Err(NOT_LOGGED_IN.to_owned());
    }
    answer.into_stdout()
}

/// A repository's open pull request whose head is in the repository itself, by its head branch,
/// with what a worktree's row and a space's list show of it (ADR 0127, step 5b-2; ADR 0243).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenPull {
    pub number: u64,
    pub branch: String,
    /// Its head commit, when the list asked for it: the tree's does.
    pub head: Option<String>,
    /// Its title, anyone's words, for a space's record (ADR 0243).
    pub title: String,
    pub draft: bool,
    /// Its review and checks: none until they are read.
    pub(crate) review: Option<Review>,
    pub(crate) counts: Counts,
}

impl OpenPull {
    /// What `gh` said of it, without its words.
    pub(crate) fn checks(&self) -> PullChecks {
        PullChecks {
            number: self.number,
            draft: self.draft,
            review: self.review,
            counts: self.counts,
        }
    }
}

/// The open pull requests of `repo` whose heads are in it, not in a fork, with their reviews
/// and checks, `gh` run in `cwd`, an empty private directory.
///
/// # Errors
///
/// Why `gh` gave no answer.
pub fn open_pulls(gh: &Gh, repo: &GhRepo, cwd: &Path) -> Result<Vec<OpenPull>, String> {
    Ok(list_open(gh, repo, cwd, (crate::vcs::pr::LIST_FIELDS, false))?.0)
}

/// As [`open_pulls`], with the fields `fields` of each asked for, and only those the login `gh`
/// uses opened if `mine`; and whether `gh` gave as many
/// as it was asked for.
pub(super) fn list_open(
    gh: &Gh,
    repo: &GhRepo,
    cwd: &Path,
    (fields, mine): (&str, bool),
) -> Result<(Vec<OpenPull>, bool), String> {
    use crate::vcs::pr::{LIST_LIMIT, MAX_LIST, read_list};
    let mut args = vec![
        "pr",
        "list",
        "--repo",
        repo.as_str(),
        "--state",
        "open",
        "--limit",
        LIST_LIMIT,
        "--json",
        fields,
    ];
    if mine {
        args.extend(["--author", "@me"]);
    }
    let out = answered(gh.run(repo, &args, cwd, MAX_LIST, RUN_LIMIT)?)?;
    let items = read_list(&out).ok_or("gh gave an unexpected answer")?;
    let full = LIST_LIMIT.parse() == Ok(items.len());
    Ok((own_pulls(&items), full))
}

/// The state of each pull request of `repo` numbered in `numbers`, read one by one (ADR 0243),
/// `gh` run in `cwd`, an empty private directory: each its state, or why `gh` gave none.
pub fn pull_statuses(
    gh: &Gh,
    repo: &GhRepo,
    numbers: &[u64],
    cwd: &Path,
) -> Vec<(u64, Result<PullStatus, String>)> {
    use crate::vcs::pr::status::{MAX_STATUS, STATUS_FIELDS, read_status};
    let one = |number: u64| -> Result<PullStatus, String> {
        let n = number.to_string();
        let args = [
            "pr",
            "view",
            &n,
            "--repo",
            repo.as_str(),
            "--json",
            STATUS_FIELDS,
        ];
        let out = answered(gh.run(repo, &args, cwd, MAX_STATUS, RUN_LIMIT)?)?;
        read_status(&out)
            .filter(|status| status.number == number)
            .ok_or_else(|| "gh gave an unexpected answer".to_owned())
    };
    numbers
        .iter()
        .map(|&number| (number, one(number)))
        .collect()
}

/// The pull requests of `items` whose heads are in the repository itself: a fork's head branch
/// is named as a local one may be, and is never a worktree's.
fn own_pulls(items: &[crate::vcs::pr::Listed]) -> Vec<OpenPull> {
    (items.iter().filter(|item| !item.cross))
        .map(|item| OpenPull {
            number: item.number,
            branch: item.branch.clone(),
            head: item.head.clone(),
            title: item.title.clone(),
            draft: item.draft,
            review: item.review,
            counts: item.counts,
        })
        .collect()
}

/// The line a worktree on `branch` shows of its open pull request in `pulls`; none for a
/// worktree on no branch.
pub fn pull_line(pulls: &[OpenPull], branch: Option<&str>) -> Option<String> {
    let branch = branch.filter(|branch| !branch.is_empty())?;
    let branch = branch.strip_prefix("refs/heads/").unwrap_or(branch);
    (pulls.iter())
        .find(|pull| pull.branch == branch)
        .map(|pull| open_summary(&pull.checks()))
}

/// The first of `remotes` whose address names a repository on GitHub, or on the host `gh_host`
/// names, and that repository: what `gh` is asked about.
pub fn github_of(
    repo: &Repo,
    remotes: &[String],
    gh_host: Option<&str>,
) -> Option<(String, GhRepo)> {
    remotes.iter().find_map(|remote| {
        let url = repo.remote_url(remote)?;
        Some((remote.clone(), GhRepo::from_url(&url, gh_host)?))
    })
}

/// The pull requests in `gh pr list --json` [`MERGED_FIELDS`]'s answer; `None` if it is not that
/// shape. Entries missing a field the merged test reads are left out.
pub fn parse_merged(json: &[u8]) -> Option<Vec<MergedPr>> {
    let Value::Array(items) = serde_json::from_slice::<Value>(json).ok()? else {
        return None;
    };
    Some(
        items
            .iter()
            .filter_map(|item| {
                let at = |field: &str| item.get(field)?.as_str().and_then(crate::vcs::pr::seconds);
                Some(MergedPr {
                    number: item.get("number")?.as_u64()?,
                    head: item.get("headRefOid")?.as_str()?.to_owned(),
                    base: item.get("baseRefName")?.as_str()?.to_owned(),
                    title: item
                        .get("title")
                        .and_then(crate::vcs::pr::text)
                        .unwrap_or_default(),
                    created: at("createdAt"),
                    merged_at: at("mergedAt"),
                    merge: item
                        .get("mergeCommit")
                        .and_then(|commit| commit.get("oid"))
                        .and_then(Value::as_str)
                        .filter(|oid| oid.len() == 40 && oid.bytes().all(|b| b.is_ascii_hexdigit()))
                        .map(str::to_owned),
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::{MergedPr, OpenPull, own_pulls, parse_merged, pull_line};
    use crate::vcs::pr::{Counts, Listed};

    fn listed(number: u64, branch: &str, cross: bool) -> Listed {
        Listed {
            number,
            title: "t".into(),
            branch: branch.into(),
            head: None,
            author: "e".into(),
            draft: false,
            review: None,
            counts: Counts::default(),
            url: String::new(),
            cross,
        }
    }

    #[test]
    fn a_fork_s_pull_request_is_never_a_worktree_s() {
        // A stranger's `main` and a fork's `feature`, newest first, then the person's own.
        let items = [
            listed(9, "main", true),
            listed(8, "feature", true),
            listed(7, "feature", false),
        ];
        let pulls = own_pulls(&items);
        assert_eq!(
            pulls,
            [OpenPull {
                number: 7,
                branch: "feature".into(),
                head: None,
                title: "t".into(),
                draft: false,
                review: None,
                counts: Counts::default(),
            }]
        );
        assert_eq!(pull_line(&pulls, Some("main")), None);
        assert_eq!(
            pull_line(&pulls, Some("feature")).as_deref(),
            Some("PR #7 open")
        );
        assert_eq!(
            pull_line(&pulls, Some("refs/heads/feature")).as_deref(),
            Some("PR #7 open")
        );
    }

    #[test]
    fn a_worktree_on_no_branch_has_no_pull_request() {
        let pulls = own_pulls(&[listed(3, "", false)]);
        assert_eq!(pull_line(&pulls, None), None);
        assert_eq!(pull_line(&pulls, Some("")), None);
    }

    #[test]
    fn gh_answers_are_read_by_shape() {
        let json = br#"[{"number":12,"headRefOid":"abc","baseRefName":"main"},{"number":"x"}]"#;
        assert_eq!(
            parse_merged(json),
            Some(vec![MergedPr {
                number: 12,
                head: "abc".into(),
                base: "main".into(),
                title: String::new(),
                created: None,
                merged_at: None,
                merge: None,
            }])
        );
        let full = br#"[{"number":3,"headRefOid":"d","baseRefName":"main","title":"Fix",
            "createdAt":"2026-12-06T10:00:00Z","mergedAt":"2026-12-06T11:00:00Z"}]"#;
        let read = parse_merged(full).unwrap();
        assert_eq!(read[0].title, "Fix");
        assert_eq!(read[0].created, Some(1_796_551_200));
        assert_eq!(read[0].merged_at, Some(1_796_554_800));
        assert_eq!(parse_merged(b"[]"), Some(Vec::new()));
        assert_eq!(parse_merged(b"{}"), None);
        assert_eq!(parse_merged(b"not json"), None);
    }
}
