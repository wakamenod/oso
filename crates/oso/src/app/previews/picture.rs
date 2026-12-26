//! What a preview's drawing has come to (ADR 0360, step 5): its picture, one that is on its way,
//! and why the last drawing failed.
//!
//! Must not depend on: the editor, a decoder, or who draws: it is told that a drawing began, and
//! what it gave.
//!
//! - The old picture stays until the new one is decoded, so that nothing blinks between them. It is
//!   shown as old once drawing has lasted [`OLD_AFTER`].
//! - Each picture is a file of its own, never written again, and has an owner of its own among the
//!   inline images: so one can be forgotten without the other.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long a drawing lasts before the picture it replaces shows as old.
pub(super) const OLD_AFTER: Duration = Duration::from_millis(300);

/// The owners of previews' pictures among the inline images, past any buffer's.
const OWNERS: u64 = 1 << 40;

/// A preview, as its file names it: its name, and how many of that name come before it.
pub(super) type Key = (String, usize);

/// What a drawing gave.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::app) enum Drawn {
    /// A picture, in a file no other drawing wrote.
    Picture(PathBuf),
    /// Why there is none.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Picture {
    pub(super) path: PathBuf,
    pub(super) owner: u64,
}

/// What the window shows below the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shows<'a> {
    /// It was never drawn.
    Nothing,
    /// Its first picture is on its way.
    Drawing,
    Picture,
    /// Its picture, of the code before.
    Old,
    Failed(&'a str),
}

#[derive(Default)]
pub(super) struct Drawing {
    shown: Option<Picture>,
    coming: Option<Picture>,
    failed: Option<String>,
    /// Since when it is drawn.
    since: Option<Instant>,
}

impl Drawing {
    pub(super) fn shown(&self) -> Option<&Picture> {
        self.shown.as_ref().filter(|_| self.failed.is_none())
    }

    pub(super) const fn coming(&self) -> Option<&Picture> {
        self.coming.as_ref()
    }

    pub(super) fn shows(&self, now: Instant) -> Shows<'_> {
        match (&self.failed, &self.shown, self.since) {
            (Some(why), ..) => Shows::Failed(why),
            (None, Some(_), Some(since)) if now.duration_since(since) >= OLD_AFTER => Shows::Old,
            (None, Some(_), _) => Shows::Picture,
            (None, None, Some(_)) => Shows::Drawing,
            (None, None, None) => Shows::Nothing,
        }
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

    /// The drawing of `key` began.
    pub(super) fn began(&mut self, key: Key, now: Instant) {
        self.of.entry(key).or_default().since = Some(now);
    }

    /// The drawing of `key` gave `drawn`. Returns the picture to read, and those to forget.
    pub(super) fn drew(&mut self, key: Key, drawn: Drawn) -> (Option<Picture>, Vec<Picture>) {
        let drawing = self.of.entry(key).or_default();
        match drawn {
            Drawn::Failed(why) => (None, drawing.failed(why).into_iter().flatten().collect()),
            Drawn::Picture(path) => {
                let owner = OWNERS + self.next;
                self.next += 1;
                let picture = Picture { path, owner };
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
    use super::{Drawings, Drawn, Duration, Instant, Key, OLD_AFTER, Shows};

    fn key() -> Key {
        ("Card".into(), 0)
    }

    #[test]
    fn the_old_picture_stays_until_the_new_one_is_decoded_and_is_old_after_a_while() {
        let (mut all, now) = (Drawings::default(), Instant::now());
        all.began(key(), now);
        assert_eq!(all.get(&key()).unwrap().shows(now), Shows::Drawing);
        let (first, _) = all.drew(key(), Drawn::Picture("1.png".into()));
        assert_eq!(all.get(&key()).unwrap().shows(now), Shows::Drawing);
        let drawing = all.get_mut(&key()).unwrap();
        assert_eq!(drawing.arrived(), None);
        assert_eq!(drawing.shows(now + OLD_AFTER), Shows::Picture);
        assert_eq!(drawing.old_at(now), None);
        all.began(key(), now);
        let drawing = all.get(&key()).unwrap();
        assert_eq!(drawing.old_at(now), Some(now + OLD_AFTER));
        let soon = now + OLD_AFTER - Duration::from_millis(1);
        assert_eq!(drawing.shows(soon), Shows::Picture, "a quick one");
        assert_eq!(drawing.shows(now + OLD_AFTER), Shows::Old);
        assert_eq!(drawing.old_at(now + OLD_AFTER), None);
        let (second, gone) = all.drew(key(), Drawn::Picture("2.png".into()));
        assert!(gone.is_empty());
        assert_ne!(first.as_ref().unwrap().owner, second.unwrap().owner);
        let drawing = all.get_mut(&key()).unwrap();
        assert_eq!(drawing.shows(now + OLD_AFTER), Shows::Old, "not decoded");
        assert_eq!(drawing.arrived(), first);
        assert_eq!(drawing.shows(now + OLD_AFTER), Shows::Picture);
    }

    #[test]
    fn a_failure_takes_the_pictures_place_until_the_next_picture() {
        let (mut all, now) = (Drawings::default(), Instant::now());
        all.drew(key(), Drawn::Picture("1.png".into()));
        all.get_mut(&key()).unwrap().arrived();
        all.drew(key(), Drawn::Picture("2.png".into()));
        let (_, gone) = all.drew(key(), Drawn::Failed("no".into()));
        assert_eq!(gone.len(), 2);
        let drawing = all.get(&key()).unwrap();
        assert_eq!(drawing.shows(now), Shows::Failed("no"));
        assert_eq!((drawing.shown(), drawing.coming()), (None, None));
        // It stays while the next is drawn, and goes once that is decoded.
        all.began(key(), now);
        all.drew(key(), Drawn::Picture("3.png".into()));
        let drawing = all.get_mut(&key()).unwrap();
        assert_eq!(drawing.shows(now + OLD_AFTER), Shows::Failed("no"));
        drawing.arrived();
        assert_eq!(drawing.shows(now), Shows::Picture);
        assert_eq!(all.clear().len(), 1);
    }
}
