//! What oso itself sees of a worker's files when it files a report, and whether they are still so when the report is
//! read (ADR 0352, section 3).
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; this runs on a worktree job's thread and waits for git.
//!
//! - **The repository gains nothing.** git works on a copy of the index, with an object directory of oso's own beside
//!   the repository's, both in a private directory that goes when the read ends. Clean filters run, as for any `git
//!   add`; hooks and the file system monitor do not.
//! - **No secret is told.** A file whose name says that it may hold secrets (ADR 0028) is not added to that copy, is
//!   counted and is never named. git itself may read it to see whether it changed.
//! - **What is not known is said to be,** with why, in words of oso's own: never git's, which may carry a file's name.
//! - `HEAD` is read before and after, and all of it again if it moved; moved twice, nothing is known.
//! - Each run has the runner's 10 s.

mod kept;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::io::Read as _;
use std::path::Path;

use oso_core::buffer::Buffer;
use oso_platform::privacy::PrivateDir;

use super::facts::RepoFacts;
use super::forecast::{alternate, clear_left, target};
use super::git::Repo;
use super::patch::fresh_dir;
use crate::git::{Git, GitError, Id, MAX_SHORT, trim_line};
use crate::sessions::report::reply::{Changed, Compared, MAX_FILES, Since, Tree};
use crate::vcs::status::parse_numstat;

/// The directory under oso's state directory where a read's index and objects go.
const SCRATCH: &str = "report-scratch";

/// The most bytes of one list of git's.
const MAX_LIST: usize = 64 * 1024 * 1024;

/// The most files kept of those that differ from the commit, to count later how many changed.
const MAX_KEPT: usize = 2_000;

/// What `files` are compared with where the branch has no landing branch.
const NO_LANDING: &str = "HEAD";

const NOT_OURS: &str = "its directory is no worktree of the project";
const NO_COMMIT: &str = "no commit is checked out";
const NO_PLACE: &str = "oso could not make its own copy of the index";
const CHANGING: &str = "the work tree was changing";
const NO_LIST: &str = "oso kept no list of the files to count them by";
const GONE: &str = "the commit it was filed at is gone";

/// Whose files are read.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    pub repo: &'a Repo,
    /// The session's directory: the main checkout or a linked worktree of it.
    pub directory: &'a Path,
    /// oso's state directory.
    pub state: &'a Path,
}

/// The files as they were at one moment: what a later read is compared with. It holds no file's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Files {
    /// The id of the whole work tree as a git tree.
    tree: String,
    /// The commit that was checked out.
    commit: String,
    /// Each file that differed from it, with its mode and its object's id; none past [`MAX_KEPT`],
    /// or where a file kept none.
    differ: Option<Differ>,
    /// How many files that may hold secrets differed from the commit and were left out.
    secret: usize,
}

impl Files {
    /// How many files that may hold secrets were left out.
    pub fn secret(&self) -> usize {
        self.secret
    }
}

/// Files by path, each with its mode and its object's id.
type Differ = BTreeMap<String, String>;

/// What a report is filed with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub tree: Tree,
    pub files: Files,
}

/// Reads the work tree at `place` as a report is filed. `landing` is what the configuration sets for the repository.
///
/// # Errors
///
/// Why nothing is known, in oso's words.
pub fn look(
    place: Place<'_>,
    facts: &RepoFacts,
    landing: Option<&[String]>,
) -> Result<Seen, &'static str> {
    steady(place, |own, head| {
        let (compared_with, base) = base(place.repo, facts, landing, own.git, head);
        let (differ, left_out) = own.differ(&head.commit)?;
        let mut secret = left_out.clone();
        let mut files = Vec::new();
        for (path, lines) in own.against(&base)? {
            if own.may_hold_secrets(&path) {
                secret.insert(path);
            } else {
                files.push(Changed { path, lines });
            }
        }
        let more_files = files.len().saturating_sub(MAX_FILES);
        files.truncate(MAX_FILES);
        Ok(Seen {
            tree: Tree {
                commit: head.commit.clone(),
                branch: head.branch.clone(),
                compared_with,
                files,
                more_files,
                uncommitted: own.uncommitted,
                secret: secret.len(),
                not_looked_at: own.not_looked_at,
            },
            files: Files {
                tree: own.tree.clone(),
                commit: head.commit.clone(),
                differ,
                secret: left_out.len(),
            },
        })
    })
}

