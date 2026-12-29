//! Another agent's message to a worker, in the app (ADR 0370): it goes once the worker is idle and nothing of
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
use crate::sessions::driver::Driver;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::opencode::turns::{named, refused_for_a_turn};
use crate::sessions::hosted::Hosted;
use crate::sessions::identity::SessionId;
use crate::sessions::native::letters::{Letter, Letters, Next, Outcome, Refusal, Told};
use crate::sessions::stream::Stream;
use crate::sessions::tools::message::{given, shown_name, writable};
use crate::sessions::wake::{Holds, LostLetter, Why};
use crate::sessions::worker::SessionKey;

const TARGET: &str = "oso::letters";

/// What an event said of the message that goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app::sessions::hosting::native) enum Heard {
    /// Nothing, or that it was taken.
    Nothing,
    /// opencode refused it because a turn runs: no turn began with it, and it waits again.
    Refused,
    /// The turn ended and nobody knows whether it was read: this one, who wrote it, is to be told.
    Lost(SessionId),
}

impl Native {
    /// What `event` of the stream says of the message that goes, once for all who read it.
    pub(in crate::app::sessions::hosting::native) fn letter_heard(
        &mut self,
        event: &Event,
    ) -> Heard {
        let letters = &mut self.composing.letters;
        let Some(given) = letters.goes() else {
            return Heard::Nothing;
        };
        if self.driver == Driver::Claude {
            return heard_of_claude(letters, event);
        }
        let prompt = match event {
            Event::User { message, .. } => message.prompt.map(|number| named(number.get().into())),
            Event::TurnEnded { turn, .. } => turn.uuid.clone(),
            _ => None,
        };
        // What a host says again after a restart, of an earlier prompt.
        if !letters.is_of(prompt.as_deref()) {
            return Heard::Nothing;
        }
        match event {
            Event::User { message, .. }
                if message.taken && message.text.as_deref() == Some(given) =>
            {
                letters.taken();
            }
            Event::TurnEnded { turn, .. } if refused_for_a_turn(&turn.how) => {
                self.rows.not_taken(given);
                letters.refused_for_a_turn(Instant::now());
                return Heard::Refused;
            }
            // An end of opencode's own says nothing of it: what is said of it may come after.
            Event::TurnEnded { turn, .. } => {
                return letters.turn_ended(turn).map_or(Heard::Nothing, Heard::Lost);
            }
            _ => {}
        }
        Heard::Nothing
    }
}

/// What `event` of Claude Code's says of the message of `letters` that goes. Its messages have no ids that oso knows as it
/// writes them, so that only Claude Code's word that it took this text confirms it, and nothing sends it again: a turn's
/// end before that word leaves it unknown whether it was read. What a host says again of the time before this oso does not count.
fn heard_of_claude(letters: &mut Letters, event: &Event) -> Heard {
    match event {
        Event::User { message, .. }
            if message.taken
                && message.text.as_deref() == letters.goes()
                && letters.says_again(message.uuid.as_deref()) == Some(false) =>
        {
            letters.taken();
            Heard::Nothing
        }
        Event::TurnEnded { turn, .. } if letters.says_again(turn.uuid.as_deref()) != Some(true) => {
            letters.not_known().map_or(Heard::Nothing, Heard::Lost)
        }
        _ => Heard::Nothing,
    }
}

impl App {
    /// The message that went to native session `key` was lost with its turn: `from`, who wrote it, is told, if one was.
    pub(in crate::app::sessions::hosting::native) fn letter_lost(
        &mut self,
        key: SessionKey,
        from: Option<SessionId>,
    ) {
        if let Some(from) = from {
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
                        let prompt = (native.stream.as_ref()).and_then(Stream::last_prompt);
                        native.composing.letters.went_as(prompt);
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
        let name = &sender.name;
        Some(given(session.driver, as_whom, name, id, &letter.text))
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
    use super::Heard;
    use crate::sessions::driver::Driver;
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

    /// An end of a turn of opencode's own, then what is said of the message.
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
        for (said, told, says) in [
            (
                ended(Some("prompt-7"), refused),
                Told::Waits,
                Heard::Refused,
            ),
            (taken, Told::Over(Outcome::Sent), Heard::Nothing),
            (
                ended(Some("prompt-7"), failed),
                Told::Over(Outcome::Unconfirmed),
                Heard::Lost(from.clone()),
            ),
        ] {
            let mut native = native(editor.add_native_session_buffer("*opencode: a*"));
            native.driver = Driver::Opencode;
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
            let heard = [ended(None, How::Done), said].map(|event| native.letter_heard(&event));
            assert_eq!(heard, [Heard::Nothing, says]);
            assert_eq!(native.composing.letters.said_to(&from), Some(told));
        }
    }
}
