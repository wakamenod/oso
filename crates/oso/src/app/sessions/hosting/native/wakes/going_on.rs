//! A worker whose turn ended goes on with a message of its own queue (ADR 0302, section 1, as
//! amended), or with one of another agent's that waits for it (ADR 0370, section 3): that end is held, and wakes once the worker goes on no more, by whatever way that
//! came.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - Looked at after each event rather than told: a message taken back, refused or paused, an
//!   interrupt, a stop, and a session that is gone all leave the worker with nothing to go on with,
//!   and no wake is lost.
//! - Claude Code and opencode alike: the queue is oso's own. What Claude Code queues in its own
//!   interface is not known here.

use super::{Native, Turn};
use crate::app::App;
use crate::sessions::identity::SessionId;
use crate::sessions::native::queue::Queue;
use crate::sessions::spaces::SpaceId;
use crate::sessions::worker::SessionKey;

impl Turn {
    /// A message that waited starts the next turn: the end not kept yet was not the last.
    pub(in crate::app::sessions::hosting::native) fn sent_on(&mut self) {
        self.goes_on |= !self.ends.is_empty();
    }
}

impl Native {
    /// Whether the ends to be kept now are followed by a message that waited: one went, or the next
    /// goes by itself.
    pub(super) fn takes_going_on(&mut self) -> bool {
        std::mem::take(&mut self.turn.goes_on) || self.next_goes_by_itself()
    }

    /// Whether a message waits for it that goes by itself.
    fn next_goes_by_itself(&self) -> bool {
        let letter = self.composing.letters.waiting().is_some();
        next_goes(self.composing.queue(), letter)
    }

    /// Whether a turn runs, or comes with no word of the person's.
    pub(super) fn goes_on(&self) -> bool {
        self.stream.is_some()
            && (self.composing.busy
                || self.next_goes_by_itself()
                // Held on opencode, as its work goes on.
                || !self.turn.ends.is_empty())
    }
}

/// Whether a message goes with no word of the person's: the first of the `queue`, or, where that
/// holds none of theirs and is not paused, another agent's, `letter`.
fn next_goes(queue: &Queue, letter: bool) -> bool {
    queue.goes_by_itself() || (letter && queue.is_empty() && queue.paused().is_none())
}

impl App {
    /// Whether a worker of space `at` other than `key`, native or TUI, is in a turn.
    pub(super) fn workers_working(&self, at: usize, key: Option<SessionKey>) -> bool {
        (self.hosting.table().iter())
            .filter(|session| Some(session.key) != key)
            .filter(|session| self.wake_space_of(session).is_some_and(|(of, _)| of == at))
            .any(|session| {
                (self.hosting.natives.map.get(&session.key))
                    .is_some_and(|native| native.composing.busy || native.goes_on())
                    || self.tui_working(session.key)
            })
    }

