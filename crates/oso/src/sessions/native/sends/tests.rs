//! Tests of what the composer says its send key does (ADR 0305, ADR 0308): that it is what the
//! send then does, and its mark and words.
//!
//! Must not depend on: the UI, threads or the stream.

use super::super::queue::{MAX_QUEUED, NotSteered, Queue, Refusal, Run, Sent, Turn};
use super::{Holds, MarkKind, Outcome, Piece, SendKeys, outcome, text_of, words};

fn turn(busy: bool, run: Run) -> Turn {
    Turn {
        busy,
        run,
        leaving: false,
    }
}

/// A queue with `waiting` messages, the first of them edited if `editing`.
fn queue(waiting: usize, editing: bool) -> Queue {
    let mut queue = Queue::default();
    for index in 0..waiting {
        queue.send(format!("m{index}").into(), turn(true, Run::Running));
    }
    if editing {
        let first = queue.waiting().next().unwrap().id;
        queue.edit(first);
    }
    queue
}

fn keys() -> SendKeys {
    SendKeys {
        send: Some("C-c C-c".to_owned()),
        prefix: Some("C-u".to_owned()),
        cancel: Some("C-c C-k".to_owned()),
    }
}

/// Each part's text.
fn said(outcome: Outcome, holds: Holds, keys: &SendKeys) -> Vec<String> {
    words(outcome, holds, keys)
        .iter()
        .map(|part| text_of(part))
        .collect()
}

