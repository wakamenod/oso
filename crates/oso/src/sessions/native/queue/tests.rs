//! The queue's rules (ADR 0165, step 2, Q1 (a)): when a message goes, waits, comes back or is
//! refused, and its rows.
//!
//! Must not depend on: the app; the tests say where the session is.

use super::{
    Held, MAX_MESSAGE, MAX_QUEUED, Move, NotSteered, Pause, Queue, Refusal, Run, Sent, Turn,
};
use crate::sessions::native::render::{QueueKeys, queue_rows};

const IDLE: Turn = Turn {
    busy: false,
    run: Run::Running,
    leaving: false,
};
const BUSY: Turn = Turn { busy: true, ..IDLE };
const STARTING: Turn = Turn {
    busy: true,
    run: Run::Starting,
    leaving: false,
};
const STOPPED: Turn = Turn {
    busy: false,
    run: Run::Ended,
    leaving: false,
};

fn texts(queue: &Queue) -> Vec<&str> {
    queue
        .waiting()
        .map(|queued| queued.message.text.as_str())
        .collect()
}

fn queued(queue: &mut Queue, text: &str) -> u64 {
    assert!(matches!(queue.send(text.into(), BUSY), Sent::Queued(_)));
    queue.waiting().last().unwrap().id
}

#[test]
fn an_idle_session_takes_a_message_at_once_and_a_busy_one_queues_it() {
    let mut queue = Queue::default();
    assert_eq!(queue.send("a".into(), IDLE), Sent::Now("a".into()));
    assert_eq!(queue.send("b".into(), BUSY), Sent::Queued(1));
    assert_eq!(queue.idle(BUSY), None, "only once the turn ends");
    assert_eq!(queue.idle(IDLE).as_deref(), Some("b"));
    assert!(queue.is_empty());
}

#[test]
fn a_message_sent_while_the_session_starts_waits_unpaused_for_its_first_turn() {
    let mut queue = Queue::default();
    assert_eq!(queue.send("a".into(), STARTING), Sent::Queued(1));
    assert_eq!(queue.paused(), None);
    assert_eq!(queue.idle(STARTING), None);
    assert_eq!(queue.idle(IDLE).as_deref(), Some("a"));
}

#[test]
fn empty_long_and_one_too_many_are_refused_and_change_nothing() {
    let mut queue = Queue::default();
    assert_eq!(
        queue.send(" \n".into(), IDLE),
        Sent::Refused(Refusal::Empty)
    );
    let long = "x".repeat(MAX_MESSAGE + 1);
    assert_eq!(
        queue.send(long.into(), IDLE),
        Sent::Refused(Refusal::TooLong)
    );
    for n in 0..MAX_QUEUED {
        queued(&mut queue, &n.to_string());
    }
    queue.failed(None);
    assert_eq!(
        queue.send("late".into(), BUSY),
        Sent::Refused(Refusal::Full)
    );
    assert_eq!(
        queue.paused(),
        Some(Pause::Held),
        "a refusal keeps the pause"
    );
}

#[test]
fn an_edit_put_back_keeps_the_place_and_the_limits() {
    let mut queue = Queue::default();
    let a = queued(&mut queue, "a");
    queued(&mut queue, "b");
    assert_eq!(queue.edit(a).as_deref(), Some("a"));
    assert_eq!(queue.idle(IDLE), None, "the first is being edited");
    assert_eq!(queue.send("".into(), IDLE), Sent::Refused(Refusal::Empty));
    let long = "x".repeat(MAX_MESSAGE + 1);
    assert_eq!(
        queue.send(long.into(), IDLE),
        Sent::Refused(Refusal::TooLong)
    );
    assert_eq!(queue.send("a, better".into(), IDLE), Sent::PutBack);
    assert_eq!(texts(&queue), ["a, better", "b"]);
    // Idle again, the caller asks for the next: the edit held the queue back meanwhile.
    assert_eq!(queue.idle(IDLE).as_deref(), Some("a, better"));
}

