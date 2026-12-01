//! The install's note, `browser/install` (ADR 0206, step B7b): what `oso.app` and `oso.app.new`
//! hold while a CEF build is installed, tried and kept or rolled back. It names the state, the
//! version, the app's path and the identity (device and inode) of each bundle's main executable,
//! so that a note left by another bundle, or one that `just install` has since replaced, is
//! told apart and ignored. It is written whole to a new name and renamed over the old, under
//! `browser/install.lock`.
//!
//! Must not depend on: `list`, `fetch`, `unpack`, `sign` or `install`.
//!
//! The note is never trusted to say what is signed: staging signs only what came from a tarball
//! checked against the list fetched afresh. A forged note can at most ask for a swap of
//! `oso.app.new`, which must first be signed as this app is.

use std::fs;
use std::io::{self, Read as _};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

/// The note's name in `browser/`.
const NAME: &str = "install";
/// Its lock's name in `browser/`.
const LOCK: &str = "install.lock";
/// The most read of a note.
const LIMIT: u64 = 8 << 10;

/// Where an install stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    /// `oso.app.new` holds the version, signed and checked, not swapped in.
    Staged,
    /// `oso.app` holds it since a restart swapped it in; CEF has not started from it yet.
    Swapped,
    /// Its first `CefInitialize` is under way, or ended the process.
    Trying,
    /// It started; `oso.app.new` holds the build before, for one rollback.
    Kept,
    /// The person asked to roll back from it; the next restart swaps `oso.app.new` in.
    Back,
    /// `oso.app.new` holds a build rolled back from, to be removed.
    Discard,
}

impl State {
    fn word(self) -> &'static str {
        match self {
            Self::Staged => "staged",
            Self::Swapped => "swapped",
            Self::Trying => "trying",
            Self::Kept => "ok",
            Self::Back => "back",
            Self::Discard => "discard",
        }
    }

    fn of(word: &str) -> Option<Self> {
        [
            Self::Staged,
            Self::Swapped,
            Self::Trying,
            Self::Kept,
            Self::Back,
            Self::Discard,
        ]
        .into_iter()
        .find(|s| s.word() == word)
    }
}

/// A file's device and inode.
pub type Identity = (u64, u64);

/// The note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Note {
    pub(super) state: State,
    pub(super) version: String,
    /// The bundle, `…/oso.app`.
    pub(super) app: PathBuf,
    /// The identity of `app`'s main executable.
    pub(super) at_app: Identity,
    /// The identity of `app.new`'s main executable.
    pub(super) at_new: Identity,
    /// While `trying`, the process trying it, by its id: another process that finds `trying`
    /// knows that one ended before the trial was settled (ADR 0212). `None` in a note an older
    /// oso wrote.
    pub(super) by: Option<u32>,
}

impl Note {
    fn text(&self) -> String {
        let by = self
            .by
            .map_or_else(String::new, |pid| format!("by {pid}\n"));
        format!(
            "{}\n{}\n{}\n{} {}\n{} {}\n{by}",
            self.state.word(),
            self.version,
            self.app.display(),
            self.at_app.0,
            self.at_app.1,
            self.at_new.0,
            self.at_new.1
        )
    }

    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let state = State::of(lines.next()?)?;
        let version = lines.next()?.to_owned();
        let app = PathBuf::from(lines.next()?);
        let mut identity = || -> Option<Identity> {
            let (dev, ino) = lines.next()?.split_once(' ')?;
            Some((dev.parse().ok()?, ino.parse().ok()?))
        };
        let (at_app, at_new) = (identity()?, identity()?);
        let by = match lines.next() {
            None => None,
            Some(line) => Some(line.strip_prefix("by ")?.parse().ok()?),
        };
        (lines.next().is_none() && app.is_absolute() && !version.contains(' ')).then_some(Self {
            state,
            version,
            app,
            at_app,
            at_new,
            by,
        })
    }

    /// The same note, `trying` by this process.
    pub(super) fn tried_here(&self) -> Self {
        Self {
            state: State::Trying,
            by: Some(std::process::id()),
            ..self.clone()
        }
    }

    /// Whether the note is `trying` by this process.
    pub(super) fn trying_here(&self) -> bool {
        self.state == State::Trying && self.by == Some(std::process::id())
    }

    /// The same note in `state`.
    pub(super) fn now(&self, state: State) -> Self {
        Self {
            state,
            by: None,
            ..self.clone()
        }
    }

    /// The same note once `oso.app` and `oso.app.new` swapped, in `state`.
    pub(super) fn swapped(&self, state: State) -> Self {
        Self {
            state,
            at_app: self.at_new,
            at_new: self.at_app,
            by: None,
            ..self.clone()
        }
    }

    /// Whether the bundles at `app` and its `.new` are still those the note names.
    pub(super) fn holds(&self, app: &Path) -> bool {
        self.app == app
            && identity(app) == Some(self.at_app)
            && (self.state == State::Discard || identity(&new_of(app)) == Some(self.at_new))
    }
}

