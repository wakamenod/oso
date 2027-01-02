//! The items the person chose from the completion popup, as the file keeps them (ADR 0295):
//! each choice its mode, its label and a stamp.
//!
//! Must not depend on: threads, the UI or the disk. The rules of a merge and a clear are
//! `stamped`'s.
//!
//! - A label chosen again is in the history again: how often counts for the popup's order.
//! - At most [`COMPLETION_HISTORY_LENGTH`] choices a mode and [`COMPLETION_HISTORY_MODES`]
//!   modes.
//! - `Debug` gives counts and stamps, never a label.

use std::fmt;

use oso_core::editor::{
    COMPLETION_HISTORY_LENGTH, COMPLETION_HISTORY_MODES, completion_label_kept,
    completion_mode_kept,
};

use super::file::{LOCK, MAX_BYTES};
use crate::app::agent::sites::COMPLETION_HISTORY;
use crate::app::stamped::{self, MAX_STAMP, Store};

/// The choices, the newest first.
pub(crate) type History = stamped::History<Entry>;

/// A choice: its mode's name, its label, and when it was made.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Entry {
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

impl stamped::Entry for Entry {
    const STORE: Store = Store {
        called: "completion history",
        names: &COMPLETION_HISTORY,
        lock: LOCK,
        thread: "oso-completion-history",
        version: 1,
        keys: ("mode", "label"),
        repeats: true,
        bounds: (COMPLETION_HISTORY_LENGTH, COMPLETION_HISTORY_MODES),
        max_bytes: MAX_BYTES,
    };

    fn new(mode: &str, label: &str, at: u64) -> Self {
        Self {
            mode: mode.into(),
            label: label.into(),
            at,
        }
    }

    fn group(&self) -> &str {
        &self.mode
    }

    fn text(&self) -> &str {
        &self.label
    }

    fn at(&self) -> u64 {
        self.at
    }

    fn kept(&self) -> bool {
        completion_mode_kept(&self.mode)
            && completion_label_kept(&self.label)
            && self.at <= MAX_STAMP
    }
}

impl History {
    /// Each mode's labels, the newest first, the mode chosen in most recently first: what the
    /// editor orders the popup by.
    pub(super) fn by_mode(&self) -> Vec<(Box<str>, Vec<Box<str>>)> {
        self.by_group()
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