/// Whether the files at `place` are still as they were `then`, and how many that may hold secrets were not compared:
/// those that differ from the commit, then or now, whichever are more.
pub fn since(place: Place<'_>, then: &Files) -> Compared {
    let found = steady(place, |own, _| {
        if own.tree == then.tree {
            return Ok((Since::Unchanged, own.secret.len()));
        }
        match own.git.resolve(&then.commit, "commit") {
            Ok(Some(_)) => {}
            Ok(None) => return Err(GONE),
            Err(e) => return Err(why(&e)),
        }
        let (now, left_out) = own.differ(&then.commit)?;
        let (Some(then), Some(now)) = (&then.differ, &now) else {
            return Err(NO_LIST);
        };
        let changed = (then
            .iter()
            .filter(|(path, what)| now.get(*path) != Some(what)))
        .count()
            + now.keys().filter(|path| !then.contains_key(*path)).count();
        // With none, only a file that may hold secrets differs.
        let since = match changed {
            0 => Since::Unchanged,
            files => Since::Changed(files),
        };
        Ok((since, left_out.len()))
    });
    let (since, secret) = found.unwrap_or_else(|why| (Since::NotKnown(why), 0));
    Compared {
        since,
        secret: secret.max(then.secret),
    }
}

/// What is checked out.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Head {
    commit: String,
    branch: Option<String>,
}

fn head(git: &Git) -> Result<Head, &'static str> {
    let commit = git.resolve("HEAD", "commit").map_err(|e| why(&e))?;
    Ok(Head {
        commit: commit.ok_or(NO_COMMIT)?.as_str().to_owned(),
        branch: git.line(&["symbolic-ref", "--quiet", "--short", "HEAD"]),
    })
}

/// What `read` makes of the work tree at `place`, read again once if `HEAD` moved meanwhile.
fn steady<T>(
    place: Place<'_>,
    read: impl Fn(&Own<'_>, &Head) -> Result<T, &'static str>,
) -> Result<T, &'static str> {
    let git = if oso_core::project::same_place(place.directory, place.repo.main()) {
        place.repo.git().clone()
    } else {
        (place.repo.in_worktree(place.directory)).ok_or(NOT_OURS)?
    };
    let ours = alternate(place.repo).map_err(|_| NO_PLACE)?;
    let scratch = PrivateDir::open(place.state.join(SCRATCH)).map_err(|_| NO_PLACE)?;
    clear_left(scratch.path());
    for _ in 0..2 {
        let before = head(&git)?;
        let dir = fresh_dir(scratch.path()).map_err(|_| NO_PLACE)?;
        let found = Own::make(&git, &dir, &ours).and_then(|own| read(&own, &before));
        let _ = std::fs::remove_dir_all(&dir);
        if head(&git)? == before {
            return found;
        }
    }
    Err(CHANGING)
}

/// Where the branch at `head` left its landing branch, and that branch's short name; the commit itself where it has
/// none. No branch is named to [`target`], so that work on `main` itself is compared with the remote's `main`.
fn base(
    repo: &Repo,
    facts: &RepoFacts,
    landing: Option<&[String]>,
    git: &Git,
    head: &Head,
) -> (String, String) {
    let left = target(repo, facts, landing, "").and_then(|full| {
        let args = ["merge-base", &full, &head.commit].map(OsStr::new);
        let id = Id::parse(trim_line(&git.run(&args, &[], MAX_SHORT).ok()?))?;
        let short = (full.strip_prefix("refs/remotes/"))
            .or_else(|| full.strip_prefix("refs/heads/"))
            .unwrap_or(&full);
        Some((short.to_owned(), id.as_str().to_owned()))
    });
    left.unwrap_or_else(|| (NO_LANDING.to_owned(), head.commit.clone()))
}

/// oso's own copy of the index, with every file of the work tree in it that is not secret.
#[derive(Debug)]
struct Own<'a> {
    git: &'a Git,
    index: OsString,
    objects: OsString,
    /// The repository's objects.
    ours: &'a OsStr,
    /// The id of the whole as a tree.
    tree: String,
    uncommitted: usize,
    /// The files left out, by name.
    secret: BTreeSet<String>,
    not_looked_at: usize,
}

impl<'a> Own<'a> {
    fn make(git: &'a Git, dir: &Path, ours: &'a OsStr) -> Result<Own<'a>, &'static str> {
        let objects = dir.join("objects");
        std::fs::create_dir(&objects).map_err(|_| NO_PLACE)?;
        let index = dir.join("index");
        let theirs = git
            .line(&["rev-parse", "--path-format=absolute", "--git-path", "index"])
            .ok_or(NO_PLACE)?;
        match std::fs::copy(theirs, &index) {
            Ok(_) => {}
            // Nothing was added yet.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(NO_PLACE),
        }
        let mut own = Own {
            git,
            index: crate::git::for_git(&index).into_os_string(),
            objects: crate::git::for_git(&objects).into_os_string(),
            ours,
            tree: String::new(),
            uncommitted: 0,
            secret: BTreeSet::new(),
            not_looked_at: 0,
        };
        own.fill()?;
        Ok(own)
    }

