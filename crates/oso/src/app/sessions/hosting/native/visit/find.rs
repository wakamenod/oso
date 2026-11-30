//! Where a path written in a native session's reply is (ADR 0198, ADR 0207), looked for on a
//! thread of its own, in ECC's order: the first place that has it ends the look.
//!
//! Must not depend on: the editor, the UI thread or the window; it reads the disk and is given
//! all else.
//!
//! - `~/` and an absolute path are taken as written, and nowhere else.
//! - A relative one against the session's directory, then its repository's root.
//! - Then, if it has no `..`, as the end, on a directory boundary, of a file: the one picked
//!   for it before in this session, while it is there; the files the session's calls named
//!   and those oso visits inside the project; the project's files, as `project-find-file`
//!   lists them (ADR 0114); the files oso visits outside it. Nothing is searched beyond.
//! - Several that match are offered in ECC's order: the session's own first, then the
//!   nearest to its directory, then the shortest as shown, then by name.
//! - A path on another computer, an automounter's or a device's is never looked at, as written,
//!   matched or reached through a link: each link on the way is read by its words, hop by hop,
//!   and judged before it is followed. The project's walk lists no link.
//! - The project is walked as `project-find-file` walks it, never a root that is or holds the
//!   home directory, and a newer look stops it.

use std::cell::Cell;
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::app::dired::lexically_clean;
use crate::git::printable;
use crate::walk::{self, File, Limits, Visit};

use super::MAX_SHOWN;

/// The most files a path written short is matched against in each place, and the most of
/// them offered.
pub(super) const MAX_CANDIDATES: usize = 4096;
/// The most links followed in a path, as a system follows at most so many.
const MAX_HOPS: usize = 40;
/// The most of a project's files that match a path written short which are kept.
const MAX_MATCHED: usize = 300;

/// A file or directory a path written in a reply names.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(super) path: PathBuf,
    /// From 1, as written.
    pub(super) line: Option<usize>,
    pub(super) column: Option<usize>,
    pub(super) entry: Entry,
    pub(super) how: How,
    /// It is not under the session's directory.
    pub(super) outside: bool,
    /// What the echo area names it: relative to the session's directory under it, else whole.
    pub(super) shown: String,
}

/// What is at a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Entry {
    File,
    Directory,
}

/// Where a path written in a reply was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum How {
    /// As written, or against the session's directory.
    Written,
    /// Against the session's repository's root.
    Root,
    /// The one picked for it before.
    Picked,
    /// As the end of a path the session's calls named.
    Called,
    /// As the end of a file oso visits in the project.
    Visited,
    /// As the end of one of the project's files.
    Project,
    /// As the end of a file oso visits outside the project.
    Outside,
}

/// What a look found: one place, or several to choose from, in the order offered.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Looked {
    One(Place),
    Several(Vec<Place>),
}

/// A path written in a reply, and what to look at for it.
pub(super) struct Look {
    pub(super) written: String,
    pub(super) line: Option<usize>,
    pub(super) column: Option<usize>,
    pub(super) directory: PathBuf,
    pub(super) home: Option<PathBuf>,
    /// The paths the session's calls named, as they named them, the newest first.
    pub(super) called: Vec<String>,
    /// The files oso's buffers visit.
    pub(super) visited: Vec<PathBuf>,
    /// The file picked for this path before in this session.
    pub(super) picked: Option<PathBuf>,
    /// The looks' generation, and this one's: a newer look stops this one's walk.
    pub(super) live: (Arc<AtomicU64>, u64),
}

impl Look {
    /// Whether a newer look began.
    fn stopped(&self) -> bool {
        self.live.0.load(Ordering::Relaxed) != self.live.1
    }

    /// `path`, found `how`, as a place.
    fn place(&self, path: PathBuf, how: How, entry: Entry) -> Place {
        Place {
            outside: !path.starts_with(&self.directory),
            shown: (path.strip_prefix(&self.directory))
                .ok()
                .filter(|relative| !relative.as_os_str().is_empty())
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned(),
            path,
            line: self.line,
            column: self.column,
            entry,
            how,
        }
    }
}

