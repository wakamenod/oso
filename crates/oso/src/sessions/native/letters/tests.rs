//! The tests of the place where another agent's message waits.
//!
//! Must not depend on: the app, threads or the stream.

use std::time::{Duration, Instant};

use super::{Given, Letter, Letters, Next, Outcome, Refusal, Told};
use crate::sessions::driver::event::turn::{Fault, How, TurnEnded};
use crate::sessions::identity::SessionId;
use crate::sessions::wake::{Holds, Why};

fn who(byte: u8) -> SessionId {
    SessionId::from_random([byte; 16])
}

fn letter(from: u8, text: &str) -> Letter {
    Letter {
        from: who(from),
        text: text.into(),
    }
}

const FREE: Holds = Holds {
    off: false,
    busy: false,
    persons_queued: false,
    request: false,
    paused: false,
    typed_ago: None,
};

/// What `letters` does at `now` for a sender that may write.
fn next(letters: &mut Letters, holds: Holds, now: Instant) -> Next {
    letters.next(holds, now, |letter| Some(format!("line\n{}", letter.text)))
}

/// What the senders of these tests are told became of the last message.
fn over(letters: &Letters) -> Option<Outcome> {
    let told = [1, 2].map(|from| letters.said_to(&who(from)));
    told.into_iter().flatten().find_map(|told| match told {
        Told::Over(outcome) => Some(outcome),
        Told::Waits | Told::Goes => None,
    })
}

/// The message of `letters` goes now.
fn goes(letters: &mut Letters) -> bool {
    matches!(next(letters, FREE, Instant::now()), Next::Write(_))
}

#[test]
fn one_waits_and_only_its_sender_replaces_it() {
    let mut letters = Letters::default();
    assert_eq!(letters.put(letter(1, "a"), true), Ok(false));
    assert_eq!(letters.put(letter(1, "b"), false), Err(Refusal::OwnWaits));
    for replace in [false, true] {
        assert_eq!(
            letters.put(letter(2, "c"), replace),
            Err(Refusal::AnothersWaits)
        );
    }
    assert_eq!(letters.waiting().unwrap().text, "a");
    assert!(Refusal::OwnWaits.why().contains("replace: true"));
    assert!(!Refusal::AnothersWaits.why().contains("replace"));
    assert_eq!(letters.put(letter(1, "b"), true), Ok(true));
    assert_eq!(
        next(&mut letters, FREE, Instant::now()),
        Next::Write(Given("line\nb".into()))
    );
    assert_eq!(letters.goes(), Some("line\nb"));
    for replace in [false, true] {
        assert_eq!(letters.put(letter(1, "d"), replace), Err(Refusal::Goes));
    }
    letters.taken();
    assert_eq!(letters.put(letter(2, "c"), false), Ok(false));
}

#[test]
fn everything_of_the_persons_comes_before_it() {
    let held = [
        (Holds { busy: true, ..FREE }, Why::Busy),
        (
            Holds {
                persons_queued: true,
                ..FREE
            },
            Why::PersonsQueued,
        ),
        (
            Holds {
                request: true,
                ..FREE
            },
            Why::Request,
        ),
        (
            Holds {
                paused: true,
                ..FREE
            },
            Why::Paused,
        ),
        (
            Holds {
                typed_ago: Some(Duration::from_secs(5)),
                ..FREE
            },
            Why::Typing(Duration::from_secs(15)),
        ),
    ];
    let now = Instant::now();
    let mut letters = Letters::default();
    assert_eq!(next(&mut letters, held[0].0, now), Next::Nothing);
    letters.put(letter(1, "a"), false).unwrap();
    for (holds, why) in held {
        let left = matches!(why, Why::Typing(_)).then_some(Duration::from_secs(15));
        assert_eq!(next(&mut letters, holds, now), Next::Wait(why, left));
        assert!(letters.waiting().is_some());
    }
    let long_ago = Holds {
        typed_ago: Some(Duration::from_secs(20)),
        ..FREE
    };
    assert!(matches!(next(&mut letters, long_ago, now), Next::Write(_)));
    assert_eq!(next(&mut letters, FREE, now), Next::Nothing, "it goes once");
}

#[test]
fn who_may_write_is_judged_as_it_goes() {
    let now = Instant::now();
    let mut letters = Letters::default();
    letters.put(letter(1, "a"), false).unwrap();
    let busy = Holds { busy: true, ..FREE };
    let held = letters.next(busy, now, |_| panic!("judged while it waits"));
    assert_eq!(held, Next::Wait(Why::Busy, None));
    assert_eq!(letters.next(FREE, now, |_| None), Next::NotAllowed(who(1)));
    assert_eq!(over(&letters), Some(Outcome::NotAllowed));
    assert!(!goes(&mut letters));
}

