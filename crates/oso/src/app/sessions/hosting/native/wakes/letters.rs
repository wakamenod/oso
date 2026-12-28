//! Another agent's message to a worker on opencode, in the app (ADR 0370): it goes once the worker is idle and nothing of
//! the person's is in the way, and its row says why it waits.
//!
//! Must not depend on: how a frame is drawn.
//!
//! The rules are `sessions::native::letters`'s and `sessions::tools::message`'s.

mod carried;

use std::time::Instant;

use super::super::Native;
use super::super::composer::Whose;
use super::why_said;
use crate::app::App;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::opencode::turns::refused_for_a_turn;
use crate::sessions::hosted::Hosted;
use crate::sessions::identity::SessionId;
use crate::sessions::native::letters::{Letter, Next};
use crate::sessions::tools::message::{message, shown_name, writable};
use crate::sessions::wake::Holds;
use crate::sessions::worker::SessionKey;

const TARGET: &str = "oso::letters";

impl Native {
    /// What the stream said, `events`, of the message that goes: it was taken, or refused.
    pub(in crate::app::sessions::hosting::native) fn letter_heard(&mut self, events: &[Event]) {
        let letters = &mut self.composing.letters;
        for event in events {
            let Some(given) = letters.goes().map(str::to_owned) else {
                return;
            };
            match event {
                Event::User { message, .. }
                    if message.taken && message.text.as_deref() == Some(given.as_str()) =>
                {
                    letters.taken();
                }
                Event::TurnEnded { turn, .. } if refused_for_a_turn(&turn.how) => {
                    self.rows.not_taken(&given);
                    letters.refused_for_a_turn(Instant::now());
                }
                Event::TurnEnded { turn, .. } => {
                    letters.turn_ended(turn);
                }
                _ => {}
            }
        }
    }
}

impl App {
    /// After each event, once the person's queues went: each message of another agent's that nothing holds goes.
    pub(in crate::app::sessions::hosting::native) fn send_waiting_letters(&mut self) {
        self.hosting.natives.waking.letters = None;
        let waiting: Vec<SessionKey> = (self.hosting.natives.map.iter())
            .filter(|(_, native)| native.composing.letters.waiting().is_some())
            .map(|(key, _)| *key)
            .collect();
        for key in waiting {
            self.send_letter(key, Instant::now());
        }
    }

    fn send_letter(&mut self, key: SessionKey, now: Instant) {
        let holds = self.letter_holds(key, now);
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        // Taken out, as who may write is judged from all of the app.
        let mut letters = std::mem::take(&mut native.composing.letters);
        let next = letters.next(holds, now, |letter| self.letter_given(key, letter));
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.composing.letters = letters;
        }
        match next {
            Next::Nothing => {}
            Next::Wait(_, left) => {
                if let Some(at) = left.map(|left| now + left) {
                    let retry = &mut self.hosting.natives.waking.letters;
                    *retry = Some(retry.map_or(at, |retry| retry.min(at)));
                }
            }
            Next::NotAllowed(from) => {
                log::debug!(target: TARGET, "a message to {key:?} is dropped: its sender may not write there now");
                let name = self.letter_from(&from);
                self.editor.message(format!(
                    "The message from {name} was dropped: it may not write to that session any more"
                ));
                self.request_redraw();
            }
            Next::Write(given) => {
                log::debug!(target: TARGET, "a message goes to {key:?}");
                if !self.write_message(key, &given.0, Whose::Agent)
                    && let Some(native) = self.hosting.natives.map.get_mut(&key)
                {
                    native.composing.letters.not_written();
                }
                // Its row, also when only the clock brought it.
                self.request_redraw();
            }
        }
        self.draw_queue(key);
    }

    /// What holds a message to native session `key` at `now`: what holds a wake, and any work of its process, a subagent's
    /// too.
    fn letter_holds(&self, key: SessionKey, now: Instant) -> Holds {
        let holds = self.wake_holds(key, now);
        Holds {
            off: false,
            busy: holds.busy || self.process_works(key),
            ..holds
        }
    }

    /// `letter` as native session `key` is given it, or `None` where its sender may not write there now.
    fn letter_given(&self, key: SessionKey, letter: &Letter) -> Option<String> {
        let sender = self.letter_sender(&letter.from)?;
        let session = self.hosting.table().get(key)?;
        let as_whom = writable(self.writable_by(sender, session)).ok()?;
        let id = letter.from.as_str();
        Some(message(as_whom, &sender.name, id, &letter.text))
    }

    fn letter_sender(&self, from: &SessionId) -> Option<&Hosted> {
        (self.hosting.table().iter()).find(|session| session.id == *from)
    }

    /// The name of session `from`, as oso's line says it.
    fn letter_from(&self, from: &SessionId) -> String {
        let name = (self.letter_sender(from)).map_or("", |sender| sender.name.as_str());
        shown_name(name, from.as_str()).to_owned()
    }

    /// The row of the message that waits for native session `key`, under the person's queue: whose it is, and why it waits.
    pub(in crate::app::sessions::hosting::native) fn letter_row(
        &self,
        key: SessionKey,
    ) -> Option<String> {
        let letters = &self.hosting.natives.map.get(&key)?.composing.letters;
        let name = self.letter_from(&letters.waiting()?.from);
        let now = Instant::now();
        let why = (letters.held(self.letter_holds(key, now), now))
            .map_or_else(String::new, |(why, _)| format!(" · {}", why_said(why)));
        Some(format!("  ▸ Message from {name}{why} · d drops it\n"))
    }

    /// `d` on that row: the message is dropped, said in the echo area.
    pub(in crate::app::sessions::hosting::native) fn drop_letter(&mut self, key: SessionKey) {
        let native = self.hosting.natives.map.get_mut(&key);
        let Some(from) = native.and_then(|native| native.composing.letters.drop_waiting()) else {
            return;
        };
        let name = self.letter_from(&from);
        self.editor
            .message(format!("The message from {name} was dropped"));
        self.draw_queue(key);
    }
}
