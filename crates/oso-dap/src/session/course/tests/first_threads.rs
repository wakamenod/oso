//! The first list of threads, which the session asks for right behind `configurationDone`: it is
//! never a stop's, nothing waits for it, and it serves a pause before any stop.
//!
//! Must not depend on: threads or processes; the time is made up.

use super::*;

impl Talk {
    /// Up to a running program whose session has asked for the threads, with no answer yet.
    fn asks_first() -> Self {
        let mut talk = Self::new();
        talk.answer(
            "initialize",
            json!({"supportsConfigurationDoneRequest": true}),
        );
        talk.answer("launch", Value::Null);
        talk.event("initialized", Value::Null);
        assert_eq!(talk.waits_for(), ["configurationDone", "threads"]);
        talk.answer("configurationDone", Value::Null);
        talk
    }
}

/// LLDB answers the first question for the threads with those from before the program ran on. The
/// session asks it, so that a stop's own gets those of the stop, whenever the first is answered.
#[test]
fn the_first_list_of_threads_is_never_a_stop_s() {
    let old = json!({"threads": [{"id": 3, "name": "Thread 1"}]});
    let all = json!({"threads": [{"id": 7, "name": "main"}, {"id": 8, "name": "pool"}]});
    let all_told = |talk: &Talk| {
        let [News::Told(told)] = &talk.news[..] else {
            panic!("{:?}", talk.news);
        };
        assert!(matches!(&told.answer, Answer::Threads(all) if all.len() == 2));
        assert_eq!((told.stop, &told.order), (1, &Order::Threads));
    };
    // Before the stop, before the stop's own answer, and after it.
    for answered in 0..3 {
        let mut talk = Talk::asks_first();
        let first = talk.sent("threads");
        if answered == 0 {
            talk.answer_to(first, old.clone());
        }
        talk.stop(7);
        talk.order(1, Order::Threads);
        if answered == 1 {
            talk.answer_to(first, old.clone());
        }
        assert_eq!(talk.news, [], "{answered}");
        talk.answer("threads", all.clone());
        all_told(&talk);
        if answered == 2 {
            talk.answer_to(first, old.clone());
        }
        all_told(&talk);
        // A pause is of the thread that stopped, not of the old list's.
        talk.order(1, Order::Continue { thread: 7 });
        talk.order(1, Order::Pause);
        assert_eq!(talk.sent[1].2, json!({"threadId": 7}), "{answered}");
    }
}

#[test]
fn nothing_depends_on_the_first_list_of_threads() {
    let mut talk = Talk::asks_first();
    talk.later(WAITS.initialize);
    assert_eq!(*talk.course.state(), State::Running, "no answer");
    talk.refuse("threads");
    assert_eq!(*talk.course.state(), State::Running, "refused");
    let mut talk = Talk::asks_first();
    talk.answer("threads", Value::Null);
    assert_eq!(*talk.course.state(), State::Running, "no list");
    assert_eq!(talk.news, []);
}

/// LLDB gives the list once while the program runs, so a pause before any stop asks for no other.
#[test]
fn a_pause_before_any_stop_uses_the_first_list_of_threads() {
    let first = json!({"threads": [{"id": 3}, {"id": 4}]});
    for answered in [true, false] {
        let mut talk = Talk::asks_first();
        if answered {
            talk.answer("threads", first.clone());
        }
        talk.order(0, Order::Pause);
        talk.order(0, Order::Pause);
        if !answered {
            assert_eq!(talk.waits_for(), ["threads"]);
            talk.answer("threads", first.clone());
        }
        // And again, if the debugger refuses the first.
        for _ in 0..2 {
            assert_eq!(talk.waits_for(), ["pause"], "{answered}");
            assert_eq!(talk.sent[0].2, json!({"threadId": 3}));
            talk.refuse("pause");
            talk.order(0, Order::Pause);
        }
    }
    // It waits only so long, from when it was asked for.
    let mut talk = Talk::asks_first();
    talk.later(WAITS.answer);
    talk.order(0, Order::Pause);
    assert_eq!(talk.course.due(), Some(talk.now + WAITS.answer));
    talk.later(WAITS.answer);
    assert!(matches!(&talk.news[..], [News::Told(told)] if told.order == Order::Pause));
}
