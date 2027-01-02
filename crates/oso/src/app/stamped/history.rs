//! The choices of a history with their stamps, the newest first, and its last clear.
//!
//! Must not depend on: threads, the UI or the disk; `file` reads and writes it.
//!
//! - A stamp is in milliseconds since the epoch, but always later than every one this instance
//!   knows, whatever the clock does meanwhile, so that two choices are never at once here.
//! - What was chosen up to the last clear is not in it, whichever instance chose it.
//! - A choice is in it once, by its group, text and stamp, or where its store keeps no repeats
//!   by its group and text, at its latest stamp; at most as many a group, and as many
//!   groups, as its store's bounds say, those chosen in most recently.

use std::cmp::Reverse;
use std::collections::HashSet;

use super::Entry;

/// The latest stamp there may be: the end of the year 9999. A file's later one is corrupt.
pub(in crate::app) const MAX_STAMP: u64 = 253_402_300_799_999;

/// What tells `entry` from another of its group and text: its stamp, where repeats stay.
fn stamp_of<E: Entry>(entry: &E) -> u64 {
    if E::STORE.repeats { entry.at() } else { 0 }
}

/// The choices, the newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct History<E> {
    pub(in crate::app) entries: Vec<E>,
    /// What was chosen up to then is gone.
    pub(in crate::app) cleared: u64,
    /// The newest stamp given here.
    pub(in crate::app) last: u64,
}

impl<E> Default for History<E> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            cleared: 0,
            last: 0,
        }
    }
}

impl<E: Entry> History<E> {
    /// What was chosen up to then is gone.
    pub(in crate::app) fn cleared(&self) -> u64 {
        self.cleared
    }

    pub(in crate::app) fn len(&self) -> usize {
        self.entries.len()
    }

    /// A stamp for `now`, later than every one known.
    fn stamp(&mut self, now: u64) -> u64 {
        let known = (self.entries.first())
            .map_or(0, Entry::at)
            .max(self.cleared)
            .max(self.last);
        self.last = now.max(known.saturating_add(1)).min(MAX_STAMP);
        self.last
    }

    /// Notes that the person chose `text` in `group` at `now`.
    pub(in crate::app) fn note(&mut self, group: &str, text: &str, now: u64) {
        let at = self.stamp(now);
        self.entries.insert(0, E::new(group, text, at));
        self.settle();
    }

    /// Takes every choice out, as of `now`, and gives how many there were.
    pub(in crate::app) fn clear(&mut self, now: u64) -> usize {
        self.cleared = self.stamp(now);
        std::mem::take(&mut self.entries).len()
    }

    /// Takes in what another instance, or the file, has.
    pub(in crate::app) fn merge(&mut self, other: &Self) {
        self.cleared = self.cleared.max(other.cleared);
        self.last = self.last.max(other.last);
        self.entries.extend(other.entries.iter().cloned());
        self.settle();
    }

    /// Clears what `other` has too, whatever its stamps.
    pub(in crate::app) fn clear_all_of(&mut self, other: &Self) {
        let newest = other.entries.first().map_or(0, Entry::at);
        self.cleared = self.cleared.max(other.cleared).max(newest);
        self.settle();
    }

    /// Sorts the choices and drops those that may not stay, as the module says.
    pub(in crate::app) fn settle(&mut self) {
        let cleared = self.cleared;
        (self.entries).retain(|entry| entry.at() > cleared && entry.kept());
        // Stable: of two at once, the one first here stays first.
        self.entries.sort_by_key(|entry| Reverse(entry.at()));
        let mut seen = HashSet::new();
        (self.entries)
            .retain(|entry| seen.insert(E::new(entry.group(), entry.text(), stamp_of(entry))));
        // Groups in the order they were last chosen in, each with its count so far.
        let (length, most) = E::STORE.bounds;
        let mut groups: Vec<(Box<str>, usize)> = Vec::new();
        self.entries.retain(|entry| {
            if let Some((_, count)) =
                (groups.iter_mut()).find(|(group, _)| **group == *entry.group())
            {
                *count += 1;
                return *count <= length;
            }
            let room = groups.len() < most;
            if room {
                groups.push((entry.group().into(), 1));
            }
            room
        });
    }

    /// Each group's texts, the newest first, the group chosen in most recently first.
    pub(in crate::app) fn by_group(&self) -> Vec<(Box<str>, Vec<Box<str>>)> {
        let mut groups: Vec<(Box<str>, Vec<Box<str>>)> = Vec::new();
        for entry in &self.entries {
            match (groups.iter_mut()).find(|(group, _)| **group == *entry.group()) {
                Some((_, texts)) => texts.push(entry.text().into()),
                None => groups.push((entry.group().into(), vec![entry.text().into()])),
            }
        }
        groups
    }
}
