//! The permission requests' queue, with calls the tests say are found or not.
//!
//! Must not depend on: the app; the tests stand in for its look at the rows.

use std::time::{Duration, Instant};

use serde_json::json;

use super::{
    Answerer, Ask, Asks, Block, Denied, FIND_WITHIN, Given, HOLD_FOR, Look, MAX_GIVEN,
    MAX_PER_SESSION, Made, Outcome, Process, Refused, RequestId,
};
use crate::channel::protocol::permission::Call;
use crate::sessions::driver::event::ask::Plan;
use crate::sessions::driver::event::call::Kind;
use crate::sessions::native::plan::Approving;
use crate::sessions::native::request::questions::{self, Unasked};

/// Process `from`'s request of session `key` about the call `id`, which the CLI names by all
/// three.
pub(crate) fn ask(from: u32, key: u64, id: &str, came: Instant) -> Ask {
    Ask {
        id: RequestId::default(),
        request_id: format!("q{from}-{key}-{id}"),
        from: Process(from),
        key,
        call: Call {
            tool_name: "Bash".into(),
            tool_use_id: id.into(),
            input: None,
        },
        kind: Kind::Run,
        acts: None,
        row: Default::default(),
        input: json!({}),
        person_only: false,
        once: true,
        task: None,
        came,
        held: None,
        made: Made::Call(Box::new(Block::call("Bash", None, came))),
        asked: None,
        shown: None,
    }
}

fn denied(outcomes: &[Outcome]) -> Vec<(String, Denied)> {
    outcomes
        .iter()
        .filter_map(|outcome| match outcome {
            Outcome::Denied(ask, why, _) => Some((ask.call.tool_use_id.clone(), *why)),
            Outcome::Found(_) => None,
        })
        .collect()
}

