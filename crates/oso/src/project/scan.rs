//! Looking for projects for `project-switch-project` (ADR 0197), on a thread of its own: the
//! roots oso knows, those of the recent files, and those found under the directories
//! `[projects] search-path` names, each checked as detection checks a root (ADR 0114).
//!
//! Must not depend on: `app`, `config` or the UI thread; this touches the file system, and
//! what to look at comes with each request.
//!
//! Nothing is run and no file is read but a `.git` file of at most 1 KiB, as in detection. A
//! directory is entered only if it is one, not a link, this user's or root's, on the same file
//! system as the directory it was found under, and its name does not start with `.`. A project
//! is not entered, so nothing inside one is listed. A git worktree is left out, as its main
//! repository is the project to switch to. The directories are looked at level by level, all
//! of `search-path`'s together, so that a large tree under one cannot keep the shallow projects
//! of the others out. At most [`MOST_LOOKED`] directories are looked at, [`MOST_ENTRIES`]
//! entries read and [`MOST_FOUND`] roots found; past any, the scan stops, and the count says
//! `+`.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use oso_core::editor::{ProjectScanRequest, WalkEnd};

use super::{DIRECTORY_STANDIN, Marker, detect, detect_root, device_of, markers_in, ours};

/// The most directories a scan looks at, in all the directories it is given.
pub const MOST_LOOKED: usize = 4096;
/// The most entries a scan reads from the directories it lists, in all.
pub const MOST_ENTRIES: usize = 65_536;
/// How many entries are read between looks at whether the scan was stopped.
const STOP_EVERY: usize = 1024;
/// The most roots a scan finds.
pub const MOST_FOUND: usize = 1000;
/// How often found roots are sent while a scan goes on.
const EVERY: Duration = Duration::from_millis(50);

/// What a scan looks at.
pub struct Scan {
    pub request: ProjectScanRequest,
    /// Roots oso knows, in their order: each is checked to be one still.
    pub known: Vec<PathBuf>,
    /// The recent files, the most recent first: each one's project is found.
    pub recent: Vec<PathBuf>,
    /// The directories to look for projects under, as the person's home makes them.
    pub search: Vec<PathBuf>,
    /// How many levels below each of those a project may be, 1 for its children.
    pub depth: u8,
    /// How far the scan may go.
    pub limits: Limits,
}

/// How far a scan may go: past any, it stops, and the count says `+`.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The most directories looked at.
    pub looked: usize,
    /// The most entries read from the directories listed, in all.
    pub entries: usize,
    /// The most roots found.
    pub found: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            looked: MOST_LOOKED,
            entries: MOST_ENTRIES,
            found: MOST_FOUND,
        }
    }
}

/// Roots a scan found, in the order found, and whether it ended.
pub struct Scanned {
    pub generation: u64,
    pub roots: Vec<PathBuf>,
    pub end: Option<WalkEnd>,
}

impl std::fmt::Debug for Scanned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scanned")
            .field("generation", &self.generation)
            .field("roots", &self.roots.len())
            .finish_non_exhaustive()
    }
}

/// Hands found roots to the event loop; `false` once it is gone.
type SendScanned = Arc<dyn Fn(Scanned) -> bool + Send + Sync>;

/// The scanning thread, started with the first scan.
pub struct Scanner {
    requests: Option<Sender<Scan>>,
    send: SendScanned,
    /// The home directory as the person's environment spells it, which the thread finds the
    /// real place of once.
    home: Option<PathBuf>,
}

