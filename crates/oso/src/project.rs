//! Finding the project a file is in (ADR 0114), on a thread of its own, after the file's text
//! has come, and the project whose root a repository or worktree with no buffer is, for a
//! review started in a space (ADR 0163); and the way up from a file that detection and EditorConfig both walk
//! ([`upward`], ADR 0115).
//!
//! Must not depend on: `app`, `config` or the UI thread; this touches the file system, and the
//! trusted roots come with each request.
//!
//! From the file's directory up, it asks the metadata of each directory and of `.git`, `.jj`
//! and `.hg` in it, without following a link: a link is no marker and no way up. It stops at
//! the home directory, which is never a project, at a directory another user owns (root
//! aside), and where the file system changes, as git does. Windows has no owner or device to
//! go by, so there only the home directory and a link stop it. It reads a worktree's `.git`,
//! at most [`MAX_GIT_FILE`] bytes, and keeps what that names by its words alone. Nothing is
//! run (security.md, T1).
//!
//! A worktree's claim is checked only when its words name a root the record of trusted
//! projects holds, matched by the words before anything is looked up, so no path a repository
//! writes is looked up unless the person trusted it. Then it reads the main repository's
//! record of the worktree, `<main>/.git/worktrees/<name>/gitdir`, which must name this root's
//! own `.git` back. Neither the worktree's place nor its `.git` may be a link.
//!
//! [`linked_worktree`] checks a worktree's claim the same way for worktree sessions (ADR 0121),
//! against the main repository they run git in, and a native session's start thread reads a
//! root afresh with [`detect_root`], never on the `oso-project` thread (ADR 0165).
//!
//! One thread answers every request in turn, so a slow or hung file system delays other
//! projects, never a file's text or the UI. [`scan`] looks for projects to switch to on a
//! thread of its own, by the same rules (ADR 0197).

