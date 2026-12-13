//! The items the person chose from the completion popup, as the file keeps them (ADR 0295):
//! each choice its mode, its label and a stamp, the newest first, with the last clear.
//!
//! Must not depend on: threads, the UI or the disk; `file` reads and writes it.
//!
//! - A stamp is in milliseconds since the epoch, but always later than every one this instance
//!   knows, whatever the clock does meanwhile, so that two choices are never at once here.
//! - What was chosen up to the last clear is not in it, whichever instance chose it.
//! - A choice is in it once, by its mode, label and stamp; at most
//!   [`COMPLETION_HISTORY_LENGTH`] a mode and [`COMPLETION_HISTORY_MODES`] modes, those chosen
//!   in most recently.
//! - `Debug` gives counts and stamps, never a label.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fmt;

use oso_core::editor::{
    COMPLETION_HISTORY_LENGTH, COMPLETION_HISTORY_MODES, completion_label_kept,
    completion_mode_kept,
};

/// The latest stamp there may be: the end of the year 9999. A file's later one is corrupt.
pub(super) const MAX_STAMP: u64 = 253_402_300_799_999;

/// A choice: its mode's name, its label, and when it was made.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Entry {
    pub(super) mode: Box<str>,
    pub(super) label: Box<str>,
    pub(super) at: u64,
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry")
            .field("mode", &self.mode)
            .field("bytes", &self.label.len())
            .field("at", &self.at)
            .finish()
    }
}

impl Entry {
    /// Whether it may be kept.
    pub(super) fn kept(&self) -> bool {
        completion_mode_kept(&self.mode)
            && completion_label_kept(&self.label)
            && self.at <= MAX_STAMP
    }
}

/// The choices, the newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct History {
    pub(super) entries: Vec<Entry>,
    /// What was chosen up to then is gone.
    pub(super) cleared: u64,
    /// The newest stamp given here.
    last: u64,
}

impl History {
    /// What was chosen up to then is gone.
    pub(super) fn cleared(&self) -> u64 {
        self.cleared
    }

    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    /// A stamp for `now`, later than every one known.
    fn stamp(&mut self, now: u64) -> u64 {
        let known = (self.entries.first())
            .map_or(0, |entry| entry.at)
            .max(self.cleared)
            .max(self.last);
        self.last = now.max(known.saturating_add(1)).min(MAX_STAMP);
        self.last
    }

    /// Notes that the person chose `label` in `mode` at `now`.
    pub(super) fn note(&mut self, mode: &str, label: &str, now: u64) {
        let at = self.stamp(now);
        self.entries.insert(
            0,
            Entry {
                mode: mode.into(),
                label: label.into(),
                at,
            },
        );
        self.settle();
    }

    /// Takes every choice out, as of `now`, and gives how many there were.
    pub(super) fn clear(&mut self, now: u64) -> usize {
        self.cleared = self.stamp(now);
        std::mem::take(&mut self.entries).len()
    }

    /// Takes in what another instance, or the file, has.
    pub(super) fn merge(&mut self, other: &Self) {
        self.cleared = self.cleared.max(other.cleared);
        self.last = self.last.max(other.last);
        self.entries.extend(other.entries.iter().cloned());
        self.settle();
    }

    /// Clears what `other` has too, whatever its stamps.
    pub(super) fn clear_all_of(&mut self, other: &Self) {
        let newest = other.entries.first().map_or(0, |entry| entry.at);
        self.cleared = self.cleared.max(other.cleared).max(newest);
        self.settle();
    }

    /// Sorts the choices and drops those that may not stay, as the module says.
    pub(super) fn settle(&mut self) {
        let cleared = self.cleared;
        self.entries
            .retain(|entry| entry.at > cleared && entry.kept());
        // Stable: of two at once, the one first here stays first.
        self.entries.sort_by_key(|entry| Reverse(entry.at));
        let mut seen = HashSet::new();
        self.entries.retain(|entry| seen.insert(entry.clone()));
        // Modes in the order they were last chosen in, each with its count so far.
        let mut modes: Vec<(Box<str>, usize)> = Vec::new();
        self.entries.retain(|entry| {
            if let Some((_, count)) = modes.iter_mut().find(|(mode, _)| *mode == entry.mode) {
                *count += 1;
                return *count <= COMPLETION_HISTORY_LENGTH;
            }
            let room = modes.len() < COMPLETION_HISTORY_MODES;
            if room {
                modes.push((entry.mode.clone(), 1));
            }
            room
        });
    }

