//! A worktree's uncommitted work saved as a patch just before a removal the person's
//! configuration lets a space's orchestrator make without asking (ADR 0331): its uncommitted
//! changes and its untracked files, never what git ignores, under oso's state directory.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; this runs on a worktree job's thread
//! and waits for git.
//!
//! - **The repository is not written.** Each build gets an index and an object directory of
//!   its own under oso's state directory, with the repository's objects as its alternate:
//!   `git read-tree HEAD`, `git add --all` (untracked files in, ignored ones out), then `git
//!   diff --cached --binary HEAD`. The worktree's own index, its files and the repository's
//!   objects are left as they are, and the directory is removed after the build. Clean
//!   filters run, as for any `git add`; hooks and the file system monitor do not.
//! - **Nothing secret.** A changed, deleted or untracked file whose path matches the patterns
//!   that make a buffer secret (ADR 0028, ADR 0044), or a repository of its own inside the
//!   worktree, which a patch cannot hold, refuses the build, naming the first: nothing is saved,
//!   and the removal falls back to refusing a worktree with uncommitted files.
//! - **Bounded.** At most [`MAX_PATCH`] bytes, each git run within the runner's 10 s; past
//!   either, nothing is saved.
//! - **Whole or not at all.** The file is created new with mode `0600` in a private directory,
//!   `worktree-patches/REPOSITORY/WORKTREE-TIME.patch`, written, synced and its length read
//!   back; a file that fails any of these is removed, and the removal does not go on. oso never
//!   deletes a patch it saved: the person does.

use std::ffi::{OsStr, OsString};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use oso_core::buffer::Buffer;
use oso_platform::privacy::PrivateDir;

use super::forecast::{alternate, clear_left};
use super::git::{Repo, said};
use crate::git::{GitError, printable};

/// The most bytes a patch may take: past it, nothing is saved, and the removal is refused.
pub const MAX_PATCH: usize = 64 * 1024 * 1024;

/// The directory under oso's state directory where patches are kept, one directory a
/// repository.
pub const DIRECTORY: &str = "worktree-patches";

/// The directory under oso's state directory where a build's index and objects go.
const SCRATCH: &str = "worktree-patch-scratch";

/// The most bytes of one name in a patch's path.
const MAX_NAME: usize = 80;

/// The most bytes of the list of what a patch changes.
const MAX_RAW: usize = 16 * 1024 * 1024;

/// A patch built and not yet written.
#[derive(Debug)]
pub struct Built {
    /// What `git diff --cached --binary HEAD` wrote.
    pub bytes: Vec<u8>,
    /// How many files it changes, adds or deletes.
    pub files: usize,
    /// The commit it applies to.
    pub head: String,
}

/// A patch written whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub path: PathBuf,
    /// Its size on disk.
    pub bytes: u64,
    /// How many files it changes, adds or deletes.
    pub files: usize,
    /// The worktree's branch, which its removal keeps.
    pub branch: Option<String>,
}

/// Builds and writes the patch of the worktree at `worktree` of `repo`, on branch `branch`,
/// under `state`, oso's state directory.
///
/// # Errors
///
/// Why nothing was saved.
pub fn save(
    repo: &Repo,
    worktree: &Path,
    branch: Option<&str>,
    state: &Path,
) -> Result<Saved, String> {
    let built = build(repo, worktree, state, MAX_PATCH)?;
    write(&built, (repo, worktree, branch), state, SystemTime::now())
}

/// The patch of the worktree at `worktree` of `repo` against its `HEAD`: its uncommitted
/// changes and untracked files, at most `limit` bytes, built in a scratch directory under
/// `state`.
///
/// # Errors
///
/// Why it cannot be built whole: git failed or ran too long, it is larger than `limit`, or a
/// file in it is secret or a repository of its own.
pub fn build(repo: &Repo, worktree: &Path, state: &Path, limit: usize) -> Result<Built, String> {
    let git =
        (repo.in_worktree(worktree)).ok_or("it is not a linked worktree of this repository")?;
    let head = match git.resolve("HEAD", "commit") {
        Ok(Some(id)) => id.as_str().to_owned(),
        Ok(None) => return Err("its HEAD names no commit".to_owned()),
        Err(e) => return Err(said(&e)),
    };
    let ours = alternate(repo)?;
    let scratch = PrivateDir::open(state.join(SCRATCH))
        .map_err(|e| format!("cannot make oso's directory for the patch: {e}"))?;
    let scratch = scratch.path();
    clear_left(scratch);
    let dir = fresh_dir(scratch)?;
    let built = build_in(&git, &dir, &ours, (&head, limit));
    let _ = std::fs::remove_dir_all(&dir);
    built
}

