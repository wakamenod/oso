//! `oso hosts`' words, and its stops refused or declined: no test here signals anything.
//!
//! Must not depend on: a host, the private directory or a terminal.

use std::time::SystemTime;

use super::{Answers, Asked, Known, Seen, parse, stop_these};
use crate::sessions::hosts::Unseen;

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

#[test]
fn the_words_after_hosts() {
    assert_eq!(parse(&args(&[])), Some(Asked::List));
    assert_eq!(parse(&args(&["stop", "--all"])), Some(Asked::StopAll));
    assert_eq!(
        parse(&args(&["stop", "12", "34"])),
        Some(Asked::Stop(vec![12, 34]))
    );
    for wrong in [
        &["stop"][..],
        &["stop", "x"],
        &["stop", "1"],
        &["stop", "0"],
        &["stop", "--all", "3"],
        &["list"],
    ] {
        assert_eq!(parse(&args(wrong)), None, "{wrong:?}");
    }
}

/// Answers as the test says, and counts the questions.
struct Told {
    terminal: bool,
    yes: bool,
    asked: usize,
}

impl Answers for Told {
    fn can_ask(&self) -> bool {
        self.terminal
    }

    fn yes(&mut self) -> bool {
        self.asked += 1;
        self.yes
    }
}

fn host(pid: u32, started: Option<SystemTime>) -> Seen {
    Seen {
        pid,
        started,
        what: Err(Unseen::Older),
    }
}

fn stopped(pids: &[u32], seen: &[Seen], told: &mut Told) -> (i32, String) {
    let mut said = Vec::new();
    let status = stop_these(pids, seen, &Known::default(), told, &mut said);
    (status, String::from_utf8(said).unwrap())
}

#[test]
fn a_stop_with_no_terminal_asks_nothing_and_stops_nothing() {
    let mut told = Told {
        terminal: false,
        yes: true,
        asked: 0,
    };
    let (status, said) = stopped(&[77], &[host(77, Some(SystemTime::now()))], &mut told);
    assert_eq!(status, 1);
    assert!(said.contains("asks on a terminal"), "{said}");
    assert_eq!(told.asked, 0);
}

#[test]
fn a_stop_is_refused_for_no_host_one_this_runs_under_and_one_of_no_known_start() {
    let mut told = Told {
        terminal: true,
        yes: true,
        asked: 0,
    };
    // This process's parent: this runs under it, as a session's tool would under its host.
    let parent = std::os::unix::process::parent_id();
    let seen = [host(parent, Some(SystemTime::now())), host(4_000_000, None)];
    let (status, said) = stopped(&[parent, 4_000_000, 4_000_001], &seen, &mut told);
    assert_eq!(status, 1);
    assert!(said.contains("runs under that host's claude"), "{said}");
    assert!(said.contains("not proven a session host"), "{said}");
    assert!(said.contains("4000001 is no session host"), "{said}");
    assert_eq!(told.asked, 0, "nothing was asked");
}

#[test]
fn an_unproven_host_is_never_stopped() {
    let mut told = Told {
        terminal: true,
        yes: true,
        asked: 0,
    };
    let mut seen = host(4_000_000, Some(SystemTime::now()));
    for unproven in [Unseen::Unreachable, Unseen::Unverified, Unseen::Replaced] {
        seen.what = Err(unproven);
        let (status, said) = stopped(&[4_000_000], std::slice::from_ref(&seen), &mut told);
        assert_eq!(status, 1);
        assert!(said.contains("not proven a session host"), "{said}");
    }
    assert_eq!(told.asked, 0);
}

#[test]
fn a_no_keeps_the_host() {
    let mut told = Told {
        terminal: true,
        yes: false,
        asked: 0,
    };
    let (status, said) = stopped(
        &[4_000_000],
        &[host(4_000_000, Some(SystemTime::now()))],
        &mut told,
    );
    assert_eq!(status, 0);
    assert_eq!(told.asked, 1);
    assert!(
        said.starts_with("Stop session host 4000000 (from an older oso)?"),
        "{said}"
    );
    assert!(!said.contains("Stopping"), "{said}");
}