    /// Adds what the work tree holds and the index does not, and writes the whole as a tree.
    fn fill(&mut self) -> Result<(), &'static str> {
        let status = self.run(&[
            "status",
            "--porcelain",
            "-z",
            "--no-renames",
            "--untracked-files=all",
        ])?;
        let mut names = Vec::new();
        for record in status.split(|&b| b == 0) {
            // `XY PATH`
            let Some(path) = record.get(3..).filter(|path| !path.is_empty()) else {
                continue;
            };
            self.uncommitted += 1;
            let name = String::from_utf8_lossy(path);
            if self.may_hold_secrets(&name) {
                self.secret.insert(name.into_owned());
            } else if path.ends_with(b"/") {
                // A repository of its own, which no index holds.
                self.not_looked_at += 1;
            } else {
                names.extend_from_slice(path);
                names.push(0);
            }
        }
        if !names.is_empty() {
            self.feed(
                &[
                    "update-index",
                    "-z",
                    "--add",
                    "--remove",
                    "--replace",
                    "--stdin",
                ],
                names,
            )?;
        }
        // A small letter is `assume-unchanged`, an `S` is `skip-worktree`.
        let hidden = self.run(&["ls-files", "-v", "-z"])?;
        self.not_looked_at += (hidden.split(|&b| b == 0))
            .filter_map(<[u8]>::first)
            .filter(|tag| tag.is_ascii_lowercase() || **tag == b'S')
            .count();
        let tree = self.run(&["write-tree"])?;
        let tree = Id::parse(trim_line(&tree)).ok_or("git failed")?;
        tree.as_str().clone_into(&mut self.tree);
        Ok(())
    }

    /// The files that differ from `commit`, by path, with the lines added and removed; none for one that is no text.
    #[expect(clippy::type_complexity, reason = "a list read in one place")]
    fn against(&self, commit: &str) -> Result<Vec<(String, Option<(usize, usize)>)>, &'static str> {
        let out = self.diff("--numstat", commit)?;
        let mut files: Vec<_> = parse_numstat(&out)
            .into_iter()
            .map(|(path, lines)| {
                let count = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
                let lines = lines.map(|(added, removed)| (count(added), count(removed)));
                (String::from_utf8_lossy(&path).into_owned(), lines)
            })
            .collect();
        files.sort();
        Ok(files)
    }

    /// The files that differ from `commit`, with each one's mode and object id, `None` past [`MAX_KEPT`]; and apart,
    /// the names of those that may hold secrets.
    fn differ(&self, commit: &str) -> Result<(Option<Differ>, BTreeSet<String>), &'static str> {
        let out = self.diff("--raw", commit)?;
        let mut parts = out.split(|&b| b == 0);
        let (mut files, mut secret) = (Some(Differ::new()), self.secret.clone());
        while let Some(fields) = parts.next() {
            if fields.is_empty() {
                continue;
            }
            let path = String::from_utf8_lossy(parts.next().ok_or("git failed")?).into_owned();
            if self.may_hold_secrets(&path) {
                secret.insert(path);
                continue;
            }
            // `:OLD_MODE NEW_MODE OLD_ID NEW_ID STATUS`
            let fields = String::from_utf8_lossy(fields);
            let mut fields = fields.split(' ').skip(1);
            let (Some(mode), Some(id)) = (fields.next(), fields.nth(1)) else {
                return Err("git failed");
            };
            let what = format!("{mode} {id}");
            files = files.filter(|files| files.len() < MAX_KEPT);
            if let Some(files) = &mut files {
                files.insert(path, what);
            }
        }
        Ok((files, secret))
    }

    fn diff(&self, form: &str, commit: &str) -> Result<Vec<u8>, &'static str> {
        self.run(&[
            "diff",
            "--cached",
            form,
            "-z",
            "--no-renames",
            "--no-abbrev",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=none",
            commit,
            "--",
        ])
    }

    fn may_hold_secrets(&self, path: &str) -> bool {
        Buffer::name_may_hold_secrets(&self.git.top().join(path))
    }

    fn set(&self) -> [(&str, &OsStr); 3] {
        [
            ("GIT_INDEX_FILE", &self.index),
            ("GIT_OBJECT_DIRECTORY", &self.objects),
            ("GIT_ALTERNATE_OBJECT_DIRECTORIES", self.ours),
        ]
    }

    fn run(&self, args: &[&str]) -> Result<Vec<u8>, &'static str> {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        (self.git.run(&args, &self.set(), MAX_LIST)).map_err(|e| why(&e))
    }

    /// Runs git with `input` on its standard input; what it prints is not kept.
    fn feed(&self, args: &[&str], input: Vec<u8>) -> Result<(), &'static str> {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let read = |mut out: std::process::ChildStdout| {
            let mut all = Vec::new();
            out.by_ref().take(MAX_SHORT as u64).read_to_end(&mut all)?;
            Ok((all, false))
        };
        let out =
            (self.git.output_with(&args, &self.set(), Some(input), read)).map_err(|e| why(&e))?;
        if out.status.success() {
            Ok(())
        } else {
            Err("git failed")
        }
    }
}

/// Why git did not answer, in words of oso's own.
fn why(error: &GitError) -> &'static str {
    match error {
        GitError::TimedOut => "git took too long",
        GitError::TooLong => "git wrote more than oso reads",
        _ => "git failed",
    }
}
