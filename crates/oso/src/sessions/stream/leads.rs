//! Where the paths of a request lead, looked up before its block is shown (ADR 0182, "Where a path
//! leads"): a link's target is put in the block, and with what the call acts on, for the rules of who
//! may answer it (ADR 0186).
//!
//! Must not depend on: `app`, a driver or the UI thread, which never looks; it changes what a stream
//! hands on, on the thread that hands it on.
//!
//! - Each stream has one thread for its looks, started at its first request with a path. A request
//!   waits for it for at most [`WITHIN`]. While a look hangs, as on a volume that does not answer, each
//!   later request is told at once that nothing is known. So a stream has at most one that hangs.
//! - It follows links by their words and opens no file. A link may change after it.
//! - A target may be a private path: it is in no log and no error.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::Duration;

use super::{Deliver, Out, Requested, asked, named};
use crate::sessions::driver::Lines;
use crate::sessions::driver::event::ask::{About, Asked, Leads, Named, Part, Paths, Target};
use crate::sessions::driver::event::call::Kind;
use crate::sessions::native::asks::Made;

/// How long a request waits for its paths' look.
pub const WITHIN: Duration = Duration::from_millis(200);
/// The most links followed for one path, as a system does before it says that they go in a loop.
const MAX_LINKS: usize = 40;

/// Where each of some paths leads, in their order: `None` for one that leads where it says.
type Found = Vec<Option<Leads>>;
type Look = Box<dyn FnMut(&Paths) -> Found + Send>;

/// `deliver`, for a session in `directory`, of the project at `project` if it is in one, given each
/// request with where its paths lead.
pub fn looking(directory: &Path, project: Option<&Path>, deliver: Deliver) -> Deliver {
    looking_by(Looks::new(directory, project), deliver)
}

fn looking_by(mut looks: Looks, mut deliver: Deliver) -> Deliver {
    Box::new(move |out| {
        deliver(match out {
            Out::Asked(mut requested) => {
                looks.add_to(&mut requested);
                Out::Asked(requested)
            }
            out => out,
        });
    })
}

/// The requests of `lines`, each as [`asked`] reads one, of a session in the directory and the project of
/// `places`, looked up where their paths lead: not for the UI thread.
pub fn asked_again(
    driver: Lines,
    lines: &[String],
    pid: u32,
    places: Option<&(PathBuf, Option<PathBuf>)>,
) -> Vec<Requested> {
    let mut looks = places.map(|(directory, project)| Looks::new(directory, project.as_deref()));
    (lines.iter())
        .filter_map(|line| asked(driver, line.as_bytes(), pid))
        .map(|mut requested| {
            if let Some(looks) = &mut looks {
                looks.add_to(&mut requested);
            }
            requested
        })
        .collect()
}

/// What looks for one stream.
pub struct Looks {
    /// How to look, until its thread has it.
    look: Option<Look>,
    /// The thread, once it runs.
    thread: Option<(Sender<Paths>, Receiver<Found>)>,
    /// The thread did not answer the last request in time, and has not yet.
    hangs: bool,
}

impl Looks {
    pub fn new(directory: &Path, project: Option<&Path>) -> Self {
        let places = (directory.to_owned(), project.map(Path::to_owned));
        Self::by(Box::new(move |paths| {
            let places = Places::of(&places.0, places.1.as_deref());
            (paths.named.iter())
                .map(|named| match &places {
                    Ok(places) => places.leads(&named.path, &paths.whole),
                    Err(_) => Some(Leads::Unknown),
                })
                .collect()
        }))
    }

    fn by(look: Look) -> Self {
        Self {
            look: Some(look),
            thread: None,
            hangs: false,
        }
    }

