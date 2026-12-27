//! What a preview's drawing has come to (ADR 0360, step 5): its picture, one that is on its way,
//! and why the last drawing failed.
//!
//! Must not depend on: the editor, a decoder, or who draws: it is told that a drawing began, and
//! what it gave.
//!
//! - The old picture stays until the new one is decoded, so that nothing blinks between them. It is
//!   shown as old once drawing has lasted [`OLD_AFTER`].
//! - One of the code before the last change on disk is old too, and stays until it is drawn again.
//! - Each picture is a file of its own, never written again, and has an owner of its own among the
//!   inline images: so one can be forgotten without the other.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// How long a drawing lasts before the picture it replaces shows as old.
pub(super) const OLD_AFTER: Duration = Duration::from_millis(300);

/// The owners of previews' pictures among the inline images, past any buffer's.
const OWNERS: u64 = 1 << 40;

/// A preview, as its file names it: its name, and how many of that name come before it.
pub(super) type Key = (String, usize);

/// The folder one drawing wrote its pictures in, removed once none of them is held.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Folder(pub(super) PathBuf);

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
#[derive(Debug, PartialEq, Eq)]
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
    Drew(Vec<(Key, Drawn)>),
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
}

/// What the window shows below the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shows<'a> {
    /// It was never drawn.
    Nothing,
    /// Its first picture is on its way.
    Drawing,
    Picture,
    /// Its picture, of the code before, while the new one is drawn.
    Old,
    /// Its picture, of the code before, and nothing draws it again by itself.
    Stale,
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
        self.shown.as_ref().filter(|_| self.failed.is_none())
    }

    pub(super) const fn coming(&self) -> Option<&Picture> {
        self.coming.as_ref()
    }

    pub(super) fn shows(&self, look: Look) -> Shows<'_> {
        let drawn = look.wanted || self.since.is_some();
        let long = |since| look.now.duration_since(since) >= OLD_AFTER;
        match (&self.failed, &self.shown) {
            (Some(why), _) => Shows::Failed(why),
            (None, None) if drawn => Shows::Drawing,
            (None, None) => Shows::Nothing,
            // One that was old already does not look new for a moment.
            (None, Some(_)) if self.since.is_some_and(long) || (drawn && self.faded) => Shows::Old,
            (None, Some(_)) if drawn || self.is_of(look.disk) => Shows::Picture,
            (None, Some(_)) => Shows::Stale,
        }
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
        self.since = None;
        self.of = None;
    }

    /// When its picture begins to show as old, if it does not yet.
    pub(super) fn old_at(&self, now: Instant) -> Option<Instant> {
        self.shown()?;
        Some(self.since? + OLD_AFTER).filter(|at| *at > now)
    }

    /// Its new picture is decoded: it takes the old one's place, which is given back.
    pub(super) fn arrived(&mut self) -> Option<Picture> {
        let coming = self.coming.take()?;
        self.since = None;
        self.failed = None;
        self.faded = false;
        self.shown.replace(coming)
    }

    /// It has no picture, because of `why`. The pictures it had are given back.
    pub(super) fn failed(&mut self, why: String) -> [Option<Picture>; 2] {
        self.since = None;
        self.failed = Some(why);
        [self.shown.take(), self.coming.take()]
    }
}

/// The drawings of a file's previews.
#[derive(Default)]
pub(super) struct Drawings {
    of: HashMap<Key, Drawing>,
    next: u64,
}

impl Drawings {
    pub(super) fn get(&self, key: &Key) -> Option<&Drawing> {
        self.of.get(key)
    }

    pub(super) fn get_mut(&mut self, key: &Key) -> Option<&mut Drawing> {
        self.of.get_mut(key)
    }

    /// The drawing of `key` began, of the state `disk` of the files.
    pub(super) fn began(&mut self, key: Key, now: Instant, disk: u64) {
        let drawing = self.of.entry(key).or_default();
        drawing.since = Some(now);
        drawing.of = Some(disk);
    }

