//! Whose plugin a connection is, by peers made here and one a real socket names.
//!
//! Must not depend on: a window or a running agent.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

#[cfg(unix)]
use oso_platform::control::ControlStream;
use oso_platform::control::{Peer, PeerProcess};

use super::{Early, HELD, MAX_HELD, MAX_OPEN, NotTaken, Plugins};
use crate::channel::{Connection, Say};
use crate::sessions::bridge::{Runs, Starts};
use crate::sessions::driver::opencode::plugin::lines::How;
use crate::sessions::driver::opencode::plugin::state::{Change, Standing};
use crate::sessions::worker::SessionKey;

const HELLO: &str = r#"{"oso":1,"hook":true,"directory":"/d","running":[]}"#;
const KEY: SessionKey = 1;
/// The process of session 1.
const RUNS: Runs = Runs {
    pid: 100,
    carried: false,
    started: None,
};

const fn connection(number: u64) -> Connection {
    Connection { run: 1, number }
}

fn peer(pid: u32, parent: u32) -> Peer {
    Peer {
        process: Some(PeerProcess::new(pid, Some("opencode"))),
        parent: Some(PeerProcess::new(parent, Some("opencode"))),
        runs_this_program: false,
    }
}

/// Session 1, whose process is 100, waiting for its plugin.
fn waiting() -> Plugins {
    let mut plugins = Plugins::default();
    plugins.wait_for(KEY, true);
    plugins
}

/// What came of `peer`'s connection `number`, and what it is told while it is open.
fn come(
    plugins: &mut Plugins,
    number: u64,
    peer: &Peer,
    first: &str,
) -> (Result<(), NotTaken>, Receiver<String>) {
    let (say, told) = Say::heard();
    let starts = Starts {
        process: Some(std::time::SystemTime::UNIX_EPOCH),
        parent: None,
    };
    let child = |key| (key == KEY).then_some(RUNS);
    let from = (peer, starts, Some(100));
    let taken = plugins.came(
        connection(number),
        from,
        (first, say),
        child,
        Instant::now(),
    );
    (taken.map(|_| ()), told)
}

fn is_open(told: &Receiver<String>) -> bool {
    told.try_recv() == Err(TryRecvError::Empty)
}

/// With no room for more, those held still wait for their session's process: the real plugin is
/// among them.
#[test]
fn as_many_as_are_held_wait_until_the_sessions_process_is_known() {
    let mut plugins = waiting();
    let now = Instant::now();
    for number in 0..MAX_HELD {
        assert!(plugins.has_room(), "{number}");
        plugins.1.push(Early {
            connection: connection(number as u64),
            peer: peer(900, 100),
            starts: Starts::default(),
            above: None,
            first: HELLO.to_owned(),
            say: Say::heard().0,
            reply: std::sync::mpsc::channel().0,
            until: now + HELD,
        });
    }
    assert!(!plugins.has_room());
    let unknown = plugins.waits(|_| None);
    assert!(unknown);
    assert!(plugins.next_early(unknown, now).is_none());
    assert_eq!(plugins.1.len(), MAX_HELD);
    let known = plugins.waits(|_| Some(RUNS));
    let judged = std::iter::from_fn(|| plugins.next_early(known, now)).count();
    assert_eq!(judged, MAX_HELD, "each once its process is known");
}

#[test]
fn a_sessions_plugin_is_taken_and_its_turns_are_the_sessions() {
    let mut plugins = waiting();
    let (taken, told) = come(&mut plugins, 1, &peer(900, 100), HELLO);
    assert_eq!(taken, Ok(()));
    assert!(is_open(&told));
    assert!(plugins.0[0].open[0].1.say("a line".to_owned()));
    assert_eq!(told.try_recv().as_deref(), Ok("a line"));
    let started = r#"{"type":"session.execution.started","session":"ses_a"}"#;
    let change = Change::Started("ses_a".to_owned());
    assert_eq!(plugins.said(connection(1), started), Some((KEY, change)));
    let idle = r#"{"type":"idle","session":"ses_a"}"#;
    let change = Change::Ended("ses_a".to_owned(), How::Unsaid);
    assert_eq!(plugins.said(connection(1), idle), Some((KEY, change)));
    assert_eq!(plugins.said(connection(2), started), None, "not taken");
    let now = Instant::now();
    assert_eq!(plugins.0[0].word.standing(now), Standing::Stands);
    plugins.gone(connection(1), now);
    assert!(!is_open(&told));
    assert_eq!(plugins.0[0].word.standing(now), Standing::Away);
}