#[test]
fn the_message_edited_taken_back_or_dropped_ends_the_edit() {
    let mut queue = Queue::default();
    let a = queued(&mut queue, "a");
    let b = queued(&mut queue, "b");
    queue.edit(a).unwrap();
    assert_eq!(queue.take_back(a).as_deref(), Some("a"));
    assert_eq!(queue.editing(), None);
    queue.edit(b).unwrap();
    assert!(queue.take_back(b).is_some());
    assert_eq!(queue.editing(), None);
    assert_eq!(queue.send("c".into(), IDLE), Sent::Now("c".into()));
}

#[test]
fn a_failed_delivery_pauses_and_the_queues_own_goes_back_first() {
    let mut queue = Queue::default();
    queued(&mut queue, "a");
    queued(&mut queue, "b");
    let first = queue.idle(IDLE).unwrap();
    queue.failed(Some(first));
    assert_eq!(texts(&queue), ["a", "b"]);
    assert_eq!(queue.paused(), Some(Pause::Held));
    assert_eq!(queue.idle(IDLE), None);
    // The person's own text failing pauses too: nothing queued goes ahead of it.
    let Sent::Now(_) = queue.send("mine".into(), IDLE) else {
        panic!("sent now")
    };
    queue.failed(None);
    assert_eq!(texts(&queue), ["a", "b"]);
    assert_eq!(queue.idle(IDLE), None);
}

#[test]
fn a_paused_queue_goes_on_with_the_persons_send_or_an_empty_one() {
    let mut queue = Queue::default();
    queued(&mut queue, "a");
    queue.ended();
    assert_eq!(queue.paused(), Some(Pause::Ended));
    // Still stopped: a send waits, and the queue stays paused.
    assert_eq!(queue.send("b".into(), STOPPED), Sent::Queued(2));
    assert_eq!(queue.paused(), Some(Pause::Ended));
    assert_eq!(
        queue.send("".into(), STOPPED),
        Sent::Refused(Refusal::Empty)
    );
    // Running again and busy with a peer's turn: an empty send resumes, and writes nothing.
    assert_eq!(queue.send("".into(), BUSY), Sent::Resumed);
    assert_eq!(queue.paused(), None);
    assert_eq!(queue.idle(IDLE).as_deref(), Some("a"));
    // Paused and idle: an empty send writes the next at once.
    queue.ended();
    assert_eq!(queue.send("".into(), IDLE), Sent::Next("b".into()));
    // A message the person sends while paused and idle goes, and the rest with it.
    queued(&mut queue, "c");
    queue.failed(None);
    assert_eq!(queue.send("d".into(), IDLE), Sent::Now("d".into()));
    assert_eq!(queue.paused(), None);
}

#[test]
fn nothing_queued_goes_while_a_restart_is_under_way_but_the_persons_send_does() {
    let mut queue = Queue::default();
    queued(&mut queue, "a");
    let leaving = Turn {
        leaving: true,
        ..IDLE
    };
    assert_eq!(queue.idle(leaving), None);
    assert_eq!(queue.send("b".into(), leaving), Sent::Now("b".into()));
    assert_eq!(queue.idle(IDLE).as_deref(), Some("a"));
}

/// What `held` says of `turn`, checked against `idle`, which sends only when nothing holds.
fn held_and_idle(queue: &mut Queue, turn: Turn) -> Option<Held> {
    let held = queue.held(turn);
    let before = queue.waiting().len();
    let sent = queue.idle(turn);
    assert_eq!(sent.is_some(), held.is_none(), "{turn:?}: {held:?}");
    if let Some(text) = sent {
        // Put back first, so that the next case sees the same queue.
        queue.failed(Some(text));
        assert_eq!(queue.send("".into(), BUSY), Sent::Resumed);
    }
    assert_eq!(queue.waiting().len(), before);
    held
}