#[test]
fn one_refused_for_a_turn_waits_again_and_no_other_does() {
    let start = Instant::now();
    let mut letters = Letters::default();
    letters.put(letter(1, "a"), false).unwrap();
    assert!(goes(&mut letters));
    // Each time longer, and never more than a minute, so that a turn oso knows nothing of brings no storm.
    let mut now = start;
    for wait in [2, 4, 8, 16, 32, 60, 60, 60, 60, 60, 60] {
        letters.refused_for_a_turn(now);
        assert_eq!(over(&letters), None);
        let wait = Duration::from_secs(wait);
        assert_eq!(
            next(&mut letters, FREE, now),
            Next::Wait(Why::Busy, Some(wait))
        );
        now += wait;
        assert_eq!(
            next(&mut letters, FREE, now),
            Next::Write(Given("line\na".into()))
        );
    }
    assert_eq!(letters.not_written(), Some(who(1)));
    assert_eq!(over(&letters), Some(Outcome::NotSent));
    assert!(!goes(&mut letters));
    // Nothing goes, so nothing is told of.
    letters.taken();
    letters.refused_for_a_turn(now);
    assert_eq!((letters.not_written(), letters.ended()), (None, None));
    assert_eq!(over(&letters), Some(Outcome::NotSent));
    // The next one does not wait for what the last one was refused for.
    letters.put(letter(1, "b"), false).unwrap();
    assert!(goes(&mut letters));
}

#[test]
fn its_sender_is_told_of_one_dropped_or_ended_with_its_session() {
    let mut letters = Letters::default();
    assert_eq!(letters.drop_waiting(), None);
    letters.put(letter(1, "a"), false).unwrap();
    assert_eq!(letters.drop_waiting(), Some(who(1)));
    assert_eq!(over(&letters), Some(Outcome::Dropped));
    for written in [false, true] {
        letters.put(letter(2, "b"), false).unwrap();
        assert_eq!(over(&letters), None, "a new one waits");
        if written {
            assert!(goes(&mut letters));
            assert_eq!(letters.drop_waiting(), None, "it is on its way");
        }
        assert_eq!(letters.ended(), Some(who(2)));
        // Written, it may have been read: its sender must not take it for one to send again.
        let outcome = [Outcome::NotSent, Outcome::Unconfirmed][usize::from(written)];
        assert_eq!(over(&letters), Some(outcome));
    }
}

#[test]
fn only_who_wrote_it_is_told_of_it() {
    let mut letters = Letters::default();
    let told = |letters: &Letters, expected| {
        assert_eq!(letters.said_to(&who(1)), expected);
        assert_eq!(letters.said_to(&who(2)), None, "another session");
    };
    told(&letters, None);
    letters.put(letter(1, "a"), false).unwrap();
    told(&letters, Some(Told::Waits));
    assert!(goes(&mut letters));
    told(&letters, Some(Told::Goes));
    letters.taken();
    told(&letters, Some(Told::Over(Outcome::Sent)));
    // The next one's sender learns nothing of the one before, nor does that one's of the next.
    letters.put(letter(2, "b"), false).unwrap();
    assert_eq!(letters.said_to(&who(1)), None);
    assert_eq!(letters.said_to(&who(2)), Some(Told::Waits));
}

#[test]
fn a_turn_that_ended_well_never_says_that_its_message_was_not_sent() {
    let mut letters = Letters::default();
    let end = |name: Option<&str>, how| TurnEnded {
        uuid: name.map(str::to_owned),
        how,
        ..TurnEnded::default()
    };
    let failed = How::Failed {
        kind: Fault::Error,
        why: None,
    };
    for (how, told, outcome) in [
        (How::Done, None, Outcome::Sent),
        (failed.clone(), Some(who(1)), Outcome::Unconfirmed),
    ] {
        let its = end(Some("prompt-7"), how);
        letters.put(letter(1, "a"), false).unwrap();
        assert_eq!(
            letters.turn_ended(&its),
            None,
            "it waits: the turn is another's"
        );
        assert!(letters.waiting().is_some());
        assert!(goes(&mut letters));
        // What a restart carries is what waits: one written is never written again.
        assert_eq!(letters.waiting(), None);
        // Turns of opencode's own, heard just after it was written.
        for how in [How::Done, failed.clone()] {
            assert_eq!(letters.turn_ended(&end(None, how)), None);
            assert!(letters.goes().is_some());
        }
        assert_eq!(letters.turn_ended(&its), told);
        assert_eq!(over(&letters), Some(outcome));
    }
}

#[test]
fn no_debug_line_holds_its_words() {
    let mut letters = Letters::default();
    letters.put(letter(1, "sesame"), false).unwrap();
    let waits = format!("{letters:?}");
    let written = next(&mut letters, FREE, Instant::now());
    for line in [waits, format!("{written:?}"), format!("{letters:?}")] {
        assert!(!line.contains("sesame"), "{line}");
    }
}