    /// The held ends of the workers that go on no more wake.
    pub(super) fn let_go_ended(&mut self) {
        let spaces = &self.hosting.natives.waking.spaces;
        let held: Vec<(SpaceId, SessionId)> = (spaces.iter())
            .flat_map(|(space, wakes)| wakes.going_on().map(|id| (space.clone(), id.clone())))
            .collect();
        for (space, id) in held {
            let key = (self.hosting.table().iter())
                .find(|session| session.id == id)
                .map(|session| session.key);
            let letters = &self.hosting.natives.waking.carried_letters;
            let carried = letters.iter().any(|(worker, _)| *worker == id);
            // One a restart carries is not here yet.
            if key.is_some_and(|key| {
                let native = self.hosting.natives.map.get(&key);
                native.is_some_and(Native::goes_on) || self.native_awaited(key) || carried
            }) {
                continue;
            }
            let at = self.watch.spaces().find(&space);
            let working = at.is_some_and(|at| self.workers_working(at, key));
            if let Some(wakes) = self.hosting.natives.waking.spaces.get_mut(&space) {
                wakes.over(&id, working);
            }
            if let Some(at) = at {
                self.draw_wake(at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;
    use std::time::{Instant, SystemTime};

    use oso_core::buffer::Buffer;
    use oso_core::editor::Editor;

    use super::super::super::attached::again;
    use super::super::super::folding::fold;
    use super::super::super::markdown::tests::native;
    use super::{Native, next_goes};
    use crate::carry::host_blob::ToldEnd;
    use crate::sessions::driver::Driver;
    use crate::sessions::driver::event::Event;
    use crate::sessions::driver::event::incoming::Incoming;
    use crate::sessions::driver::event::turn::{Fault, How, TurnEnded};
    use crate::sessions::identity::SessionId;
    use crate::sessions::native::letters::{Letter, Next, Outcome, Told};
    use crate::sessions::native::queue::Queue;
    use crate::sessions::wake::{Ending, Holds, Rule, State, Wakes};

    fn from() -> SessionId {
        SessionId::parse("0123abcd-0123-4567-89ab-0123456789ab").unwrap()
    }

    fn with_letter() -> Native {
        let mut editor = Editor::with_buffer(Buffer::from_text("*scratch*", ""));
        let mut native = native(editor.add_native_session_buffer("*opencode: a*"));
        let letter = Letter {
            from: from(),
            text: "Fix it".into(),
        };
        native.composing.letters.put(letter, false).unwrap();
        native.driver = Driver::Opencode;
        native
    }

    /// The message goes, as the app has it go: its turn starts.
    fn goes(native: &mut Native) {
        let next = (native.composing.letters).next(Holds::default(), Instant::now(), |letter| {
            Some(letter.text.clone())
        });
        assert!(matches!(next, Next::Write(_)), "{next:?}");
        native.turn.sent_on();
    }

    fn ended(how: How) -> Event {
        Event::TurnEnded {
            turn: TurnEnded {
                uuid: Some("prompt-1".into()),
                how,
                ..TurnEnded::default()
            },
            local: None,
        }
    }

    fn failed(why: &str) -> Event {
        ended(How::Failed {
            kind: Fault::Error,
            why: Some(why.into()),
        })
    }

    /// The stream says `event`, as the app takes it.
    fn said(native: &mut Native, event: Event) {
        fold((7, native), None, vec![event], (false, None), true);
    }

    /// The ends to be kept now, and whether the worker goes on after them.
    fn kept(native: &mut Native) -> (usize, bool) {
        let goes_on = native.takes_going_on();
        (std::mem::take(&mut native.turn.ends).len(), goes_on)
    }

    #[test]
    fn an_end_before_another_agents_message_is_held_whether_it_waits_or_went() {
        let mut waits = with_letter();
        said(&mut waits, ended(How::Done));
        assert_eq!(kept(&mut waits), (1, true));

        let mut went = with_letter();
        said(&mut went, ended(How::Done));
        goes(&mut went);
        assert_eq!(kept(&mut went), (1, true));
        said(&mut went, ended(How::Done));
        assert_eq!(kept(&mut went), (1, false), "its own turn was the last");
    }

    /// Behind a queue that is paused or edited it goes only once the person lets that go on, so nothing
    /// is held for it.
    #[test]
    fn a_message_behind_a_paused_or_an_edited_queue_holds_no_end() {
        let mut queue = Queue::default();
        assert!(!next_goes(&queue, false));
        assert!(next_goes(&queue, true));
        queue.ahead("use ls".into());
        assert!(next_goes(&queue, true), "after the person's");
        let first = queue.waiting().next().unwrap().id;
        queue.edit(first);
        assert!(!next_goes(&queue, true), "the person edits theirs");
        queue.give_up_edit();
        queue.interrupted();
        assert!(!next_goes(&queue, true), "paused");
    }

    /// Refused as a turn runs, it waits again and no turn of its failed; as the session ends it is not sent, and the end
    /// held before it wakes, once.
    #[test]
    fn a_message_that_waits_is_refused_and_never_sent_leaves_one_wake() {
        let mut native = with_letter();
        let mut wakes = Wakes::default();
        said(&mut native, ended(How::Done));
        goes(&mut native);
        assert_eq!(kept(&mut native), (1, true));
        let ending = Ending {
            worker: from(),
            name: "proj".into(),
            state: State::TurnEnded,
            took: None,
            cost_usd: None,
            reported: None,
            report: None,
        };
        wakes.goes_on(ending, Rule::End, false);

        let refused = failed("Internal error: Session already has an active ACP prompt: ses_1");
        said(&mut native, refused);
        assert_eq!(kept(&mut native), (0, true), "no end, and it waits again");
        assert!(!wakes.due());

        assert_eq!(native.composing.letters.ended(), Some(from()));
        let told = native.composing.letters.said_to(&from());
        assert_eq!(told, Some(Told::Over(Outcome::NotSent)));
        assert!(!native.next_goes_by_itself());
        wakes.over(&from(), false);
        let text = wakes.take(Instant::now()).expect("due").text();
        assert_eq!(text.matches("proj: turn ended").count(), 1, "{text}");
        assert!(wakes.is_empty());
    }

    /// After a restart the host says again what the oso before heard. If that comes once this oso sent the message, it is of
    /// an earlier prompt: a refusal among it would send the message a second time. What is said of its own prompt counts.
    #[test]
    fn what_a_host_says_again_is_not_of_the_message_that_goes() {
        const REFUSED: &str = "Internal error: Session already has an active ACP prompt: ses_1";
        let of = |number: u32, event| match event {
            Event::TurnEnded { mut turn, local } => {
                turn.uuid = Some(format!("prompt-{number}"));
                Event::TurnEnded { turn, local }
            }
            other => other,
        };
        let taken = |number: u32| Event::User {
            message: Incoming {
                taken: true,
                text: Some("Fix it".into()),
                prompt: NonZeroU32::new(number),
                ..Incoming::default()
            },
            origin: Default::default(),
        };
        let sent = || {
            let mut native = with_letter();
            goes(&mut native);
            native.composing.letters.went_as(Some("prompt-5".into()));
            native
        };
        let told = |native: &Native| native.composing.letters.said_to(&from());
        // Whether the oso before had told of that end or not.
        for retells in [true, false] {
            for (event, own) in [
                (failed(REFUSED), Told::Waits),
                (failed("no"), Told::Over(Outcome::Unconfirmed)),
                (ended(How::Done), Told::Over(Outcome::Sent)),
                (taken(1), Told::Over(Outcome::Sent)),
            ] {
                let end = ToldEnd {
                    result: "prompt-1".into(),
                    at: SystemTime::now(),
                    unseen: false,
                    failed: true,
                };
                let mut again = again(Some(&end), &["prompt-1".into()]).filter(|_| retells);
                let mut native = sent();
                let earlier = vec![of(1, event.clone())];
                fold(
                    (7, &mut native),
                    again.as_mut(),
                    earlier,
                    (false, None),
                    true,
                );
                assert_eq!(told(&native), Some(Told::Goes), "{event:?}");

                let live = match event {
                    Event::User { .. } => taken(5),
                    event => of(5, event),
                };
                said(&mut native, live);
                assert_eq!(told(&native), Some(own));
            }
        }
    }

    /// Any other failure is one, and so is a refusal of what is no message of another agent's.
    #[test]
    fn another_failure_ends_the_turn() {
        let refused = "Session already has an active ACP prompt";
        let mut native = with_letter();
        said(&mut native, failed(refused));
        assert_eq!(kept(&mut native).0, 1, "none goes");
        goes(&mut native);
        said(&mut native, failed("overloaded"));
        assert_eq!(kept(&mut native).0, 1);
    }
    /// Claude Code says that it took the message, on a line with `id`.
    fn took(id: Option<&str>) -> Event {
        Event::User {
            message: Incoming {
                taken: true,
                text: Some("Fix it".into()),
                uuid: id.map(str::to_owned),
                ..Incoming::default()
            },
            origin: Default::default(),
        }
    }

    /// `event`, a turn's end, on a line with `id`.
    fn over(event: Event, id: Option<&str>) -> Event {
        match event {
            Event::TurnEnded { mut turn, local } => {
                turn.uuid = id.map(str::to_owned);
                Event::TurnEnded { turn, local }
            }
            other => other,
        }
    }

    /// A message to a worker on Claude Code: what its host says again counts for nothing, whether it comes before the
    /// message goes or after. A line with no id cannot be told apart: it confirms nothing. Nothing sends it again.
    #[test]
    fn what_claude_codes_host_says_again_is_not_of_the_message_that_goes() {
        let refused = || failed("Internal error: Session already has an active ACP prompt: ses_1");
        let told = |native: &Native| native.composing.letters.said_to(&from());
        for goes_first in [true, false] {
            let sent = || {
                let mut native = with_letter();
                native.driver = Driver::Claude;
                let ids = ["taken-1", "end-1", "end-2", "end-3"].map(str::to_owned);
                native.composing.letters.said_before(ids);
                if goes_first {
                    goes(&mut native);
                }
                let at = if goes_first { Told::Goes } else { Told::Waits };
                for event in [
                    took(Some("taken-1")),
                    over(ended(How::Done), Some("end-1")),
                    over(failed("no"), Some("end-2")),
                    over(refused(), Some("end-3")),
                ] {
                    said(&mut native, event.clone());
                    assert_eq!(told(&native), Some(at), "{event:?}");
                }
                if !goes_first {
                    goes(&mut native);
                }
                native
            };
            for (live, became) in [
                (took(Some("taken-2")), Outcome::Sent),
                (over(ended(How::Done), Some("end-4")), Outcome::Unconfirmed),
                (over(failed("no"), Some("end-4")), Outcome::Unconfirmed),
                (over(refused(), Some("end-4")), Outcome::Unconfirmed),
                (over(ended(How::Done), None), Outcome::Unconfirmed),
            ] {
                let mut native = sent();
                said(&mut native, live.clone());
                assert_eq!(told(&native), Some(Told::Over(became)), "{live:?}");
            }
            let mut native = sent();
            said(&mut native, took(None));
            assert_eq!(told(&native), Some(Told::Goes), "nobody can tell");
        }
    }
}