/// Takes `ask` unless it is refused, and says why it is.
fn push(asks: &mut Asks, ask: Ask) -> Option<Refused> {
    match asks.take(ask) {
        Given::Taken => None,
        Given::Refused(why, _) => Some(why),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_call_is_asked_once_and_a_session_waits_for_a_bounded_few() {
    let now = Instant::now();
    let mut asks = Asks::default();
    assert_eq!(push(&mut asks, ask(1, 7, "t1", now)), None);
    // A turn's calls are asked together, on one stream (ADR 0195).
    assert_eq!(push(&mut asks, ask(1, 7, "t2", now)), None);
    assert_eq!(push(&mut asks, ask(2, 7, "t1", now)), Some(Refused::Again));
    // Another session's call of the same id is its own.
    assert_eq!(push(&mut asks, ask(2, 8, "t1", now)), None);
    for n in 2..MAX_PER_SESSION {
        assert_eq!(push(&mut asks, ask(1, 7, &format!("u{n}"), now)), None);
    }
    assert_eq!(asks.count_waiting(7), MAX_PER_SESSION);
    assert_eq!(push(&mut asks, ask(1, 7, "over", now)), Some(Refused::Many));
}

/// opencode asks about a call as often as it needs: a script about each call of its, one after another or
/// at once, and an edit outside the project about its directory first. Each request is its own there, with
/// an id of its own for its answer; the bound and the one answer an id gets stay (ADR 0341).
#[test]
fn a_call_may_be_asked_about_again_where_a_request_is_known_by_its_own_id() {
    let now = Instant::now();
    let opencodes = |request: &str| Ask {
        once: false,
        request_id: request.into(),
        ..ask(1, 7, "script", now)
    };
    let mut asks = Asks::default();
    assert_eq!(push(&mut asks, opencodes("1")), None);
    assert_eq!(push(&mut asks, opencodes("2")), None);
    assert!(!asks.asks_about(7, "script"), "none is found yet");
    asks.look(now, |_| Look::Made(None));
    asks.unshown().next().unwrap().shown = Some(now);
    let first = asks.take_shown(7, Answerer::Person).unwrap();
    assert_eq!(first.request_id, "1");
    assert!(asks.asks_about(7, "script"), "the second waits");
    assert!(!asks.asks_about(8, "script"), "another session's");
    // One after the answer is asked too.
    assert_eq!(push(&mut asks, opencodes("3")), None);
    asks.unshown().next().unwrap().shown = Some(now);
    let second = asks.take_shown(7, Answerer::Person).unwrap();
    assert_eq!(second.request_id, "2");
    assert_ne!(first.id, second.id, "each has its own id of oso's");
    // An id given before is never answered again, whatever the call.
    assert!(matches!(asks.take(opencodes("2")), Given::Seen));
    assert!(matches!(asks.take(opencodes("3")), Given::Twice(_)));
    assert!(matches!(asks.take(opencodes("3")), Given::Seen));
    for n in 0..MAX_PER_SESSION {
        assert_eq!(push(&mut asks, opencodes(&format!("m{n}"))), None);
    }
    assert_eq!(push(&mut asks, opencodes("over")), Some(Refused::Many));
}

/// The CLI's id of a request is answered once: given again while it waits, oso's request
/// closes and the id is denied once; given again after, nothing more is written (ADR 0195).
#[test]
fn an_id_given_twice_closes_its_request_and_is_answered_once() {
    let now = Instant::now();
    let mut asks = Asks::default();
    assert!(matches!(asks.take(ask(1, 7, "t1", now)), Given::Taken));
    let mut again = ask(1, 7, "t2", now);
    again.request_id = "q1-7-t1".into();
    match asks.take(again) {
        Given::Twice(gone) => assert_eq!(gone.call.tool_use_id, "t1"),
        other => panic!("{other:?}"),
    }
    assert!(asks.is_empty());
    let mut third = ask(1, 7, "t3", now);
    third.request_id = "q1-7-t1".into();
    assert!(matches!(asks.take(third), Given::Seen));
    // Another process's id of the same text is its own.
    let mut other = ask(2, 7, "t4", now);
    other.request_id = "q1-7-t1".into();
    assert!(matches!(asks.take(other), Given::Taken));
    // So is an id answered at once, unasked.
    assert!(asks.given(Process(3), "x"));
    assert!(!asks.given(Process(3), "x"));
    let mut late = ask(3, 9, "t5", now);
    late.request_id = "x".into();
    assert!(matches!(asks.take(late), Given::Seen));
}

#[test]
fn the_ids_given_are_kept_within_a_bound() {
    let mut asks: Asks = Asks::default();
    for n in 0..MAX_GIVEN + 10 {
        assert!(asks.given(Process(1), &format!("id{n}")));
    }
    assert!(!asks.given(Process(1), &format!("id{}", MAX_GIVEN + 9)));
    assert!(asks.given_count() <= MAX_GIVEN);
}

/// A cancel closes the request of that process and id, and no other; one for no request is
/// nothing (ADR 0195, Q3 (a)).
#[test]
fn a_cancel_takes_its_request_out_unanswered() {
    let now = Instant::now();
    let mut asks = Asks::default();
    asks.take(ask(1, 7, "t1", now));
    asks.take(ask(1, 7, "t2", now));
    assert!(
        asks.cancelled(Process(2), "q1-7-t1").is_none(),
        "another process's"
    );
    let gone = asks.cancelled(Process(1), "q1-7-t1").unwrap();
    assert_eq!(gone.call.tool_use_id, "t1");
    assert!(asks.cancelled(Process(1), "q1-7-t1").is_none(), "once");
    assert!(asks.cancelled(Process(1), "nothing").is_none());
    assert_eq!(asks.count_waiting(7), 1);
    // Its call was not answered: asked again, by a later process, it is asked.
    assert_eq!(push(&mut asks, ask(4, 7, "t1", now)), None);
}

#[test]
fn a_sessions_requests_on_two_connections_are_shown_one_at_a_time_in_turn() {
    let start = Instant::now();
    let mut asks = Asks::default();
    asks.push(ask(1, 7, "t1", start));
    asks.push(ask(2, 7, "t2", start));
    assert!(asks.asked().next().is_none(), "none is found yet");
    let found = |_: &Ask| Look::Made(None);
    asks.look(start, found);
    let first: Vec<String> = (asks.unshown())
        .map(|a| a.call.tool_use_id.clone())
        .collect();
    assert_eq!(first, ["t1"]);
    // Both wait for the person, the one shown and the one behind it, until answered.
    let asked =
        |asks: &Asks| -> Vec<String> { asks.asked().map(|(_, id)| id.to_owned()).collect() };
    assert_eq!(asked(&asks), ["t1", "t2"]);
    asks.unshown().next().unwrap().shown = Some(start);
    // The second waits while the first is shown, and is not shown with it.
    assert!(asks.unshown().next().is_none());
    assert_eq!(
        asks.take_shown(7, Answerer::Person)
            .unwrap()
            .call
            .tool_use_id,
        "t1"
    );
    assert_eq!(asked(&asks), ["t2"]);
    let next: Vec<String> = (asks.unshown())
        .map(|a| a.call.tool_use_id.clone())
        .collect();
    assert_eq!(next, ["t2"]);
}

#[test]
fn a_call_that_does_not_show_in_time_is_denied_and_one_found_is_asked_in_turn() {
    let start = Instant::now();
    let mut asks = Asks::default();
    asks.push(ask(1, 7, "t1", start));
    asks.push(ask(2, 8, "t2", start));
    assert_eq!(asks.deadline(), Some(start + FIND_WITHIN));
    let found = |ask: &Ask| match ask.call.tool_use_id.as_str() {
        "t2" => Look::Made(None),
        _ => Look::NotWaiting,
    };
    let outcomes = asks.look(start + Duration::from_millis(10), found);
    assert!(matches!(outcomes.as_slice(), [Outcome::Found(8)]));
    let late = asks.look(start + FIND_WITHIN, found);
    assert_eq!(denied(&late), [("t1".to_owned(), Denied::NotFound)]);
    assert_eq!(asks.deadline(), None, "only found ones wait");
    let next = asks.unshown().next().unwrap();
    assert!(next.to_allow().is_some());
    next.shown = Some(start);
    assert!(asks.unshown().next().is_none(), "it is shown");
    assert!(asks.shown(7).is_none(), "another session's");
    let answered = asks.take_shown(8, Answerer::Person).unwrap();
    assert_eq!(answered.call.tool_use_id, "t2");
    assert!(asks.is_empty());
    // Asked about once.
    assert_eq!(
        push(&mut asks, ask(2, 8, "t2", start)),
        Some(Refused::Again)
    );
}

#[test]
fn a_found_call_that_stops_waiting_or_differs_is_denied_before_it_is_asked() {
    let now = Instant::now();
    let mut asks = Asks::default();
    asks.push(ask(1, 7, "t1", now));
    asks.push(ask(2, 8, "t2", now));
    asks.push(ask(3, 9, "t3", now));
    asks.look(now, |ask| match ask.call.tool_use_id.as_str() {
        "t3" => Look::Differs,
        _ => Look::Made(None),
    });
    let outcomes = asks.look(now, |ask| match ask.key {
        7 => Look::NotWaiting,
        8 => Look::Gone,
        _ => Look::Waits,
    });
    let mut said = denied(&outcomes);
    said.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        said,
        [
            ("t1".to_owned(), Denied::NoLonger),
            ("t2".to_owned(), Denied::Gone)
        ]
    );
    assert!(asks.is_empty());
}

/// A shown request whose call got its result meanwhile, as when the CLI stopped waiting for
/// the bridge, leaves the queue: the app closes its request. One whose call still
/// waits stays shown.
#[test]
fn a_shown_call_that_got_its_result_leaves() {
    let now = Instant::now();
    let mut asks = Asks::default();
    asks.push(ask(1, 7, "t1", now));
    asks.push(ask(2, 8, "t2", now));
    asks.look(now, |_| Look::Made(None));
    for ask in asks.unshown() {
        ask.shown = Some(now);
    }
    let outcomes = asks.look(now, |ask| match ask.key {
        7 => Look::NotWaiting,
        _ => Look::Waits,
    });
    assert_eq!(denied(&outcomes), [("t1".to_owned(), Denied::NoLonger)]);
    let Some(Outcome::Denied(gone, _, found)) = outcomes.first() else {
        panic!("{outcomes:?}");
    };
    assert!(
        *found && gone.shown.is_some(),
        "the app closes what it showed"
    );
    assert!(asks.shown(7).is_none());
    assert!(asks.shown(8).is_some(), "its call still waits");
}

#[test]
fn a_call_is_shown_by_the_block_made_of_it_and_denied_with_none() {
    let now = Instant::now();
    let mut asks = Asks::default();
    let block = Block::call("Bash", Some(&json!({"command": "ls"})), now);
    let mut made = ask(1, 7, "t1", now);
    made.made = Made::Call(Box::new(block.clone()));
    asks.push(made);
    let mut none = ask(2, 7, "t2", now);
    none.made = Made::Nothing;
    asks.push(none);
    let mut plan = ask(3, 8, "t3", now);
    let (text, cut, others) = ("Do it.".to_owned(), false, Vec::new());
    let approving = Approving::new(&Plan { text, cut, others }, 80);
    plan.made = Made::Plan(Box::new(approving));
    asks.push(plan);
    assert_eq!(asks.count(7), 0);
    let outcomes = asks.look(now, |_| Look::Made(None));
    assert_eq!(denied(&outcomes), [("t2".to_owned(), Denied::Unreadable)]);
    // Found, it is as it was made.
    asks.look(now, |_| Look::Made(None));
    assert_eq!((asks.count(7), asks.count(8)), (1, 1));
    for ask in asks.unshown() {
        ask.shown = Some(now);
    }
    let shown = asks.shown(7).unwrap();
    assert_eq!(shown.to_allow().unwrap().block, block);
    assert!(shown.plan().is_none() && matches!(shown.made, Made::Nothing));
    assert!(shown.asking().is_none(), "a call asks no question");
    // A plan is no call, whatever it shows in the conversation (ADR 0353).
    let plan = asks.shown(8).unwrap();
    assert!(plan.to_allow().is_none() && plan.asking().is_none());
    assert_eq!(plan.plan().unwrap().plan().source(), "Do it.");
    assert_eq!(plan.in_block().unwrap().body.text, "  Do it.");
}

/// An `AskUserQuestion` is asked in the conversation by the block made of it, never as a call, and
/// one whose questions were not to be asked is denied with why.
#[test]
fn questions_are_asked_by_their_block_and_unasked_ones_are_denied_saying_why() {
    let now = Instant::now();
    let mut asks = Asks::default();
    let input = json!({"questions": [
        {"question": "Which?", "header": "Scope", "options": [{"label": "A"}, {"label": "B"}]},
        {"question": "And?", "options": [{"label": "C"}]},
    ]});
    let (picks, block) = questions::read(Some(&input)).unwrap();
    let whole = block.clone();
    let mut question = ask(1, 7, "t1", now);
    question.call.tool_name = "AskUserQuestion".into();
    question.made = Made::Questions(Box::new(questions::Asking::new(picks, block)));
    asks.push(question);
    let mut unasked = ask(2, 8, "t2", now);
    unasked.call.tool_name = "AskUserQuestion".into();
    unasked.made = Made::Unasked(Unasked::Questions(5));
    asks.push(unasked);
    let outcomes = asks.look(now, |_| Look::Made(None));
    assert_eq!(
        denied(&outcomes),
        [("t2".to_owned(), Denied::Unasked(Unasked::Questions(5)))]
    );
    for ask in asks.unshown() {
        ask.shown = Some(now);
    }
    let shown = asks.shown(7).unwrap();
    assert!(shown.to_allow().is_none() && shown.plan().is_none());
    assert_eq!(
        *shown.in_block().unwrap().block,
        whole,
        "the block of every question"
    );
    assert_eq!(shown.asking().unwrap().picks().asked().len(), 2);
}

#[test]
fn a_gone_processs_requests_leave() {
    let now = Instant::now();
    let mut asks = Asks::default();
    asks.push(ask(1, 7, "t1", now));
    asks.push(ask(2, 8, "t2", now));
    assert!(asks.remove_where(|ask| ask.key == 99).is_empty());
    let gone = asks.remove_where(|ask| ask.from == Process(1));
    assert_eq!(gone.len(), 1);
    assert!(!asks.is_empty());
}

/// What the queue costs each key with a full table of 256 sessions, as the app looks for each
/// request's call in two maps, its session's rows and their calls: run with `--ignored
/// --nocapture` to see it (ADR 0165, step 2, measured for the PR).
#[test]
#[ignore = "a measurement"]
#[expect(
    clippy::disallowed_macros,
    reason = "the measurement prints what it measured"
)]
fn what_the_queue_costs_a_key() {
    use std::collections::HashMap;
    let now = Instant::now();
    let sessions: HashMap<u64, HashMap<String, ()>> = (0..256)
        .map(|key| (key, (0..64).map(|n| (format!("u{n}"), ())).collect()))
        .collect();
    for waiting in [0, 1, 16, 256] {
        let mut asks = Asks::default();
        for n in 0..waiting {
            asks.push(ask(n, n.into(), &format!("t{n}"), now));
        }
        let rounds = 10_000u32;
        let started = Instant::now();
        for _ in 0..rounds {
            let outcomes = asks.look(now, |ask| {
                match sessions
                    .get(&ask.key)
                    .and_then(|calls| calls.get(&ask.call.tool_use_id))
                {
                    Some(()) => Look::Waits,
                    None => Look::NotWaiting,
                }
            });
            assert!(outcomes.is_empty());
            assert!(asks.unshown().next().is_none());
        }
        let each = started.elapsed() / rounds;
        println!("{waiting} waiting: {each:?} a key");
    }
}

