//! Pictures another part of the app gives as open files, a device's stills (ADR 0357): asked of
//! the view helper as image-mode's are, their answers kept for that part to take.
//!
//! Must not depend on: what the files are, or how their pictures show.

use std::fs::File;

use oso_view::client::{Answer, Ask};

use super::opener::{Open, What};
use super::{Images, not_asked_line};
use crate::app::Waker;
use crate::app::images::NotAsked;

/// The requests not taken yet, and their answers.
#[derive(Default)]
pub(super) struct Given {
    waiting: Vec<u64>,
    /// Each with its slot, or why nothing was asked.
    answers: Vec<(u64, Result<Answer, String>)>,
}

impl Given {
    pub(super) fn owns(&self, slot: u64) -> bool {
        self.waiting.contains(&slot)
    }

    pub(super) fn answered(&mut self, slot: u64, answer: Result<Answer, String>) {
        self.waiting.retain(|waiting| *waiting != slot);
        self.answers.push((slot, answer));
    }

    pub(super) fn not_asked(&mut self, slot: u64, not_asked: NotAsked) {
        self.answered(slot, Err(not_asked_line(not_asked).into()));
    }
}

impl Images {
    /// Asks `ask` of the picture in `file`, and gives the number its answer comes with
    /// ([`Self::take_given`]); `None` if no thread could be started.
    pub(in crate::app) fn ask_given(&mut self, file: File, ask: Ask, waker: &Waker) -> Option<u64> {
        let slot = self.next_slot;
        self.next_slot += 1;
        let open = Open {
            slot,
            what: What::File(file),
            ask,
            pdf: false,
        };
        if !self.send(open, waker) {
            return None;
        }
        self.given.waiting.push(slot);
        Some(slot)
    }

    /// The answers that came, each with its number, or why nothing was asked.
    pub(in crate::app) fn take_given(&mut self) -> Vec<(u64, Result<Answer, String>)> {
        std::mem::take(&mut self.given.answers)
    }

    /// A version for pixels, which no others have.
    pub(in crate::app) fn new_version(&mut self) -> u64 {
        self.cache.new_version()
    }
}
