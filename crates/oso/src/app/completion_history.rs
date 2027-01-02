//! The items the person chose from the completion popup (ADR 0295), in the app: held here with
//! their stamps, handed to the editor, which orders the popup by them, and kept by
//! `oso-completion-history`, a thread of its own, in oso's state directory. `file` has the
//! file's names, `history` what a choice is; `stamped` has the rules of both.
//!
//! Must not depend on: key presses or how a frame is drawn. The file is read and written on
//! the thread only; the UI thread waits for it but at an exit or a restart's start
//! (`flush_records`).
//!
//! - The file is read once, after the first event. Until then the popup orders by what this
//!   instance chose; once read, the two are merged.
//! - `completion-history-clear` takes every choice out, here and in the file, at once.
//! - Nothing of a label reaches a log or a message of oso's.

mod file;
mod history;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use super::stamped::{Event, Kept, Place, Told};
use super::{App, UserEvent};
use history::Entry;

/// What the thread did.
pub(crate) type CompletionHistoryEvent = Event<Entry>;

/// The choices, and what keeps them.
pub(in crate::app) type Chosen = Kept<Entry>;

impl App {
    /// The state directory's `completion/`, where the file is: none in tests.
    fn completion_directory(&self) -> Option<PathBuf> {
        (self.hosting.directory.as_ref()).map(|state| state.join(file::DIRECTORY))
    }

    fn completion_place(&self) -> Place<Entry> {
        Place {
            directory: self.completion_directory(),
            waker: self.waker.clone(),
            event: UserEvent::CompletionHistory,
        }
    }

    /// After an event: asks for the file once, takes what the person chose from the popup, and
    /// hands the history to the thread if it changed.
    pub(in crate::app) fn sync_completion_history(&mut self) {
        for chosen in self.editor.take_completion_chosen() {
            self.chosen.note(&chosen.mode, &chosen.label);
        }
        if self.chosen.waits() {
            let place = self.completion_place();
            self.chosen.sync(place);
        }
    }

    /// `completion-history-clear`: takes every choice out, here and in the file, which other
    /// instances' next writes follow.
    pub(in crate::app) fn clear_completion_history(&mut self) {
        // What the editor holds and has not handed over goes too.
        drop(self.editor.take_completion_chosen());
        let place = self.completion_place();
        let told = self.chosen.clear(place);
        self.give_completion_history();
        self.tell_of_completion_history(told);
    }

    /// The thread did something.
    pub(in crate::app) fn completion_history_event(&mut self, event: CompletionHistoryEvent) {
        let (changed, told) = self.chosen.took(event);
        if changed {
            self.give_completion_history();
        }
        self.tell_of_completion_history(told);
    }

    fn tell_of_completion_history(&mut self, told: Option<Told>) {
        match told {
            Some(Told::Cleared(count)) => {
                let s = if count == 1 { "" } else { "s" };
                self.editor
                    .message(format!("Cleared {count} completion{s} chosen before"));
            }
            Some(Told::Error(why)) => self.editor.error(why),
            None => {}
        }
    }

    /// Asks the thread to say whether all it was handed is written, what is unsaved among it, if
    /// it was handed any.
    pub(in crate::app) fn flush_completion_history(&mut self) -> Option<Receiver<bool>> {
        self.sync_completion_history();
        self.chosen.flush()
    }

    /// Gives the editor each mode's labels, to order the popup by.
    fn give_completion_history(&mut self) {
        self.editor
            .set_completion_history(self.chosen.history().by_mode());
    }
}