#[test]
fn each_request_taken_gets_an_id_of_osos_that_reads_back() {
    let now = Instant::now();
    let mut asks = Asks::default();
    asks.push(ask(1, 7, "t1", now));
    asks.push(ask(2, 8, "t1", now));
    let found = |_: &Ask| Look::Made(None);
    asks.look(now, found);
    for ask in asks.unshown() {
        ask.shown = Some(now);
    }
    let ids: Vec<String> = [7, 8]
        .into_iter()
        .map(|key| asks.shown(key).unwrap().id.to_string())
        .collect();
    assert_eq!(ids, ["r1", "r2"]);
    assert_eq!(RequestId::parse("r2"), Some(asks.shown(8).unwrap().id));
    for text in [
        "",
        "r",
        "2",
        "r-1",
        "r+1",
        "r01",
        "R1",
        "r1 ",
        " r1",
        "r1x",
        "r99999999999999999999",
    ] {
        assert_eq!(RequestId::parse(text), None, "{text:?}");
    }
    assert_eq!(RequestId::parse("r0"), Some(RequestId::default()));
    // An answer keeps its call as answered lately, by whomever it came from.
    assert!(!asks.answered_lately(7, "t1"));
    let first = asks.shown(7).unwrap().id;
    asks.take_shown(7, Answerer::Person);
    assert!(asks.answered_lately(7, "t1"));
    assert!(!asks.answered_lately(8, "t1"));
    // And who answered it, by its id (ADR 0186): never another session's of that id.
    assert_eq!(asks.answered_by(7, first), Some(Answerer::Person));
    assert_eq!(asks.answered_by(8, first), None);
    let second = asks.shown(8).unwrap().id;
    assert_eq!(asks.answered_by(8, second), None);
    asks.take_shown(8, Answerer::StandIn);
    assert_eq!(asks.answered_by(8, second), Some(Answerer::StandIn));
}

