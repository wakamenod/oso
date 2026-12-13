//! A terminal session's side of the wakes (ADR 0302, step 4): a TUI worker's turn end, or its
//! process's failure, is kept as a native worker's is, and a TUI orchestrator's wake is typed
//! into its input box as one line, the way an `/add-dir` is (ADR 0185).
//!
//! Must not depend on: how a frame is drawn.
//!
//! - A TUI worker's turn end is the tracker's, into idle, done or ready for review, with no
//!   time, cost or `SendMessage` word. One the person's Esc or C-c caused, sent into its
//!   terminal while it worked, is not kept.
//! - A clean exit wakes no one, as it is almost always the person's `/exit`; a failed one is
//!   kept as `failed: process ended`, unless oso stopped it.
//! - The line is `Notice::line`, which only the wake module makes. It is taken only while the
//!   orchestrator's turn ended, its input box is empty, nothing oso typed into it waits, and no
//!   review's Enter does; the typing path then waits for the person's pause, and presses Enter
//!   only while the box holds the line alone.

use oso_core::buffer::BufferId;
use oso_core::key::{Key, KeyPress, Modifiers, NamedKey};

use crate::app::App;
use crate::sessions::send::InputBox;
use crate::sessions::spaces::SpaceId;
use crate::sessions::state::{Exit, State as Tracked};
use crate::sessions::wake::{Holds, Notice, State};
use crate::sessions::worker::SessionKey;

impl App {
    /// TUI session `key`'s turn ended into `state`, as the tracker read it: a worker's end is
    /// kept, unless the person's interrupt caused it.
    pub(in crate::app) fn wake_on_tui_turn(&mut self, key: SessionKey, state: Tracked) {
        if self.hosting.natives.map.contains_key(&key) {
            return;
        }
        if !matches!(
            state,
            Tracked::Idle | Tracked::Done | Tracked::ReadyForReview
        ) {
            return;
        }
        if !self.hosting.natives.waking.interrupted.remove(&key) {
            self.keep_end(key, State::TurnEnded, (None, None), None);
        }
        self.wake_worker_gone(key);
    }

    /// The person sent `keys` into terminal `buffer`: an Esc or C-c into a TUI session's while
    /// its turn runs makes that turn's end the person's.
    pub(in crate::app) fn note_tui_interrupt(&mut self, buffer: BufferId, keys: &[KeyPress]) {
        if !keys.iter().copied().any(interrupts) {
            return;
        }
        let Some(key) = (self.hosting.table().by_buffer(buffer)).map(|session| session.key) else {
            return;
        };
        if matches!(self.judged_state(key), Some(Tracked::Working)) {
            self.hosting.natives.waking.interrupted.insert(key);
        }
    }

    /// TUI session `key`'s process ended as `exit`, with `status`, not as oso's stop or a switch:
    /// a worker's failure is kept, and any end may free the ends that waited for it.
    pub(in crate::app) fn wake_on_tui_exit(
        &mut self,
        key: SessionKey,
        exit: Exit,
        status: Option<i32>,
    ) {
        self.hosting.natives.waking.interrupted.remove(&key);
        self.wake_on_process_end(key, exit == Exit::Failed, status);
    }

    /// What holds a wake for TUI orchestrator `key`: its turn runs, a dialog of its asks the
    /// person, its box holds text, a line oso typed into it waits, or a restart goes.
    pub(super) fn tui_wake_holds(&self, key: SessionKey) -> Holds {
        let state = self.judged_state(key);
        let ended = matches!(
            state,
            Some(Tracked::Idle | Tracked::Done | Tracked::ReadyForReview)
        );
        let empty = (self.paste_target(key))
            .is_ok_and(|buffer| self.input_box_of(buffer) == InputBox::Empty);
        Holds {
            off: (self.hosting.table().get(key)).is_some_and(|session| session.wake.off),
            // While a restart goes, it carries the wake instead.
            busy: !ended
                || !empty
                || self.line_for(key)
                || self.review_enter_waits(key)
                || self.restart_holds(),
            request: matches!(state, Some(Tracked::NeedsInput(_))),
            ..Holds::default()
        }
    }

    /// Wake `notice` goes to TUI orchestrator `key` of space `id`: its one line is queued for
    /// the typing path.
    pub(super) fn type_wake(&mut self, key: SessionKey, id: &SpaceId, notice: &Notice) {
        if notice.is_empty() {
            return;
        }
        self.queue_wake_line((key, id.clone()), notice.line());
        self.sync_add_dirs();
    }

    /// Whether a wake line queued for TUI session `key` in space `id` still goes: it is the
    /// space's running orchestrator, and wakes are on for it.
    pub(in crate::app) fn wake_line_holds(&self, key: SessionKey, id: &SpaceId) -> bool {
        let Some(at) = self.watch.spaces().find(id) else {
            return false;
        };
        self.configuration.wake_rule().is_some()
            && self.live_orchestrator(at) == Some(key)
            && !(self.hosting.table().get(key)).is_some_and(|session| session.wake.off)
    }

    /// Whether TUI session `key`'s turn runs, or waits on the person in a dialog.
    pub(super) fn tui_working(&self, key: SessionKey) -> bool {
        !self.hosting.natives.map.contains_key(&key)
            && matches!(
                self.judged_state(key),
                Some(Tracked::Working | Tracked::NeedsInput(_))
            )
    }
}

/// Whether `key` interrupts a TUI's turn: Esc, or C-c.
fn interrupts(key: KeyPress) -> bool {
    match key.key {
        Key::Named(NamedKey::Escape) => key.modifiers.is_empty(),
        Key::Char('c') => key.modifiers == Modifiers::CONTROL,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use oso_core::key::KeyPress;

    use super::interrupts;

    #[test]
    fn esc_and_control_c_interrupt_a_turn() {
        for (key, said) in [
            ("ESC", true),
            ("C-c", true),
            ("c", false),
            ("M-c", false),
            ("RET", false),
        ] {
            let key: KeyPress = key.parse().expect(key);
            assert_eq!(interrupts(key), said, "{key:?}");
        }
    }
}
