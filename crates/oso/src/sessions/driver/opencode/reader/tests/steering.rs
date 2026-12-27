//! What became of a message sent into a turn (ADR 0341, step 8.4): each case that leaves it open whether it was
//! read, in which no empty prompt goes, and that one goes at most once.
//!
//! Must not depend on: `app`, threads or a process.

use serde_json::{Value, json};

use super::again::Log;
use super::{CHILD, ROOT, call, childs, chunk, give, own, reader};
use crate::sessions::driver::acp::connection::{PICKED, Sent};
use crate::sessions::driver::acp::handshake;
use crate::sessions::driver::event::ask::QuestionAnswer;
use crate::sessions::driver::event::{Event, Steer};
use crate::sessions::driver::opencode::plugin::lines::How;
use crate::sessions::driver::opencode::reader::{Reader, Told};

/// A session that is open, whose opencode takes messages into a turn, and its log.
struct Session {
    reader: Reader,
    log: Log,
}

fn number(line: &str) -> u64 {
    serde_json::from_str::<Value>(line).unwrap()["id"]
        .as_u64()
        .unwrap()
}

impl Session {
    fn open() -> Self {
        let mut session = Session {
            reader: reader(),
            log: Log::default(),
        };
        let hello = |id| handshake::initialize(id, "1", None);
        let (id, line) = session.reader.send(Sent::Initialize, hello).unwrap();
        session.log.oso(line);
        session.says(&json!({ "id": id, "result": {
            "protocolVersion": 1,
            "agentInfo": { "name": "OpenCode", "version": "2.6.7" },
            "agentCapabilities": { "_meta": { "steering": { "supported": true } } },
            "_meta": { "steering": { "supported": true } },
        }}));
        session.says(&json!({ "id": id + 1, "result": {} }));
        session.reader.word(true);
        assert!(session.reader.steers());
        session
    }

    /// opencode writes `line`: what that tells of messages sent into a turn.
    fn says(&mut self, line: &Value) -> Vec<Steer> {
        self.log.opencode(&mut self.reader, line);
        self.log.gave().iter().filter_map(steer).collect()
    }

    fn prompt(&mut self, text: &str) -> u64 {
        let line = self.reader.message(text).unwrap();
        self.log.oso(line.clone());
        number(&line)
    }

    fn steer(&mut self, text: &str) -> (u64, String) {
        let (line, id) = self.reader.steer(text).unwrap();
        self.log.oso(line.clone());
        (number(&line), id)
    }

    /// A turn that runs, `m1` under way, and a message that joined it.
    fn joined() -> (Self, u64, String) {
        let mut session = Self::open();
        let turn = session.prompt("go");
        session.says(&reply("m1"));
        let (number, id) = session.steer("wait");
        assert_eq!(session.says(&injected(number)), [Steer::Joined(id.clone())]);
        (session, turn, id)
    }

    fn read_on(&mut self) -> Option<String> {
        let line = self.reader.read_on();
        if let Some(line) = &line {
            self.log.oso(line.clone());
        }
        line
    }
}

fn steer(told: &Told) -> Option<Steer> {
    match told {
        Told::Event(Event::Steer(steer)) => Some(steer.clone()),
        _ => None,
    }
}

fn reply(id: &str) -> Value {
    own(&chunk("agent_message", Some(id), "x"))
}

fn injected(id: u64) -> Value {
    json!({ "id": id, "result": { "outcome": "injected" } })
}

fn ends(id: u64, why: &str) -> Value {
    json!({ "id": id, "result": { "stopReason": why } })
}

fn unread(id: &str, sure: bool) -> Vec<Steer> {
    let id = id.to_owned();
    vec![Steer::Unread { id, sure }]
}

#[test]
fn one_that_joined_is_read_by_the_next_message() {
    let (mut session, turn, id) = Session::joined();
    assert_eq!(session.says(&reply("m1")), [], "the message under way");
    assert_eq!(session.says(&reply("m2")), [Steer::Read(id)]);
    assert_eq!(session.says(&ends(turn, "end_turn")), []);
    assert_eq!(session.read_on(), None);
}

#[test]
fn a_thought_reads_it_too() {
    let (mut session, _, id) = Session::joined();
    let thought = own(&chunk("agent_thought", Some("m2"), "hm"));
    assert_eq!(session.says(&thought), [Steer::Read(id)]);
}