impl Scanner {
    /// A scanner that hands what it finds to `send`.
    pub fn new(
        home: Option<PathBuf>,
        send: impl Fn(Scanned) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            requests: None,
            send: Arc::new(send),
            home,
        }
    }

    /// Runs `scan` on the scanning thread, after the one before it, which a newer list has
    /// stopped. If the thread cannot start, the scan ends at once with nothing found, so the
    /// prompt stops waiting.
    pub fn scan(&mut self, scan: Scan) {
        if self.requests.is_none() {
            let (requests, queue) = mpsc::channel::<Scan>();
            let send = Arc::clone(&self.send);
            let home = self.home.clone();
            let spawned = thread::Builder::new()
                .name("oso-scan".into())
                .spawn(move || serve(&queue, &*send, home.as_deref()));
            if spawned.is_ok() {
                self.requests = Some(requests);
            } else {
                log::warn!("the thread that looks for projects could not start");
            }
        }
        let scan = match &self.requests {
            Some(requests) => match requests.send(scan) {
                Ok(()) => return,
                Err(failed) => failed.0,
            },
            None => scan,
        };
        self.requests = None;
        (self.send)(Scanned {
            generation: scan.request.generation,
            roots: Vec::new(),
            end: Some(WalkEnd { cut: false }),
        });
    }
}

/// Runs each scan asked for, the newest of those waiting, until the editor goes.
fn serve(queue: &Receiver<Scan>, send: &(dyn Fn(Scanned) -> bool + Sync), home: Option<&Path>) {
    let home = home.and_then(|home| fs::canonicalize(home).ok());
    while let Ok(mut scan) = queue.recv() {
        while let Ok(newer) = queue.try_recv() {
            scan = newer;
        }
        if !run(&scan, home.as_deref(), send) {
            return;
        }
    }
}

/// What a scan has found and not sent yet.
struct Found<'a> {
    generation: u64,
    send: &'a (dyn Fn(Scanned) -> bool + Sync),
    seen: HashSet<PathBuf>,
    waiting: Vec<PathBuf>,
    sent_at: Instant,
    looked: usize,
    entries: usize,
    limits: Limits,
    cut: bool,
}

impl Found<'_> {
    /// Keeps `root` once; false once the scan has found as many as it may.
    fn keep(&mut self, root: PathBuf) -> bool {
        if self.seen.len() >= self.limits.found {
            self.cut = true;
            return false;
        }
        if self.seen.insert(root.clone()) {
            self.waiting.push(root);
        }
        true
    }

    /// Sends what waits, if a while has gone since the last send or `now`; false once the
    /// editor is gone.
    fn flush(&mut self, now: bool) -> bool {
        if self.waiting.is_empty() || (!now && self.sent_at.elapsed() < EVERY) {
            return true;
        }
        self.sent_at = Instant::now();
        (self.send)(Scanned {
            generation: self.generation,
            roots: std::mem::take(&mut self.waiting),
            end: None,
        })
    }
}

/// Runs `scan`; false once the editor is gone.
fn run(scan: &Scan, home: Option<&Path>, send: &(dyn Fn(Scanned) -> bool + Sync)) -> bool {
    let request = &scan.request;
    let stopped = || request.live.load(Ordering::Relaxed) != request.generation;
    let mut found = Found {
        generation: request.generation,
        send,
        seen: HashSet::new(),
        waiting: Vec::new(),
        sent_at: Instant::now(),
        looked: 0,
        entries: 0,
        limits: scan.limits,
        cut: false,
    };
    'scan: {
        for root in &scan.known {
            if stopped() {
                return true;
            }
            if let Some(root) = main_root(root, home)
                && !found.keep(root)
            {
                break 'scan;
            }
        }
        for file in &scan.recent {
            if stopped() {
                return true;
            }
            if let Some(root) = project_of(file, home)
                && !found.keep(root)
            {
                break 'scan;
            }
        }
        // What oso knows shows at once; the directories may take longer.
        if !found.flush(true) {
            return false;
        }
        look_under(&scan.search, scan.depth, home, &mut found, &stopped);
    }
    if stopped() {
        return true;
    }
    (found.send)(Scanned {
        generation: request.generation,
        roots: std::mem::take(&mut found.waiting),
        end: Some(WalkEnd { cut: found.cut }),
    })
}