/// A new directory in `scratch` for one build, named by this oso's process id: the first name
/// not taken, as creating a directory takes one name once.
pub(super) fn fresh_dir(scratch: &Path) -> Result<PathBuf, String> {
    for n in 0..1000 {
        let dir = scratch.join(format!("{}-{n}", std::process::id()));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("cannot make oso's directory for the patch: {e}")),
        }
    }
    Err("cannot make oso's directory for the patch: its names are taken".to_owned())
}

/// [`build`]'s runs, with its index and objects in `dir` and `ours` the repository's objects.
fn build_in(
    git: &crate::git::Git,
    dir: &Path,
    ours: &OsStr,
    (head, limit): (&str, usize),
) -> Result<Built, String> {
    let objects = dir.join("objects");
    std::fs::create_dir(&objects)
        .map_err(|e| format!("cannot make oso's directory for the patch: {e}"))?;
    let index: OsString = crate::git::for_git(&dir.join("index")).into_os_string();
    let objects: OsString = crate::git::for_git(&objects).into_os_string();
    let set = [
        ("GIT_INDEX_FILE", index.as_os_str()),
        ("GIT_OBJECT_DIRECTORY", objects.as_os_str()),
        ("GIT_ALTERNATE_OBJECT_DIRECTORIES", ours),
    ];
    let run = |args: &[&str], limit: usize| {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        git.run(&args, &set, limit)
    };
    run(&["read-tree", head], MAX_RAW).map_err(|e| said(&e))?;
    run(&["add", "--all", "--", "."], MAX_RAW).map_err(|e| said(&e))?;
    let raw = run(
        &[
            "diff",
            "--cached",
            "--raw",
            "-z",
            "--no-renames",
            head,
            "--",
        ],
        MAX_RAW,
    )
    .map_err(|e| said(&e))?;
    let files = judged(git.top(), &raw)?;
    let args = [
        "diff",
        "--cached",
        "--binary",
        "--full-index",
        "--no-renames",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        head,
        "--",
    ];
    let bytes = run(&args, limit).map_err(|e| match e {
        GitError::TooLong => format!("the patch is larger than {}", limit_said(limit)),
        e => said(&e),
    })?;
    Ok(Built {
        bytes,
        files,
        head: head.to_owned(),
    })
}

/// `limit` in words: whole MiB, or bytes.
fn limit_said(limit: usize) -> String {
    const MIB: usize = 1024 * 1024;
    if limit >= MIB && limit.is_multiple_of(MIB) {
        format!("{} MiB", limit / MIB)
    } else {
        format!("{limit} bytes")
    }
}

/// How many files `raw`, what `git diff --raw -z` wrote, names, once none of them under `top` is
/// secret or a repository of its own.
///
/// # Errors
///
/// The first such file.
fn judged(top: &Path, raw: &[u8]) -> Result<usize, String> {
    let mut parts = raw.split(|&b| b == 0);
    let mut files = 0;
    while let Some(fields) = parts.next() {
        if fields.is_empty() {
            continue;
        }
        let Some(name) = parts.next() else {
            return Err("git gave an unexpected list of changes".to_owned());
        };
        let name = String::from_utf8_lossy(name);
        let shown = printable(&name, 200);
        if Buffer::name_may_hold_secrets(&top.join(&*name)) {
            return Err(format!(
                "{shown} may hold secrets, so it is not copied into a patch"
            ));
        }
        // `:OLD NEW OLD_ID NEW_ID STATUS`: a new mode of 160000 is a repository of its own.
        let new_mode = fields.split(|&b| b == b' ').nth(1);
        if new_mode == Some(b"160000") {
            return Err(format!(
                "{shown} is a repository of its own, which a patch cannot hold"
            ));
        }
        files += 1;
    }
    Ok(files)
}

/// Writes `built`, the patch of the worktree at `worktree` of `repo` on `branch`, to a new file
/// under `state`, named by the repository, the worktree and `now`.
///
/// # Errors
///
/// Why it is not written whole; a file begun is removed.
pub fn write(
    built: &Built,
    (repo, worktree, branch): (&Repo, &Path, Option<&str>),
    state: &Path,
    now: SystemTime,
) -> Result<Saved, String> {
    let dir = state.join(DIRECTORY).join(plain_name(repo.main()));
    let dir =
        PrivateDir::open(&dir).map_err(|e| format!("cannot make the patch's directory: {e}"))?;
    let stem = format!("{}-{}", plain_name(worktree), stamp(now));
    let header = header(worktree, branch, &built.head);
    let expected = (header.len() + built.bytes.len()) as u64;
    for n in 1..=9 {
        let name = match n {
            1 => format!("{stem}.patch"),
            n => format!("{stem}-{n}.patch"),
        };
        let path = dir.path().join(name);
        let mut file = match oso_platform::file_meta::create_private(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("cannot write the patch: {e}")),
        };
        let written = file
            .write_all(header.as_bytes())
            .and_then(|()| file.write_all(&built.bytes))
            .and_then(|()| file.sync_all())
            .and_then(|()| std::fs::metadata(&path))
            .and_then(|meta| {
                if meta.len() == expected {
                    Ok(())
                } else {
                    Err(std::io::Error::other(
                        "its length differs from what was written",
                    ))
                }
            })
            .and_then(|()| sync_directory(dir.path()));
        if let Err(e) = written {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(format!("cannot write the patch whole: {e}"));
        }
        return Ok(Saved {
            path,
            bytes: expected,
            files: built.files,
            branch: branch.map(str::to_owned),
        });
    }
    Err("cannot write the patch: its names are taken".to_owned())
}