    /// The drawing of `key` gave `drawn`, in `folder`. Returns the picture to read, and those to
    /// forget.
    pub(super) fn drew(
        &mut self,
        key: Key,
        drawn: Drawn,
        folder: Option<Arc<Folder>>,
    ) -> (Option<Picture>, Vec<Picture>) {
        let drawing = self.of.entry(key).or_default();
        match drawn {
            Drawn::Failed(why) => (None, drawing.failed(why).into_iter().flatten().collect()),
            Drawn::Picture(path) => {
                let owner = OWNERS + self.next;
                self.next += 1;
                let picture = Picture {
                    path,
                    owner,
                    folder,
                };
                let before = drawing.coming.replace(picture.clone());
                (Some(picture), before.into_iter().collect())
            }
        }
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
mod tests {
    use super::{
        Arc, Drawings, Drawn, Duration, Folder, Instant, Key, Look, OLD_AFTER, Shows, thread,
    };
    use crate::saver::tests::Scratch;

    fn key() -> Key {
        ("Card".into(), 0)
    }

    /// A look at the first state of the files, with nothing about to be drawn.
    const fn at(now: Instant) -> Look {
        Look {
            now,
            disk: 0,
            wanted: false,
        }
    }

    #[test]
    fn the_old_picture_stays_until_the_new_one_is_decoded_and_is_old_after_a_while() {
        let (mut all, now) = (Drawings::default(), Instant::now());
        all.began(key(), now, 0);
        assert_eq!(all.get(&key()).unwrap().shows(at(now)), Shows::Drawing);
        let (first, _) = all.drew(key(), Drawn::Picture("1.png".into()), None);
        assert_eq!(all.get(&key()).unwrap().shows(at(now)), Shows::Drawing);
        let drawing = all.get_mut(&key()).unwrap();
        assert_eq!(drawing.arrived(), None);
        assert_eq!(drawing.shows(at(now + OLD_AFTER)), Shows::Picture);
        assert_eq!(drawing.old_at(now), None);
        all.began(key(), now, 0);
        let drawing = all.get(&key()).unwrap();
        assert_eq!(drawing.old_at(now), Some(now + OLD_AFTER));
        let soon = now + OLD_AFTER - Duration::from_millis(1);
        assert_eq!(drawing.shows(at(soon)), Shows::Picture, "a quick one");
        assert_eq!(drawing.shows(at(now + OLD_AFTER)), Shows::Old);
        assert_eq!(drawing.old_at(now + OLD_AFTER), None);
        let (second, gone) = all.drew(key(), Drawn::Picture("2.png".into()), None);
        assert!(gone.is_empty());
        assert_ne!(first.as_ref().unwrap().owner, second.unwrap().owner);
        let drawing = all.get_mut(&key()).unwrap();
        assert_eq!(
            drawing.shows(at(now + OLD_AFTER)),
            Shows::Old,
            "not decoded"
        );
        assert_eq!(drawing.arrived(), first);
        assert_eq!(drawing.shows(at(now + OLD_AFTER)), Shows::Picture);
    }

    #[test]
    fn a_failure_takes_the_pictures_place_until_the_next_picture() {
        let (mut all, now) = (Drawings::default(), Instant::now());
        all.drew(key(), Drawn::Picture("1.png".into()), None);
        all.get_mut(&key()).unwrap().arrived();
        all.drew(key(), Drawn::Picture("2.png".into()), None);
        let (_, gone) = all.drew(key(), Drawn::Failed("no".into()), None);
        assert_eq!(gone.len(), 2);
        let drawing = all.get(&key()).unwrap();
        assert_eq!(drawing.shows(at(now)), Shows::Failed("no"));
        assert_eq!((drawing.shown(), drawing.coming()), (None, None));
        // It stays while the next is drawn, and goes once that is decoded.
        all.began(key(), now, 0);
        all.drew(key(), Drawn::Picture("3.png".into()), None);
        let drawing = all.get_mut(&key()).unwrap();
        assert_eq!(drawing.shows(at(now + OLD_AFTER)), Shows::Failed("no"));
        drawing.arrived();
        assert_eq!(drawing.shows(at(now)), Shows::Picture);
        assert_eq!(all.clear().len(), 1);
    }

    #[test]
    fn one_of_the_code_before_is_old_until_it_is_drawn_again_and_never_looks_new_between() {
        let (mut all, now) = (Drawings::default(), Instant::now());
        all.began(key(), now, 0);
        all.drew(key(), Drawn::Picture("1.png".into()), None);
        let drawing = all.get_mut(&key()).unwrap();
        drawing.arrived();
        let changed = Look { disk: 1, ..at(now) };
        let wanted = Look {
            wanted: true,
            ..changed
        };
        assert!(drawing.is_of(0) && !drawing.is_of(1));
        assert_eq!(
            drawing.shows(wanted),
            Shows::Picture,
            "a save draws it at once"
        );
        assert_eq!(drawing.shows(changed), Shows::Stale);
        drawing.note(changed);
        assert_eq!(drawing.shows(wanted), Shows::Old, "g");
        all.began(key(), now, 1);
        let drawing = all.get_mut(&key()).unwrap();
        assert_eq!(drawing.shows(changed), Shows::Old, "from the start");
        // C-g: it is still the one before.
        drawing.stopped();
        assert_eq!(drawing.shows(changed), Shows::Stale);
        all.began(key(), now, 1);
        all.drew(key(), Drawn::Picture("2.png".into()), None);
        let drawing = all.get_mut(&key()).unwrap();
        drawing.arrived();
        assert_eq!(drawing.shows(changed), Shows::Picture);
    }

    #[test]
    fn a_folder_goes_once_no_picture_of_it_is_held() {
        let scratch = Scratch::new("preview-folder");
        let path = scratch.path().join("1");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("a.png"), "").unwrap();
        let folder = Arc::new(Folder(path.clone()));
        let mut all = Drawings::default();
        for (name, file) in [("a", "a.png"), ("b", "b.png")] {
            let drawn = Drawn::Picture(path.join(file));
            all.drew((name.into(), 0), drawn, Some(Arc::clone(&folder)));
        }
        drop(folder);
        all.get_mut(&("a".into(), 0)).unwrap().failed("no".into());
        assert!(path.exists());
        drop(all.clear());
        let until = Instant::now() + Duration::from_secs(10);
        while path.exists() && Instant::now() < until {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!path.exists());
    }
}
