//! Other programs' sessions (ADR 0121 step 3): once a second while the app asks, the worker
//! looks at Claude Code's registry, and reads it again with the registry's reader only when a
//! `<pid>.json` file changed. Live entries go to the app when the set changes; the app leaves
//! out its own sessions.
//!
//! Must not depend on: `app` or `dispatch`. The instants come from the caller.
//!
//! Only names the reader opens are looked at: `<digits>.json`, never `*.key`, at most
//! [`registry::MAX_FILES`] of them. A look is one listing, a `stat` of each, and the start
//! time of each process read, as a process that ends leaves its file behind. Each session's
//! directory is resolved once, when first seen (ADR 0131): its real path, and the repository
//! root nearest above it, for where the tree lists it. The same look `stat`s each watched
//! project's `worktrees` directory, and the `.git` of one git could not list, and says which changed.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use oso_core::display_map::escape;

use crate::sessions::identity::SessionId;
use crate::sessions::recap;
use crate::sessions::registry::{self, Live};

/// The most names of the registry's directory looked at, entries or not.
const MAX_LISTED: usize = 4 * registry::MAX_FILES;

/// How often the registry is looked at.
pub const POLL_EVERY: Duration = Duration::from_secs(1);

/// A live session of Claude Code's registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct External {
    pub pid: u32,
    pub session_id: Option<SessionId>,
    /// The name the registry gives it, if any.
    pub name: Option<String>,
    pub directory: Option<PathBuf>,
    /// The CLI says it is busy.
    pub working: bool,
    /// When the CLI last changed its status, as its registry entry says.
    pub status_changed: Option<SystemTime>,
    /// Its directory with links resolved, where it is still there.
    pub place: Option<PathBuf>,
    /// The repository root nearest above that.
    pub repo: Option<PathBuf>,
}

impl External {
    /// The name `*Spaces*` lists it by: the registry's, else `claude PID`.
    pub fn listed_name(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| format!("claude {}", self.pid))
    }

    /// Since when it is in its status, as an instant of `now`, whose wall-clock time is
    /// `wall`: never later than `now`. `None` when the registry does not say.
    pub fn since(&self, now: Instant, wall: SystemTime) -> Option<Instant> {
        let ago = wall
            .duration_since(self.status_changed?)
            .unwrap_or_default();
        Some(now.checked_sub(ago).unwrap_or(now))
    }

    /// Its directory's last name, cleaned as its name is, as its place in `*Spaces*` when
    /// no space of oso's holds it.
    pub fn directory_name(&self) -> String {
        let name = self.directory.as_deref().and_then(Path::file_name);
        name.map_or_else(String::new, |name| shown(&name.to_string_lossy()))
    }
}

/// The poll's state.
#[derive(Debug, Default)]
pub struct Poll {
    /// The registry's directory, while the app asks for the poll.
    dir: Option<PathBuf>,
    next: Option<Instant>,
    /// Each `<pid>.json` file's name and change time at the last look.
    stamps: Vec<(OsString, Option<SystemTime>)>,
    /// The entries read, by file name: whether each process lives is asked each look, and a
    /// file is read again only when it changed.
    entries: HashMap<OsString, registry::Entry>,
    /// What went to the app last.
    told: Option<Vec<External>>,
    /// Each directory seen, resolved: its real path and its repository's root.
    places: HashMap<PathBuf, Resolved>,
    /// Each watched project's root, a directory of its git's and when that last changed.
    watched: Vec<(PathBuf, PathBuf, Option<SystemTime>)>,
    /// The watched projects a directory of which changed since taken.
    moved: Vec<PathBuf>,
}

/// A directory, resolved.
type Resolved = (Option<PathBuf>, Option<PathBuf>);

/// How far up a directory a repository's root is looked for.
const MAX_REPO_DEPTH: usize = 32;

impl Poll {
    /// Starts looking at `dir`, or stops with `None`. What was read and told is forgotten, so
    /// that a poll started again tells the app what it finds, as the app forgot it.
    pub fn set(&mut self, dir: Option<PathBuf>, now: Instant) {
        self.next = dir.as_ref().map(|_| now);
        self.dir = dir;
        self.stamps.clear();
        self.entries.clear();
        self.told = None;
    }

    pub fn due(&self) -> Option<Instant> {
        self.next
    }

