//! What the plugin's lines and closes come to, in each order they may be seen.
//!
//! Must not depend on: a running clock, sockets or the UI; each time is given.

use std::time::{Duration, Instant};

use super::{AWAY, Change, MAX_DIRECTORIES, MAX_SESSIONS, NotHeld, OVERLAP, Standing, Word};
use crate::sessions::driver::opencode::plugin::lines::{Hello, How, Line};

fn hello(running: &[&str]) -> Hello {
    of("/a", running)
}

fn of(directory: &str, running: &[&str]) -> Hello {
    Hello {
        hook: true,
        directory: directory.to_owned(),
        running: running.iter().map(|&id| id.to_owned()).collect(),
    }
}

fn start(id: &str) -> Line {
    Line::Started(id.to_owned())
}

fn end(id: &str, how: How) -> Line {
    Line::Ended(id.to_owned(), how)
}

fn began(id: &str) -> Change {
    Change::Started(id.to_owned())
}

fn over(id: &str, how: How) -> Change {
    Change::Ended(id.to_owned(), how)
}

fn said(id: &str, how: How) -> Change {
    Change::Said(id.to_owned(), how)
}

/// A word that connection 1 gave at the time returned.
fn stands(running: &[&str]) -> (Word<u32>, Instant) {
    let (mut word, now) = (Word::new(true), Instant::now());
    word.hello(1, hello(running), now).unwrap();
    (word, now)
}

#[test]
fn the_word_stands_from_the_first_line_until_the_plugin_is_away_for_too_long() {
    let now = Instant::now();
    let mut word = Word::new(true);
    assert_eq!(word.standing(now), Standing::Waiting);
    assert_eq!(word.connection(), None);
    assert_eq!(word.hello(1, hello(&[]), now), Ok(vec![]));
    assert_eq!(word.standing(now), Standing::Stands);
    assert_eq!(word.connection(), Some(1));
    word.closed(1, now);
    let last = now + AWAY - Duration::from_millis(1);
    assert_eq!(word.standing(now), Standing::Away);
    assert_eq!(word.standing(last), Standing::Away);
    assert_eq!(word.standing(now + AWAY), Standing::Gone);
    assert_eq!(word.connection(), None);
    word.closed(1, last);
    assert_eq!(word.standing(now + AWAY), Standing::Gone, "counted once");
}

#[test]
fn a_reload_stands_in_either_order_of_the_close_and_the_first_line() {
    let (mut word, now) = stands(&[]);
    word.closed(1, now);
    word.hello(2, hello(&[]), now).unwrap();
    assert_eq!(word.standing(now + AWAY), Standing::Stands, "close first");

    let (mut word, now) = stands(&[]);
    word.hello(2, hello(&[]), now).unwrap();
    word.closed(1, now);
    assert_eq!(word.standing(now + AWAY), Standing::Stands, "line first");
    assert_eq!(word.connection(), Some(2));
    word.closed(2, now);
    assert_eq!(word.standing(now), Standing::Away);
}

/// The plugin connects again by itself, and may be back before its old connection is seen to close.
#[test]
fn away_counts_from_the_last_connection_lost() {
    let (mut word, now) = stands(&["ses_a"]);
    let back = now + Duration::from_secs(1);
    assert_eq!(word.hello(2, hello(&["ses_a"]), back), Ok(vec![]));
    assert_eq!(word.connection(), Some(2), "the newer");
    word.closed(1, back);
    let lost = now + AWAY;
    assert_eq!(word.standing(lost), Standing::Stands);
    word.closed(2, lost);
    let last = lost + AWAY - Duration::from_millis(1);
    assert_eq!(word.standing(last), Standing::Away);
    assert_eq!(word.standing(lost + AWAY), Standing::Gone);
}

/// On each connection the plugin says again where its sessions are and which wait.
#[test]
fn what_is_said_again_on_a_new_connection_is_told_once() {
    let moved = || Line::Moved("ses_a".to_owned(), "/b".to_owned());
    let asked = || Line::Asked("ses_a".to_owned());
    let (mut word, now) = stands(&["ses_a"]);
    assert!(word.line(1, moved()).is_some());
    assert!(word.line(1, asked()).is_some());
    word.closed(1, now);
    assert_eq!(word.hello(2, hello(&["ses_a"]), now), Ok(vec![]));
    assert_eq!(word.line(2, moved()), None);
    assert_eq!(word.line(2, asked()), None);
}

