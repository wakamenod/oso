//! A space's own directory (ADR 0136, Q1): `<root>/<name>`, named for the space when it was
//! made, where the orchestrator starts, outside every repository; `space-rename` leaves it
//! where it is. oso makes it private and checks it before each use; it reads nothing in it.
//!
//! Must not depend on: threads, the UI or `app`; it touches the disk, so it runs on a worker,
//! but for [`place`] and [`made_under`], which touch nothing and may run anywhere.
//!
//! - The root, and each directory on the way to it, must be writable by no one but the person
//!   and root, as `config.toml`'s directories are (ADR 0108). A shared one is refused, never
//!   repaired: another user could have put hooks or a `CLAUDE.md` there.
//! - The space's directory is mode `0700`, the person's own, not a link, as
//!   [`PrivateDir`] has it, with the identity it had when it was made (its volume and inode on
//!   macOS, ADR 0204, its device, inode and birth time on Linux, ADR 0285, else its device and
//!   inode): one moved away, or another put in its place,
//!   is refused, as Claude Code keys its memory by the path.
//! - No directory from the space's own up holds `.git`, and none above it holds a
//!   `CLAUDE.md`, `CLAUDE.local.md` or `.claude` another user owns: Claude Code reads
//!   `CLAUDE.md` from every directory above where it starts. The directory is inside none of
//!   the space's repositories, as their real paths say.
//! - A space's directory is made new: one already at its place is not taken over.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use oso_core::project::DirIdentity;
use oso_platform::privacy::{PrivateDir, Writers, who_can_change};

use super::stored::{Member, same, slug};

/// Why a space's directory may not be used.
#[derive(Debug)]
pub enum Refusal {
    /// The root, or a directory on the way to it, that others can write.
    Shared(PathBuf),
    /// The directory is missing at its path.
    Missing(PathBuf),
    /// Another directory is at its path than the one oso made.
    Replaced(PathBuf),
    /// It, or the root, is a repository.
    Repository(PathBuf),
    /// It is inside one of the space's repositories.
    InsideRepository(PathBuf),
    /// Something is already at its place.
    Exists(PathBuf),
    /// Another user's file that Claude Code would read is in a directory above it.
    Planted(PathBuf),
    /// It is not private, or could not be looked at: the system's words.
    Refused(PathBuf, io::Error),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shared(path) => write!(
                f,
                "space directory refused: others can change {}; set [spaces] root to a \
                 directory only you can write",
                path.display()
            ),
            Self::Missing(path) => write!(f, "space directory missing: {}", path.display()),
            Self::Replaced(path) => write!(
                f,
                "space directory replaced: {} is not the directory oso made",
                path.display()
            ),
            Self::Repository(path) => {
                write!(
                    f,
                    "space directory refused: {} is a repository",
                    path.display()
                )
            }
            Self::InsideRepository(path) => write!(
                f,
                "space directory refused: {} is inside a repository of the space",
                path.display()
            ),
            Self::Exists(path) => write!(
                f,
                "space directory refused: {} exists already",
                path.display()
            ),
            Self::Planted(path) => write!(
                f,
                "space directory refused: another user owns {}, which Claude Code would read",
                path.display()
            ),
            Self::Refused(path, e) => {
                write!(f, "space directory refused: {}: {e}", path.display())
            }
        }
    }
}

/// Where the directory of a space called `name` goes under `root`.
pub fn place(root: &Path, name: &str) -> PathBuf {
    root.join(name)
}

/// Whether `dir` is where oso makes the directory of a space of some name under `root`: the
/// [`place`] of a name as [`slug`] leaves it. Not necessarily the space's name now, as
/// `space-rename` does not move the directory.
pub fn made_under(root: &Path, dir: &Path) -> bool {
    let name = dir.file_name().and_then(|name| name.to_str());
    name.is_some_and(|name| slug(name) == name && same(dir, &place(root, name)))
}

/// Makes the directory of a space called `name` under `root`, and `root` if missing, both
/// private, for a space of `members`. Gives its path, its identity and the device that was read
/// on, as [`device_of`] has it.
///
/// # Errors
///
/// A [`Refusal`]; nothing is made under a root that is refused.
pub fn make(
    root: &Path,
    name: &str,
    members: &[Member],
) -> Result<(PathBuf, Option<DirIdentity>, Option<u64>), Refusal> {
    let path = place(root, name);
    usable(&path, members)?;
    if root.exists() {
        unshared(root)?;
    } else {
        PrivateDir::open(root).map_err(|e| Refusal::Refused(root.to_owned(), e))?;
    }
    // Made new, never taken over: something put at its place meanwhile is refused.
    #[cfg(unix)]
    let made = {
        let mut builder = fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path)
    };
    #[cfg(not(unix))]
    let made = fs::DirBuilder::new().create(&path);
    match made {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(Refusal::Exists(path)),
        Err(e) => return Err(Refusal::Refused(path, e)),
    }
    match PrivateDir::existing(&path) {
        Ok(Some(_)) => {}
        Ok(None) => return Err(Refusal::Missing(path)),
        Err(e) => return Err(Refusal::Refused(path, e)),
    }
    let meta = fs::symlink_metadata(&path).map_err(|e| Refusal::Refused(path.clone(), e))?;
    let made = identity(&path, &meta);
    if made.is_none() && cfg!(unix) {
        let unread = io::Error::other("its identity could not be read");
        return Err(Refusal::Refused(path, unread));
    }
    unshared(root)?;
    usable(&path, members)?;
    let device = device_of(made, &meta);
    Ok((path, made, device))
}