#[test]
fn ids_count_on_from_where_the_app_starts_them_so_that_a_restart_names_none_again() {
    let now = Instant::now();
    let mut asks = Asks::default();
    asks.ids_after(1_000_000);
    // Only the first start counts: ids never go back.
    asks.ids_after(5);
    asks.push(ask(1, 7, "t1", now));
    asks.look(now, |_: &Ask| Look::Made(None));
    for ask in asks.unshown() {
        ask.shown = Some(now);
    }
    assert_eq!(asks.shown(7).unwrap().id.to_string(), "r1000001");
    assert_eq!(
        RequestId::parse("r1000001"),
        Some(asks.shown(7).unwrap().id)
    );
}

/// A call that comes while a plan waits is behind it, in its count: the plan's answer takes the plan
/// alone, and the call is shown next, nothing of it read (ADR 0353).
#[test]
fn a_plans_answer_leaves_the_call_behind_it_unread() {
    let now = Instant::now();
    let mut asks = Asks::default();
    let mut plan = ask(1, 7, "t1", now);
    let (text, cut, others) = ("Do it.".to_owned(), false, Vec::new());
    let approving = Approving::new(&Plan { text, cut, others }, 80);
    plan.made = Made::Plan(Box::new(approving));
    asks.push(plan);
    asks.push(ask(1, 7, "t2", now));
    asks.look(now, |_| Look::Made(None));
    assert_eq!(asks.count(7), 2);
    let shown: Vec<&mut Ask> = asks.unshown().collect();
    assert_eq!(shown.len(), 1, "one at a time");
    for ask in shown {
        ask.shown = Some(now);
    }
    let taken = asks.take_shown(7, Answerer::Person).unwrap();
    assert!(taken.plan().is_some() && taken.call.tool_use_id == "t1");
    assert_eq!(asks.count(7), 1);
    assert!(asks.shown(7).is_none(), "not shown by it");
    // The same key again answers nothing.
    assert!(asks.take_shown(7, Answerer::Person).is_none());
    let next = asks.unshown().next().unwrap();
    assert_eq!(next.call.tool_use_id, "t2");
    let call = next.to_allow().unwrap();
    assert!(!call.reading.may_ask() && !call.allows_call());
}