/// The empty prompt goes once, whatever its turn comes to, and its number is no other request's.
#[test]
fn one_certainly_unread_gets_one_empty_prompt() {
    let (mut session, turn, id) = Session::joined();
    assert_eq!(session.read_on(), None, "its turn runs");
    assert_eq!(session.says(&ends(turn, "end_turn")), unread(&id, true));
    let line = session.read_on().expect("an empty prompt");
    let sent: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(sent["method"], "session/prompt");
    assert_eq!(sent["params"], json!({ "sessionId": ROOT, "prompt": [] }));
    assert!(number(&line) > PICKED);
    assert_eq!(session.read_on(), None, "it waits for its answer");
    // Its turn said nothing: the message may be read or not, and no second one goes.
    assert_eq!(
        session.says(&ends(number(&line), "end_turn")),
        unread(&id, false)
    );
    assert_eq!(session.read_on(), None);
    let next = session.prompt("next");
    assert_eq!(next, turn + 2, "after the one sent into the turn");
    assert_eq!(session.says(&ends(next, "end_turn")), unread(&id, false));
    assert_eq!(session.read_on(), None);
}

#[test]
fn the_empty_prompts_turn_reads_it() {
    let (mut session, turn, id) = Session::joined();
    session.says(&ends(turn, "end_turn"));
    let line = session.read_on().unwrap();
    assert_eq!(session.says(&reply("m2")), [Steer::Read(id)]);
    assert_eq!(session.says(&ends(number(&line), "end_turn")), []);
}

/// One that joined the empty prompt's turn, unread as that ends, gets one of its own.
#[test]
fn one_sent_into_the_empty_prompts_turn_counts_for_itself() {
    let (mut session, turn, _) = Session::joined();
    session.says(&ends(turn, "end_turn"));
    let first = number(&session.read_on().unwrap());
    session.says(&reply("m2"));
    let (asked, id) = session.steer("and this");
    session.says(&injected(asked));
    assert_eq!(session.says(&ends(first, "end_turn")), unread(&id, true));
    let second = number(&session.read_on().unwrap());
    assert_ne!(first, second);
}

/// Whatever leaves it open whether it was read: it is told so, and nothing is sent.
#[test]
fn in_doubt_nothing_is_sent() {
    let shell = json!({ "rawInput": { "command": "ls" } });
    let runs = json!({ "method": "opencode/session/child_update", "params": {
        "rootSessionId": ROOT, "childSessionId": CHILD, "parentSessionId": ROOT,
        "type": "status", "status": "running" } });
    let compacts = json!({
        "sessionUpdate": "compaction_update", "compactionId": "k", "status": "in_progress" });
    for (what, line) in [
        ("a call", own(&call("c", "in_progress", &shell))),
        ("a call's result", own(&call("c", "completed", &shell))),
        ("a text with no id", own(&chunk("agent_message", None, "y"))),
        (
            "a subagent's text",
            childs(&chunk("agent_message", Some("s1"), "y")),
        ),
        ("a subagent that runs", runs),
        ("a compaction", own(&compacts)),
    ] {
        let (mut session, turn, id) = Session::joined();
        assert_eq!(session.says(&line), [], "{what}");
        let left = session.says(&ends(turn, "end_turn"));
        assert_eq!(left, unread(&id, false), "{what}");
        assert_eq!(session.read_on(), None, "{what}");
    }
}

/// A subagent that ran before the message joined, and says nothing until the end, leaves it open too.
#[test]
fn a_subagent_that_still_runs_leaves_it_open() {
    let mut session = Session::open();
    let turn = session.prompt("go");
    let runs = json!({ "method": "opencode/session/child_update", "params": {
        "rootSessionId": ROOT, "childSessionId": CHILD, "parentSessionId": ROOT,
        "type": "status", "status": "running",
    } });
    session.says(&runs);
    let (asked, id) = session.steer("wait");
    session.says(&injected(asked));
    assert_eq!(session.says(&ends(turn, "end_turn")), unread(&id, false));
    assert_eq!(session.read_on(), None);
}

