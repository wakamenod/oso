//! What a preview's drawing has come to (ADR 0360, step 5): its picture, one that is on its way,
//! and why the last drawing failed.
//!
//! Must not depend on: the editor, a decoder, or who draws: it is told that a drawing began, and
//! what it gave.
//!
//! - The old picture stays until the new one is decoded, so that nothing blinks between them. It is
//!   shown as old once drawing has lasted [`OLD_AFTER`].
//! - One of the code before the last change on disk is old too, and stays until it is drawn again.
//! - A SwiftUI picture of the edited file built alone is [`Check::Being`] checked until the whole build's
//!   comes (step 6c). If that build fails, it stays beside the reason, as an old one, and one that is not
//!   decoded by then still comes.
//! - Each picture is a file of its own, never written again, and has an owner of its own among the
//!   inline images: so one can be forgotten without the other.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// How long a drawing lasts before the picture it replaces shows as old.
pub(super) const OLD_AFTER: Duration = Duration::from_millis(300);

/// The owners of previews' pictures among the inline images, past any buffer's.
const OWNERS: u64 = 1 << 40;

/// A preview, as its file names it: its name, and how many of that name come before it.
pub(super) type Key = (String, usize);

/// Where a preview is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum On {
    /// SwiftUI's usual way, and Compose's only one.
    #[default]
    Mac,
    /// oso's own simulator.
    IPhone,
}

/// How a preview is drawn: each way needs a drawing of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct As {
    pub(super) on: On,
    /// With the largest text size that iOS has, and not the usual one. On the Mac a text ignores it.
    pub(super) large: bool,
    /// Which of the models that the person picked, if they did.
    pub(super) model: Option<usize>,
    /// In landscape, which only an iPad is.
    pub(super) wide: bool,
}

impl As {
    pub(super) const MAC: Self = Self {
        on: On::Mac,
        large: false,
        model: None,
        wide: false,
    };
}

/// A preview as it is drawn there: each has pictures of its own.
pub(super) type Id = (As, Key);

/// What a drawing tells before it has ended.
#[cfg_attr(
    not(target_os = "macos"),
    expect(dead_code, reason = "SwiftUI is drawn on macOS")
)]
#[derive(Debug)]
pub(super) enum Tells {
    /// The picture of the edited file built alone, still to be checked.
    Quick(PathBuf, Arc<Folder>),
    /// Whether it waits for the simulator, which turns on.
    Waits(bool),
}

/// What a drawing gave of a preview that no text of the project names, by its name if it has one.
pub(super) type Rest = (Option<String>, Drawn);

/// The folder one drawing wrote its pictures in, removed once none of them is held; and which of them were taken
/// while the view was still changing.
#[derive(Debug)]
pub(super) struct Folder(pub(super) PathBuf, Mutex<Vec<PathBuf>>);

impl Folder {
    #[cfg(any(unix, test))]
    pub(super) const fn new(path: PathBuf) -> Self {
        Self(path, Mutex::new(Vec::new()))
    }

    /// Notes which pictures of the one at `picture` were still changing, as the drawing program says with a file
    /// beside each. Not for the UI thread.
    #[cfg(target_os = "macos")]
    pub(super) fn note_changing(&self, picture: &Path) {
        let all = [Kind::default()].into_iter().chain(Kind::OTHERS);
        let changing = all.map(|kind| kind.file(picture)).filter(|file| {
            let mut mark = file.clone().into_os_string();
            mark.push(".moving");
            Path::new(&mark).exists()
        });
        let mut known = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        known.extend(changing);
    }

    fn was_changing(&self, file: &Path) -> bool {
        let known = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        known.iter().any(|known| known == file)
    }
}

impl PartialEq for Folder {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for Folder {}

impl Drop for Folder {
    fn drop(&mut self) {
        let path = std::mem::take(&mut self.0);
        // On a thread, as the UI thread lets go of pictures. What is left goes at oso's exit.
        let _ = (thread::Builder::new().name("oso-preview-remove".into())).spawn(move || {
            let _ = std::fs::remove_dir_all(path);
        });
    }
}

/// What a drawing gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) enum Drawn {
    /// A picture, in a file no other drawing wrote.
    #[cfg_attr(
        not(any(unix, test)),
        expect(dead_code, reason = "nothing is drawn there")
    )]
    Picture(PathBuf),
    /// Why there is none.
    Failed(String),
}