    /// Looks where the paths of `requested`'s call lead, if it reads, searches or changes files, and puts
    /// what is found with what it acts on, and in its block.
    pub fn add_to(&mut self, requested: &mut Requested) {
        let asked = &mut requested.asked;
        let About::Call { kind, .. } = asked.about else {
            return;
        };
        if !matches!(kind, Kind::Read | Kind::Search | Kind::Edit) || asked.paths.named.is_empty() {
            return;
        }
        let found = self.look(&asked.paths);
        let leads: Vec<(Named, Leads)> = (asked.paths.named.iter().zip(found))
            .filter_map(|(named, leads)| Some((named.clone(), leads?)))
            .collect();
        if show(asked, kind, &leads) {
            requested.made = Made::of(&asked.call.tool_name, &asked.about);
        }
        if let Some(acts) = &mut asked.acts {
            acts.leads = (leads.into_iter())
                .map(|(named, leads)| (named.path, leads))
                .collect();
        }
    }

    fn look(&mut self, paths: &Paths) -> Found {
        let unknown = || vec![Some(Leads::Unknown); paths.named.len()];
        if self.thread.is_none() {
            self.thread = self.look.take().and_then(start);
        }
        let Some((ask, found)) = &self.thread else {
            return unknown();
        };
        if self.hangs {
            match found.try_recv() {
                // What it was asked last time, too late.
                Ok(_) => self.hangs = false,
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return unknown(),
            }
        }
        if ask.send(paths.clone()).is_err() {
            return unknown();
        }
        match found.recv_timeout(WITHIN) {
            Ok(found) => found,
            Err(RecvTimeoutError::Timeout) => {
                self.hangs = true;
                unknown()
            }
            Err(RecvTimeoutError::Disconnected) => unknown(),
        }
    }
}

fn start(mut look: Look) -> Option<(Sender<Paths>, Receiver<Found>)> {
    let (ask, asked) = mpsc::channel::<Paths>();
    let (say, found) = mpsc::channel();
    let started = named("oso-native-leads", move || {
        while let Ok(paths) = asked.recv() {
            if say.send(look(&paths)).is_err() {
                return;
            }
        }
    });
    started.ok().map(|()| (ask, found))
}

/// Puts `leads` in what `asked`'s block shows, of a call that does `kind`, each under the part that shows its
/// path, never under another with the same text: whether there is any to show. A link that stays in the
/// project is shown only for a change, which another file than the one named would get.
fn show(asked: &mut Asked, kind: Kind, leads: &[(Named, Leads)]) -> bool {
    let About::Call {
        parts: Some(parts), ..
    } = &mut asked.about
    else {
        return false;
    };
    let inside =
        |leads: &Leads| matches!(leads, Leads::To(to) | Leads::Nowhere(to) if to.project.is_some());
    let mut rows: Vec<(usize, &Leads)> = (leads.iter())
        .filter(|(_, leads)| kind == Kind::Edit || !inside(leads))
        .filter_map(|(named, leads)| Some((named.part?, leads)))
        .collect();
    // From the last, so that each part keeps its place until its own row is there.
    rows.sort_by_key(|&(part, _)| std::cmp::Reverse(part));
    for &(part, leads) in &rows {
        parts.insert(part + 1, Part::Leads(leads.clone()));
    }
    !rows.is_empty()
}

/// The directories by which a path is taken and judged, as written and where they are.
struct Places<'a> {
    directory: &'a Path,
    real: PathBuf,
    project: PathBuf,
}

impl<'a> Places<'a> {
    fn of(directory: &'a Path, project: Option<&Path>) -> io::Result<Self> {
        let real = std::fs::canonicalize(directory)?;
        let project = match project {
            Some(project) => std::fs::canonicalize(project)?,
            None => real.clone(),
        };
        Ok(Self {
            directory,
            real,
            project,
        })
    }

