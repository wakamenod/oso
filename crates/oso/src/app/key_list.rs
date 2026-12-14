//! The time a prefix key waits before its key list shows (ADR 0117, step 6): after each input
//! that leaves a prefix pending with no list, the list shows once `[key-list] delay` passes
//! with no other. What the list holds is the dispatcher's; this only keeps time.
//!
//! Must not depend on: the renderer or the window. [`KeyListTimer`] is told the time, so it
//! is tested with no clock.

use std::time::{Duration, Instant};

use super::App;
use super::flash::EARLY;
use crate::config::KeyList;
use crate::dispatch::Dispatcher;

/// When a pending prefix's key list shows, if one waits.
#[derive(Debug)]
pub(super) struct KeyListTimer {
    delay: Duration,
    due: Option<Instant>,
}

impl Default for KeyListTimer {
    fn default() -> Self {
        Self {
            delay: crate::config::KEY_LIST_DELAY,
            due: None,
        }
    }
}

impl KeyListTimer {
    /// Takes `[key-list]` on every look: its delay, and `dispatcher` its switch and labels.
    pub(super) fn configure(&mut self, dispatcher: &mut Dispatcher, key_list: &KeyList) {
        dispatcher.set_key_list(key_list.enabled, key_list.labels.clone());
        self.delay = key_list.delay;
        self.due = None;
    }

    /// After an input at `now`: the time starts again while a prefix `waits` for its list, and
    /// stops otherwise.
    fn after_input(&mut self, waits: bool, now: Instant) {
        self.due = waits.then(|| now + self.delay);
    }

    /// When the loop must wake for it.
    pub(super) fn next_wake(&self) -> Option<Instant> {
        self.due
    }

    /// Whether its time has come at `now`, which it then forgets.
    fn take_due(&mut self, now: Instant) -> bool {
        match self.due {
            Some(due) if now + EARLY >= due => {
                self.due = None;
                true
            }
            _ => false,
        }
    }
}

impl App {
    /// After an input the dispatcher handled, if one came: the list's time starts again.
    pub(super) fn time_key_list(&mut self, input: bool) {
        if input {
            let waits = self.dispatcher.key_list_waits(&self.editor);
            self.key_list_timer.after_input(waits, Instant::now());
        }
    }

    /// Shows the pending prefix's key list once its time has passed. A replay's own time never
    /// passes, and the dispatcher shows none while a prompt, a menu or a secret's keys are
    /// about.
    pub(super) fn show_key_list_if_due(&mut self) {
        if !self.key_list_timer.take_due(Instant::now()) || self.editor.macro_replaying() {
            return;
        }
        if self.dispatcher.show_key_list(&self.editor) {
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::KeyListTimer;

    #[test]
    fn it_waits_its_delay_after_the_last_key_and_once() {
        let mut timer = KeyListTimer::default();
        let start = Instant::now();
        timer.after_input(true, start);
        assert_eq!(timer.next_wake(), Some(start + Duration::from_secs(1)));
        assert!(!timer.take_due(start + Duration::from_millis(500)));
        // Another prefix key starts the time again.
        let later = start + Duration::from_millis(600);
        timer.after_input(true, later);
        assert!(!timer.take_due(start + Duration::from_secs(1)));
        assert!(timer.take_due(later + Duration::from_secs(1)));
        assert!(!timer.take_due(later + Duration::from_secs(2)));
    }

    #[test]
    fn a_key_that_ends_the_prefix_stops_it() {
        let mut timer = KeyListTimer::default();
        let start = Instant::now();
        timer.after_input(true, start);
        timer.after_input(false, start + Duration::from_millis(10));
        assert_eq!(timer.next_wake(), None);
        assert!(!timer.take_due(start + Duration::from_secs(5)));
    }
}