/// With a plan behind a call, what answers the call takes the call alone: the plan is then shown, nothing
/// of it read, and no question asked before it was shown is of it.
#[test]
fn a_calls_answer_leaves_the_plan_behind_it_unread() {
    let now = Instant::now();
    let mut asks = Asks::default();
    asks.push(ask(1, 7, "t1", now));
    let mut plan = ask(1, 7, "t2", now);
    let (text, cut, others) = ("Do it.".to_owned(), false, Vec::new());
    let approving = Approving::new(&Plan { text, cut, others }, 80);
    plan.made = Made::Plan(Box::new(approving));
    asks.push(plan);
    asks.look(now, |_| Look::Made(None));
    for ask in asks.unshown() {
        ask.shown = Some(now);
    }
    let shown = asks.shown(7).unwrap();
    assert!(shown.to_allow().is_some() && shown.plan().is_none());
    assert_eq!(asks.count(7), 2);
    let taken = asks.take_shown(7, Answerer::Person).unwrap();
    assert_eq!(taken.call.tool_use_id, "t1");
    assert!(asks.shown(7).is_none(), "the plan is not shown by it");
    // The same key again answers nothing.
    assert!(asks.take_shown(7, Answerer::Person).is_none());
    let next = asks.unshown().next().unwrap();
    let reading = next.plan().unwrap().plan().reading();
    assert!(!reading.may_ask() && !reading.allows());
}