use std::fs::{self, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use oso_core::editor::ProjectRequest;
use oso_core::project::{
    Found, MARKERS, MAX_GIT_FILE, RootIdentity, same_place, worktree_backlink, worktree_claim,
    worktree_entry,
};

pub mod scan;

/// A request answered: the project found, or none.
pub type Answer = (ProjectRequest, Option<Found>);

/// A root asked about with no buffer answered: the project whose root it is, or none
/// (ADR 0163).
pub type RootAnswer = (PathBuf, Option<Found>);

/// What the thread is asked: a buffer's file's project, or a root's.
enum Asked {
    File(ProjectRequest),
    Root(PathBuf),
}

/// The roots the record of trusted projects held when a request was made, by path.
pub type Trusted = Arc<[PathBuf]>;

/// The thread that finds projects, started with the first request.
pub struct Detector {
    home: Option<PathBuf>,
    wake: Arc<dyn Fn() -> bool + Send + Sync>,
    requests: Option<Sender<(Asked, Trusted)>>,
    answers: Arc<Mutex<Answers>>,
}

/// The answers that wait for the UI thread.
#[derive(Default)]
struct Answers {
    files: Vec<Answer>,
    roots: Vec<RootAnswer>,
}

impl Answers {
    fn len(&self) -> usize {
        self.files.len() + self.roots.len()
    }
}

impl Detector {
    /// A detector that never takes `home` for a project, and calls `wake` when answers wait
    /// after none did. `wake` returns false once the UI is gone, which ends the thread.
    pub fn new(home: Option<PathBuf>, wake: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self {
            home,
            wake: Arc::new(wake),
            requests: None,
            answers: Arc::default(),
        }
    }

    /// Finds the project of `request`'s file, on the thread, checking a worktree's claim
    /// only against the roots `trusted`. Returns whether an answer comes: none does where the
    /// thread could not start or has gone.
    pub fn find(&mut self, request: ProjectRequest, trusted: Trusted) -> bool {
        self.ask(Asked::File(request), trusted)
    }

    /// Finds the project whose root is `root`, a repository or worktree no buffer may be in,
    /// on the thread, as [`Self::find`] finds a file's (ADR 0163). The answer is `None` unless
    /// the project found has that root, where it leads.
    pub fn find_root(&mut self, root: PathBuf, trusted: Trusted) {
        self.ask(Asked::Root(root), trusted);
    }

    fn ask(&mut self, asked: Asked, trusted: Trusted) -> bool {
        if self.requests.is_none() {
            self.requests = self.start();
        }
        let sent = (self.requests.as_ref())
            .is_some_and(|requests| requests.send((asked, trusted)).is_ok());
        if !sent {
            self.requests = None;
        }
        sent
    }

    /// The answers about files and about roots that came since the last call, both taken at
    /// once: the thread wakes the UI only when the answers were empty, so a list left behind
    /// would keep it from waking again.
    pub fn take(&self) -> (Vec<Answer>, Vec<RootAnswer>) {
        let mut answers = lock(&self.answers);
        (
            std::mem::take(&mut answers.files),
            std::mem::take(&mut answers.roots),
        )
    }

    fn start(&self) -> Option<Sender<(Asked, Trusted)>> {
        let (requests, received) = mpsc::channel::<(Asked, Trusted)>();
        let answers = Arc::clone(&self.answers);
        let wake = Arc::clone(&self.wake);
        let home = self.home.clone();
        let started = thread::Builder::new()
            .name("oso-project".into())
            .spawn(move || {
                // The home directory as the person's environment names it, not a repository.
                let home = home.and_then(|home| fs::canonicalize(home).ok());
                for (asked, trusted) in received {
                    let was_empty = match asked {
                        Asked::File(request) => {
                            // A panic leaves the file in no project, and the thread goes on.
                            let found = std::panic::catch_unwind(|| {
                                let location = real_place(&request.location)?;
                                detect(&location, home.as_deref(), &trusted)
                            })
                            .ok()
                            .flatten();
                            let mut answers = lock(&answers);
                            answers.files.push((request, found));
                            answers.len() == 1
                        }
                        Asked::Root(root) => {
                            let found = std::panic::catch_unwind(|| {
                                detect_root(&root, home.as_deref(), &trusted)
                            })
                            .ok()
                            .flatten();
                            let mut answers = lock(&answers);
                            answers.roots.push((root, found));
                            answers.len() == 1
                        }
                    };
                    if was_empty && !wake() {
                        return;
                    }
                }
            });
        match started {
            Ok(_) => Some(requests),
            Err(e) => {
                log::warn!("cannot start finding projects: {e}");
                None
            }
        }
    }
}

/// The name oso-core asks a session's directory, or a listing's, under (ADR 0132, ADR 0213),
/// which names no file.
const DIRECTORY_STANDIN: &str = "*session*";

/// `location` with its directory resolved to the real place it leads, on this thread. A
/// file's already is, and a new file's directories may not exist yet, so it stays as it is if
/// they do not. A session's or a listing's directory (ADR 0132, ADR 0213) is a path as typed or
/// remembered: one that does not exist, or does not resolve, is in no project, as the walk would
/// pass over what is missing.
fn real_place(location: &Path) -> Option<PathBuf> {
    let resolved = location
        .parent()
        .and_then(|dir| fs::canonicalize(dir).ok())
        .zip(location.file_name());
    match resolved {
        Some((dir, name)) => Some(dir.join(name)),
        None if location.file_name() == Some(DIRECTORY_STANDIN.as_ref()) => None,
        None => Some(location.to_path_buf()),
    }
}

/// The project whose root is `root`, where it leads: `None` if the walk from it finds another
/// root, or none. `home` is compared with what `root` resolves to, so it comes resolved. It
/// touches the disk, so it belongs off the UI thread.
pub(crate) fn detect_root(root: &Path, home: Option<&Path>, trusted: &[PathBuf]) -> Option<Found> {
    let real = fs::canonicalize(root).ok()?;
    let found = detect(&real.join(DIRECTORY_STANDIN), home, trusted)?;
    (found.root.path == real).then_some(found)
}

fn lock(answers: &Mutex<Answers>) -> std::sync::MutexGuard<'_, Answers> {
    answers.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The project of the file at `location`, the real place a path led, whether or not a file is
/// there yet, with a worktree's claim checked if it names a root of `trusted`. `None` if no
/// directory on the way up holds a marker before the walk stops.
pub fn detect(location: &Path, home: Option<&Path>, trusted: &[PathBuf]) -> Option<Found> {
    for Above {
        dir,
        metadata,
        home,
    } in upward(location, home)
    {
        // The home directory is never a project.
        if home {
            return None;
        }
        match markers_in(dir) {
            Marker::None => {}
            Marker::Plain => return Some(found(dir, &metadata, None)),
            Marker::GitFile => {
                let git_file = read_short(&dir.join(".git")).ok();
                let git_file = git_file.as_deref().unwrap_or_default();
                let claim = worktree_claim(dir, git_file);
                let checked = claim
                    .as_deref()
                    .and_then(|claim| check_main((dir, &metadata), git_file, claim, trusted))
                    .map(|(main, _)| main);
                let mut found = found(dir, &metadata, claim);
                found.checked_main = checked;
                return Some(found);
            }
        }
    }
    None
}

/// A directory on the way up from a file, as [`upward`] finds it.
pub struct Above<'a> {
    pub dir: &'a Path,
    /// Its metadata, not following a link.
    pub metadata: Metadata,
    /// Whether it is the home directory, after which the way up ends.
    pub home: bool,
}

