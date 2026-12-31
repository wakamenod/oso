//! Anything at all happens to a session, in any order.
//!
//! Must not depend on: threads or processes; the time is made up.

use proptest::prelude::*;

use super::*;
use crate::limits::tests::any_json;

/// Something that happens to a session.
#[derive(Clone, Debug)]
enum Happens {
    /// The oldest request is answered, or refused.
    Answered(bool, Value),
    Event(&'static str, Value),
    Message(Value),
    Order(u64, Order),
    Breakpoints(u8, Vec<u32>),
    Later(u64),
    End,
}

fn any_order() -> impl Strategy<Value = Order> {
    prop_oneof![
        prop::sample::select(MOVES.to_vec()),
        Just(Order::Pause),
        Just(Order::Threads),
        Just(Order::Frames { thread: 7, from: 0 }),
        Just(Order::Scopes { frame: 1 }),
        Just(Order::Variables { of: 1, from: 0 }),
        Just(Order::Place { of: 1 }),
        Just(value(How::Look)),
        Just(value(How::WorkOut)),
    ]
}

fn anything() -> impl Strategy<Value = Happens> {
    let events = [
        "initialized",
        "stopped",
        "continued",
        "exited",
        "terminated",
        "output",
        "process",
        "breakpoint",
        "capabilities",
        "other",
    ];
    let body = prop_oneof![
        Just(Value::Null),
        Just(json!({"threadId": 7, "reason": "step"})),
        any_json(),
    ];
    prop_oneof![
        8 => (any::<bool>(), any_json()).prop_map(|(done, body)| Happens::Answered(done, body)),
        8 => (prop::sample::select(events.to_vec()), body)
            .prop_map(|(name, body)| Happens::Event(name, body)),
        1 => any_json().prop_map(Happens::Message),
        6 => (0..4u64, any_order()).prop_map(|(stop, order)| Happens::Order(stop, order)),
        2 => (0..3u8, prop::collection::vec(0..9u32, 0..3))
            .prop_map(|(file, rows)| Happens::Breakpoints(file, rows)),
        2 => (0..70u64).prop_map(Happens::Later),
        1 => Just(Happens::End),
    ]
}

proptest! {
    /// Whatever happens in whatever order: no panic; stops are numbered on; what is over stays over
    /// and closes in the end; an answer told is of the stop that the program stands at; and at most
    /// one step or one expression to work out is in flight.
    #[test]
    fn whatever_happens_the_session_keeps_its_order(
        all in prop::collection::vec(anything(), 0..60)
    ) {
        let mut talk = Talk::new();
        let mut last = 0;
        for one in all {
            let was_over = talk.course.ending();
            let told = talk.news.len();
            match one {
                Happens::Answered(done, body) => {
                    if let Some((seq, ..)) = (!talk.sent.is_empty()).then(|| talk.sent.remove(0)) {
                        talk.say(json!({"type": "response", "request_seq": seq,
                            "success": done, "body": body}));
                    }
                }
                Happens::Event(name, body) => talk.event(name, body),
                Happens::Message(message) => talk.say(message),
                Happens::Order(stop, order) => talk.order(stop, order),
                Happens::Breakpoints(file, rows) => {
                    talk.breakpoints(&format!("/p/{file}"), &rows);
                }
                Happens::Later(seconds) => talk.later(Duration::from_secs(seconds)),
                Happens::End => talk.end(),
            }
            prop_assert!(!was_over || talk.course.ending());
            if let Some(number) = talk.number() {
                prop_assert!(number >= last);
                last = number;
            }
            for news in &talk.news[told..] {
                if let News::Told(told) = news && told.order != Order::Pause {
                    prop_assert_eq!(Some(told.stop), talk.number());
                }
            }
            let mut steps = 0;
            for waiting in talk.course.waiting.values() {
                if let Asked::Order(stop, order) = &waiting.asked
                    && (order.moves() || order.works_out())
                    && *stop == last
                {
                    steps += 1;
                }
            }
            prop_assert!(steps <= 1);
        }
        talk.end();
        talk.later(WAITS.end);
        prop_assert!(talk.closed);
    }
}