/// What a drawing came to.
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(unix), expect(dead_code, reason = "nothing is drawn there"))]
pub(super) enum Ended {
    Stopped,
    /// Why there is no picture of any.
    Failed(String),
    /// Why there is none with this scheme, where another may give one.
    #[cfg_attr(
        all(unix, not(target_os = "macos")),
        expect(dead_code, reason = "SwiftUI is drawn on macOS")
    )]
    OtherScheme(String),
    /// The scheme does not build for what was asked.
    #[cfg_attr(
        all(unix, not(target_os = "macos")),
        expect(dead_code, reason = "SwiftUI is drawn on macOS")
    )]
    NotFor(On),
    /// The person's word is needed first, to make this simulator.
    #[cfg(target_os = "macos")]
    Asks(crate::app::device::simctl::own_set::Model),
    /// Each preview's, and what else the drawing gave: the previews of an annotation that oso cannot
    /// read, by their names.
    Drew(Vec<(Key, Drawn)>, Vec<Rest>),
    /// The picture that was being checked is right.
    #[cfg_attr(
        all(unix, not(target_os = "macos")),
        expect(dead_code, reason = "SwiftUI is drawn on macOS")
    )]
    Same(Key),
}

/// How sure a picture is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Check {
    #[default]
    Right,
    /// The whole build runs, and says.
    Being,
    /// It was ended before it said.
    Not,
    /// It failed.
    Failed,
}

/// What is said where there is no picture and no reason.
pub(super) const NO_PICTURE: &str = "The drawing gave no picture.";

/// What `draws` came to, with the folder it made. If it panics, that is a failed drawing: oso draws one
/// at a time, and would wait for the end of one it never hears of.
#[cfg(unix)]
pub(super) fn fallen_too(
    draws: impl FnOnce(&mut Option<Arc<Folder>>) -> Ended,
) -> (Ended, Option<Arc<Folder>>) {
    let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut folder = None;
        (draws(&mut folder), folder)
    }));
    drawn.unwrap_or_else(|_| {
        log::error!("the thread of a preview's drawing panicked");
        (Ended::Failed(NO_PICTURE.into()), None)
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Picture {
    pub(super) path: PathBuf,
    pub(super) owner: u64,
    /// Held for as long as the picture is.
    pub(super) folder: Option<Arc<Folder>>,
    check: Check,
    /// Which one shows.
    pub(super) kind: Kind,
    /// Those that could not be read.
    pub(super) missing: Vec<Kind>,
}

/// Which of the pictures that one start of the SwiftUI drawing program gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Kind {
    pub(super) dark: bool,
    /// The whole screen, and not the view alone.
    pub(super) whole: bool,
}

impl Kind {
    /// Those beside the light view alone, as the drawing program gets their files.
    #[cfg(target_os = "macos")]
    pub(super) const OTHERS: [Self; 3] = [
        Self::new(false, true),
        Self::new(true, false),
        Self::new(true, true),
    ];

    pub(super) const fn new(dark: bool, whole: bool) -> Self {
        Self { dark, whole }
    }

    /// Its file, where the light view alone is at `path`.
    pub(super) fn file(self, path: &Path) -> PathBuf {
        match (self.dark, self.whole) {
            (false, false) => path.to_owned(),
            (false, true) => path.with_extension("whole.png"),
            (true, false) => path.with_extension("dark.png"),
            (true, true) => path.with_extension("dark.whole.png"),
        }
    }
}

impl Picture {
    /// The one that is `wanted`, or the nearest to it that may be there: the look counts before the size.
    pub(super) fn nearest(&self, wanted: Kind) -> Kind {
        [
            wanted,
            Kind::new(wanted.dark, false),
            Kind::new(false, wanted.whole),
        ]
        .into_iter()
        .find(|kind| !self.missing.contains(kind))
        .unwrap_or_default()
    }

    /// The file of the one that is `wanted`, or of the nearest.
    pub(super) fn file(&self, wanted: Kind) -> PathBuf {
        self.nearest(wanted).file(&self.path)
    }

    /// The file that shows.
    pub(super) fn seen(&self) -> PathBuf {
        self.kind.file(&self.path)
    }

    /// Whether the one that shows was taken while the view was still changing.
    pub(super) fn was_changing(&self) -> bool {
        let folder = self.folder.as_ref();
        folder.is_some_and(|folder| folder.was_changing(&self.seen()))
    }
}

/// What the window shows below the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shows<'a> {
    /// It was never drawn.
    Nothing,
    /// Its first picture is on its way.
    Drawing,
    /// The same, and the simulator starts for it.
    Starting,
    Picture,
    /// Its picture, of the edited file alone, while the whole build runs.
    Checking,
    /// Such a one, whose whole build was ended.
    Unchecked,
    /// Its picture, of the code before, while the new one is drawn.
    Old,
    /// Its picture, of the code before, and nothing draws it again by itself.
    Stale,
    /// Why there is none, or one that the whole build did not give.
    Failed(&'a str),
}

#[derive(Default)]
pub(super) struct Drawing {
    shown: Option<Picture>,
    coming: Option<Picture>,
    failed: Option<String>,
    /// Since when it is drawn.
    since: Option<Instant>,
    /// Which state of the files on disk it is of, by its number.
    of: Option<u64>,
    /// Its picture was shown as an old one.
    faded: bool,
    /// Its drawing waits for the simulator to start.
    starts: bool,
}

/// What a drawing is looked at with: the time, the number of the state of the files on disk, and
/// whether it is about to be drawn.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub(super) now: Instant,
    pub(super) disk: u64,
    pub(super) wanted: bool,
}