/// The real place of `root` if it is the root of a project that is no git worktree.
fn main_root(root: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let found = detect_root(root, home, &[])?;
    found.worktree_of.is_none().then_some(found.root.path)
}

/// The root of the project the file at `path` is in, by the real place of its directory, if
/// that project is no git worktree.
fn project_of(path: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let directory = fs::canonicalize(path.parent()?).ok()?;
    let found = detect(&directory.join(DIRECTORY_STANDIN), home, &[])?;
    found.worktree_of.is_none().then_some(found.root.path)
}

/// Looks for projects in `directories` and below them, `depth` levels deep, level by level,
/// each directory's children in the order of their names, keeping each in `found`. A directory
/// that is a project is kept and not entered. Ends early at a limit, a newer list, or the editor
/// gone.
fn look_under(
    directories: &[PathBuf],
    depth: u8,
    home: Option<&Path>,
    found: &mut Found<'_>,
    stopped: &dyn Fn() -> bool,
) {
    let mut queue: VecDeque<(PathBuf, u8, Option<u64>)> = VecDeque::new();
    for directory in directories {
        // The person named this directory, so a link to it is followed; nothing under it is.
        let Ok(top) = fs::canonicalize(directory) else {
            continue;
        };
        let Ok(metadata) = fs::symlink_metadata(&top) else {
            continue;
        };
        // The home directory and the root of the file system are never looked through whole.
        let whole = Some(top.as_path()) == home || top.parent().is_none();
        if metadata.is_dir() && ours(&metadata) && !whole {
            queue.push_back((top, 0, device_of(&metadata)));
        }
    }
    while let Some((dir, level, device)) = queue.pop_front() {
        if stopped() {
            return;
        }
        if found.looked >= found.limits.looked {
            found.cut = true;
            return;
        }
        found.looked += 1;
        // Only a directory holding a marker is checked whole, as detection checks a root.
        if Some(dir.as_path()) != home && !matches!(markers_in(&dir), Marker::None) {
            // A directory swapped for a link since it was listed leads elsewhere: left out.
            if let Some(root) = main_root(&dir, home).filter(|root| *root == dir)
                && (!found.keep(root) || !found.flush(false))
            {
                return;
            }
            continue;
        }
        if level >= depth {
            continue;
        }
        let Some(children) = children_of(&dir, device, found, stopped) else {
            return;
        };
        queue.extend(children.into_iter().map(|child| (child, level + 1, device)));
    }
}

/// The directories in `dir` a scan enters, in the order of their names: not a link, not hidden,
/// this user's or root's, and on `device`. `None` once the scan must stop: its entries ran out,
/// or a newer list came. Only an entry that is a directory is looked at further.
fn children_of(
    dir: &Path,
    device: Option<u64>,
    found: &mut Found<'_>,
    stopped: &dyn Fn() -> bool,
) -> Option<Vec<PathBuf>> {
    // Looked at again just before it is listed: a directory swapped for a link since is not.
    let still = fs::symlink_metadata(dir)
        .is_ok_and(|metadata| metadata.is_dir() && device_of(&metadata) == device);
    if !still {
        return Some(Vec::new());
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return Some(Vec::new());
    };
    let mut children: Vec<PathBuf> = Vec::new();
    for entry in entries {
        if found.entries >= found.limits.entries {
            found.cut = true;
            return None;
        }
        found.entries += 1;
        if found.entries.is_multiple_of(STOP_EVERY) && stopped() {
            return None;
        }
        let Ok(entry) = entry else { continue };
        // The kind comes with the listing on most systems, so a file costs no look of its own.
        let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
        let hidden = entry.file_name().as_encoded_bytes().first() == Some(&b'.');
        if !is_dir || hidden {
            continue;
        }
        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.is_dir() && ours(&metadata) && device_of(&metadata) == device {
            children.push(path);
        }
    }
    children.sort_unstable();
    Some(children)
}

#[cfg(test)]
mod tests;