/// opencode's own request about a script's call, which oso's plugin mostly answers, is held: until then nothing counts,
/// shows or tells it, and one that is never taken back is asked by the clock alone (ADR 0341).
#[test]
fn a_held_request_is_asked_when_it_is_not_taken_back() {
    let now = Instant::now();
    let held = |request: &str, came: Instant| Ask {
        once: false,
        request_id: request.into(),
        held: Some(came + HOLD_FOR),
        ..ask(1, 7, "script", came)
    };
    let mut asks = Asks::default();
    assert_eq!(push(&mut asks, held("1", now)), None);
    let unseen = |asks: &mut Asks, at: Instant| {
        assert!(asks.look(at, |_| Look::Made(None)).is_empty());
        assert_eq!((asks.count(7), asks.unshown().count()), (0, 0));
        assert!(!asks.asks_about(7, "script") && asks.shown(7).is_none());
    };
    unseen(&mut asks, now);
    assert_eq!(asks.deadline(), Some(now + HOLD_FOR));
    unseen(&mut asks, now + HOLD_FOR - Duration::from_millis(1));
    // Nothing came of it but the time.
    let outcomes = asks.look(now + HOLD_FOR, |_| Look::Made(None));
    assert!(matches!(outcomes[..], [Outcome::Found(7)]));
    assert_eq!((asks.count(7), asks.unshown().count()), (1, 1));
    assert_eq!(asks.deadline(), None);

    // One taken back leaves with nothing asked, and the next is asked at once.
    let mut asks = Asks::default();
    assert_eq!(push(&mut asks, held("1", now)), None);
    unseen(&mut asks, now);
    let gone = asks.cancelled(Process(1), "1").unwrap();
    assert!(gone.asked.is_none() && gone.shown.is_none());
    assert!(asks.is_empty());

    // One whose call does not show is denied when any is, held or not.
    assert_eq!(push(&mut asks, held("2", now)), None);
    assert!(asks.look(now + HOLD_FOR, |_| Look::NotWaiting).is_empty());
    assert_eq!(asks.deadline(), Some(now + FIND_WITHIN));
    let outcomes = asks.look(now + FIND_WITHIN, |_| Look::NotWaiting);
    assert_eq!(denied(&outcomes), [("script".to_owned(), Denied::NotFound)]);
}