    /// Each mode's labels, the newest first, the mode chosen in most recently first: what the
    /// editor orders the popup by.
    pub(super) fn by_mode(&self) -> Vec<(Box<str>, Vec<Box<str>>)> {
        let mut modes: Vec<(Box<str>, Vec<Box<str>>)> = Vec::new();
        for entry in &self.entries {
            match modes.iter_mut().find(|(mode, _)| *mode == entry.mode) {
                Some((_, labels)) => labels.push(entry.label.clone()),
                None => modes.push((entry.mode.clone(), vec![entry.label.clone()])),
            }
        }
        modes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(history: &History) -> Vec<(&str, &str)> {
        (history.entries.iter())
            .map(|entry| (&*entry.mode, &*entry.label))
            .collect()
    }

    #[test]
    fn stamps_keep_rising_whatever_the_clock_does() {
        let mut history = History::default();
        history.note("Ruby", "new", 100);
        history.note("Ruby", "each", 50);
        assert_eq!(history.entries[0].at, 101);
        assert_eq!(labels(&history), [("Ruby", "each"), ("Ruby", "new")]);
    }

    #[test]
    fn a_merge_keeps_each_choice_once_and_both_instances_choices() {
        let mut ours = History::default();
        ours.note("Ruby", "new", 10);
        let mut theirs = ours.clone();
        theirs.note("Rust", "len", 20);
        ours.note("Ruby", "each", 30);
        ours.merge(&theirs);
        assert_eq!(
            labels(&ours),
            [("Ruby", "each"), ("Rust", "len"), ("Ruby", "new")]
        );
    }

    #[test]
    fn a_clear_holds_against_what_another_instance_would_write_back() {
        let mut theirs = History::default();
        theirs.note("Ruby", "new", 10);
        let mut ours = theirs.clone();
        assert_eq!(ours.clear(20), 1);
        ours.merge(&theirs);
        assert!(ours.entries.is_empty());
        // One stamped by a clock ahead goes too.
        let mut ahead = History::default();
        ahead.note("Ruby", "x", 99);
        let mut cleared = History::default();
        cleared.clear(20);
        cleared.clear_all_of(&ahead);
        cleared.merge(&ahead);
        assert!(cleared.entries.is_empty());
    }

    #[test]
    fn each_mode_keeps_its_last_choices_and_the_modes_chosen_in_last() {
        let mut history = History::default();
        for n in 0..=COMPLETION_HISTORY_LENGTH {
            history.note("Ruby", &format!("m{n}"), 1);
        }
        assert_eq!(history.len(), COMPLETION_HISTORY_LENGTH);
        assert_eq!(history.by_mode()[0].1.last().map(|l| &**l), Some("m1"));
        for n in 0..COMPLETION_HISTORY_MODES {
            history.note(&format!("Mode{n}"), "x", 1);
        }
        let modes = history.by_mode();
        assert_eq!(modes.len(), COMPLETION_HISTORY_MODES);
        assert!(
            modes.iter().all(|(mode, _)| &**mode != "Ruby"),
            "chosen in least recently"
        );
    }

    #[test]
    fn what_may_not_be_kept_is_left_out() {
        let mut history = History {
            entries: Vec::new(),
            ..History::default()
        };
        history.entries.extend([
            Entry {
                mode: "Ruby".into(),
                label: "a\nb".into(),
                at: 3,
            },
            Entry {
                mode: "".into(),
                label: "x".into(),
                at: 2,
            },
            Entry {
                mode: "Ruby".into(),
                label: "new".into(),
                at: MAX_STAMP + 1,
            },
        ]);
        history.settle();
        assert!(history.entries.is_empty());
    }
}