    /// Looks at the registry if due at `now`: the live sessions, if they changed since told.
    pub fn tick(&mut self, now: Instant) -> Option<Vec<External>> {
        let (Some(dir), Some(next)) = (&self.dir, self.next) else {
            return None;
        };
        if now < next {
            return None;
        }
        self.next = Some(now + POLL_EVERY);
        let stamps = stamps(dir);
        if stamps != self.stamps || self.told.is_none() {
            let before: HashMap<&OsString, &Option<SystemTime>> =
                self.stamps.iter().map(|(name, at)| (name, at)).collect();
            let mut entries = HashMap::new();
            for (name, at) in &stamps {
                let kept = (before.get(name) == Some(&at) && self.told.is_some())
                    .then(|| self.entries.remove(name))
                    .flatten();
                if let Some(entry) = kept.or_else(|| registry::read_file(dir, name)) {
                    entries.insert(name.clone(), entry);
                }
            }
            self.entries = entries;
            self.stamps = stamps;
        }
        for (root, dir, changed) in &mut self.watched {
            let now = std::fs::metadata(&*dir)
                .and_then(|meta| meta.modified())
                .ok();
            if now != *changed {
                *changed = now;
                self.moved.push(root.clone());
            }
        }
        let mut live = live(self.entries.values());
        let places = &mut self.places;
        places.retain(|dir, _| live.iter().any(|e| e.directory.as_ref() == Some(dir)));
        for external in &mut live {
            if let Some(dir) = &external.directory {
                let (place, repo) = places.entry(dir.clone()).or_insert_with(|| resolve(dir));
                external.place.clone_from(place);
                external.repo.clone_from(repo);
            }
        }
        if self.told.as_ref() == Some(&live) {
            return None;
        }
        self.told = Some(live.clone());
        Some(live)
    }
}

impl Poll {
    /// Watches directories of projects' git, by `(root, directory)`, from the next look:
    /// a change is said once.
    pub fn watch(&mut self, watched: Vec<(PathBuf, PathBuf)>) {
        let kept = std::mem::take(&mut self.watched);
        self.watched = watched
            .into_iter()
            .map(|(root, dir)| {
                let changed = kept
                    .iter()
                    .find(|(_, at, _)| *at == dir)
                    .and_then(|(.., changed)| *changed);
                (root, dir, changed)
            })
            .collect();
    }

    /// The watched projects a directory of which changed since the last call.
    pub fn take_moved(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.moved)
    }
}

/// `dir` resolved: its real path, and the nearest directory at or above it that holds `.git`.
fn resolve(dir: &Path) -> Resolved {
    let Ok(real) = std::fs::canonicalize(dir) else {
        return (None, None);
    };
    let repo = real
        .ancestors()
        .take(MAX_REPO_DEPTH)
        .find(|at| std::fs::symlink_metadata(at.join(".git")).is_ok())
        .map(Path::to_owned);
    (Some(real), repo)
}

/// Each file of the registry the reader would open, with when it changed, in name order. At
/// most [`MAX_LISTED`] names are looked at, whatever they are.
fn stamps(dir: &Path) -> Vec<(OsString, Option<SystemTime>)> {
    let Ok(listing) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut stamps: Vec<_> = listing
        .take(MAX_LISTED)
        .filter_map(Result::ok)
        .filter(|entry| registry::is_entry_name(&entry.file_name()))
        .take(registry::MAX_FILES)
        .map(|entry| {
            let changed = entry.metadata().and_then(|meta| meta.modified()).ok();
            (entry.file_name(), changed)
        })
        .collect();
    stamps.sort();
    stamps
}

/// The entries whose process still runs, by process id.
fn live<'a>(entries: impl Iterator<Item = &'a registry::Entry>) -> Vec<External> {
    let started = oso_platform::process::start_time;
    let mut live: Vec<External> = entries
        .filter(|entry| registry::liveness(entry, started) == Live::Yes)
        .map(|entry| External {
            pid: entry.pid,
            name: shown_name(entry),
            directory: entry.cwd.clone(),
            working: entry.status.as_deref() == Some("busy"),
            session_id: entry.session_id.clone(),
            place: None,
            repo: None,
            status_changed: entry
                .status_updated_at
                .map(|ms| std::time::UNIX_EPOCH + Duration::from_millis(ms)),
        })
        .collect();
    live.sort_by_key(|external| external.pid);
    live
}

/// The name `*Spaces*` lists for `entry`, if it has one. It is the registry's text, so it is
/// cleaned as a recap is, that it cannot reorder or break the line it is drawn on.
/// Characters that draw nothing, or a blank, are dropped too: a name of them alone would show
/// as no name, and among others they would make a copy of another session's name.
fn shown_name(entry: &registry::Entry) -> Option<String> {
    entry
        .name
        .as_deref()
        .map(shown)
        .filter(|name| !name.is_empty())
}

/// `text` as a recap is cleaned, without the characters that draw nothing or a blank.
fn shown(text: &str) -> String {
    let drawn: String = text.chars().filter(|&c| !draws_nothing(c)).collect();
    recap::clean(&drawn)
}

