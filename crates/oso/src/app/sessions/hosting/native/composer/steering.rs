//! A send from a native session's composer into the turn under way (ADR 0303): whether the session
//! takes it so, its write, and why one was queued instead. The queue decides (`queue`), and
//! `sessions::native::steering` says what the process takes.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::collections::VecDeque;
use std::time::Instant;

use super::super::Native;
use super::super::interrupting::Interrupted;
use crate::app::App;
use crate::sessions::driver::request::Request;
use crate::sessions::native::control::Control;
use crate::sessions::native::queue::{MAX_MESSAGE, Message, NotSteered, Run, Sent, Turn};
use crate::sessions::state::Target;
use crate::sessions::stream::NotSent;
use crate::sessions::worker::SessionKey;

/// Which way the person sends the composer's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Way {
    /// `C-c C-c`: into the turn under way, where that takes it.
    Usual,
    /// `C-u C-u C-c C-c`: queued for the end of the turn under way.
    Queue,
    /// `C-u C-c C-c`: ahead of the queue, the turn under way interrupted (ADR 0165, step 2c).
    Now,
}

/// What was typed for the messages sent into a turn whose names stood for something (ADR 0373), by
/// their ids, for one that is dropped unread: the last [`Steered::MOST`], more than may be unread.
#[derive(Debug, Default)]
pub(super) struct Steered(VecDeque<(String, Message)>);

impl Steered {
    const MOST: usize = 16;

    fn note(&mut self, id: &str, message: &Message) {
        if message.typed() == message.text {
            return;
        }
        if self.0.len() >= Self::MOST {
            self.0.pop_front();
        }
        let typed = Message::from(message.typed()).with_outputs(message.outputs.clone());
        self.0.push_back((id.to_owned(), typed));
    }

    /// The messages dropped, by their ids and as sent, as one, a line each.
    pub(super) fn dropped(&mut self, dropped: &[(String, String)]) -> Message {
        let mut outputs = Vec::new();
        let typed_of = |(id, text): &(String, String)| {
            let found = self.0.iter().position(|(of, _)| of == id);
            let typed = found.and_then(|at| self.0.remove(at));
            typed.map_or_else(
                || text.clone(),
                |(_, typed)| {
                    outputs.extend(typed.outputs);
                    typed.text
                },
            )
        };
        let typed: Vec<String> = dropped.iter().map(typed_of).collect();
        let sent: Vec<&str> = dropped.iter().map(|(_, text)| text.as_str()).collect();
        Message::new(sent.join("\n"), &typed.join("\n")).with_outputs(outputs)
    }
}

/// Whether the process of `native` takes `text` into a turn, or why not.
pub(super) fn able(native: &Native, text: &str) -> Result<(), NotSteered> {
    if native.opencode.is_some() {
        return super::super::opencode::able(native, text);
    }
    let takes = native.composing.steering.takes()
        && (native.stream.as_ref()).is_some_and(|stream| stream.gives_ids());
    if !takes {
        return Err(NotSteered::Unable);
    }
    if native.commands.runs(text) {
        return Err(NotSteered::Command);
    }
    if !native.rows.may_steer() {
        return Err(NotSteered::Unread);
    }
    Ok(())
}

/// What the queue of `native` makes of `message`, the person's, sent in `turn` as `way` has it, and why it
/// was not sent into that turn, if that was asked.
pub(super) fn decided(
    native: &mut Native,
    message: Message,
    turn: Turn,
    way: Way,
) -> (Sent, Option<NotSteered>) {
    let able = able(native, &message);
    let queue = &mut native.composing.queue;
    match way {
        Way::Usual => {
            let why = queue.steers(turn, able).err();
            (queue.steer(message, turn, able), why)
        }
        Way::Queue => (queue.send(message, turn), None),
        // opencode gives the model what joined the turn before its next prompt.
        Way::Now if native.opencode.is_none() && native.rows.steer_waits() => {
            let able = able_now(native.control.as_ref(), able);
            (queue.steer_now(message, turn, able), None)
        }
        Way::Now => (queue.send_now(message, turn), None),
    }
}