/// Where `look`'s path is: the first place that has it, as the module says, or why none did.
pub(super) fn find(look: &Look) -> Result<Looked, String> {
    let written = look.written.as_str();
    let shown = printable(written, MAX_SHOWN);
    if elsewhere(Path::new(written)) {
        return Err(format!("Not looked for, not on this computer: {shown}"));
    }
    let one = |path, how, entry| Ok(Looked::One(look.place(path, how, entry)));
    let rooted = match written.strip_prefix("~/") {
        Some(rest) => match look.home.as_deref().filter(|home| home.is_absolute()) {
            Some(home) => Some(home.join(rest)),
            None => return Err(format!("No home directory for {shown}")),
        },
        None => Path::new(written)
            .is_absolute()
            .then(|| PathBuf::from(written)),
    };
    if let Some(path) = rooted {
        let path = clean(&path);
        return match there(&path) {
            Some(entry) => one(path, How::Written, entry),
            None => Err(format!("No such file: {shown} (looked as written)")),
        };
    }
    let mut looked = vec!["the session's directory"];
    let path = clean(&look.directory.join(written));
    if let Some(entry) = there(&path) {
        return one(path, How::Written, entry);
    }
    let found = crate::project::detect(
        &look.directory.join(".oso-visit"),
        look.home.as_deref(),
        &[],
    );
    let root = found.map(|found| found.root.path);
    if let Some(root) = root.as_ref().filter(|root| **root != look.directory) {
        looked.push("its repository's root");
        let path = clean(&root.join(written));
        if let Some(entry) = there(&path) {
            return one(path, How::Root, entry);
        }
    }
    let end = Path::new(written);
    if is_short(end) {
        let end: PathBuf = (end.components())
            .filter(|part| *part != Component::CurDir)
            .collect();
        if let Some(found) = by_end(look, &end, root.as_deref(), &mut looked) {
            return Ok(found);
        }
    }
    Err(format!(
        "No such file: {shown} (looked in {})",
        looked.join(", ")
    ))
}

/// Whether `path` is written short, with no root and no `..`, so that it may be the end of
/// another.
pub(super) fn is_short(path: &Path) -> bool {
    path.components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

/// The files `end` is the end of, in the places after the root, as [`find`] says; notes each
/// place looked in.
fn by_end(
    look: &Look,
    end: &Path,
    root: Option<&Path>,
    looked: &mut Vec<&'static str>,
) -> Option<Looked> {
    if let Some(path) = look.picked.as_ref().filter(|path| path.ends_with(end))
        && let Some(entry) = there(path)
    {
        return Some(Looked::One(look.place(path.clone(), How::Picked, entry)));
    }
    let project = root.unwrap_or(&look.directory);
    let (inside, outside): (Vec<&PathBuf>, Vec<&PathBuf>) = look
        .visited
        .iter()
        .partition(|path| path.starts_with(project));
    looked.push("the paths this session's calls named and the files open in the project");
    let called =
        (look.called.iter()).map(|named| (clean(&look.directory.join(named)), How::Called));
    let visited = inside.into_iter().map(|path| (clean(path), How::Visited));
    if let Some(found) = matching(look, end, called.chain(visited)) {
        return Some(found);
    }
    looked.push("the project's files");
    if let Some(found) = matching(look, end, project_files(look, project, end)) {
        return Some(found);
    }
    looked.push("the files open outside the project");
    matching(
        look,
        end,
        outside.into_iter().map(|path| (clean(path), How::Outside)),
    )
}

/// Those of `paths` that end in `end` and are there, each once, as found: one, or several in
/// the order offered.
fn matching(
    look: &Look,
    end: &Path,
    paths: impl Iterator<Item = (PathBuf, How)>,
) -> Option<Looked> {
    let mut seen = HashSet::new();
    let mut places: Vec<Place> = paths
        .filter(|(path, _)| path.ends_with(end) && seen.insert(path.clone()))
        .take(MAX_CANDIDATES)
        .filter_map(|(path, how)| Some(look.place(path.clone(), how, there(&path)?)))
        .collect();
    match places.len() {
        0 => None,
        1 => places.pop().map(Looked::One),
        _ => {
            places.sort_by_cached_key(|place| {
                let session = place.how != How::Called;
                let steps = steps(&look.directory, place.path.parent().unwrap_or(&place.path));
                // And by name, so that the order is the same whatever the walk's.
                (session, steps, place.shown.len(), place.shown.clone())
            });
            Some(Looked::Several(places))
        }
    }
}

/// How many directories there are to walk from `from` to `to`, both absolute.
fn steps(from: &Path, to: &Path) -> usize {
    let (mut a, mut b) = (from.components(), to.components());
    loop {
        match (a.next(), b.next()) {
            (Some(x), Some(y)) if x == y => {}
            (x, y) => {
                return usize::from(x.is_some()) + a.count() + usize::from(y.is_some()) + b.count();
            }
        }
    }
}

/// The files of the project at `root` that end in `end`, as `project-find-file` lists them
/// (ADR 0114), but no link, at most [`MAX_MATCHED`]: none of a root that is or holds the home
/// directory, and no more once a newer look began.
fn project_files(look: &Look, root: &Path, end: &Path) -> impl Iterator<Item = (PathBuf, How)> {
    struct Matching<'a> {
        root: &'a Path,
        end: &'a Path,
        found: Vec<PathBuf>,
        full: &'a Cell<bool>,
    }
    impl Visit for Matching<'_> {
        fn file(&mut self, file: File<'_>) {
            let path = Path::new(&*file.path);
            // A link that leaves the root is listed unlooked at; none is matched.
            if !file.link && path.ends_with(self.end) {
                self.found.push(self.root.join(path));
                self.full.set(self.found.len() >= MAX_MATCHED);
            }
        }
    }
    let full = Cell::new(false);
    let mut matching = Matching {
        root,
        end,
        found: Vec::new(),
        full: &full,
    };
    let home = walk::real_home(look.home.as_deref());
    if !walk::holds_home(root, home.as_deref()) {
        let stop = || full.get() || look.stopped();
        let _ = walk::walk_files(root, home.as_deref(), Limits::PROJECT, &stop, &mut matching);
    }
    matching.found.into_iter().map(|path| (path, How::Project))
}