/// Whether `c` draws nothing, or a blank that is not white space: what oso boxes in a buffer, and
/// two jamo fillers and the empty Braille pattern, which it does not. Controls stay, as
/// [`recap::clean`] parts words at them.
fn draws_nothing(c: char) -> bool {
    let boxed = escape(c).is_some() && !c.is_control() && !c.is_whitespace();
    boxed || matches!(c, '\u{115F}' | '\u{1160}' | '\u{2800}')
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Poll;

    #[test]
    fn a_project_git_could_not_list_is_said_as_its_repository_is_made() {
        let dir = crate::review::tests::scratch_dir("externals-made-good");
        let (root, now) = (dir.join("p"), Instant::now());
        let git = root.join(".git");
        std::fs::create_dir_all(&root).unwrap();
        let mut poll = Poll::default();
        poll.set(Some(dir.clone()), now);
        poll.watch(vec![
            (root.clone(), git.join("worktrees")),
            (root.clone(), git.clone()),
        ]);
        let mut moved = |looks: u32| {
            poll.tick(now + super::POLL_EVERY * looks);
            poll.take_moved()
        };
        assert!((0..3).all(|looks| moved(looks).is_empty()));
        std::fs::create_dir(&git).unwrap();
        assert_eq!(moved(3), [root]);
        assert!((4..7).all(|looks| moved(looks).is_empty()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nothing_is_looked_at_until_asked_and_an_empty_registry_is_told_once() {
        let dir = crate::review::tests::scratch_dir("externals-poll");
        let now = Instant::now();
        let mut poll = Poll::default();
        assert_eq!(poll.due(), None);
        assert_eq!(poll.tick(now), None);
        poll.set(Some(dir.clone()), now);
        assert_eq!(poll.tick(now), Some(Vec::new()));
        assert_eq!(poll.due(), Some(now + super::POLL_EVERY));
        // Too soon, then nothing changed.
        assert_eq!(poll.tick(now + Duration::from_millis(10)), None);
        assert_eq!(poll.tick(now + super::POLL_EVERY), None);
        // A file that is not an entry is never looked at.
        std::fs::write(dir.join("1.key"), b"secret").unwrap();
        assert_eq!(poll.tick(now + super::POLL_EVERY * 2), None);
        // An entry of a process that does not run is not live.
        std::fs::write(
            dir.join("999999.json"),
            br#"{"pid":999999,"startedAt":1,"status":"busy"}"#,
        )
        .unwrap();
        assert_eq!(poll.tick(now + super::POLL_EVERY * 3), None);
        poll.set(None, now);
        assert_eq!(poll.due(), None);
        // Started again, it tells what it finds, though that did not change.
        poll.set(Some(dir.clone()), now);
        assert_eq!(poll.tick(now), Some(Vec::new()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn its_age_counts_from_the_registrys_change_of_status_and_never_from_the_future() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let external = |changed: Option<u64>| super::External {
            pid: 42,
            session_id: None,
            name: None,
            directory: Some("/work/a\u{202E}b".into()),
            working: false,
            status_changed: changed.map(|s| UNIX_EPOCH + Duration::from_secs(s)),
            place: None,
            repo: None,
        };
        // Far enough ahead that 300 s back is always an `Instant`, even on a
        // machine that started less than 300 s ago.
        let now = Instant::now() + Duration::from_secs(3_600);
        let wall = UNIX_EPOCH + Duration::from_secs(1_000);
        assert_eq!(
            external(Some(700)).since(now, wall),
            Some(now - Duration::from_secs(300))
        );
        assert_eq!(external(Some(2_000)).since(now, wall), Some(now));
        assert_eq!(external(None).since(now, SystemTime::now()), None);
        assert_eq!(external(None).directory_name(), "ab");
        // It stands in the list as a session's name does.
        let mut hidden = external(None);
        hidden.directory = Some("/work/o\u{E0041}s\u{200B}o".into());
        assert_eq!(hidden.directory_name(), "oso");
    }

    #[test]
    fn a_name_is_listed_clean_on_one_line() {
        let named = |name: Option<&str>| crate::sessions::registry::Entry {
            pid: 42,
            name: name.map(str::to_owned),
            ..Default::default()
        };
        let shown = super::shown_name(&named(Some("fix\u{202E}txt.exe\tnow\nx")));
        assert_eq!(shown.as_deref(), Some("fixtxt.exe now x"));
        // No name is left: `*Spaces*` lists it as `claude PID`.
        assert_eq!(super::shown_name(&named(Some("\u{2066}\t"))), None);
        assert_eq!(super::shown_name(&named(None)), None);
        let blank = named(Some("\u{200B}\u{2800}\u{3164}\u{FEFF}"));
        assert_eq!(super::shown_name(&blank), None);
        assert_eq!(
            super::shown_name(&named(Some("fi\u{200B}x"))).as_deref(),
            Some("fix")
        );
        // Tag characters and a Mongolian variation selector would copy another session's name.
        let tagged = named(Some("fix\u{E0066}\u{E007F}-lo\u{180B}gin"));
        assert_eq!(super::shown_name(&tagged).as_deref(), Some("fix-login"));
        for hidden in ["\u{E0041}", "\u{180B}", "\u{200E}", "\u{206A}", "\u{FFF9}"] {
            assert_eq!(super::shown_name(&named(Some(hidden))), None, "{hidden:?}");
        }
    }
}