/// `oso.app.new` beside `app`.
pub(super) fn new_of(app: &Path) -> PathBuf {
    let mut name = app.as_os_str().to_owned();
    name.push(".new");
    PathBuf::from(name)
}

/// The identity of the bundle `app`'s main executable, not following a link.
pub(super) fn identity(app: &Path) -> Option<Identity> {
    fs::symlink_metadata(app.join("Contents/MacOS/oso"))
        .ok()
        .filter(fs::Metadata::is_file)
        .map(|m| (m.dev(), m.ino()))
}

/// The identity of this process's own executable, read now. A swap moves another file to the
/// path this process came from, so the host reads it once, at start, and keeps it.
#[must_use]
pub fn own_identity() -> Option<Identity> {
    let exe = std::env::current_exe().ok()?;
    fs::metadata(exe).ok().map(|m| (m.dev(), m.ino()))
}

/// `browser/install.lock`, held while the note changes.
pub(super) struct Lock(#[expect(dead_code, reason = "held for its lock")] fs::File);

/// As [`lock`], but `None` if another holds it past a brief try, for oso's exit, which must not
/// wait.
pub(super) fn try_lock(browser: &Path) -> io::Result<Option<Lock>> {
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(browser.join(LOCK))?;
    Ok(crate::fetching::try_lock_briefly(&file)?.then_some(Lock(file)))
}

/// Waits for the note's lock in `browser`.
pub(super) fn lock(browser: &Path) -> io::Result<Lock> {
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(browser.join(LOCK))?;
    file.lock()?;
    Ok(Lock(file))
}

/// The note in `browser`, if there is one that reads; one that does not read is none.
pub(super) fn read(browser: &Path) -> io::Result<Option<Note>> {
    let file = match fs::File::open(browser.join(NAME)) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut text = String::new();
    file.take(LIMIT).read_to_string(&mut text)?;
    Ok(Note::parse(&text))
}

/// Writes `note` in `browser`, whole, replacing the one there.
pub(super) fn write(browser: &Path, note: &Note) -> io::Result<()> {
    let fresh = browser.join(format!("{NAME}.writing"));
    let _ = fs::remove_file(&fresh);
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&fresh)?;
    io::Write::write_all(&mut file, note.text().as_bytes())?;
    file.sync_all()?;
    fs::rename(&fresh, browser.join(NAME))
}

/// Removes the note in `browser`.
pub(super) fn remove(browser: &Path) -> io::Result<()> {
    match fs::remove_file(browser.join(NAME)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Note, State, new_of};

    fn note(state: State) -> Note {
        Note {
            state,
            version: "158.0.6+g23f1736+chromium-158.0.8127.89".to_owned(),
            app: PathBuf::from("/Users/x/Applications/oso.app"),
            at_app: (1, 2),
            at_new: (1, 3),
            by: None,
        }
    }

    #[test]
    fn a_note_reads_back_and_a_broken_one_does_not() {
        for state in [
            State::Staged,
            State::Swapped,
            State::Trying,
            State::Kept,
            State::Back,
            State::Discard,
        ] {
            let note = note(state);
            assert_eq!(Note::parse(&note.text()), Some(note));
        }
        let text = note(State::Kept).text();
        assert_eq!(Note::parse(&text.replace("ok", "maybe")), None);
        assert_eq!(Note::parse(&format!("{text}more\n")), None);
        assert_eq!(Note::parse(&text.replace("/Users", "Users")), None);
        assert_eq!(Note::parse(""), None);
        // The process trying it, on a line of its own, which only `trying` has.
        let tried = note(State::Swapped).tried_here();
        assert!(tried.trying_here());
        assert_eq!(Note::parse(&tried.text()), Some(tried.clone()));
        assert!(
            tried
                .text()
                .ends_with(&format!("by {}\n", std::process::id()))
        );
        assert_eq!(tried.now(State::Kept).by, None);
        assert_eq!(tried.swapped(State::Discard).by, None);
        let base = note(State::Trying).text();
        assert_eq!(Note::parse(&format!("{base}by x\n")), None);
        assert_eq!(Note::parse(&format!("{base}pid 5\n")), None);
        assert_eq!(Note::parse(&format!("{base}by 5\nby 6\n")), None);
    }

    #[test]
    fn a_swap_exchanges_the_identities() {
        let swapped = note(State::Staged).swapped(State::Swapped);
        assert_eq!((swapped.at_app, swapped.at_new), ((1, 3), (1, 2)));
        assert_eq!(swapped.state, State::Swapped);
        assert_eq!(
            new_of(Path::new("/a/oso.app")),
            PathBuf::from("/a/oso.app.new")
        );
    }
}
