//! Taking a native session over (ADR 0281, section 4): its pipes, and what its stream says
//! again of what its transcript drew.
//!
//! Must not depend on: a window or a process; the pipes are this process's own.

use std::collections::HashSet;

use serde_json::json;

#[cfg(unix)]
use super::Adopting;
use super::{drop_repeats, uuid};
use crate::sessions::driver::claude::wire;
use crate::sessions::driver::event::Event;
use crate::sessions::worker::SessionKey;

impl super::Adopting {
    /// One that takes session `key` over, whose process is `process`, for a test.
    pub(in crate::app::sessions::hosting::native) fn taking(
        key: SessionKey,
        process: oso_platform::process::Carried,
    ) -> Self {
        let resume = crate::carry::natives::NativeResume {
            id: "a".to_owned(),
            mode: None,
            model: None,
            effort: None,
            remote: None,
            driver: None,
        };
        let under_way = super::UnderWay {
            resume,
            process,
            asks: Vec::new(),
        };
        Self {
            under_way: std::collections::HashMap::from([(key, under_way)]),
            ..Self::default()
        }
    }
}

/// A line of the CLI's, read as the stream reads it.
fn event(line: &serde_json::Value) -> Event {
    wire::parse(line.to_string().as_bytes())
}

fn assistant(uuid: &str) -> Event {
    event(&json!({
        "type": "assistant",
        "uuid": uuid,
        "message": { "id": uuid, "content": [{ "type": "text", "text": uuid }] },
    }))
}

fn status() -> Event {
    event(&json!({ "type": "system", "subtype": "status", "status": "requesting" }))
}

fn ids(events: &[Event]) -> Vec<Option<&str>> {
    events.iter().map(uuid).collect()
}

/// What the transcript drew is dropped until the first message it did not draw: from there,
/// nothing is, even a message it drew (question 2 (a)).
#[test]
fn repeats_are_dropped_until_the_first_new_message() {
    let seen: HashSet<String> = ["a", "b"].map(str::to_owned).into();
    let mut events = vec![assistant("a"), status(), assistant("b"), assistant("c")];
    events.push(assistant("a"));
    let mut again = Vec::new();
    assert!(drop_repeats(&seen, &mut events, &mut again));
    assert_eq!(ids(&events), [None, Some("c"), Some("a")]);
    assert!(again.is_empty(), "no call: {again:?}");
    // A batch of repeats only: all go, and more may follow.
    let mut events = vec![assistant("a"), assistant("b")];
    assert!(!drop_repeats(&seen, &mut events, &mut again));
    assert!(events.is_empty());
    // A repeat's calls are said again, as its process still runs them (ADR 0312, step 7a-2).
    let mut events = vec![event(&json!({
        "type": "assistant",
        "uuid": "a",
        "message": { "id": "a", "content": [
            { "type": "tool_use", "id": "t1", "name": "Bash", "input": { "command": "make" } },
        ] },
    }))];
    assert!(!drop_repeats(&seen, &mut events, &mut again));
    assert_eq!(again, ["t1"]);
}

/// `n` pipes' read ends, and whether each write end is closed.
#[cfg(unix)]
fn fds(n: usize) -> (Vec<crate::carry::fds::Fd>, Vec<std::io::PipeReader>) {
    (0..n)
        .map(|_| {
            let (reader, writer) = std::io::pipe().unwrap();
            (writer.into(), reader)
        })
        .unzip()
}

#[cfg(unix)]
fn closed(readers: Vec<std::io::PipeReader>) -> bool {
    readers.into_iter().all(|mut reader| {
        let mut byte = [0];
        std::io::Read::read(&mut reader, &mut byte).unwrap() == 0
    })
}

/// Holding the pipes of `carried` sessions.
#[cfg(unix)]
fn holding(carried: usize) -> Adopting {
    Adopting {
        pipes: (0..carried).map(|_| None).collect(),
        ..Adopting::default()
    }
}

/// Pipes past the sessions carried, for none, too few or too many, or a second time, are
/// refused, and close; pipes that fit are held, three a session (ADR 0281).
#[cfg(unix)]
#[test]
fn pipes_are_held_only_for_sessions_carried_that_have_none() {
    let mut adopting = holding(2);
    for (first, count, n) in [(2, 1, 3), (1, 2, 6), (0, 0, 0), (0, 1, 2), (0, 1, 4)] {
        let (given, readers) = fds(n);
        assert!(
            adopting.take_pipes(first, count, given).is_err(),
            "{first}+{count}"
        );
        assert!(closed(readers), "{first}+{count}: refused pipes close");
    }
    let (given, _readers) = fds(3);
    adopting.take_pipes(1, 1, given).unwrap();
    assert!(adopting.pipes[1].is_some() && adopting.pipes[0].is_none());
    let (again, readers) = fds(3);
    assert!(adopting.take_pipes(1, 1, again).is_err());
    assert!(closed(readers));
    assert!(holding(1).take_pipes(usize::MAX, 2, Vec::new()).is_err());
}

/// A process carried over `oso-restart` has the mode it last said: shown at once, and the next
/// process starts with it, as the person's choice (ADR 0281).
#[test]
fn a_carried_process_has_the_mode_it_said() {
    use crate::channel::protocol::mode::PermissionMode::Plan;
    use crate::sessions::native::mode::ModeState;
    let state = ModeState::adopted(Some(Plan));
    assert_eq!(state.in_force(), Some("plan"));
    assert_eq!(state.carried(), Some(Plan));
    assert_eq!(ModeState::adopted(None).carried(), None);
}

/// A session being taken over, its pipes or its host, is so until its stream is here or will
/// not be: a send to it meanwhile is queued as to a process that starts ("A send while a
/// session is being attached, as amended").
#[test]
fn a_session_is_taken_over_until_its_stream_is_here() {
    let process = oso_platform::process::Carried::new(4300, std::time::SystemTime::UNIX_EPOCH);
    assert!(!super::Adopting::default().takes(2));
    let mut adopting = super::Adopting::taking(2, process);
    assert!(adopting.takes(2) && !adopting.takes(3));
    assert_eq!((adopting.pid(2), adopting.pid(3)), (Some(4300), None));
    adopting.under_way.remove(&2);
    assert!(!adopting.takes(2));
    assert_eq!(adopting.pid(2), None);
}