/// What is at `path`, a file or a directory, or `None`: never a path on another computer, an
/// automounter's or a device's, which is not looked at, nor anything else.
pub(super) fn there(path: &Path) -> Option<Entry> {
    let metadata = std::fs::metadata(resolved(path)?).ok()?;
    if metadata.is_dir() {
        Some(Entry::Directory)
    } else {
        metadata.is_file().then_some(Entry::File)
    }
}

/// `path`, absolute, with each link on the way read by its words and followed, hop by hop, at
/// most [`MAX_HOPS`]: `None` when a part of it, or of where a link leads, is [`elsewhere`],
/// which is judged before it is looked at, or when a part is not there.
fn resolved(path: &Path) -> Option<PathBuf> {
    /// Puts `path`'s start in `done`, and its parts in `left`, the first last.
    fn split(path: &Path, done: &mut PathBuf, left: &mut Vec<OsString>) {
        let mut parts = Vec::new();
        for part in path.components() {
            match part {
                Component::Prefix(_) | Component::RootDir => {
                    done.push(part.as_os_str());
                }
                part => parts.push(part.as_os_str().to_owned()),
            }
        }
        left.extend(parts.into_iter().rev());
    }
    if elsewhere(path) {
        return None;
    }
    let (mut done, mut left, mut hops) = (PathBuf::new(), Vec::new(), 0);
    split(path, &mut done, &mut left);
    while let Some(part) = left.pop() {
        if part == ".." {
            done.pop();
            continue;
        }
        if part == "." {
            continue;
        }
        let next = done.join(&part);
        if elsewhere(&next) {
            return None;
        }
        if !std::fs::symlink_metadata(&next)
            .ok()?
            .file_type()
            .is_symlink()
        {
            done = next;
            continue;
        }
        hops += 1;
        let target = std::fs::read_link(&next).ok()?;
        if hops > MAX_HOPS || elsewhere(&target) {
            return None;
        }
        if target.has_root() {
            done = PathBuf::new();
        }
        split(&target, &mut done, &mut left);
    }
    Some(done)
}

/// Whether `path` leads to another computer or a device: `//host`, `\\host`, a prefix other
/// than a drive's, an automounter's `/net` or macOS's `/Network`, on Windows a device's name.
pub(super) fn elsewhere(path: &Path) -> bool {
    let text = path.as_os_str().to_string_lossy();
    let prefix = match path.components().next() {
        Some(Component::Prefix(prefix)) => Some(prefix.kind()),
        _ => None,
    };
    let mut normal = path.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name.to_string_lossy()),
        _ => None,
    });
    let mounted = path.has_root() && normal.next().is_some_and(|first| automounted(&first));
    let device = cfg!(windows)
        && path.components().any(|part| match part {
            Component::Normal(name) => device_name(&name.to_string_lossy()),
            _ => false,
        });
    far_start(&text, prefix) || mounted || device
}

/// Whether a path that starts with `text`, its prefix `prefix` as Windows parses it, names
/// another computer or a device: any prefix but a drive's, and else `//` or `\\`. A drive's
/// verbatim one, `\\?\C:\`, as `canonicalize` gives on Windows, is this computer's.
pub(super) fn far_start(text: &str, prefix: Option<Prefix<'_>>) -> bool {
    match prefix {
        Some(Prefix::Disk(_) | Prefix::VerbatimDisk(_)) => false,
        Some(_) => true,
        None => text.starts_with("//") || text.starts_with("\\\\"),
    }
}

/// Whether a root directory named `first` is an automounter's, which looks up whatever host
/// the next part names: `/net` on macOS and Linux, `/Network` on macOS.
fn automounted(first: &str) -> bool {
    first == "net" || (cfg!(target_os = "macos") && first == "Network")
}

/// Whether `name` is a Windows device's: `CON`, `PRN`, `AUX`, `NUL`, `COM0`–`COM9` or
/// `LPT0`–`LPT9`, in any case, with any extension.
pub(super) fn device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit())
}

/// `path`, absolute, with its `.` gone and each `..` taking the part before it.
pub(super) fn clean(path: &Path) -> PathBuf {
    lexically_clean(path, Path::new("/"))
}