    /// Where `path` leads, a relative one from the session's directory, with each `..` taken away by the
    /// text; `None` for one that leads where it says. It is not known of one that is none of those in
    /// `whole`, if there are any, nor of one from the home directory, `~`, which a backend may read so.
    fn leads(&self, path: &str, whole: &[String]) -> Option<Leads> {
        if whole.is_empty() && path.starts_with('~') {
            return Some(Leads::Unknown);
        }
        let written = plain(&self.directory.join(path));
        let says = match written.strip_prefix(self.directory) {
            Ok(below) => self.real.join(below),
            Err(_) => as_the_system_has_it(&written),
        };
        let is = |given: &String| Path::new(given) == written || Path::new(given) == says;
        if !whole.is_empty() && !whole.iter().any(is) {
            return Some(Leads::Unknown);
        }
        let Ok(followed) = follow(&says) else {
            return Some(Leads::Unknown);
        };
        if !followed.linked || followed.to == says {
            return None;
        }
        let Some(target) = self.target(&followed.to) else {
            return Some(Leads::Unknown);
        };
        Some(match followed.nowhere {
            true => Leads::Nowhere(target),
            false => Leads::To(target),
        })
    }

    /// `to` as it is shown and judged; `None` for one that is no UTF-8.
    fn target(&self, to: &Path) -> Option<Target> {
        let below = |of: &Path| match to.strip_prefix(of) {
            Ok(below) if below.as_os_str().is_empty() => Some(".".to_owned()),
            Ok(below) => below.to_str().map(str::to_owned),
            Err(_) => None,
        };
        let path = to.to_str()?;
        Some(Target {
            // As Windows gives a path once links are followed.
            path: path.strip_prefix(r"\\?\").unwrap_or(path).to_owned(),
            below: below(&self.real),
            project: below(&self.project),
        })
    }
}

/// `path` with each `.` and `..` taken away by the text.
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// `path` with the links that macOS itself has at the root followed, as they say nothing to the person.
fn as_the_system_has_it(path: &Path) -> PathBuf {
    let of_system = |name: &str| path.starts_with(Path::new("/").join(name));
    if cfg!(target_os = "macos") && ["tmp", "var", "etc"].into_iter().any(of_system) {
        let below = path.strip_prefix("/").unwrap_or(path);
        return Path::new("/private").join(below);
    }
    path.to_owned()
}

/// A path with its links followed.
struct Followed {
    to: PathBuf,
    /// It goes through a link, or is one.
    linked: bool,
    /// A link on the way names something that is not there.
    nowhere: bool,
}

/// Follows every link of `path`, an absolute one, to where it leads, there or not.
fn follow(path: &Path) -> io::Result<Followed> {
    let mut at = PathBuf::new();
    let mut links = 0;
    // Each part left, and whether a link's words gave it.
    let mut left: VecDeque<(OsString, bool)> = parts(path, false).collect();
    while let Some((part, of_link)) = left.pop_front() {
        if part == ".." {
            at.pop();
            continue;
        }
        let next = at.join(&part);
        // The root, and a drive on Windows: no link.
        if matches!(
            (Path::new(&part).components()).next(),
            Some(Component::Prefix(_) | Component::RootDir)
        ) {
            at = next;
            continue;
        }
        let there = match std::fs::symlink_metadata(&next) {
            Ok(there) => there,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let nowhere = of_link || left.iter().any(|(_, of_link)| *of_link);
                // What is there may be spelled in another way.
                let mut to = std::fs::canonicalize(&at)?;
                to.push(part);
                to.extend(left.into_iter().map(|(part, _)| part));
                return Ok(Followed {
                    to: plain(&to),
                    linked: links > 0,
                    nowhere,
                });
            }
            Err(e) => return Err(e),
        };
        if !there.file_type().is_symlink() {
            at = next;
            continue;
        }
        links += 1;
        if links > MAX_LINKS {
            return Err(io::Error::other("a loop of links"));
        }
        let target = std::fs::read_link(&next)?;
        if target.has_root() {
            at = PathBuf::new();
        }
        for part in parts(&target, true).collect::<Vec<_>>().into_iter().rev() {
            left.push_front(part);
        }
    }
    Ok(Followed {
        to: std::fs::canonicalize(&at)?,
        linked: links > 0,
        nowhere: false,
    })
}

fn parts(path: &Path, of_link: bool) -> impl Iterator<Item = (OsString, bool)> {
    (path.components())
        .filter(|part| *part != Component::CurDir)
        .map(move |part| (part.as_os_str().to_owned(), of_link))
}

#[cfg(test)]
mod tests;