#[test]
fn a_connection_that_is_not_the_sessions_plugin_is_refused_and_says_why() {
    let old = r#"{"oso":2,"hook":true,"directory":"/d","running":[]}"#;
    let off = r#"{"oso":1,"hook":false,"directory":"/d","running":[]}"#;
    for (peer, first, why) in [
        (peer(900, 100), old, NotTaken::Version(KEY)),
        (peer(900, 100), r#"{"oso":1}"#, NotTaken::Unread(KEY)),
        (peer(900, 100), off, NotTaken::NoHook(KEY)),
        (peer(900, 300), HELLO, NotTaken::Launched(KEY)),
        (Peer::default(), HELLO, NotTaken::NoSessions),
    ] {
        let mut plugins = waiting();
        let (taken, told) = come(&mut plugins, 1, &peer, first);
        assert_eq!(taken, Err(why));
        assert!(!is_open(&told), "{why:?}: closed");
        let standing = plugins.0[0].word.standing(Instant::now());
        let after = come(&mut plugins, 2, &self::peer(900, 100), HELLO).0;
        // One that is not the plugin changes nothing; the plugin's own refusal is for good.
        let (stood, then) = match why {
            NotTaken::NoSessions | NotTaken::Launched(_) => (Standing::Waiting, Ok(())),
            _ => (Standing::Gone, Err(NotTaken::Gone(KEY))),
        };
        assert_eq!((standing, after), (stood, then), "{why:?}");
    }
    let mut none = Plugins::default();
    let (taken, _) = come(&mut none, 1, &peer(900, 100), HELLO);
    assert_eq!(taken, Err(NotTaken::NoSessions), "no session waits for one");
}

#[test]
fn the_same_process_may_connect_again_and_no_other() {
    let mut plugins = waiting();
    let (_, first) = come(&mut plugins, 1, &peer(900, 100), HELLO);
    let (taken, second) = come(&mut plugins, 2, &peer(900, 100), HELLO);
    assert_eq!(taken, Ok(()));
    plugins.gone(connection(1), Instant::now());
    assert!(!is_open(&first) && is_open(&second));
    let other = come(&mut plugins, 3, &peer(901, 100), HELLO).0;
    assert_eq!(other, Err(NotTaken::Another(KEY)));
    // The refused one's end is heard too, and is not the plugin's.
    plugins.gone(connection(3), Instant::now());
    assert!(is_open(&second));
    let standing = plugins.0[0].word.standing(Instant::now());
    assert_eq!(standing, Standing::Stands);
    plugins.gone(connection(2), Instant::now());
    let other = come(&mut plugins, 4, &peer(901, 100), HELLO).0;
    assert_eq!(other, Err(NotTaken::Another(KEY)), "none open");
    // The session's next process has a plugin of its own.
    plugins.wait_for(KEY, true);
    assert_eq!(come(&mut plugins, 5, &peer(901, 100), HELLO).0, Ok(()));
}

#[test]
fn no_plugins_word_outlives_the_socket() {
    let mut plugins = waiting();
    let (_, first) = come(&mut plugins, 1, &peer(900, 100), HELLO);
    let (_, second) = come(&mut plugins, 2, &peer(900, 100), HELLO);
    let now = Instant::now();
    plugins.all_gone(now);
    assert!(!is_open(&first) && !is_open(&second));
    assert_eq!(plugins.0[0].word.standing(now), Standing::Away);
}

#[test]
fn a_line_that_is_none_closes_the_connection_and_coming_back_does_not_help() {
    let mut plugins = waiting();
    let (_, told) = come(&mut plugins, 1, &peer(900, 100), HELLO);
    assert_eq!(plugins.said(connection(1), r#"{"type":"new","x":1}"#), None);
    assert!(is_open(&told), "a later kind is passed over");
    assert_eq!(plugins.said(connection(1), "not a line"), None);
    assert!(!is_open(&told));
    plugins.gone(connection(1), Instant::now());
    let (taken, _) = come(&mut plugins, 2, &peer(900, 100), HELLO);
    assert_eq!(taken, Err(NotTaken::Gone(KEY)));
}

#[test]
fn a_plugin_that_sent_too_many_lines_does_not_begin_anew() {
    let mut plugins = waiting();
    come(&mut plugins, 1, &peer(900, 100), HELLO).0.unwrap();
    assert_eq!(plugins.flooded(connection(9)), None, "of no session");
    assert_eq!(plugins.flooded(connection(1)), Some(KEY));
    plugins.gone(connection(1), Instant::now());
    let (taken, _) = come(&mut plugins, 2, &peer(900, 100), HELLO);
    assert_eq!(taken, Err(NotTaken::Gone(KEY)));
}

#[test]
fn one_plugin_holds_a_few_connections_at_most() {
    let mut plugins = waiting();
    let mut open = Vec::new();
    for number in 0..MAX_OPEN as u64 {
        let first = HELLO.replace("/d", &format!("/d{}", number / 2));
        let (taken, told) = come(&mut plugins, number, &peer(900, 100), &first);
        assert_eq!(taken, Ok(()));
        open.push(told);
    }
    let (taken, _) = come(&mut plugins, 99, &peer(900, 100), HELLO);
    assert_eq!(taken, Err(NotTaken::TooMany(KEY)));
    drop(open);
}

#[test]
fn a_directory_oso_cannot_read_ends_the_word_of_all() {
    let mut plugins = waiting();
    let (_, told) = come(&mut plugins, 1, &peer(900, 100), HELLO);
    let odd = HELLO.replace("/d", "/d\\n");
    let (taken, _) = come(&mut plugins, 2, &peer(900, 100), &odd);
    assert_eq!(taken, Err(NotTaken::Unread(KEY)));
    assert!(is_open(&told));
    let standing = plugins.0[0].word.standing(Instant::now());
    assert_eq!(standing, Standing::Gone);
}

#[test]
fn a_second_directory_is_the_plugins_too_and_must_stand() {
    let mut plugins = waiting();
    come(&mut plugins, 1, &peer(900, 100), HELLO).0.unwrap();
    let other = HELLO.replace("/d", "/e");
    come(&mut plugins, 2, &peer(900, 100), &other).0.unwrap();
    let now = Instant::now();
    assert_eq!(plugins.0[0].word.standing(now), Standing::Stands);
    plugins.gone(connection(1), now);
    assert_eq!(plugins.0[0].word.standing(now), Standing::Away);
    come(&mut plugins, 3, &peer(900, 100), HELLO).0.unwrap();
    assert_eq!(plugins.0[0].word.standing(now), Standing::Stands);
}

/// Who a real socket says is there: this process, whose parent stands for the session's.
/// Only Unix has the socket (ADR 0032).
#[cfg(unix)]
#[test]
fn a_real_connection_is_known_by_its_parent() {
    let (ours, _theirs) = ControlStream::pair().unwrap();
    let peer = ours.peer();
    let parent = peer.parent.as_ref().unwrap().pid();
    let mut plugins = waiting();
    let mut come = |child: u32| {
        let starts = Starts {
            process: Some(std::time::SystemTime::UNIX_EPOCH),
            parent: None,
        };
        let from = (&peer, starts, None);
        let said = (HELLO, Say::heard().0);
        let runs = Some(Runs { pid: child, ..RUNS });
        let taken = plugins.came(connection(1), from, said, |_| runs, Instant::now());
        taken.map(|(key, _)| key)
    };
    assert_eq!(come(std::process::id()), Err(NotTaken::NoSessions));
    assert_eq!(come(parent), Ok(KEY));
}

/// oso's exit stops a subagent's turn too, whose end the parent's own stop does not bring, and leaves the
/// turn of an open prompt to its cancel.
#[test]
fn an_exit_stops_every_turn_that_runs_but_the_prompts() {
    let mut plugins = waiting();
    let (_, told) = come(&mut plugins, 1, &peer(900, 100), HELLO);
    assert!(!plugins.interrupt_all(KEY, None), "no turn runs");
    for session in ["ses_b", "ses_a"] {
        let line = format!("{{\"type\":\"session.execution.started\",\"session\":\"{session}\"}}");
        plugins.said(connection(1), &line);
    }
    let said = || told.try_iter().collect::<String>();
    assert!(plugins.interrupt_all(KEY, None));
    assert_eq!(
        said(),
        "{\"interrupt\":\"ses_a\"}\n{\"interrupt\":\"ses_b\"}\n"
    );
    assert!(plugins.interrupt_all(KEY, Some("ses_a")));
    assert_eq!(said(), "{\"interrupt\":\"ses_b\"}\n");
    assert!(!plugins.interrupt_all(KEY + 1, None), "another session's");
}

/// An interrupt goes to the newest connection alone, as a reload's old one may not hear it.
#[test]
fn an_interrupt_goes_to_the_newest_connection_of_its_session() {
    let mut plugins = waiting();
    assert!(!plugins.interrupt(KEY, "ses_a"), "no plugin yet");
    let (_, first) = come(&mut plugins, 1, &peer(900, 100), HELLO);
    let (_, second) = come(&mut plugins, 2, &peer(900, 100), HELLO);
    assert!(plugins.interrupt(KEY, "ses_a"));
    assert_eq!(
        second.try_recv().as_deref(),
        Ok("{\"interrupt\":\"ses_a\"}\n")
    );
    assert!(is_open(&first), "and it was told nothing");
    assert!(!plugins.interrupt(KEY + 1, "ses_a"), "another session");
    assert!(!plugins.interrupt(KEY, "x\"}"), "no id of opencode's");
    plugins.gone(connection(2), Instant::now());
    assert!(plugins.interrupt(KEY, "ses_a"));
    assert!(first.try_recv().is_ok());
}

/// One left of an oso that has gone tries again every few seconds, and does not fill the log.
#[test]
fn a_plugin_of_no_session_is_said_once_in_a_while() {
    let (mut strangers, now) = (super::Strangers::default(), Instant::now());
    assert!(strangers.says(now));
    assert!(!strangers.says(now + super::Duration::from_secs(5)));
    assert!(strangers.says(now + super::STRANGER_SAID));
}