/// Whether the turn of `native` that ended, as `target` says, left a message sent into it unread:
/// the process starts the next with it at once, so the session is not idle, and nobody is told so.
pub(in crate::app::sessions::hosting::native) fn next_turn_comes(
    native: &mut Native,
    target: &Target,
) -> bool {
    let composing = &mut native.composing;
    if !matches!(target, Target::Idle { .. } | Target::TurnFailed) {
        composing.steering.turn_started();
        return false;
    }
    let now = Instant::now();
    let comes = composing.busy
        && composing
            .steering
            .turn_ended(native.rows.steer_waits(), now);
    if comes {
        composing.turn_since = Some(now);
    }
    comes
}

/// As [`able`] says, for a text sent as the turn is interrupted: only where a request interrupts it, as
/// a signal ends the process.
fn able_now(control: Option<&Control>, able: Result<(), NotSteered>) -> Result<(), NotSteered> {
    let asks = control.is_some_and(|control| control.has(Request::Interrupt));
    able.and(if asks {
        Ok(())
    } else {
        Err(NotSteered::Unable)
    })
}

impl App {
    /// When a native session's next turn, which a message sent into the last one starts, is given
    /// up, if one is waited for.
    pub(in crate::app::sessions::hosting::native) fn steering_deadline(&self) -> Option<Instant> {
        (self.hosting.natives.map.values())
            .filter_map(|native| native.composing.steering.deadline())
            .min()
    }

    /// The sessions whose next turn did not come by `now` are idle: what was sent into the last is
    /// unconfirmed, and nothing is sent again by itself.
    pub(in crate::app::sessions::hosting::native) fn steering_due(&mut self, now: Instant) {
        let idle = Target::Idle { visible: true };
        let mut gave_up = Vec::new();
        for (key, native) in self.hosting.natives.map.iter_mut() {
            if !native.composing.steering.gave_up(now) {
                continue;
            }
            native.rows.steers_given_up();
            native.composing.stream_turn(*key, &idle);
            super::super::sending::sync(&mut self.editor, native);
            gave_up.push(*key);
        }
        for key in gave_up {
            self.tell_turn(key, idle);
            self.write_native_note(key);
            self.request_redraw();
        }
    }