impl Drawing {
    pub(super) fn shown(&self) -> Option<&Picture> {
        let shows = |shown: &&Picture| self.failed.is_none() || shown.check == Check::Failed;
        self.shown.as_ref().filter(shows)
    }

    pub(super) const fn coming(&self) -> Option<&Picture> {
        self.coming.as_ref()
    }

    /// The picture on its way, else the one there is, to be turned to another of its kinds.
    pub(super) const fn turned(&mut self) -> Option<&mut Picture> {
        match &mut self.coming {
            Some(coming) => Some(coming),
            None => self.shown.as_mut(),
        }
    }

    pub(super) fn shows(&self, look: Look) -> Shows<'_> {
        let drawn = look.wanted || self.since.is_some();
        let long = |since| look.now.duration_since(since) >= OLD_AFTER;
        match (&self.failed, &self.shown) {
            (Some(why), _) => Shows::Failed(why),
            (None, None) if self.since.is_some() && self.starts => Shows::Starting,
            (None, None) if drawn => Shows::Drawing,
            (None, None) => Shows::Nothing,
            (None, Some(shown))
                if shown.check == Check::Being && self.since.is_some() && self.is_of(look.disk) =>
            {
                Shows::Checking
            }
            // One that was old already does not look new for a moment.
            (None, Some(_)) if self.since.is_some_and(long) || (drawn && self.faded) => Shows::Old,
            (None, Some(shown)) if drawn || self.is_of(look.disk) => match shown.check {
                Check::Not => Shows::Unchecked,
                _ => Shows::Picture,
            },
            (None, Some(_)) => Shows::Stale,
        }
    }

    /// Whether its drawing waits for the simulator.
    pub(super) const fn waits(&mut self, waits: bool) {
        self.starts = waits;
    }

    /// Notes how it shows.
    pub(super) fn note(&mut self, look: Look) {
        self.faded = matches!(self.shows(look), Shows::Old | Shows::Stale);
    }

    /// Whether it was drawn, or is, of the state `disk` of the files.
    pub(super) fn is_of(&self, disk: u64) -> bool {
        self.of == Some(disk)
    }

    /// Its drawing ended with nothing to show: what it had stays.
    pub(super) fn stopped(&mut self) {
        // One that is not decoded yet still comes.
        if let Some(coming) = being(&mut self.coming) {
            coming.check = Check::Not;
            return;
        }
        self.since = None;
        match being(&mut self.shown) {
            Some(shown) => shown.check = Check::Not,
            None => self.of = None,
        }
    }

    /// The whole build gave the picture that was being checked. Gives back what goes, if there is none.
    pub(super) fn is_right(&mut self) -> [Option<Picture>; 2] {
        if let Some(coming) = being(&mut self.coming) {
            coming.check = Check::Right;
            return [None, None];
        }
        let Some(shown) = being(&mut self.shown) else {
            return self.failed(NO_PICTURE.into());
        };
        shown.check = Check::Right;
        self.since = None;
        [None, None]
    }

    /// Its new picture cannot be read: that is its failure, but for one that is not the whole build's.
    pub(super) fn unreadable(&mut self) -> [Option<Picture>; 2] {
        match self.coming.as_ref().map(|coming| coming.check) {
            // The reason of one whose build failed stands without it.
            Some(Check::Being | Check::Failed) => {}
            Some(Check::Not) => {
                self.since = None;
                self.of = None;
            }
            _ => return self.failed(NO_PICTURE.into()),
        }
        [None, self.coming.take()]
    }

    /// When its picture begins to show as old, if it does not yet.
    pub(super) fn old_at(&self, now: Instant) -> Option<Instant> {
        self.shown()?;
        Some(self.since? + OLD_AFTER).filter(|at| *at > now)
    }

    /// Its new picture is decoded: it takes the old one's place, which is given back.
    pub(super) fn arrived(&mut self) -> Option<Picture> {
        let coming = self.coming.take()?;
        match coming.check {
            Check::Being => self.failed = None,
            // It comes beside the reason. What is drawn since then goes on.
            Check::Failed => {}
            Check::Right | Check::Not => {
                self.since = None;
                self.failed = None;
            }
        }
        self.faded = false;
        self.shown.replace(coming)
    }

    /// It has no picture, because of `why`. The pictures it had are given back, but for one that was being
    /// checked: that stays beside the reason, or comes there once it is decoded.
    pub(super) fn failed(&mut self, why: String) -> [Option<Picture>; 2] {
        self.since = None;
        self.failed = Some(why);
        if let Some(coming) = being(&mut self.coming) {
            coming.check = Check::Failed;
            return [self.shown.take(), None];
        }
        let stays = being(&mut self.shown).map(|shown| shown.check = Check::Failed);
        let gone = self.shown.take_if(|_| stays.is_none());
        [gone, self.coming.take()]
    }
}