/// A new message between the send and its answer may have had it or not.
#[test]
fn a_message_before_the_answer_leaves_it_open() {
    let mut session = Session::open();
    let turn = session.prompt("go");
    session.says(&reply("m1"));
    let (asked, id) = session.steer("wait");
    assert_eq!(session.says(&reply("m2")), []);
    session.says(&injected(asked));
    assert_eq!(session.says(&ends(turn, "end_turn")), unread(&id, false));
    assert_eq!(session.read_on(), None);
}

/// So may the request that a call's result between them went with.
#[test]
fn a_call_before_the_answer_leaves_it_open() {
    let mut session = Session::open();
    let turn = session.prompt("go");
    let (asked, id) = session.steer("wait");
    session.says(&own(&call("c", "completed", &json!({}))));
    session.says(&injected(asked));
    assert_eq!(session.says(&ends(turn, "end_turn")), unread(&id, false));
    assert_eq!(session.read_on(), None);
}

/// The answer that comes once the turn is over, or with none open.
#[test]
fn an_answer_after_the_turn_leaves_it_open() {
    let mut session = Session::open();
    let turn = session.prompt("go");
    let (asked, id) = session.steer("wait");
    assert_eq!(session.says(&ends(turn, "end_turn")), []);
    let mut late = vec![Steer::Joined(id.clone())];
    late.extend(unread(&id, false));
    assert_eq!(session.says(&injected(asked)), late);
    assert_eq!(session.read_on(), None);

    let (asked, id) = session.steer("and this");
    let mut late = vec![Steer::Joined(id.clone())];
    late.extend(unread(&id, false));
    assert_eq!(session.says(&injected(asked)), late, "no prompt is open");
    assert_eq!(session.read_on(), None);
}

/// It is certainly unread, and stays with opencode for the person's next message.
#[test]
fn after_a_stop_or_a_failure_nothing_is_sent() {
    for (cancels, end) in [
        (true, "cancelled"),
        // The turn ended by itself before the cancel came.
        (true, "end_turn"),
        (false, "max_tokens"),
        (false, "refusal"),
    ] {
        let (mut session, turn, id) = Session::joined();
        if cancels {
            assert!(!session.reader.cancel().is_empty());
        }
        assert_eq!(session.says(&ends(turn, end)), unread(&id, true), "{end}");
        assert_eq!(session.read_on(), None, "{end}");
    }
}

/// The person's next prompt brought it along: with no new message in that turn, it may have been read, and nothing
/// goes for it, now or in the oso after.
#[test]
fn a_prompt_after_it_leaves_it_open() {
    let (mut session, turn, id) = Session::joined();
    session.reader.cancel();
    assert_eq!(session.says(&ends(turn, "cancelled")), unread(&id, true));
    let next = session.prompt("go on");
    let log = replayed(&session.log);
    let end = ends(next, "end_turn");
    assert_eq!(session.says(&end), unread(&id, false));
    assert_eq!(session.read_on(), None);
    let mut reader = log.0;
    let heard: Vec<Steer> = (give(&mut reader, &end).told.iter())
        .filter_map(steer)
        .collect();
    assert_eq!(heard, unread(&id, false));
}

/// The call `c` of the tool that asks the person, and the form it opens.
fn asks(session: &mut Session) {
    let named = json!({ "name": "question", "kind": "other", "rawInput": {} });
    session.says(&own(&call("c", "in_progress", &named)));
    let option = json!({ "const": "A", "title": "A", "description": "" });
    let form = json!({ "id": 4, "method": "elicitation/create", "params": {
        "mode": "form", "sessionId": ROOT, "toolCallId": "c", "message": "Questions",
        "requestedSchema": { "type": "object", "required": [], "properties": {
            "q0": { "type": "string", "title": "Pick", "description": "Which?", "oneOf": [option] },
            "q0_custom": { "type": "string", "title": "Pick (other)", "description": "" },
        } },
    }});
    session.says(&form);
    let asked = |told: &Told| matches!(told, Told::Event(Event::Request(_)));
    assert!(session.log.gave().iter().any(asked));
}