    /// Writes `message` into the turn of native session `key` that runs. Whether it went: else it
    /// stays in the composer, and the echo area says why.
    pub(super) fn steer(&mut self, key: SessionKey, message: &Message) -> bool {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return false;
        };
        let Some(stream) = &native.stream else {
            return false;
        };
        let id = match stream.steer(message) {
            Ok(id) => id,
            Err(why) => {
                self.editor.message(match why {
                    NotSent::Full => "The session is not reading what it is sent; nothing is sent",
                    NotSent::Closed => "The session's input is closed",
                    NotSent::Unable => "The session cannot take that now; nothing is sent",
                });
                return false;
            }
        };
        let change = native.rows.steered(message, &id);
        native.composing.steered.note(&id, message);
        super::super::draw(&mut self.editor, native, change);
        native.spoke = true;
        native.composing.suggestion = None;
        native.composing.steering.sent();
        true
    }

    /// Interrupts the turn of native session `key` and writes `message`, the person's, for the next, which
    /// the process starts with the messages it has not read. Whether it went: else it stays in the
    /// composer.
    pub(super) fn interrupt_and_steer(&mut self, key: SessionKey, message: &Message) -> bool {
        // In this order, so that no turn reads it as it is being cut.
        let interrupted = self.native_interrupt(key, false);
        if !self.steer(key, message) {
            return false;
        }
        self.sent_from_composer(key, message.typed());
        if interrupted == Interrupted::Yes {
            self.editor
                .message("Interrupting the turn: your messages go next, in their order");
        }
        true
    }

    /// Interrupts the turn of native session `key` for the message just put first in its queue.
    pub(super) fn interrupt_for_queued(&mut self, key: SessionKey) {
        let interrupted = self.native_interrupt(key, false);
        let waits = (self.hosting.natives.map.get(&key))
            .is_some_and(|native| native.opencode.is_none() && native.rows.steer_waits());
        if waits {
            // The process starts a turn with those by itself, before the queue's.
            self.editor
                .message("It goes once claude has answered what you sent into the turn");
        } else if interrupted != Interrupted::Yes {
            self.editor.message("It goes first, once the turn ends");
        }
    }

    /// The person's stop dropped the messages `ids` of native session `key` before they were read.
    /// They go back to the composer, one a line, if that is free. Else what the composer holds stays
    /// as it is, and each stands at the transcript's end as dropped, with `M-p` to have it back.
    pub(in crate::app::sessions::hosting::native) fn steers_dropped(
        &mut self,
        key: SessionKey,
        ids: &[String],
    ) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let dropped = native.rows.steers_dropped(ids);
        let message = native.composing.steered.dropped(&dropped);
        let outputs = message.outputs.clone();
        let text = message.into_typed();
        if text.is_empty() && outputs.is_empty() {
            return;
        }
        let program = native.driver.name();
        self.outputs_went(key, &outputs, true);
        // One of outputs alone has no words to put back.
        let back = text.is_empty() || self.put_dropped_back(key, &text);
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            if back {
                native.rows.steers_back(ids);
            }
            // No turn comes with them: the session is idle now, if its turn ended before this.
            if !native.rows.steer_waits() {
                native.composing.steering.no_turn_comes();
            }
            super::super::sending::sync(&mut self.editor, native);
        }
        self.steering_due(Instant::now());
        self.editor.message(match back {
            true => format!("Stopped: what {program} had not read is back in the composer"),
            false => {
                format!("Stopped before {program} read your last message: M-p brings it back")
            }
        });
        self.write_native_note(key);
        self.request_redraw();
    }

    /// Whether native session `key`'s composer holds `text` now: put in if it was free, or there
    /// already, as the oso before put it back.
    fn put_dropped_back(&mut self, key: SessionKey, text: &str) -> bool {
        let composer = (self.hosting.natives.map.get(&key)).and_then(|it| it.composing.buffer);
        let there = (composer.and_then(|id| self.editor.buffer(id)))
            .is_some_and(|it| it.text().len() == text.len() && it.text().to_string() == text);
        if there {
            return true;
        }
        if text.len() > MAX_MESSAGE || !self.composer_free(key) {
            return false;
        }
        self.set_composer_text(key, text);
        self.composer_returns(key);
        true
    }

    /// Says that the person's message was queued as `count`, in `turn`, and `why` it was not sent into
    /// it, if that was asked.
    pub(super) fn say_queued(
        &mut self,
        key: SessionKey,
        count: usize,
        turn: Turn,
        why: Option<NotSteered>,
    ) {
        if let Some(why) = self.why_queued(key, why) {
            return self.editor.message(why);
        }
        let when = match turn.run {
            Run::Running => "C-c C-q goes to the queue",
            Run::Starting if turn.busy => "it goes once the first turn ends",
            Run::Starting => "it goes once the session runs",
            Run::Ended => "the session stopped, so it waits",
        };
        self.editor.message(format!("Queued as {count}: {when}"));
    }

    /// Why the person's message was queued and not sent into the turn, where that is worth a
    /// word: `why`, as the queue has it.
    fn why_queued(&mut self, key: SessionKey, why: Option<NotSteered>) -> Option<&'static str> {
        let native = self.hosting.natives.map.get_mut(&key)?;
        match why? {
            NotSteered::Command => Some("Queued for the turn's end: a command runs between turns"),
            NotSteered::Unread if native.opencode.is_some() => {
                Some("Queued for the turn's end: opencode has not read the last 8 messages yet")
            }
            NotSteered::Unread => {
                Some("Queued for the turn's end: claude has not read the last 8 messages yet")
            }
            NotSteered::Waits => {
                Some("Queued for the turn's end: opencode still takes your last message")
            }
            NotSteered::Unable if native.opencode.is_none() => (native.composing.steering.tell())
                .then_some("This claude takes messages only between turns: queued"),
            NotSteered::Unable | NotSteered::NoTurn | NotSteered::Editing | NotSteered::Behind => {
                None
            }
        }
    }
}