#[test]
fn a_plugin_without_its_hook_is_taken_only_where_none_is_needed() {
    let now = Instant::now();
    let off = Hello {
        hook: false,
        directory: "/a".to_owned(),
        running: vec![],
    };
    let mut word = Word::new(true);
    assert_eq!(word.hello(1, off.clone(), now), Err(NotHeld::NoHook));
    assert_eq!(word.standing(now), Standing::Waiting);
    let (mut word, now) = stands(&["ses_a"]);
    assert_eq!(word.hello(2, off.clone(), now), Err(NotHeld::NoHook));
    assert_eq!(word.connection(), Some(1), "the one before stays");
    assert!(word.runs("ses_a"));
    let mut word = Word::new(false);
    assert_eq!(word.hello(1, off, now), Ok(vec![]));
    assert_eq!(word.standing(now), Standing::Stands);
}

#[test]
fn a_turn_counts_once() {
    let (mut word, _) = stands(&[]);
    assert_eq!(word.line(1, start("ses_a")), Some(began("ses_a")));
    assert_eq!(word.line(1, start("ses_a")), None);
    assert!(word.runs("ses_a"));
    let ended = over("ses_a", How::Failed);
    assert_eq!(word.line(1, end("ses_a", How::Failed)), Some(ended));
    assert!(!word.runs("ses_a"));
    for how in [How::Failed, How::Unsaid, How::Succeeded] {
        assert_eq!(word.line(1, end("ses_a", how)), None, "{how:?}");
    }
    assert_eq!(word.line(1, end("ses_b", How::Succeeded)), None, "no start");
    assert_eq!(word.line(1, Line::Other), None);
}

#[test]
fn a_first_line_is_the_truth_of_what_runs() {
    let (mut word, now) = stands(&["ses_a", "ses_b"]);
    assert!(word.runs("ses_a") && word.runs("ses_b"));
    let changes = word.hello(2, hello(&["ses_b", "ses_c"]), now);
    let expected = vec![over("ses_a", How::Unsaid), began("ses_c")];
    assert_eq!(changes, Ok(expected));
    assert!(!word.runs("ses_a") && word.runs("ses_b") && word.runs("ses_c"));
}

#[test]
fn how_a_turn_ended_is_told_once_when_it_is_said_late() {
    // By the new connection, after its first line did not name the turn.
    let (mut word, now) = stands(&["ses_a"]);
    word.hello(2, hello(&[]), now).unwrap();
    let late = Some(said("ses_a", How::Interrupted));
    assert_eq!(word.line(2, end("ses_a", How::Interrupted)), late);
    assert_eq!(word.line(2, end("ses_a", How::Interrupted)), None);
    // By the old one, whose last line is read after it.
    let (mut word, now) = stands(&["ses_a"]);
    word.hello(2, hello(&[]), now).unwrap();
    let late = Some(said("ses_a", How::Succeeded));
    assert_eq!(word.line(1, end("ses_a", How::Succeeded)), late);
    // Not of an earlier turn, once a new one runs.
    let (mut word, _) = stands(&["ses_a"]);
    let unsaid = over("ses_a", How::Unsaid);
    assert_eq!(word.line(1, end("ses_a", How::Unsaid)), Some(unsaid));
    word.line(1, start("ses_a"));
    word.line(1, end("ses_a", How::Failed));
    assert_eq!(word.line(1, end("ses_a", How::Succeeded)), None);
}

/// Both connections report two short turns. However their lines fall between each other, what the
/// older one says changes nothing.
#[test]
fn an_older_connections_lines_do_not_bring_a_turn_back() {
    let turns = || {
        [
            start("ses_a"),
            end("ses_a", How::Succeeded),
            start("ses_a"),
            end("ses_a", How::Failed),
        ]
    };
    let expected = [
        began("ses_a"),
        over("ses_a", How::Succeeded),
        began("ses_a"),
        over("ses_a", How::Failed),
    ];
    let mut orders = 0;
    for order in 0_u32..256 {
        if order.count_ones() != 4 {
            continue;
        }
        orders += 1;
        let (mut word, now) = stands(&[]);
        word.hello(2, hello(&[]), now).unwrap();
        let (mut old, mut new) = (turns().into_iter(), turns().into_iter());
        let changes: Vec<Change> = (0..8)
            .filter_map(|step| {
                if order & (1 << step) == 0 {
                    word.line(1, old.next().unwrap())
                } else {
                    word.line(2, new.next().unwrap())
                }
            })
            .collect();
        assert_eq!(changes, expected, "{order:08b}");
    }
    assert_eq!(orders, 70);
}

#[test]
fn a_closed_connections_line_starts_nothing() {
    let (mut word, now) = stands(&[]);
    word.closed(1, now);
    assert_eq!(word.line(1, start("ses_a")), None);
    assert_eq!(word.line(9, start("ses_a")), None, "one never seen");
}

#[test]
fn the_sessions_held_are_bounded() {
    let (mut word, _) = stands(&[]);
    for n in 0..MAX_SESSIONS {
        assert!(word.line(1, start(&format!("ses_{n}"))).is_some());
    }
    assert_eq!(word.line(1, start("ses_more")), None);
    for n in 0..MAX_SESSIONS {
        word.line(1, end(&format!("ses_{n}"), How::Unsaid));
    }
    word.line(1, start("ses_more"));
    word.line(1, end("ses_more", How::Unsaid));
    assert!(word.unsaid.len() <= MAX_SESSIONS);
}