/// A question of opencode's declined ends its turn, with a message unread that was sent before it or while it
/// waited: no empty prompt starts the turn again that the person ended, now or in the oso after.
#[test]
fn a_question_declined_leaves_it_open_and_nothing_goes() {
    let (mut session, turn, before) = Session::joined();
    asks(&mut session);
    let (asked, meanwhile) = session.steer("and this");
    session.says(&injected(asked));
    let line = session.reader.reject("4").unwrap();
    session.log.oso(line);
    session.says(&own(&call("c", "failed", &json!({}))));
    let mut after = replayed(&session.log).0;
    let end = ends(turn, "cancelled");
    let both = [unread(&before, false), unread(&meanwhile, false)].concat();
    assert_eq!(session.says(&end), both);
    assert_eq!(session.read_on(), None);
    let heard: Vec<Steer> = (give(&mut after, &end).told.iter())
        .filter_map(steer)
        .collect();
    assert_eq!(heard, both);
    assert_eq!(after.read_on(), None);
}

/// As above, with no line of the call's end: that the turn was not over by itself is enough.
#[test]
fn a_declined_questions_turn_gets_no_empty_prompt_whatever_its_call_says() {
    let (mut session, turn, _) = Session::joined();
    asks(&mut session);
    let (asked, _) = session.steer("and this");
    session.says(&injected(asked));
    session.reader.reject("4").unwrap();
    session.says(&ends(turn, "cancelled"));
    assert_eq!(session.read_on(), None);
}

#[test]
fn a_question_answered_goes_on_and_the_next_message_reads_it() {
    let (mut session, turn, _) = Session::joined();
    asks(&mut session);
    let (asked, _) = session.steer("and this");
    session.says(&injected(asked));
    let picked = QuestionAnswer {
        question: "Which?".to_owned(),
        picked: vec!["A".to_owned()],
        own: None,
    };
    assert!(session.reader.accept("4", &[picked]).is_some());
    assert_eq!(session.says(&own(&call("c", "completed", &json!({})))), []);
    assert_eq!(session.says(&reply("m2")).len(), 2, "both are read");
    assert_eq!(session.says(&ends(turn, "end_turn")), []);
}

#[test]
fn a_turn_of_opencodes_own_leaves_it_open() {
    let mut session = Session::open();
    session.says(&reply("m1"));
    let (asked, id) = session.steer("wait");
    session.says(&injected(asked));
    let over = session.reader.over(How::Succeeded, false);
    let unread_now = |event: &Event| matches!(event, Event::Steer(steer) if vec![steer.clone()] == unread(&id, false));
    assert!(over.iter().any(unread_now), "{over:?}");
    assert_eq!(session.read_on(), None);
}

#[test]
fn an_answer_that_is_not_joined_is_told() {
    let no_turn = json!({ "outcome": "promptRequired" });
    let other = json!({ "outcome": "later" });
    for (answer, joined) in [
        (json!({ "result": no_turn }), Some(false)),
        (json!({ "result": other }), None),
        (json!({ "error": { "code": 1, "message": "no" } }), None),
    ] {
        let mut session = Session::open();
        let turn = session.prompt("go");
        let (asked, id) = session.steer("wait");
        assert_eq!(session.reader.steer("two"), None, "one at a time");
        let mut line = answer;
        line["id"] = json!(asked);
        let expected = match joined {
            Some(_) => Steer::NotTaken { id, again: false },
            None => Steer::Unsaid(id),
        };
        assert_eq!(session.says(&line), [expected]);
        assert!(session.reader.steer("two").is_some());
        assert_eq!(session.says(&ends(turn, "end_turn")), []);
        assert_eq!(session.read_on(), None);
    }
}

#[test]
fn at_most_eight_wait_to_be_read() {
    let (mut session, _, _) = Session::joined();
    for _ in 1..super::super::steering::MAX_JOINED {
        let (asked, _) = session.steer("more");
        session.says(&injected(asked));
    }
    assert_eq!(session.reader.steer("too many"), None);
    assert_eq!(session.says(&reply("m2")).len(), 8);
    assert!(session.reader.steer("room again").is_some());
}