#[test]
fn why_the_first_does_not_go_is_said_and_idle_agrees() {
    let mut queue = Queue::default();
    assert_eq!(held_and_idle(&mut queue, IDLE), Some(Held::Empty));
    let first = queued(&mut queue, "a");
    queued(&mut queue, "b");
    assert_eq!(held_and_idle(&mut queue, BUSY), Some(Held::Busy));
    let starting = Turn {
        busy: false,
        ..STARTING
    };
    assert_eq!(
        held_and_idle(&mut queue, starting),
        Some(Held::NotRunning(Run::Starting))
    );
    assert_eq!(
        held_and_idle(&mut queue, STOPPED),
        Some(Held::NotRunning(Run::Ended))
    );
    let leaving = Turn {
        leaving: true,
        ..IDLE
    };
    assert_eq!(held_and_idle(&mut queue, leaving), Some(Held::Leaving));
    queue.interrupted();
    assert_eq!(
        held_and_idle(&mut queue, IDLE),
        Some(Held::Paused(Pause::Held))
    );
    // An empty send goes on with it, and the next idle moment sends the first.
    assert_eq!(queue.send("".into(), BUSY), Sent::Resumed);
    assert!(queue.edit(first).is_some());
    assert_eq!(held_and_idle(&mut queue, IDLE), Some(Held::Editing));
    queue.give_up_edit();
    assert_eq!(queue.held(IDLE), None);
    assert_eq!(queue.idle(IDLE).as_deref(), Some("a"));
}

#[test]
fn a_message_is_moved_as_far_as_an_end_by_its_id() {
    let mut queue = Queue::default();
    let a = queued(&mut queue, "a");
    queued(&mut queue, "b");
    let c = queued(&mut queue, "c");
    assert_eq!(queue.shift(c, Move::Down), None, "at the bottom already");
    assert_eq!(queue.shift(c, Move::Up), Some(1));
    assert_eq!(texts(&queue), ["a", "c", "b"]);
    assert_eq!(queue.shift(a, Move::Up), None, "at the top already");
}

/// The rows as the composer has them, point elsewhere, in a window `width` wide.
fn rows(queue: &Queue, width: usize) -> String {
    queue_rows(queue, &QueueKeys::shipped(), false, width)
}

/// The rows with point on them.
fn on_rows(queue: &Queue, width: usize) -> String {
    queue_rows(queue, &QueueKeys::shipped(), true, width)
}

#[test]
fn the_rows_name_each_message_by_its_first_line_and_say_why_none_goes() {
    let mut queue = Queue::default();
    assert_eq!(rows(&queue, 0), "");
    let a = queued(&mut queue, "fix the tests\nthen push");
    queued(&mut queue, "short");
    queue.edit(a).unwrap();
    let shown = rows(&queue, 0);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(
        lines,
        [
            "Queued (2) · C-c C-q goes there",
            "  1. fix the tests… (editing)",
            "  2. short"
        ]
    );
    queue.give_up_edit();
    queue.ended();
    assert!(rows(&queue, 0).starts_with("Queued (2) · the session stopped · C-c C-q goes there\n"));
    queue.failed(None);
    let paused = "Queued (2) · paused, an empty C-c C-c sends the next · C-c C-q goes there\n";
    assert!(rows(&queue, 0).starts_with(paused));
}

#[test]
fn on_its_rows_the_heading_names_the_keys_there_and_the_move_with_two() {
    let mut queue = Queue::default();
    queued(&mut queue, "a");
    let one = "Queued (1) · RET takes back · e edits · d drops\n  1. a\n";
    assert_eq!(on_rows(&queue, 0), one);
    queued(&mut queue, "b");
    let two = "Queued (2) · RET takes back · e edits · d drops · M-<up>/<down> moves\n";
    assert!(on_rows(&queue, 0).starts_with(two));
    // Paused, the keys there still come first: the reason is the composer's.
    queue.failed(None);
    assert!(on_rows(&queue, 0).starts_with(two));
    let keys = QueueKeys {
        go: None,
        up: Some("C-c u".to_owned()),
        down: Some("C-c j".to_owned()),
        ..QueueKeys::shipped()
    };
    let heading = queue_rows(&queue, &keys, true, 0);
    assert!(
        heading.ends_with(" · C-c u/C-c j moves\n  1. a\n  2. b\n"),
        "{heading}"
    );
    let heading = queue_rows(&queue, &keys, false, 0);
    assert!(heading.starts_with("Queued (2) · paused, an empty C-c C-c sends the next\n"));
}