/// The directories above the file at `location`, the real place a path led, from its own up,
/// as project detection and EditorConfig both walk them (ADR 0114, ADR 0115). The way ends at
/// a link or anything but a directory, at a directory another user owns (root aside), where
/// the file system changes, and after the home directory, `home`. Directories missing below
/// the first one there, as a new file's may be, are passed over. Windows has no owner or
/// device to go by, so there only the home directory and a link end it.
pub fn upward<'a>(location: &'a Path, home: Option<&'a Path>) -> impl Iterator<Item = Above<'a>> {
    let mut device = None;
    let mut ended = false;
    location
        .parent()
        .into_iter()
        .flat_map(Path::ancestors)
        .map_while(move |dir| {
            if ended {
                return None;
            }
            let metadata = match fs::symlink_metadata(dir) {
                Ok(metadata) => metadata,
                // The directories of a new file may not exist yet.
                Err(e) if e.kind() == io::ErrorKind::NotFound && device.is_none() => {
                    return Some(None);
                }
                Err(_) => return None,
            };
            if !metadata.is_dir() || !ours(&metadata) {
                return None;
            }
            let here = device_of(&metadata);
            if *device.get_or_insert(here) != here {
                return None;
            }
            ended = Some(dir) == home;
            Some(Some(Above {
                dir,
                metadata,
                home: ended,
            }))
        })
        .flatten()
}

/// What makes a directory a root.
enum Marker {
    None,
    /// A `.git`, `.jj` or `.hg` directory.
    Plain,
    /// A `.git` file, as a worktree or a submodule has.
    GitFile,
}

/// Which marker `dir` holds, by metadata that follows no link, and only one this user or root
/// owns.
fn markers_in(dir: &Path) -> Marker {
    let entry = |name: &str| fs::symlink_metadata(dir.join(name)).ok().filter(ours);
    // `.git` is the first marker, and the only one that may be a file.
    let [git, others @ ..] = MARKERS;
    match entry(git) {
        Some(git) if git.is_dir() => return Marker::Plain,
        Some(git) if git.is_file() => return Marker::GitFile,
        _ => {}
    }
    if others
        .into_iter()
        .any(|name| entry(name).is_some_and(|marker| marker.is_dir()))
    {
        return Marker::Plain;
    }
    Marker::None
}

/// The main repository the worktree at `root`, `place` as it was before its `.git` file was
/// read, which holds `git_file` and claims `claim`, belongs with: the claim names a root of `trusted`, and that repository records this
/// worktree back, with neither `root` nor its `.git` a link. Nothing is looked up before the
/// words match, so a path a repository wrote is looked up only under a root the person trusted,
/// and then by the record's spelling of it, never the claim's. Gives the main repository and the
/// worktree's own directory in it, `<main>/.git/worktrees/<name>`.
fn check_main(
    (root, place): (&Path, &Metadata),
    git_file: &[u8],
    claim: &Path,
    trusted: &[PathBuf],
) -> Option<(RootIdentity, PathBuf)> {
    // The root as the record spells it, which on Windows is verbatim where git's words are not.
    let main = trusted.iter().find(|known| same_place(known, claim))?;
    let name = worktree_entry(root, git_file)?.file_name()?.to_owned();
    let entry = main.join(".git").join("worktrees").join(name);
    // The main repository is looked at before and after its record is read, so that one put
    // in its place for the read, and moved away again, is no record of it.
    let before = fs::symlink_metadata(main).ok()?;
    let backlink = read_short(&entry.join("gitdir")).ok()?;
    let own = root.join(".git");
    if !same_place(&worktree_backlink(&entry, &backlink)?, &own) {
        return None;
    }
    // Looked at again after the reads, which follow links: the place and its `.git` must still
    // be what the walk found, the same directory and a file, neither a link.
    let now = fs::symlink_metadata(root).ok()?;
    let git = fs::symlink_metadata(&own).ok()?;
    if !now.is_dir() || !same_node(place, &now) || !git.is_file() {
        return None;
    }
    let after = fs::symlink_metadata(main).ok()?;
    if !after.is_dir() || !same_node(&before, &after) {
        return None;
    }
    Some((found(main, &after, None).root, entry))
}