/// What the log told of messages sent into a turn, and of prompts, in short.
fn replayed(log: &Log) -> (Reader, Vec<String>) {
    let again = log.again().unwrap();
    let one = |(_, told): &(u64, Told)| match told {
        Told::Event(Event::Wrote(text)) => Some(format!("wrote {text}")),
        Told::Event(Event::Steered { text, id }) => Some(format!("{id} {text}")),
        Told::Event(Event::Steer(steer)) => Some(match steer {
            Steer::Joined(id) => format!("{id} joined"),
            Steer::Read(id) => format!("{id} read"),
            Steer::Unread { id, sure } => format!("{id} unread {sure}"),
            Steer::NotTaken { id, again } => format!("{id} not taken {again}"),
            Steer::Unsaid(id) => format!("{id} unsaid"),
        }),
        _ => None,
    };
    (again.reader, again.told.iter().filter_map(one).collect())
}

/// The oso after knows it by the same id, and in doubt sends nothing for it.
#[test]
fn an_oso_after_sends_nothing_for_it() {
    let (mut session, turn, id) = Session::joined();
    let (mut reader, told) = replayed(&session.log);
    assert_eq!(
        told,
        [
            "wrote go",
            &format!("{id} wait") as &str,
            &format!("{id} joined")
        ]
    );
    reader.word(true);
    let end = ends(turn, "end_turn");
    let heard: Vec<Steer> = (give(&mut reader, &end).told.iter())
        .filter_map(steer)
        .collect();
    assert_eq!(heard, unread(&id, false));
    assert_eq!(reader.read_on(), None);
    // As it does where the turn ended before.
    session.says(&end);
    let (mut reader, _) = replayed(&session.log);
    reader.word(true);
    assert_eq!(reader.read_on(), None);
}

/// One whose answer had not come is asked for still, by its id.
#[test]
fn an_oso_after_hears_the_answer() {
    let mut session = Session::open();
    session.prompt("go");
    let (asked, id) = session.steer("wait");
    let (mut reader, _) = replayed(&session.log);
    let heard: Vec<Steer> = (give(&mut reader, &injected(asked)).told.iter())
        .filter_map(steer)
        .collect();
    assert_eq!(heard, [Steer::Joined(id)]);
}

/// The host need not keep the empty prompt: without its line, its number is no other request's, and its answer
/// ends nothing.
#[test]
fn a_lost_empty_prompt_gives_its_number_to_none() {
    let (mut session, turn, _) = Session::joined();
    session.says(&ends(turn, "end_turn"));
    let empty = number(&session.reader.read_on().unwrap());
    let (mut reader, _) = replayed(&session.log);
    reader.word(true);
    let next = number(&reader.message("next").unwrap());
    assert_eq!(next, turn + 2);
    let heard = give(&mut reader, &ends(empty, "end_turn")).told;
    assert!(
        !(heard.iter()).any(|told| matches!(told, Told::Event(_))),
        "{heard:?}"
    );
    assert!(reader.prompted());
}

/// With its line, it is the prompt that is open, and the next number is as if it were not there.
#[test]
fn an_oso_after_knows_the_empty_prompt() {
    let (mut session, turn, id) = Session::joined();
    session.says(&ends(turn, "end_turn"));
    let empty = number(&session.read_on().unwrap());
    let (mut reader, told) = replayed(&session.log);
    assert!(!told.contains(&"wrote ".to_owned()), "{told:?}");
    assert!(reader.prompted());
    let heard: Vec<Steer> = (give(&mut reader, &ends(empty, "end_turn")).told.iter())
        .filter_map(steer)
        .collect();
    assert_eq!(heard, unread(&id, false));
    reader.word(true);
    assert_eq!(reader.read_on(), None);
    assert_eq!(number(&reader.message("next").unwrap()), turn + 2);
}

/// One that no turn took is the person's to send, unless it went as a message since.
#[test]
fn an_oso_after_offers_only_what_did_not_go_since() {
    let mut session = Session::open();
    let turn = session.prompt("go");
    let (asked, id) = session.steer("wait");
    session.says(&json!({ "id": asked, "result": { "outcome": "promptRequired" } }));
    session.says(&ends(turn, "end_turn"));
    let (_, told) = replayed(&session.log);
    let expected = [
        "wrote go".to_owned(),
        format!("{id} wait"),
        format!("{id} not taken true"),
    ];
    assert_eq!(told, expected);
    session.prompt("wait");
    assert_eq!(replayed(&session.log).1, ["wrote go", "wrote wait"]);
}