#[test]
fn what_does_not_fit_the_window_is_left_out_whole_or_cut() {
    let mut queue = Queue::default();
    queued(&mut queue, "a");
    let b = queued(&mut queue, &"long words ".repeat(20));
    let heading = |shown: String| shown.lines().next().unwrap().to_owned();
    assert_eq!(
        heading(on_rows(&queue, 60)),
        "Queued (2) · RET takes back · e edits · d drops"
    );
    assert_eq!(
        heading(on_rows(&queue, 10)),
        "Queued (2)",
        "as narrow as it is"
    );
    assert_eq!(heading(rows(&queue, 31)), "Queued (2) · C-c C-q goes there");
    assert_eq!(heading(rows(&queue, 30)), "Queued (2)");
    let shown = rows(&queue, 30);
    assert_eq!(shown.lines().nth(2), Some("  2. long words long words lo…"));
    queue.edit(b).unwrap();
    let shown = rows(&queue, 30);
    assert_eq!(shown.lines().nth(2), Some("  2. long words lon… (editing)"));
    // Unknown, the width cuts nothing.
    assert!(rows(&queue, 0).contains("long words long words long words long words"));
    // Wide characters count their cells.
    let mut queue = Queue::default();
    queued(&mut queue, "漢字漢字漢字漢字漢字");
    assert_eq!(rows(&queue, 14).lines().nth(1), Some("  1. 漢字漢字…"));
}

#[test]
fn a_resume_keeps_the_queue_waiting_for_an_empty_send() {
    let mut queue = Queue::default();
    queued(&mut queue, "a");
    queue.ended();
    queue.resumed();
    assert_eq!(queue.paused(), Some(Pause::Held));
    assert_eq!(queue.idle(IDLE), None, "still the person's to go on");
    assert_eq!(queue.send("".into(), IDLE), Sent::Next("a".into()));
    // A queue that was not paused stays so.
    queue.resumed();
    assert_eq!(queue.paused(), None);
}

#[test]
fn an_interrupt_pauses_the_queue_until_the_person_sends() {
    let mut queue = Queue::default();
    queue.interrupted();
    assert_eq!(queue.paused(), None, "an empty queue has nothing to hold");
    queued(&mut queue, "a");
    queued(&mut queue, "b");
    queue.interrupted();
    assert_eq!(queue.paused(), Some(Pause::Held));
    assert_eq!(queue.idle(IDLE), None);
    assert_eq!(queue.send("".into(), IDLE), Sent::Next("a".into()));
    assert_eq!(queue.idle(IDLE), Some("b".into()));
}

#[test]
fn a_send_now_goes_ahead_of_the_queue_which_then_goes_on() {
    let mut queue = Queue::default();
    queued(&mut queue, "a");
    queue.interrupted();
    assert_eq!(queue.send_now("now".into(), BUSY), Sent::Ahead(2));
    assert_eq!(texts(&queue), ["now", "a"]);
    assert_eq!(queue.paused(), None);
    assert_eq!(queue.idle(BUSY), None, "once the interrupted turn ends");
    assert_eq!(queue.idle(IDLE), Some("now".into()));
    assert_eq!(queue.idle(IDLE), Some("a".into()));
}

#[test]
fn words_put_ahead_go_first_whatever_is_edited_and_the_queue_goes_on() {
    let mut queue = Queue::default();
    let a = queued(&mut queue, "a");
    queue.edit(a);
    assert_eq!(queue.ahead("words".into()), Sent::Ahead(2));
    assert_eq!(queue.idle(IDLE), Some("words".into()));
    assert_eq!(queue.idle(IDLE), None, "the person still edits it");
    queue.give_up_edit();
    assert_eq!(queue.idle(IDLE), Some("a".into()));
}