#[test]
fn every_directory_must_stand_and_another_does_not_cover_one() {
    let (mut word, now) = stands(&[]);
    word.hello(2, of("/b", &[]), now).unwrap();
    assert_eq!(word.standing(now + AWAY), Standing::Stands, "two places");
    // One is lost, and a third opens just then.
    word.closed(1, now);
    word.hello(3, of("/c", &[]), now).unwrap();
    assert_eq!(word.standing(now), Standing::Away);
    let last = now + AWAY - Duration::from_millis(1);
    assert_eq!(word.standing(last), Standing::Away);
    // Its own line brings it back in time.
    word.hello(4, hello(&[]), last).unwrap();
    assert_eq!(word.standing(now + AWAY), Standing::Stands);
    word.closed(4, now);
    assert_eq!(word.standing(now + AWAY), Standing::Gone);
}

#[test]
fn once_gone_no_line_brings_it_back() {
    let (mut word, now) = stands(&[]);
    word.closed(1, now);
    // Nobody asked whether it stands in the meantime.
    let late = word.hello(2, hello(&[]), now + AWAY);
    assert_eq!(late, Err(NotHeld::Gone));
    assert_eq!(word.standing(now), Standing::Gone);
}

#[test]
fn two_connections_of_one_directory_are_a_reload_for_a_moment_only() {
    let (mut word, now) = stands(&[]);
    word.hello(2, hello(&[]), now).unwrap();
    let before = now + OVERLAP - Duration::from_millis(1);
    assert_eq!(word.standing(before), Standing::Stands);
    assert_eq!(word.standing(now + OVERLAP), Standing::Gone);
    word.closed(2, now + OVERLAP);
    assert_eq!(word.standing(now + OVERLAP), Standing::Gone, "for good");
}

#[test]
fn one_directory_too_many_ends_the_word() {
    let (mut word, now) = (Word::new(true), Instant::now());
    for n in 0..MAX_DIRECTORIES {
        let number = u32::try_from(n).unwrap();
        word.hello(number, of(&format!("/{n}"), &[]), now).unwrap();
    }
    assert_eq!(word.standing(now), Standing::Stands);
    let more = word.hello(99, of("/more", &[]), now);
    assert_eq!(more, Err(NotHeld::TooMany));
    assert_eq!(word.standing(now), Standing::Gone);
}

#[test]
fn turns_are_heard_from_another_directory_once_the_newest_closes() {
    let (mut word, now) = stands(&[]);
    word.hello(2, of("/b", &[]), now).unwrap();
    assert_eq!(word.line(1, start("ses_a")), None, "not the newest");
    assert_eq!(word.line(2, start("ses_a")), Some(began("ses_a")));
    word.closed(2, now);
    assert_eq!(word.connection(), Some(1));
    let ended = Some(over("ses_a", How::Succeeded));
    assert_eq!(word.line(1, end("ses_a", How::Succeeded)), ended);
}

#[test]
fn a_move_and_a_request_that_waits_are_told_once_whoever_says_them() {
    let moved = |to: &str| Line::Moved("ses_a".to_owned(), to.to_owned());
    let told = |to: &str| Some(Change::Moved("ses_a".to_owned(), to.to_owned()));
    let asked = || Line::Asked("ses_a".to_owned());
    let waits = || Some(Change::Asked("ses_a".to_owned()));
    let (mut word, now) = stands(&["ses_a"]);
    word.hello(2, of("/b", &["ses_a"]), now).unwrap();
    assert_eq!(word.line(1, moved("/b")), told("/b"), "the older one");
    assert_eq!(word.line(2, moved("/b")), None);
    assert_eq!(word.line(2, moved("/a")), told("/a"), "and back");
    assert_eq!(word.line(1, asked()), waits());
    assert_eq!(word.line(2, asked()), None);
    word.line(2, end("ses_a", How::Succeeded));
    assert_eq!(word.line(1, asked()), None, "late");
    word.line(2, start("ses_a"));
    assert_eq!(word.line(2, asked()), waits(), "another turn");
    assert_eq!(word.line(9, moved("/c")), None, "one never seen");
}

#[test]
fn a_subagent_runs_beside_its_session() {
    let (mut word, _) = stands(&["ses_a"]);
    assert!(!word.others_run("ses_a"));
    word.line(1, start("ses_b"));
    word.line(1, end("ses_a", How::Succeeded));
    assert!(word.others_run("ses_a"));
    word.line(1, end("ses_b", How::Succeeded));
    assert!(!word.others_run("ses_a"));
}