/// What a patch says of itself before its diff, where `git apply` reads none of it.
fn header(worktree: &Path, branch: Option<&str>, head: &str) -> String {
    let worktree = printable(&worktree.display().to_string(), 400);
    let branch = branch.map_or_else(
        || "no branch".to_owned(),
        |branch| format!("branch {}", printable(branch, 200)),
    );
    format!(
        "oso saved the uncommitted changes and untracked files of worktree {worktree}\n\
         ({branch}, at commit {head}) before a space's orchestrator removed it.\n\
         Apply them in a checkout of that commit with: git apply --binary FILE\n\
         oso does not delete this file.\n\n"
    )
}

/// The last name of `path` as a file's name: only ASCII letters, digits, `.`, `_` and `-`, never
/// starting with `.`, at most [`MAX_NAME`] bytes.
fn plain_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(OsStr::to_string_lossy)
        .unwrap_or_default();
    let mut plain: String = (name.chars())
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' | '-' => c,
            _ => '_',
        })
        .take(MAX_NAME)
        .collect();
    if plain.is_empty() || plain.starts_with('.') {
        plain.insert(0, '_');
    }
    plain
}

/// `now` in UTC as `YYYYMMDDTHHMMSSZ`.
fn stamp(now: SystemTime) -> String {
    let secs = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let secs = i64::try_from(secs).unwrap_or(i64::MAX);
    let date = oso_core::date::Date::from_days(secs.div_euclid(86_400));
    let time = secs.rem_euclid(86_400);
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        date.year(),
        date.month(),
        date.day(),
        time / 3600,
        time % 3600 / 60,
        time % 60
    )
}

/// Makes a new file's name in `dir` last, where the system can.
#[cfg(unix)]
fn sync_directory(dir: &Path) -> std::io::Result<()> {
    std::fs::File::open(dir)?.sync_all()
}

/// Windows cannot open a directory to sync it.
#[cfg(not(unix))]
fn sync_directory(_: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, UNIX_EPOCH};

    use super::{judged, plain_name, stamp};

    #[test]
    fn a_patch_is_named_in_utc_by_the_second() {
        let at = UNIX_EPOCH + Duration::from_secs(1_798_000_000);
        assert_eq!(stamp(at), "20261223T042640Z");
        assert_eq!(stamp(UNIX_EPOCH), "19700101T000000Z");
    }

    #[test]
    fn a_name_in_a_patch_s_path_is_plain() {
        assert_eq!(plain_name(Path::new("/r/.claude/worktrees/fix-1")), "fix-1");
        assert_eq!(plain_name(Path::new("/r/a b/ü")), "_");
        assert_eq!(plain_name(Path::new("/r/.hidden")), "_.hidden");
        assert_eq!(plain_name(Path::new("/")), "_");
        assert_eq!(plain_name(Path::new(&"x".repeat(200))).len(), 80);
    }

    #[test]
    fn a_secret_or_a_repository_of_its_own_stops_a_patch() {
        let raw = |entries: &[(&str, &str)]| {
            let mut raw = Vec::new();
            for (new_mode, name) in entries {
                raw.extend_from_slice(format!(":000000 {new_mode} 0 1 A").as_bytes());
                raw.push(0);
                raw.extend_from_slice(name.as_bytes());
                raw.push(0);
            }
            raw
        };
        let top = Path::new("/r/w");
        assert_eq!(
            judged(top, &raw(&[("100644", "a.txt"), ("100755", "b/c")])),
            Ok(2)
        );
        assert_eq!(judged(top, &[]), Ok(0));
        let why = judged(top, &raw(&[("100644", "a.txt"), ("100644", "conf/.env")])).unwrap_err();
        assert!(why.starts_with("conf/.env may hold secrets"), "{why}");
        let why = judged(top, &raw(&[("100644", ".ssh/known_hosts")])).unwrap_err();
        assert!(why.contains("may hold secrets"), "{why}");
        let why = judged(top, &raw(&[("160000", "vendor/lib")])).unwrap_err();
        assert!(why.contains("repository of its own"), "{why}");
    }
}
