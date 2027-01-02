//! The minibuffer's histories (ADR 0072): the answers given to each, newest first.
//!
//! Must not depend on: `editor` or prompts; a history holds strings by name.

use std::collections::{HashSet, VecDeque};
use std::fmt;

use super::{HISTORY_LENGTH, MAX_ENTRY_BYTES};

/// The most answers that wait for the host to take them.
const MAX_WAITING: usize = 256;

/// An answer that went in a prompt's history, for the host to keep. Its `Debug` never gives the
/// text, nor the history's name past a `:`, which is a project's root.
#[derive(Clone, PartialEq, Eq)]
pub struct RecordedAnswer {
    /// The history's name.
    pub history: String,
    /// The answer, as the history has it.
    pub text: String,
    /// It was a row of the prompt's list, and not text typed past it.
    pub listed: bool,
}

impl fmt::Debug for RecordedAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.history.split(':').next().unwrap_or_default();
        f.debug_struct("RecordedAnswer")
            .field("history", &name)
            .field("bytes", &self.text.len())
            .field("listed", &self.listed)
            .finish()
    }
}

/// The answers given to each history, newest first, in memory. A restart (`oso dev`,
/// `oso-restart`) carries them to the instance that replaces this one (ADR 0090), and the host
/// keeps some of them in a file (ADR 0395).
#[derive(Default)]
pub(crate) struct Histories {
    pub(crate) lists: Vec<(String, VecDeque<String>)>,
    /// The answers the host has not taken yet, the oldest first.
    pub(crate) answers: Vec<RecordedAnswer>,
    /// They were cleared, which the host has not been told yet.
    pub(crate) cleared: bool,
}

/// Whether a history keeps `text`.
fn fits(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_ENTRY_BYTES
}

impl Histories {
    /// Records `text` as the newest of `name`. An answer given before moves to the front,
    /// and the oldest goes past [`HISTORY_LENGTH`]. Nothing empty or longer than
    /// [`MAX_ENTRY_BYTES`] is recorded.
    pub(crate) fn record(&mut self, name: &str, text: &str) {
        if !fits(text) {
            return;
        }
        let list = self.list_mut(name);
        list.retain(|entry| entry != text);
        list.push_front(text.to_owned());
        list.truncate(HISTORY_LENGTH);
    }

    /// Records `text`, a prompt's answer, and hands it to the host: `listed` if it was a row of
    /// the prompt's list. Past [`MAX_WAITING`] the oldest that waits is not handed over.
    pub(crate) fn answer(&mut self, name: &str, text: &str, listed: bool) {
        self.record(name, text);
        if !fits(text) {
            return;
        }
        if self.answers.len() >= MAX_WAITING {
            self.answers.remove(0);
        }
        self.answers.push(RecordedAnswer {
            history: name.to_owned(),
            text: text.to_owned(),
            listed,
        });
    }

    /// Takes every answer out, and those the host has not taken.
    pub(crate) fn clear(&mut self) {
        self.lists.clear();
        self.answers.clear();
        self.cleared = true;
    }

    /// Puts `older` behind what `name` holds, the newest first, as far as there is room, and
    /// leaves out what it holds already and what [`Histories::record`] would not keep.
    pub(crate) fn extend_older(&mut self, name: &str, older: impl IntoIterator<Item = String>) {
        let list = self.list_mut(name);
        let mut held: HashSet<String> = list.iter().cloned().collect();
        for text in older {
            if list.len() >= HISTORY_LENGTH {
                break;
            }
            if fits(&text) && held.insert(text.clone()) {
                list.push_back(text);
            }
        }
    }

    fn list_mut(&mut self, name: &str) -> &mut VecDeque<String> {
        let index = match self.lists.iter().position(|(other, _)| other == name) {
            Some(index) => index,
            None => {
                self.lists.push((name.to_owned(), VecDeque::new()));
                self.lists.len() - 1
            }
        };
        &mut self.lists[index].1
    }

    /// Each history's name and answers, the newest first.
    pub(crate) fn all(&self) -> impl Iterator<Item = (&str, impl Iterator<Item = &str>)> {
        self.lists
            .iter()
            .map(|(name, list)| (name.as_str(), list.iter().map(String::as_str)))
    }

    /// The answers of `name`, newest first.
    pub(crate) fn entries(&self, name: &str) -> impl Iterator<Item = &str> {
        self.lists
            .iter()
            .filter(move |(other, _)| other == name)
            .flat_map(|(_, list)| list.iter().map(String::as_str))
    }

    /// The answer `index` steps back in `name`, 0 the newest.
    pub(crate) fn get(&self, name: &str, index: usize) -> Option<&str> {
        self.entries(name).nth(index)
    }
}