/// Checks the directory at `path`, made with `made` as its identity, for a space of
/// `members`, before a session starts there.
///
/// # Errors
///
/// A [`Refusal`].
pub fn check(path: &Path, made: Option<DirIdentity>, members: &[Member]) -> Result<(), Refusal> {
    movable(path, made)?;
    usable(path, members)
}

/// Checks the space's directory `path`, made with identity `made`, before it is moved aside
/// (ADR 0275): the one oso made, private, the person's own, under a root others cannot change.
///
/// # Errors
///
/// A [`Refusal`].
pub fn movable(path: &Path, made: Option<DirIdentity>) -> Result<(), Refusal> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(Refusal::Missing(path.to_owned()));
        }
        Err(e) => return Err(Refusal::Refused(path.to_owned(), e)),
    };
    // Where the system has identities, one must have been kept when it was made, and is
    // compared in the kind it was kept in (ADR 0204).
    let same = match made {
        Some(made) => crate::git::is_kept(made, path, &meta),
        None => !cfg!(unix),
    };
    if !meta.is_dir() || !same {
        return Err(Refusal::Replaced(path.to_owned()));
    }
    let root = path.parent().unwrap_or(path);
    unshared(root)?;
    match PrivateDir::existing(path) {
        Ok(Some(_)) => {}
        Ok(None) => return Err(Refusal::Missing(path.to_owned())),
        Err(e) => return Err(Refusal::Refused(path.to_owned(), e)),
    }
    Ok(())
}

/// Refuses a `root` that someone else can change, or the way to it.
fn unshared(root: &Path) -> Result<(), Refusal> {
    let who = who_can_change(root).map_err(|e| Refusal::Refused(root.to_owned(), e))?;
    if who.file == Writers::Nobody && who.way == Writers::Nobody {
        Ok(())
    } else {
        Err(Refusal::Shared(root.to_owned()))
    }
}

/// The files above a space's directory another user must not own: what Claude Code reads
/// from every directory above where it starts.
const READ_ABOVE: [&str; 3] = ["CLAUDE.md", "CLAUDE.local.md", ".claude"];

/// Refuses a space's directory at `path` when it, or a directory above it, is a repository,
/// when a directory above it holds what Claude Code reads and another user owns, or when it
/// is inside one of `members`, by their real paths where they exist.
pub(super) fn usable(path: &Path, members: &[Member]) -> Result<(), Refusal> {
    for (depth, dir) in path.ancestors().enumerate() {
        if present(&dir.join(".git"))?.is_some() {
            return Err(Refusal::Repository(dir.to_owned()));
        }
        if depth == 0 {
            continue;
        }
        for name in READ_ABOVE {
            let file = dir.join(name);
            if present(&file)?.is_some_and(|meta| !crate::project::ours(&meta)) {
                return Err(Refusal::Planted(file));
            }
        }
    }
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
    let here = real(path);
    if members
        .iter()
        .any(|member| here.starts_with(real(&member.root)))
    {
        return Err(Refusal::InsideRepository(path.to_owned()));
    }
    Ok(())
}

/// What is at `path`, not following a link: `None` when nothing is, and a refusal when it
/// cannot be looked at, which is not taken as nothing.
fn present(path: &Path) -> Result<Option<fs::Metadata>, Refusal> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Refusal::Refused(path.to_owned(), e)),
    }
}

/// What knows the directory at `path`, which `meta` describes, again (ADR 0204), where the
/// system has an identity; on Windows, where `std` keeps one unstable, the path alone counts
/// (ADR 0114).
pub fn identity(path: &Path, meta: &fs::Metadata) -> Option<DirIdentity> {
    crate::git::dir_identity(path, meta)
}

/// The device a volume's `identity` was read on, from `meta`, for the records' builds before
/// ADR 0204: none for a device's identity, which holds it, nor where there is none.
pub fn device_of(identity: Option<DirIdentity>, meta: &fs::Metadata) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!(identity, Some(DirIdentity::Volume { .. })).then(|| meta.dev())
    }
    #[cfg(not(unix))]
    {
        let _ = (identity, meta);
        None
    }
}

/// The repository whose root is at `root`, which `meta` describes, with its identity.
pub fn member(root: PathBuf, meta: &fs::Metadata) -> Member {
    let identity = identity(&root, meta);
    Member {
        device: device_of(identity, meta),
        identity,
        root,
    }
}

#[cfg(all(test, unix))]
mod tests;