#[test]
fn a_send_now_with_no_turn_to_interrupt_is_a_send() {
    let mut queue = Queue::default();
    assert_eq!(queue.send_now("a".into(), IDLE), Sent::Now("a".into()));
    assert_eq!(queue.send_now("b".into(), STARTING), Sent::Queued(1));
    assert_eq!(queue.send_now("c".into(), STOPPED), Sent::Queued(2));
    assert_eq!(texts(&queue), ["b", "c"], "behind what waits");
}

#[test]
fn a_send_now_keeps_the_limits_and_waits_for_an_edit() {
    let mut queue = Queue::default();
    assert_eq!(
        queue.send_now(" \n".into(), BUSY),
        Sent::Refused(Refusal::Empty)
    );
    let long = "x".repeat(MAX_MESSAGE + 1);
    assert_eq!(
        queue.send_now(long.into(), BUSY),
        Sent::Refused(Refusal::TooLong)
    );
    let id = queued(&mut queue, "a");
    queue.edit(id);
    assert_eq!(
        queue.send_now("b".into(), BUSY),
        Sent::Refused(Refusal::Editing)
    );
    queue.give_up_edit();
    for n in 1..MAX_QUEUED {
        queued(&mut queue, &n.to_string());
    }
    assert_eq!(
        queue.send_now("b".into(), BUSY),
        Sent::Refused(Refusal::Full)
    );
    assert_eq!(queue.waiting().len(), MAX_QUEUED);
}

#[test]
fn in_the_apps_order_a_send_now_is_not_paused_by_its_own_interrupt() {
    // The app puts it first, then interrupts without pausing: the queue goes on (Q1 (a)).
    let mut queue = Queue::default();
    queued(&mut queue, "a");
    assert_eq!(queue.send_now("now".into(), BUSY), Sent::Ahead(2));
    assert_eq!(queue.paused(), None);
    assert_eq!(queue.idle(IDLE), Some("now".into()));
    assert_eq!(queue.idle(IDLE), Some("a".into()));
    // The person's `C-c C-k` pauses it.
    queued(&mut queue, "b");
    queue.interrupted();
    assert_eq!(queue.idle(IDLE), None);
}

#[test]
fn a_message_confirmed_elsewhere_queues_as_a_new_one_and_leaves_an_edit_as_it_is() {
    let mut queue = Queue::default();
    let a = queued(&mut queue, "a");
    queue.edit(a).unwrap();
    assert_eq!(queue.send_confirmed("why?".into(), BUSY), Sent::Queued(2));
    assert_eq!(queue.editing(), Some(a));
    assert_eq!(texts(&queue), ["a", "why?"]);
    assert_eq!(
        queue.send_confirmed(" ".into(), IDLE),
        Sent::Refused(Refusal::Empty)
    );
    let mut idle = Queue::default();
    assert_eq!(
        idle.send_confirmed("why?".into(), IDLE),
        Sent::Now("why?".into())
    );
}

#[test]
fn a_message_confirmed_elsewhere_leaves_a_paused_queue_paused() {
    let mut queue = Queue::default();
    queued(&mut queue, "a");
    queue.interrupted();
    let paused = queue.paused();
    assert!(paused.is_some());
    assert_eq!(queue.send_confirmed("why?".into(), BUSY), Sent::Queued(2));
    assert_eq!(queue.paused(), paused, "only the person's send goes on");
}

/// A message an oso before did not send, offered again: first, and it goes at the person's word alone,
/// whether its session is taken over or ends and resumes.
#[test]
fn a_message_offered_again_waits_for_the_person() {
    for resumes in [false, true] {
        let mut queue = Queue::default();
        queued(&mut queue, "later");
        queue.failed(Some("first".into()));
        if resumes {
            queue.ended();
            queue.resumed();
        }
        assert_eq!(texts(&queue), ["first", "later"]);
        assert_eq!(queue.idle(IDLE), None, "not by itself");
        assert_eq!(queue.send("".into(), IDLE), Sent::Next("first".into()));
    }
}