/// The worktree's own directory in `main`'s repository, `<main>/.git/worktrees/<name>`, if the
/// directory at `root` is a linked worktree of `main` as [`detect`] checks one: its `.git` is a
/// file, not a link, this user's or root's, whose words name `main`, and `main` records this
/// worktree back. `main` is a trusted root, so only paths under it are looked up (ADR 0121,
/// `worktree-list`). It touches the disk, so it belongs off the UI thread.
pub(crate) fn linked_worktree(main: &Path, root: &Path) -> Option<PathBuf> {
    let place = fs::symlink_metadata(root).ok()?;
    let git = fs::symlink_metadata(root.join(".git")).ok()?;
    if !git.is_file() || !ours(&git) {
        return None;
    }
    let git_file = read_short(&root.join(".git")).ok()?;
    let claim = worktree_claim(root, &git_file)?;
    if !same_place(main, &claim) {
        return None;
    }
    check_main((root, &place), &git_file, &claim, &[main.to_owned()]).map(|(_, entry)| entry)
}

/// At most one byte more than [`MAX_GIT_FILE`] of a short file git writes, so that a longer one
/// is refused by its parser, never waiting on a pipe or a device. The file read must be the
/// one at `path` after the read, and no link.
fn read_short(path: &Path) -> io::Result<Vec<u8>> {
    let not_plain = || io::Error::new(io::ErrorKind::InvalidInput, "not a plain file");
    let Some((file, opened)) = oso_platform::file_meta::open_for_reading(path)? else {
        return Err(not_plain());
    };
    let mut bytes = Vec::new();
    Read::take(file, MAX_GIT_FILE + 1).read_to_end(&mut bytes)?;
    let now = fs::symlink_metadata(path)?;
    if !now.is_file() || !same_node(&now, &opened) {
        return Err(not_plain());
    }
    Ok(bytes)
}

/// Whether two sets of metadata are of one file: its device and inode, and where the system
/// keeps those unstable, its size and modification time.
fn same_node(a: &Metadata, b: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev() && a.ino() == b.ino()
    }
    #[cfg(not(unix))]
    {
        a.len() == b.len() && a.modified().ok() == b.modified().ok()
    }
}

/// Whether this user or root owns what `metadata` describes, as git's `safe.directory` asks.
pub(crate) fn ours(metadata: &Metadata) -> bool {
    #[cfg(unix)]
    let by_root = std::os::unix::fs::MetadataExt::uid(metadata) == 0;
    #[cfg(not(unix))]
    let by_root = false;
    by_root || oso_platform::privacy::is_this_users(metadata)
}

/// The device a directory is on, where the system says.
fn device_of(metadata: &Metadata) -> Option<u64> {
    #[cfg(unix)]
    return Some(std::os::unix::fs::MetadataExt::dev(metadata));
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

/// The project of the root at `root`, which `metadata` describes, known by its identity as
/// `trusted-projects` keeps one (ADR 0204); on Windows, where `std` keeps a file's identity
/// unstable, by the path alone (ADR 0114).
fn found(root: &Path, metadata: &Metadata, worktree_of: Option<PathBuf>) -> Found {
    Found {
        root: RootIdentity {
            path: root.to_path_buf(),
            identity: crate::git::dir_identity(root, metadata),
        },
        worktree_of,
        checked_main: None,
    }
}

#[cfg(test)]
mod tests;