/// `picture` if it is being checked.
fn being(picture: &mut Option<Picture>) -> Option<&mut Picture> {
    picture
        .as_mut()
        .filter(|picture| picture.check == Check::Being)
}

/// The drawings of a file's previews.
#[derive(Default)]
pub(super) struct Drawings {
    of: HashMap<Id, Drawing>,
    next: u64,
}

impl Drawings {
    pub(super) fn get(&self, key: &Id) -> Option<&Drawing> {
        self.of.get(key)
    }

    pub(super) fn get_mut(&mut self, key: &Id) -> Option<&mut Drawing> {
        self.of.get_mut(key)
    }

    /// The drawing of `key` began, of the state `disk` of the files.
    pub(super) fn began(&mut self, key: Id, now: Instant, disk: u64) {
        let drawing = self.of.entry(key).or_default();
        drawing.since = Some(now);
        drawing.of = Some(disk);
        drawing.starts = false;
    }

    /// The drawing of `key` gave `drawn`, in `folder`. Returns the picture to read, and those to
    /// forget.
    pub(super) fn drew(
        &mut self,
        key: Id,
        drawn: Drawn,
        folder: Option<Arc<Folder>>,
    ) -> (Option<Picture>, Vec<Picture>) {
        match drawn {
            Drawn::Failed(why) => {
                let gone = self.of.entry(key).or_default().failed(why);
                (None, gone.into_iter().flatten().collect())
            }
            Drawn::Picture(path) => {
                let (picture, before) = self.comes(key, path, (folder, Check::Right));
                (Some(picture), before)
            }
        }
    }

    /// The drawing of `key` goes on, and gave a picture that is still to be checked. `None` if it is not
    /// drawn any more, as in a list made anew.
    pub(super) fn checks(
        &mut self,
        key: Id,
        path: PathBuf,
        folder: Arc<Folder>,
    ) -> Option<(Picture, Vec<Picture>)> {
        self.of
            .get(&key)
            .filter(|drawing| drawing.since.is_some())?;
        Some(self.comes(key, path, (Some(folder), Check::Being)))
    }

    fn comes(
        &mut self,
        key: Id,
        path: PathBuf,
        (folder, check): (Option<Arc<Folder>>, Check),
    ) -> (Picture, Vec<Picture>) {
        let owner = OWNERS + self.next;
        self.next += 1;
        let picture = Picture {
            path,
            owner,
            folder,
            check,
            kind: Kind::default(),
            missing: Vec::new(),
        };
        let drawing = self.of.entry(key).or_default();
        let before = drawing.coming.replace(picture.clone());
        (picture, before.into_iter().collect())
    }

    /// Every picture it holds, which it lets go of.
    pub(super) fn clear(&mut self) -> Vec<Picture> {
        (self.of.drain())
            .flat_map(|(_, drawing)| [drawing.shown, drawing.coming])
            .flatten()
            .collect()
    }
}

#[cfg(test)]
mod tests;
