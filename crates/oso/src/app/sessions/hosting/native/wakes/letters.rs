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
use crate::sessions::native::letters::{Letter, Next, Outcome, Refusal, Told};
use crate::sessions::tools::message::{message, shown_name, writable};
use crate::sessions::wake::{Holds, LostLetter, Why};
use crate::sessions::worker::SessionKey;

const TARGET: &str = "oso::letters";

impl Native {
    /// Whether `event` refuses the message that goes because a turn runs: no turn began with it, and it waits again.
    pub(super) fn letter_refused(&self, event: &Event) -> bool {
        let refused =
            matches!(event, Event::TurnEnded { turn, .. } if refused_for_a_turn(&turn.how));
        refused && self.composing.letters.goes().is_some()
    }

    /// What the stream said, `events`, of the message that goes: it was taken, or refused. Who is to be told that it was not
    /// sent, if it was neither.
    pub(in crate::app::sessions::hosting::native) fn letter_heard(
        &mut self,
        events: &[Event],
    ) -> Option<SessionId> {
        let letters = &mut self.composing.letters;
        for event in events {
            let given = letters.goes().map(str::to_owned)?;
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
                // An end of opencode's own says nothing of it: what is said of it may come after, in the same batch.
                Event::TurnEnded { turn, .. } => {
                    if let Some(from) = letters.turn_ended(turn) {
                        return Some(from);
                    }
                }
                _ => {}
            }
        }
        None
    }
}

impl App {
    /// The stream of native session `key` said `events`: what they say of the message that goes.
    pub(in crate::app::sessions::hosting::native) fn letter_events(
        &mut self,
        key: SessionKey,
        events: &[Event],
    ) {
        let native = self.hosting.natives.map.get_mut(&key);
        if let Some(from) = native.and_then(|native| native.letter_heard(events)) {
            self.tell_letter_lost(key, &from, Outcome::Unconfirmed);
        }
    }

    /// Native session `key`'s process ended: a message that waited for it is not sent, and one that goes may have been read.
    pub(in crate::app::sessions::hosting::native) fn letter_ended(&mut self, key: SessionKey) {
        let native = self.hosting.natives.map.get_mut(&key);
        let Some(native) = native else {
            return;
        };
        let letters = &mut native.composing.letters;
        let Some(from) = letters.ended() else {
            return;
        };
        if let Some(Told::Over(outcome)) = letters.said_to(&from) {
            self.tell_letter_lost(key, &from, outcome);
        }
    }

    /// The message of `from` to session `key` was not sent, by `outcome`: its next wake says so, if it is the current
    /// orchestrator of that worker's space. It wakes no one by itself.
    fn tell_letter_lost(&mut self, key: SessionKey, from: &SessionId, outcome: Outcome) {
        let Some(worker) = self.hosting.table().get(key) else {
            return;
        };
        let Some((at, space)) = self.wake_space_of(worker) else {
            return;
        };
        let orchestrator = (self.watch.spaces().stored(at)).and_then(|s| s.orchestrator.as_ref());
        if orchestrator != Some(from)
            || self.configuration.wake_rule().is_none()
            || self.orchestrator_wakes_off(at)
        {
            return;
        }
        let lost = LostLetter {
            worker: worker.id.clone(),
            name: worker.name.clone(),
            outcome,
        };
        (self.hosting.natives.waking.spaces.entry(space))
            .or_default()
            .letter_lost(lost);
    }

    /// Puts `letter` where it waits for native session `key`, in the place of its sender's own if `replace`, and sends it if
    /// nothing holds it. Whether it took one's place.
    ///
    /// # Errors
    ///
    /// Why it is not kept, for the agent.
    pub(in crate::app::sessions) fn put_letter(
        &mut self,
        key: SessionKey,
        letter: Letter,
        replace: bool,
    ) -> Result<bool, String> {
        let native = (self.hosting.natives.map.get_mut(&key)).ok_or("that session is gone")?;
        let replaced = (native.composing.letters.put(letter, replace)).map_err(Refusal::why)?;
        self.send_letter(key, Instant::now());
        self.request_redraw();
        Ok(replaced)
    }

    /// What `asker` is told of its own message to native session `key`, and why that waits at `now`.
    pub(in crate::app::sessions) fn letter_said_to(
        &self,
        key: SessionKey,
        asker: &SessionId,
        now: Instant,
    ) -> Option<(Told, Option<Why>)> {
        let letters = &self.hosting.natives.map.get(&key)?.composing.letters;
        let told = letters.said_to(asker)?;
        let held = letters.held(self.letter_holds(key, now), now);
        Some((told, held.map(|(why, _)| why)))
    }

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
                let went = self.write_message(key, &given.0, Whose::Agent);
                if let Some(native) = self.hosting.natives.map.get_mut(&key) {
                    if went {
                        native.turn.sent_on();
                    } else if let Some(from) = native.composing.letters.not_written() {
                        self.tell_letter_lost(key, &from, Outcome::NotSent);
                    }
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
        self.tell_letter_lost(key, &from, Outcome::Dropped);
        self.draw_queue(key);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use oso_core::buffer::Buffer;
    use oso_core::editor::Editor;

    use super::super::super::markdown::tests::native;
    use crate::sessions::driver::event::Event;
    use crate::sessions::driver::event::incoming::Incoming;
    use crate::sessions::driver::event::turn::{Fault, How, TurnEnded};
    use crate::sessions::identity::SessionId;
    use crate::sessions::native::letters::{Letter, Next, Outcome, Told};
    use crate::sessions::wake::Holds;

    fn ended(name: Option<&str>, how: How) -> Event {
        Event::TurnEnded {
            turn: TurnEnded {
                uuid: name.map(str::to_owned),
                how,
                ..TurnEnded::default()
            },
            local: None,
        }
    }

    /// One batch: an end of a turn of opencode's own, then what is said of the message.
    #[test]
    fn what_is_said_of_a_message_is_heard_after_an_end_of_opencodes_own() {
        let from = SessionId::parse("0123abcd-0123-4567-89ab-0123456789ab").unwrap();
        let refused = How::Failed {
            kind: Fault::Error,
            why: Some("Internal error: Session already has an active ACP prompt: ses_1".into()),
        };
        let failed = How::Failed {
            kind: Fault::Error,
            why: None,
        };
        let taken = Event::User {
            message: Incoming {
                taken: true,
                text: Some("line\nFix it".into()),
                ..Incoming::default()
            },
            origin: Default::default(),
        };
        let mut editor = Editor::with_buffer(Buffer::from_text("*scratch*", ""));
        for (said, told, lost) in [
            (ended(Some("prompt-7"), refused), Told::Waits, false),
            (taken, Told::Over(Outcome::Sent), false),
            (
                ended(Some("prompt-7"), failed),
                Told::Over(Outcome::Unconfirmed),
                true,
            ),
        ] {
            let mut native = native(editor.add_native_session_buffer("*opencode: a*"));
            let letters = &mut native.composing.letters;
            let letter = Letter {
                from: from.clone(),
                text: "Fix it".into(),
            };
            letters.put(letter, false).unwrap();
            let next = letters.next(Holds::default(), Instant::now(), |letter| {
                Some(format!("line\n{}", letter.text))
            });
            assert!(matches!(next, Next::Write(_)));
            let heard = native.letter_heard(&[ended(None, How::Done), said]);
            assert_eq!(heard.is_some(), lost);
            assert_eq!(native.composing.letters.said_to(&from), Some(told));
        }
    }
}