/// What the mark and the words say is what the send then does, in every state of the queue and
/// the session.
#[test]
fn the_outcome_is_what_the_send_does() {
    for waiting in [0, 1, 2, MAX_QUEUED] {
        for editing in [false, true] {
            if editing && waiting == 0 {
                continue;
            }
            for busy in [false, true] {
                for run in [Run::Starting, Run::Running, Run::Ended] {
                    for (leaving, able) in [
                        (false, Err(NotSteered::Unable)),
                        (true, Err(NotSteered::Unable)),
                        (false, Err(NotSteered::Command)),
                        (false, Ok(())),
                    ] {
                        let at = Turn { busy, run, leaving };
                        let mut queue = queue(waiting, editing);
                        let said = outcome(&queue, at, able);
                        let did = queue.steer("text".into(), at, able);
                        let case = format!("{waiting} {editing} {busy} {run:?} {leaving} {able:?}");
                        let agrees = match said {
                            // The composer's own to say, from its text (ADR 0374).
                            Outcome::Runs => false,
                            Outcome::Sends => matches!(did, Sent::Now(_)),
                            Outcome::PutsBack => did == Sent::PutBack,
                            Outcome::Full => did == Sent::Refused(Refusal::Full),
                            Outcome::Steers => able.is_ok() && matches!(did, Sent::Steered(_)),
                            Outcome::QueuesCommand => {
                                able == Err(NotSteered::Command) && did == Sent::Queued(1)
                            }
                            Outcome::QueuesForTurn(behind) => {
                                run == Run::Running && did == Sent::Queued(behind + 1)
                            }
                            Outcome::QueuesUntilStarts => {
                                run == Run::Starting && did == Sent::Queued(waiting + 1)
                            }
                            Outcome::QueuesUntilRuns => {
                                run == Run::Ended && did == Sent::Queued(waiting + 1)
                            }
                        };
                        assert!(agrees, "{case}: said {said:?}, did {did:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn each_outcome_has_its_mark() {
    let marks = [
        (Outcome::Sends, "›", MarkKind::Sends),
        (Outcome::Steers, "↳", MarkKind::Steers),
        (Outcome::QueuesCommand, "⏸", MarkKind::Queues),
        (Outcome::QueuesForTurn(0), "⏸", MarkKind::Queues),
        (Outcome::QueuesUntilStarts, "⏸", MarkKind::Queues),
        (Outcome::QueuesUntilRuns, "⏸", MarkKind::Queues),
        (Outcome::Full, "⏸", MarkKind::Queues),
        (Outcome::PutsBack, "✎", MarkKind::PutsBack),
        (Outcome::Runs, " ", MarkKind::Runs),
    ];
    for (outcome, mark, kind) in marks {
        assert_eq!((outcome.mark(), outcome.mark_kind()), (mark, kind));
        assert_eq!(oso_core::minibuffer::cells_of(mark), 1, "{mark}");
    }
}

#[test]
fn the_words_say_each_outcome_with_its_keys() {
    let keys = keys();
    let cases: [(Outcome, &[&str]); 10] = [
        (Outcome::Runs, &["C-c C-c runs"]),
        (Outcome::Sends, &["C-c C-c sends"]),
        (
            Outcome::Steers,
            &[
                "C-c C-c steers",
                "C-u C-u C-c C-c queues",
                "C-u C-c C-c stops and sends",
            ],
        ),
        (
            Outcome::QueuesCommand,
            &[
                "C-c C-c queues: commands run between turns",
                "C-u C-c C-c stops and sends",
            ],
        ),
        (
            Outcome::QueuesForTurn(0),
            &[
                "C-c C-c queues for the turn's end",
                "C-u C-c C-c stops and sends",
            ],
        ),
        (
            Outcome::QueuesForTurn(2),
            &["C-c C-c queues behind 2", "C-u C-c C-c stops and sends"],
        ),
        (
            Outcome::QueuesUntilStarts,
            &["C-c C-c queues until it starts"],
        ),
        (
            Outcome::QueuesUntilRuns,
            &["C-c C-c queues until it runs again"],
        ),
        (
            Outcome::PutsBack,
            &["C-c C-c puts it back", "C-c C-k leaves it as it was"],
        ),
        (Outcome::Full, &["queue full"]),
    ];
    for (outcome, says) in cases {
        assert_eq!(said(outcome, Holds::Text, &keys), says, "{outcome:?}");
    }
    // The keys in the key face, the words in the prompt's, the warnings apart.
    let first = &words(Outcome::Sends, Holds::Text, &keys)[0];
    assert_eq!(
        *first,
        [
            Piece::Key("C-c C-c".to_owned()),
            Piece::Words(" sends".to_owned())
        ]
    );
    assert_eq!(
        words(Outcome::Full, Holds::Text, &keys),
        [[Piece::Warning("queue full")]]
    );
}

/// A secret composer sends nothing, whatever the session does, and says so; its mark stays the
/// outcome's.
#[test]
fn a_secret_composer_says_it_sends_nothing() {
    for outcome in [Outcome::Sends, Outcome::QueuesForTurn(1), Outcome::Full] {
        let parts = words(outcome, Holds::Secret, &keys());
        assert_eq!(parts.len(), 1);
        assert_eq!(text_of(&parts[0]), "C-c C-c sends nothing: secret");
        assert_eq!(parts[0].last(), Some(&Piece::Warning("secret")));
    }
}

/// A rebound key is named as bound; an unbound one leaves its part out, and with the send key
/// unbound nothing is said but that the queue is full.
#[test]
fn the_keys_are_named_as_bound_and_an_unbound_ones_part_is_left_out() {
    let rebound = SendKeys {
        send: Some("C-RET".to_owned()),
        prefix: Some("C-x u".to_owned()),
        cancel: None,
    };
    assert_eq!(
        said(Outcome::QueuesForTurn(0), Holds::Text, &rebound),
        [
            "C-RET queues for the turn's end",
            "C-x u C-RET stops and sends"
        ]
    );
    assert_eq!(
        said(Outcome::PutsBack, Holds::Text, &rebound),
        ["C-RET puts it back"]
    );
    let no_prefix = SendKeys {
        prefix: None,
        ..keys()
    };
    assert_eq!(
        said(Outcome::QueuesForTurn(0), Holds::Text, &no_prefix),
        ["C-c C-c queues for the turn's end"]
    );
    let unbound = SendKeys {
        send: None,
        ..keys()
    };
    assert!(said(Outcome::Sends, Holds::Text, &unbound).is_empty());
    assert!(said(Outcome::Sends, Holds::Secret, &unbound).is_empty());
    assert_eq!(said(Outcome::Full, Holds::Text, &unbound), ["queue full"]);
}

/// With nothing written, a turn that runs leaves no word: a send would queue nothing. The other
/// outcomes say what they do with a text.
#[test]
fn an_empty_composer_says_nothing_while_a_turn_runs() {
    let keys = keys();
    for behind in [0, 2] {
        let outcome = Outcome::QueuesForTurn(behind);
        assert!(said(outcome, Holds::Nothing, &keys).is_empty());
    }
    for outcome in [
        Outcome::Sends,
        Outcome::QueuesUntilStarts,
        Outcome::QueuesUntilRuns,
        Outcome::PutsBack,
        Outcome::Full,
    ] {
        assert_eq!(
            said(outcome, Holds::Nothing, &keys),
            said(outcome, Holds::Text, &keys),
            "{outcome:?}"
        );
    }
}