/// The person's message goes into the turn under way (ADR 0303), and only then.
#[test]
fn a_steer_goes_into_the_turn_under_way_and_is_a_send_with_none() {
    let mut queue = Queue::default();
    let steered = Sent::Steered("a".into());
    assert_eq!(queue.steer("a".into(), BUSY, Ok(())), steered);
    assert!(queue.is_empty());
    assert_eq!(queue.steer("b".into(), IDLE, Ok(())), Sent::Now("b".into()));
    for turn in [STARTING, STOPPED] {
        let mut queue = Queue::default();
        assert_eq!(queue.steers(turn, Ok(())), Err(NotSteered::NoTurn));
        assert_eq!(queue.steer("c".into(), turn, Ok(())), Sent::Queued(1));
    }
}

/// It never passes the person's messages that wait, and queues where the session cannot take it.
#[test]
fn a_steer_queues_behind_what_waits_and_where_it_is_not_taken() {
    let mut queue = Queue::default();
    queued(&mut queue, "first");
    assert_eq!(queue.steers(BUSY, Ok(())), Err(NotSteered::Behind));
    assert_eq!(queue.steer("second".into(), BUSY, Ok(())), Sent::Queued(2));
    assert_eq!(texts(&queue), ["first", "second"]);
    for why in [NotSteered::Command, NotSteered::Unread, NotSteered::Unable] {
        let mut queue = Queue::default();
        assert_eq!(queue.steers(BUSY, Err(why)), Err(why));
        assert_eq!(queue.steer("x".into(), BUSY, Err(why)), Sent::Queued(1));
    }
}

#[test]
fn a_steer_puts_an_edit_back_and_is_refused_as_a_send_is() {
    let mut queue = Queue::default();
    let id = queued(&mut queue, "first");
    queue.edit(id);
    assert_eq!(queue.steers(BUSY, Ok(())), Err(NotSteered::Editing));
    assert_eq!(queue.steer("again".into(), BUSY, Ok(())), Sent::PutBack);
    assert_eq!(texts(&queue), ["again"]);
    let mut queue = Queue::default();
    let long = "x".repeat(MAX_MESSAGE + 1);
    for (text, why) in [(" \n", Refusal::Empty), (&long, Refusal::TooLong)] {
        let sent = queue.steer(text.into(), BUSY, Ok(()));
        assert_eq!(sent, Sent::Refused(why));
    }
}

/// As any send does, it ends a pause that a failed send left on an empty queue.
#[test]
fn a_steer_ends_the_pause_of_an_empty_queue() {
    let mut queue = Queue::default();
    queue.failed(None);
    assert_eq!(queue.paused(), Some(Pause::Held));
    let _ = queue.steer("a".into(), BUSY, Ok(()));
    assert_eq!(queue.paused(), None);
}

/// A send now after steers not read is written at once, ahead of what is queued, as they are; where it
/// cannot be, or with nothing to interrupt, it is any send now.
#[test]
fn a_send_now_after_steers_is_written_after_them() {
    let mut queue = Queue::default();
    queued(&mut queue, "waits");
    queue.interrupted();
    let sent = queue.steer_now("now".into(), BUSY, Ok(()));
    assert_eq!(sent, Sent::Interrupts("now".into()));
    assert_eq!((texts(&queue), queue.paused()), (vec!["waits"], None));
    let unable = Err(NotSteered::Command);
    let sent = queue.steer_now("/compact".into(), BUSY, unable);
    assert_eq!((sent, texts(&queue)[0]), (Sent::Ahead(2), "/compact"));
    let sent = Queue::default().steer_now("now".into(), IDLE, Ok(()));
    assert_eq!(sent, Sent::Now("now".into()));
    let sent = Queue::default().steer_now(" ".into(), BUSY, Ok(()));
    assert_eq!(sent, Sent::Refused(Refusal::Empty));
}
