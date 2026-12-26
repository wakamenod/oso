//! Tests of where a loaded conversation meets a host's log: by an id of both, at a turn's start, at a message with
//! no answer yet, and nowhere.
//!
//! Must not depend on: files, threads or a process.

use super::super::reader::lanes::MADE_UP;
use super::super::reader::loading::Loaded;
use super::Seam;
use crate::sessions::driver::event::incoming::Incoming;
use crate::sessions::driver::event::{Block, Event, Message, Part, Partial};

fn asks(text: &str) -> Event {
    Event::User {
        message: Incoming {
            text: Some(text.to_owned()),
            ..Incoming::default()
        },
        origin: Default::default(),
    }
}

fn says(id: &str) -> Event {
    Event::Message(Message {
        id: id.to_owned(),
        uuid: None,
        parent: None,
        blocks: vec![Block::Text(format!("text of {id}"))],
        usage: None,
    })
}

fn wrote(text: &str) -> Event {
    Event::Wrote(text.to_owned())
}

/// What a log or a live stream of `events` holds, all of it there as the load started.
fn seam(events: &[Event]) -> Seam {
    let mut seam = Seam::default();
    events.iter().for_each(|event| seam.take(event));
    seam.load_starts();
    seam
}

/// How many of `events` are before the log's first turn.
fn before(seam: &Seam, events: Vec<Event>) -> Option<usize> {
    let loaded = Loaded {
        events,
        ..Loaded::default()
    };
    seam.before(loaded).map(|loaded| loaded.events.len())
}

#[test]
fn they_meet_at_the_message_that_began_the_turn_of_the_first_id_of_both() {
    let log = seam(&[wrote("two"), says("b"), wrote("three"), says("c")]);
    let loaded = vec![
        asks("one"),
        says("a"),
        asks("two"),
        says("b"),
        asks("three"),
        says("c"),
    ];
    assert_eq!(before(&log, loaded), Some(2));
    // The log lost the start of its first turn: what is lost there shows from the load no more than once.
    let log = seam(&[says("b2")]);
    let loaded = vec![asks("one"), says("a"), asks("two"), says("b1"), says("b2")];
    assert_eq!(before(&log, loaded), Some(2));
}

/// Nothing of the log's first turn was said before the load ended, but its message is there.
#[test]
fn they_meet_at_a_message_with_no_answer_yet() {
    let log = seam(&[wrote("two")]);
    let loaded = vec![asks("one"), says("a"), asks("two")];
    assert_eq!(before(&log, loaded), Some(2));
    // The same words with an answer are an earlier turn: which one the log's is cannot be told.
    let loaded = vec![asks("one"), says("a"), asks("two"), says("b")];
    assert_eq!(before(&log, loaded), None);
}

/// A message that was cancelled before anything was said, and the next.
#[test]
fn of_messages_with_nothing_between_the_logs_first_is_the_turns_start() {
    let loaded = || vec![says("a"), asks("one"), asks("two"), says("b")];
    let both = seam(&[wrote("one"), wrote("two"), says("b")]);
    assert_eq!(before(&both, loaded()), Some(1));
    let second = seam(&[wrote("two"), says("b")]);
    assert_eq!(before(&second, loaded()), Some(2));
}

#[test]
fn a_turn_that_began_before_what_was_loaded_leaves_nothing() {
    let log = seam(&[wrote("one"), says("b")]);
    assert_eq!(before(&log, vec![says("a"), says("b")]), Some(0));
}

#[test]
fn with_nothing_of_both_nothing_is_guessed() {
    let log = seam(&[wrote("other"), says("x")]);
    assert_eq!(before(&log, vec![asks("one"), says("a")]), None);
    // A subagent's message is not the session's own.
    let Event::Message(mut message) = says("a") else {
        unreachable!()
    };
    message.parent = Some("call".to_owned());
    let log = seam(&[Event::Message(message)]);
    assert_eq!(before(&log, vec![asks("one"), says("a")]), Some(2));
}

/// A process that was resumed and given nothing yet: all of the conversation is before it, also as a turn starts
/// while it is loaded.
#[test]
fn a_log_that_held_nothing_as_the_load_started_has_all_of_it_before() {
    let mut log = seam(&[]);
    assert_eq!(before(&log, vec![asks("one"), says("a")]), Some(2));
    log.take(&wrote("two"));
    log.take(&says("b"));
    assert_eq!(before(&log, vec![asks("one"), says("a")]), Some(2));
    let loaded = vec![asks("one"), says("a"), asks("two"), says("b")];
    assert_eq!(before(&log, loaded), Some(2));
}

#[test]
fn it_says_nothing_of_the_conversation_as_it_is_logged() {
    let said = format!("{:?}", seam(&[wrote("secret words"), says("b")]));
    assert!(!said.contains("secret"), "{said}");
}

/// A message that still streams has its id already: the load has the start of the same turn.
#[test]
fn they_meet_at_a_message_still_under_way() {
    let part = |id: &str| {
        Event::Partial(Partial {
            message_id: id.to_owned(),
            parent: None,
            part: Part::Message,
        })
    };
    let log = seam(&[wrote("two"), part("b")]);
    let loaded = || vec![asks("one"), says("a"), asks("two"), says("b")];
    assert_eq!(before(&log, loaded()), Some(2));
    // Nor is a log that holds only such a part empty.
    assert_eq!(before(&seam(&[part("c")]), loaded()), None);
}

/// Where opencode gave no id, each reader makes up its own: the same one names two messages.
#[test]
fn an_id_that_was_made_up_joins_nothing() {
    let made_up = format!("{MADE_UP}0");
    let log = seam(&[wrote("two"), says(&made_up)]);
    let loaded = vec![asks("one"), says(&made_up), asks("two"), says("b")];
    assert_eq!(before(&log, loaded), None);
}
